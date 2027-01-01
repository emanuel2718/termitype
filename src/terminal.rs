//! What comes from the terminal: keys, a new size, and answers to what we asked it.
//!
//! crossterm can do this too. But it goes through several layers for each key, it does not know
//! the answers that we are interested in, and it does not hand out the bytes before they are
//! decoded, which is what makes it possible to answer a key before anything else happens. See
//! `Screen::prepare_echo`.

use crossterm::event::KeyEvent;
use std::{io, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Key(KeyEvent),
    /// A character of a text that was pasted. Nobody typed it, so it must not count as that
    Pasted(char),
    /// Whether the terminal can show images. There is no answer if it does not even know what that is
    CanShowImages(bool),
    /// The color of the background or of the cursor. See `tui::colors`
    Color(u8, (u8, u8, u8)),
}

/// Whether this is the terminal that comes with macOS, which needs a few things done differently
pub fn is_terminal_app() -> bool {
    std::env::var_os("TERM_PROGRAM").is_some_and(|name| name == "Apple_Terminal")
}

#[cfg(unix)]
pub use unix::{Events, stopped_by};

#[cfg(not(unix))]
pub use other::{Events, stopped_by};

/// Sleeping is a single system call, which ends when there is something to do
#[cfg(unix)]
mod unix {
    use super::{
        Event,
        decode::{Decoded, decode},
        first_of,
    };
    use std::{
        fs::File,
        io::{self, IsTerminal, Read},
        mem::MaybeUninit,
        os::fd::{AsRawFd, FromRawFd, IntoRawFd},
        ptr,
        sync::atomic::{AtomicBool, AtomicI32, Ordering},
        time::{Duration, Instant},
    };

    /// Longer than any key or answer
    const MAX_PENDING: usize = 256;

    /// What the terminal puts around a text that is pasted, because we ask for it
    const PASTE_START: &[u8] = b"\x1b[200~";
    const PASTE_END: &[u8] = b"\x1b[201~";
    const CTRL_C: u8 = 0x03;

    /// How long to wait for the rest of a key
    const MAX_SPLIT: Duration = Duration::from_millis(20);

    static DID_RESIZE: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_resize(_: libc::c_int) {
        DID_RESIZE.store(true, Ordering::Relaxed);
    }

    /// Signals that ask us to end. Ctrl+C is not one of them, because it arrives as a key
    const STOP_SIGNALS: [libc::c_int; 2] = [libc::SIGTERM, libc::SIGINT];

    static STOPPED_BY: AtomicI32 = AtomicI32::new(0);

    extern "C" fn on_stop(signal: libc::c_int) {
        STOPPED_BY.store(signal, Ordering::Relaxed);
    }

    /// The signal that asked us to end
    pub fn stopped_by() -> Option<i32> {
        Some(STOPPED_BY.load(Ordering::Relaxed)).filter(|signal| *signal != 0)
    }

    pub struct Events {
        /// Never closed, because it may be the standard input
        tty: std::mem::ManuallyDrop<File>,
        buffer: [u8; 1024],
        /// The part of the buffer that is not decoded yet
        start: usize,
        end: usize,
        /// Since when there is an escape character after the end. See `hold_back`
        held_since: Option<Instant>,
        /// Between the start and the end of a text that is pasted
        is_pasting: bool,
        sleep: Sleep,
    }

    /// How to wait
    enum Sleep {
        /// Takes the signals that are blocked meanwhile
        Pselect(libc::sigset_t),
        #[cfg(target_os = "macos")]
        Kqueue(super::kqueue::Kqueue),
    }

    impl Events {
        pub fn new() -> io::Result<Self> {
            let tty = if io::stdin().is_terminal() {
                // SAFETY: the standard input stays open, and we never close it either
                unsafe { File::from_raw_fd(libc::STDIN_FILENO) }
            } else {
                let tty = File::open("/dev/tty")?;
                // SAFETY: it was just given up by the only owner
                unsafe { File::from_raw_fd(tty.into_raw_fd()) }
            };
            catch_signals()?;
            #[cfg(target_os = "macos")]
            let sleep = match super::kqueue::Kqueue::new(tty.as_raw_fd()) {
                Ok(kqueue) => Sleep::Kqueue(kqueue),
                // it does not accept `/dev/tty`
                Err(_) => Sleep::Pselect(block_signals()),
            };
            #[cfg(not(target_os = "macos"))]
            let sleep = Sleep::Pselect(block_signals());
            Ok(Self {
                tty: std::mem::ManuallyDrop::new(tty),
                buffer: [0; 1024],
                start: 0,
                end: 0,
                held_since: None,
                is_pasting: false,
                sleep,
            })
        }

        #[cfg(test)]
        pub const fn is_pasting(&self) -> bool {
            self.is_pasting
        }

        #[cfg(test)]
        pub fn from_file(file: File) -> Self {
            Self {
                tty: std::mem::ManuallyDrop::new(file),
                buffer: [0; 1024],
                start: 0,
                end: 0,
                held_since: None,
                is_pasting: false,
                // SAFETY: a set without any signals is all zeros
                sleep: Sleep::Pselect(unsafe { std::mem::zeroed() }),
            }
        }

        /// Sleeps until something arrives, the size changes, or the time is up
        pub fn wait(&mut self, timeout: Option<Duration>) -> io::Result<()> {
            let until_rest = self
                .held_since
                .map(|since| MAX_SPLIT.saturating_sub(since.elapsed()));
            let timeout = first_of([timeout, until_rest]);
            let is_ready = match &self.sleep {
                Sleep::Pselect(mask) => pselect(self.tty.as_raw_fd(), timeout, mask),
                #[cfg(target_os = "macos")]
                Sleep::Kqueue(kqueue) => kqueue.wait(timeout),
            };
            match is_ready {
                Ok(true) => self.read(),
                Ok(false) => {
                    let is_over = |since: Instant| since.elapsed() >= MAX_SPLIT;
                    if self.held_since.take_if(|since| is_over(*since)).is_some() {
                        self.end += 1;
                    }
                    Ok(())
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => Ok(()),
                Err(err) => Err(err),
            }
        }

        fn read(&mut self) -> io::Result<()> {
            if self.held_since.take().is_some() {
                self.end += 1;
            }
            self.buffer.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
            if self.end > MAX_PENDING {
                // whatever this is, it is not for us
                self.end = 0;
            }
            match self.tty.read(&mut self.buffer[self.end..]) {
                Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(length) => {
                    self.end += length;
                    self.hold_back(length);
                    Ok(())
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => Ok(()),
                Err(err) => Err(err),
            }
        }

        /// When a lot arrives at once it may be cut off anywhere, for example if somebody holds an
        /// arrow key while we are busy. An escape character at the end is a key of its own then, or
        /// the first part of one.
        fn hold_back(&mut self, length: usize) {
            if length > 1 && self.buffer[self.end - 1] == b'\x1b' {
                self.end -= 1;
                self.held_since = Some(Instant::now());
            }
        }

        /// The keys that arrived and are not decoded yet
        pub fn pending(&self) -> &[u8] {
            if self.is_pasting { &[] } else { self.rest() }
        }

        fn rest(&self) -> &[u8] {
            &self.buffer[self.start..self.end]
        }

        pub fn take(&mut self) -> Option<Event> {
            loop {
                if self.is_pasting {
                    if let Some(chr) = self.take_pasted() {
                        return Some(Event::Pasted(chr));
                    }
                    if self.is_pasting {
                        return None;
                    }
                }
                if self.rest().starts_with(PASTE_START) {
                    self.start += PASTE_START.len();
                    self.is_pasting = true;
                    continue;
                }
                match decode(self.rest()) {
                    Decoded::Event(length, event) => {
                        self.start += length;
                        return Some(event);
                    }
                    Decoded::Nothing(length) => self.start += length,
                    Decoded::Incomplete => return None,
                }
            }
        }

        /// All of this paste that has arrived so far, including its first decoded character.
        /// Leave any keys after the end marker for the next call to `take`.
        pub(crate) fn pasted(&mut self, first: char) -> impl Iterator<Item = char> + '_ {
            std::iter::once(first).chain(std::iter::from_fn(|| self.take_pasted()))
        }

        /// The next character of a text that is pasted. None if it is over or if the rest did not
        /// arrive yet.
        fn take_pasted(&mut self) -> Option<char> {
            loop {
                let rest = self.rest();
                match *rest.first()? {
                    _ if rest.starts_with(PASTE_END) => {
                        self.start += PASTE_END.len();
                        self.is_pasting = false;
                        return None;
                    }
                    _ if PASTE_END.starts_with(rest) => return None,
                    // the way out if the end got lost
                    CTRL_C => {
                        self.is_pasting = false;
                        return None;
                    }
                    // the space between the last word of a line and the next one
                    b'\r' | b'\n' | b'\t' => {
                        self.start += 1;
                        return Some('\n');
                    }
                    byte if byte.is_ascii_control() => self.start += 1,
                    _ => match decode(rest) {
                        Decoded::Event(length, event) => {
                            self.start += length;
                            if let Event::Key(key) = event
                                && let Some(chr) = key.code.as_char()
                            {
                                return Some(chr);
                            }
                        }
                        Decoded::Nothing(length) => self.start += length,
                        Decoded::Incomplete => return None,
                    },
                }
            }
        }

        /// Whether the size may have changed since the last call
        pub fn did_resize(&mut self) -> bool {
            DID_RESIZE.load(Ordering::Relaxed) && DID_RESIZE.swap(false, Ordering::Relaxed)
        }
    }

    pub fn to_timespec(duration: Duration) -> libc::timespec {
        libc::timespec {
            tv_sec: duration.as_secs().min(1 << 24) as libc::time_t,
            tv_nsec: duration.subsec_nanos() as _,
        }
    }

    /// Returns true if there is something to read
    fn pselect(
        fd: libc::c_int,
        timeout: Option<Duration>,
        mask: &libc::sigset_t,
    ) -> io::Result<bool> {
        let timeout = timeout.map(to_timespec);
        // SAFETY: all pointers are valid or null. The set is initialized by `FD_ZERO`, and the
        // descriptor is either 0 or one of the first that were opened, so it fits in there
        let ready = unsafe {
            let mut fds = MaybeUninit::<libc::fd_set>::uninit();
            libc::FD_ZERO(fds.as_mut_ptr());
            libc::FD_SET(fd, fds.as_mut_ptr());
            libc::pselect(
                fd + 1,
                fds.as_mut_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
                timeout.as_ref().map_or(ptr::null(), ptr::from_ref),
                mask,
            )
        };
        match ready {
            0.. => Ok(ready > 0),
            _ => Err(io::Error::last_os_error()),
        }
    }

    fn catch_signals() -> io::Result<()> {
        catch(libc::SIGWINCH, on_resize, 0)?;
        for signal in STOP_SIGNALS {
            // only the first one, so that the second one works even if we are stuck
            catch(signal, on_stop, libc::SA_RESETHAND)?;
        }
        Ok(())
    }

    fn catch(
        signal: libc::c_int,
        handler: extern "C" fn(libc::c_int),
        flags: libc::c_int,
    ) -> io::Result<()> {
        // SAFETY: all pointers are valid, the struct is initialized before it is used, and the
        // handlers do nothing but to set a flag
        let result = unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = handler as libc::sighandler_t;
            action.sa_flags = flags;
            libc::sigemptyset(&raw mut action.sa_mask);
            libc::sigaction(signal, &raw const action, ptr::null_mut())
        };
        match result {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    /// Blocks the signals that we wait for, except while we sleep. Or else one could arrive right
    /// before that, and we would sleep through it. Returns the mask for sleeping.
    fn block_signals() -> libc::sigset_t {
        // SAFETY: all pointers are valid, and the sets are initialized before they are used
        unsafe {
            let mut blocked = std::mem::zeroed();
            let mut before = std::mem::zeroed();
            libc::sigemptyset(&raw mut blocked);
            for signal in [libc::SIGWINCH].into_iter().chain(STOP_SIGNALS) {
                libc::sigaddset(&raw mut blocked, signal);
            }
            libc::pthread_sigmask(libc::SIG_BLOCK, &raw const blocked, &raw mut before);
            for signal in [libc::SIGWINCH].into_iter().chain(STOP_SIGNALS) {
                libc::sigdelset(&raw mut before, signal);
            }
            before
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::unix::Events;
    use super::*;
    use crossterm::event::KeyCode;
    use std::{
        fs::File,
        io::Write,
        os::fd::{FromRawFd, OwnedFd},
    };

    fn pipe() -> (File, File) {
        let mut ends = [0; 2];
        // SAFETY: there is space for two descriptors, and nobody else owns them
        let [reader, writer] = unsafe {
            assert_eq!(libc::pipe(ends.as_mut_ptr()), 0);
            ends.map(|end| OwnedFd::from_raw_fd(end))
        };
        (reader.into(), writer.into())
    }

    fn take_all(events: &mut Events) -> Vec<KeyCode> {
        events.wait(Some(Duration::from_secs(5))).unwrap();
        std::iter::from_fn(|| events.take())
            .filter_map(|event| match event {
                Event::Key(key) => Some(key.code),
                _ => None,
            })
            .collect()
    }

    /// The buffer has space for 341 arrow keys and one byte
    #[test]
    fn test_many_keys_at_once() {
        let (reader, mut writer) = pipe();
        let mut events = Events::from_file(reader);
        writer.write_all(&b"\x1b[C".repeat(1000)).unwrap();
        let mut count = 0;
        while count < 1000 {
            let codes = take_all(&mut events);
            assert!(!codes.is_empty(), "stuck after {count}");
            assert!(codes.iter().all(|code| *code == KeyCode::Right));
            count += codes.len();
        }
        assert_eq!(count, 1000);
    }

    #[test]
    fn test_escape_after_other_keys() {
        let (reader, mut writer) = pipe();
        let mut events = Events::from_file(reader);
        writer.write_all(b"a\x1b").unwrap();
        assert_eq!(take_all(&mut events), [KeyCode::Char('a')]);
        assert_eq!(take_all(&mut events), [KeyCode::Esc]);
        // on its own there is nothing to wait for
        writer.write_all(b"\x1b").unwrap();
        assert_eq!(take_all(&mut events), [KeyCode::Esc]);
    }

    /// Whatever is pasted, and wherever the connection splits it, none of it is a key
    #[test]
    fn test_pasting_is_not_typing() {
        let key = |chr| Event::Key(KeyCode::Char(chr).into());
        let mut expected = vec![key('a')];
        expected.extend("one\n\n ñ日[A".chars().map(Event::Pasted));
        expected.push(key('b'));
        let bytes = "a\x1b[200~one\r\t \x1bñ日\x1b[A\x1b[201~b".as_bytes();
        for split in 1..=bytes.len() {
            let (reader, mut writer) = pipe();
            let mut events = Events::from_file(reader);
            let mut taken = Vec::new();
            for part in [&bytes[..split], &bytes[split..]] {
                if part.is_empty() {
                    continue;
                }
                writer.write_all(part).unwrap();
                events.wait(Some(Duration::from_secs(5))).unwrap();
                while let Some(event) = events.take() {
                    taken.push(event);
                }
                if events.is_pasting() {
                    assert!(events.pending().is_empty(), "it must not be echoed");
                }
            }
            assert_eq!(taken, expected, "split at {split}");
        }
    }

    #[test]
    fn a_paste_batch_stops_at_split_utf8_the_end_marker_or_quit() {
        let (reader, mut writer) = pipe();
        let mut events = Events::from_file(reader);
        for (bytes, expected) in [
            (&b"\x1b[200~a\tb\xe7"[..], "a\nb"),
            (&b"\x8c\xab\x1b[20"[..], "猫"),
            (&b"1~\x1b[200~cd\x03"[..], "cd"),
        ] {
            writer.write_all(bytes).unwrap();
            events.wait(Some(Duration::from_secs(5))).unwrap();
            let Some(Event::Pasted(first)) = events.take() else {
                panic!("expected a paste")
            };
            assert_eq!(events.pasted(first).collect::<String>(), expected);
        }
        let Some(Event::Key(key)) = events.take() else {
            panic!("lost Ctrl+C")
        };
        assert_eq!(key.code, KeyCode::Char('c'));
        assert_eq!(key.modifiers, crossterm::event::KeyModifiers::CONTROL);
    }

    #[test]
    fn test_long_paste_and_a_lost_end() {
        let (reader, mut writer) = pipe();
        let mut events = Events::from_file(reader);
        let mut text = b"\x1b[200~".to_vec();
        text.extend(b"word ".repeat(1000));
        writer.write_all(&text).unwrap();
        let mut count = 0;
        while count < 5000 {
            events.wait(Some(Duration::from_secs(5))).unwrap();
            while let Some(event) = events.take() {
                assert!(matches!(event, Event::Pasted(_)));
                count += 1;
            }
        }
        // there has to be a way to quit
        writer.write_all(b"\x03").unwrap();
        assert_eq!(take_all(&mut events), [KeyCode::Char('c')]);
    }
}

/// The way to sleep on macOS.
///
/// It lets most timers be late in order to save energy, so an animation gets a frame every 10.4 ms
/// instead of every 8.3, or whenever. That is fine for the clock of a test, but not for something
/// that glides. These timers are the exception, and only this can wait for them.
#[cfg(target_os = "macos")]
mod kqueue {
    use super::unix::to_timespec;
    use std::{io, mem::MaybeUninit, ptr, time::Duration};

    /// Timeouts up to this belong to animations
    const PRECISE: Duration = Duration::from_millis(20);
    const TIMER: usize = 1;

    pub struct Kqueue {
        queue: libc::c_int,
    }

    fn event(ident: usize, filter: i16, flags: u16, fflags: u32, data: isize) -> libc::kevent {
        libc::kevent {
            ident,
            filter,
            flags,
            fflags,
            data,
            udata: ptr::null_mut(),
        }
    }

    impl Kqueue {
        pub fn new(tty: libc::c_int) -> io::Result<Self> {
            // SAFETY: there are no arguments
            let queue = unsafe { libc::kqueue() };
            if queue < 0 {
                return Err(io::Error::last_os_error());
            }
            // it remembers signals that arrive before we sleep
            let signal = |signal: libc::c_int| {
                let flags = libc::EV_ADD | libc::EV_CLEAR;
                event(signal as usize, libc::EVFILT_SIGNAL, flags, 0, 0)
            };
            let changes = [
                event(tty as usize, libc::EVFILT_READ, libc::EV_ADD, 0, 0),
                signal(libc::SIGWINCH),
                signal(libc::SIGTERM),
                signal(libc::SIGINT),
            ];
            // SAFETY: the array has four elements, and nothing is returned
            let result = unsafe {
                libc::kevent(queue, changes.as_ptr(), 4, ptr::null_mut(), 0, ptr::null())
            };
            match result {
                0 => Ok(Self { queue }),
                _ => Err(io::Error::last_os_error()),
            }
        }

        /// Returns true if there is something to read
        pub fn wait(&self, timeout: Option<Duration>) -> io::Result<bool> {
            let timer = timeout
                .filter(|timeout| !timeout.is_zero() && *timeout <= PRECISE)
                .map(|timeout| {
                    event(
                        TIMER,
                        libc::EVFILT_TIMER,
                        libc::EV_ADD | libc::EV_ONESHOT,
                        libc::NOTE_USECONDS | libc::NOTE_CRITICAL,
                        timeout.as_micros() as isize,
                    )
                });
            let timeout = timeout.filter(|_| timer.is_none()).map(to_timespec);
            let mut happened = MaybeUninit::<[libc::kevent; 5]>::uninit();
            // SAFETY: the pointers are valid or null, and the lengths are right
            let count = unsafe {
                libc::kevent(
                    self.queue,
                    timer.as_ref().map_or(ptr::null(), ptr::from_ref),
                    timer.is_some().into(),
                    happened.as_mut_ptr().cast(),
                    5,
                    timeout.as_ref().map_or(ptr::null(), ptr::from_ref),
                )
            };
            if count < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: that many are initialized
            let happened = unsafe {
                std::slice::from_raw_parts(happened.as_ptr().cast::<libc::kevent>(), count as usize)
            };
            Ok(happened
                .iter()
                .any(|event| event.filter == libc::EVFILT_READ))
        }
    }
}

/// Where there are no such system calls it is up to crossterm
#[cfg(not(unix))]
mod other {
    use super::Event;
    use crossterm::event::{self, KeyEventKind};
    use std::{collections::VecDeque, io, time::Duration};

    /// There are no signals here
    pub const fn stopped_by() -> Option<i32> {
        None
    }

    #[derive(Default)]
    pub struct Events {
        queue: VecDeque<Event>,
        did_resize: bool,
    }

    impl Events {
        pub fn new() -> io::Result<Self> {
            Ok(Self::default())
        }

        pub fn wait(&mut self, timeout: Option<Duration>) -> io::Result<()> {
            // how long to sleep if there is nothing to wake up for
            const FOREVER: Duration = Duration::from_secs(24 * 60 * 60);
            let mut has_event = event::poll(timeout.unwrap_or(FOREVER))?;
            while has_event {
                match event::read()? {
                    // https://ratatui.rs/faq/#why-am-i-getting-duplicate-key-events-on-windows
                    event::Event::Key(key) if key.kind == KeyEventKind::Press => {
                        self.queue.push_back(Event::Key(key));
                    }
                    event::Event::Resize(..) => self.did_resize = true,
                    _ => {}
                }
                has_event = event::poll(Duration::ZERO)?;
            }
            Ok(())
        }

        pub fn pending(&self) -> &[u8] {
            &[]
        }

        pub fn take(&mut self) -> Option<Event> {
            self.queue.pop_front()
        }

        pub(crate) fn pasted(&mut self, first: char) -> impl Iterator<Item = char> {
            std::iter::once(first)
        }

        pub fn did_resize(&mut self) -> bool {
            std::mem::take(&mut self.did_resize)
        }
    }
}

/// See <https://invisible-island.net/xterm/ctlseqs/ctlseqs.html>
#[cfg(unix)]
mod decode {
    use super::Event;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    const ESC: u8 = 0x1b;

    /// The number is how many bytes that was
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Decoded {
        Event(usize, Event),
        /// Something that we do not know or care about
        Nothing(usize),
        /// The rest did not arrive yet
        Incomplete,
    }

    pub fn decode(bytes: &[u8]) -> Decoded {
        match bytes {
            [] => Decoded::Incomplete,
            [ESC, rest @ ..] => decode_escape(rest),
            [byte, ..] if *byte < 0x80 => key(1, decode_ascii(*byte)),
            _ => decode_utf8(bytes),
        }
    }

    fn key(length: usize, key: KeyEvent) -> Decoded {
        Decoded::Event(length, Event::Key(key))
    }

    fn decode_ascii(byte: u8) -> KeyEvent {
        let ctrl = |chr: u8| KeyEvent::new(KeyCode::Char(chr.into()), KeyModifiers::CONTROL);
        match byte {
            b'\r' => KeyCode::Enter.into(),
            b'\t' => KeyCode::Tab.into(),
            0x7f => KeyCode::Backspace.into(),
            ESC => KeyCode::Esc.into(),
            0 => ctrl(b' '),
            0x01..=0x1a => ctrl(byte - 1 + b'a'),
            0x1c..=0x1f => ctrl(byte - 0x1c + b'4'),
            _ => character(byte.into()),
        }
    }

    fn character(chr: char) -> KeyEvent {
        let modifiers = if chr.is_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        KeyEvent::new(KeyCode::Char(chr), modifiers)
    }

    fn decode_utf8(bytes: &[u8]) -> Decoded {
        let length = match bytes[0] {
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => return Decoded::Nothing(1),
        };
        let Some(chr) = bytes.get(..length) else {
            return Decoded::Incomplete;
        };
        match str::from_utf8(chr).map(|chr| chr.chars().next()) {
            Ok(Some(chr)) => key(length, character(chr)),
            _ => Decoded::Nothing(1),
        }
    }

    /// Decodes what comes after an escape character
    fn decode_escape(bytes: &[u8]) -> Decoded {
        match bytes {
            // The key itself sends nothing but this character. Everything else arrives at once
            [] => key(1, KeyCode::Esc.into()),
            [ESC, ..] => key(1, KeyCode::Esc.into()),
            [b'['] | [b'O'] | [b'_'] => Decoded::Incomplete,
            [b'[', rest @ ..] => decode_csi(rest),
            [b'O', code, ..] => match function_key(*code) {
                Some(code) => key(3, code.into()),
                None => Decoded::Nothing(3),
            },
            [b'_', b'G', rest @ ..] => decode_answer(rest),
            [b']', rest @ ..] if is_color(rest) => decode_color(rest),
            _ => match decode(bytes) {
                Decoded::Event(length, Event::Key(mut event)) => {
                    event.modifiers |= KeyModifiers::ALT;
                    key(length + 1, event)
                }
                Decoded::Event(length, _) | Decoded::Nothing(length) => {
                    Decoded::Nothing(length + 1)
                }
                Decoded::Incomplete => Decoded::Incomplete,
            },
        }
    }

    const fn function_key(code: u8) -> Option<KeyCode> {
        Some(match code {
            b'A' => KeyCode::Up,
            b'B' => KeyCode::Down,
            b'C' => KeyCode::Right,
            b'D' => KeyCode::Left,
            b'F' => KeyCode::End,
            b'H' => KeyCode::Home,
            b'P'..=b'S' => KeyCode::F(code - b'P' + 1),
            _ => return None,
        })
    }

    /// Decodes what comes after `ESC [`: numbers, and a letter that says what they are about
    fn decode_csi(bytes: &[u8]) -> Decoded {
        // the console of Linux is the only one that sends this
        if let [b'[', rest @ ..] = bytes {
            return match rest {
                [] => Decoded::Incomplete,
                [code @ b'A'..=b'E', ..] => key(4, KeyCode::F(code - b'A' + 1).into()),
                _ => Decoded::Nothing(4),
            };
        }
        // the mouse, from a terminal that only knows the old way: a button and a place, one byte each
        if let [b'M', rest @ ..] = bytes {
            return match rest {
                [_, _, _, ..] => Decoded::Nothing(6),
                _ => Decoded::Incomplete,
            };
        }
        let Some(end) = bytes.iter().position(|byte| (0x40..=0x7e).contains(byte)) else {
            return Decoded::Incomplete;
        };
        let length = end + 3;
        let mut numbers = bytes[..end].split(|byte| *byte == b';').map(|number| {
            // there may be details after a colon
            let number = number.split(|byte| *byte == b':').next();
            let number = number.and_then(|number| str::from_utf8(number).ok());
            number.and_then(|number| number.parse::<u32>().ok())
        });
        let number = numbers.next().flatten();
        let mask = numbers.next().flatten().unwrap_or(1).saturating_sub(1);
        let mut modifiers = KeyModifiers::NONE;
        for (bit, modifier) in [
            (1, KeyModifiers::SHIFT),
            (2, KeyModifiers::ALT),
            (4, KeyModifiers::CONTROL),
            (8, KeyModifiers::SUPER),
        ] {
            if mask & bit != 0 {
                modifiers |= modifier;
            }
        }

        let code = match (bytes[end], number) {
            (b'Z', _) => {
                modifiers |= KeyModifiers::SHIFT;
                Some(KeyCode::BackTab)
            }
            (b'~', Some(number)) => numbered_key(number),
            (b'u', Some(number)) => match number {
                13 => Some(KeyCode::Enter),
                9 => Some(KeyCode::Tab),
                27 => Some(KeyCode::Esc),
                127 => Some(KeyCode::Backspace),
                // letters from the private area stand for keys that we have no use for
                0xe000..=0xf8ff => None,
                _ => char::from_u32(number).map(KeyCode::Char),
            },
            // answers, and not keys
            (b'R', _) => None,
            _ if bytes.first() == Some(&b'?') => None,
            (letter, _) => function_key(letter),
        };
        match code {
            Some(code) => key(length, KeyEvent::new(code, modifiers)),
            None => Decoded::Nothing(length),
        }
    }

    const fn numbered_key(number: u32) -> Option<KeyCode> {
        Some(match number {
            1 | 7 => KeyCode::Home,
            2 => KeyCode::Insert,
            3 => KeyCode::Delete,
            4 | 8 => KeyCode::End,
            5 => KeyCode::PageUp,
            6 => KeyCode::PageDown,
            11..=15 => KeyCode::F(number as u8 - 10),
            17..=21 => KeyCode::F(number as u8 - 11),
            23..=24 => KeyCode::F(number as u8 - 12),
            _ => return None,
        })
    }

    /// Decodes what comes after `ESC _ G`: a number, `;`, and `OK` or what is wrong
    fn decode_answer(bytes: &[u8]) -> Decoded {
        let Some(end) = bytes.windows(2).position(|pair| pair == [ESC, b'\\']) else {
            return Decoded::Incomplete;
        };
        let is_ok = bytes[..end].ends_with(b";OK");
        Decoded::Event(end + 5, Event::CanShowImages(is_ok))
    }

    /// The start of an answer about the background or the cursor. Without the rest it could be a key
    /// that is pressed together with alt too, but that one does nothing
    fn is_color(bytes: &[u8]) -> bool {
        let starts_with = |answer: &[u8]| {
            let length = bytes.len().min(answer.len());
            bytes[..length] == answer[..length]
        };
        starts_with(b"11;rgb") || starts_with(b"12;rgb")
    }

    /// Decodes what comes after `ESC ]`: a number, `;`, and a color such as `rgb:ffff/8080/0000`,
    /// where the first two digits of each part are enough
    fn decode_color(bytes: &[u8]) -> Decoded {
        let Some(end) = bytes.iter().position(|byte| matches!(*byte, ESC | 0x07)) else {
            return Decoded::Incomplete;
        };
        let length = match bytes[end..] {
            [ESC] => return Decoded::Incomplete,
            [ESC, b'\\', ..] => end + 4,
            [ESC, ..] => return Decoded::Nothing(end + 2),
            _ => end + 3,
        };
        let parse = || {
            let (code, color) = str::from_utf8(&bytes[..end]).ok()?.split_once(';')?;
            let mut parts = color.split_once(':')?.1.split('/').map(|part| {
                let digits = part.get(..2)?;
                u8::from_str_radix(digits, 16).ok()
            });
            let mut next = || parts.next().flatten();
            Some(Event::Color(
                code.parse().ok()?,
                (next()?, next()?, next()?),
            ))
        };
        match parse() {
            Some(event) => Decoded::Event(length, event),
            None => Decoded::Nothing(length),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn decode_all(mut bytes: &[u8]) -> Vec<Event> {
            let mut events = Vec::new();
            loop {
                match decode(bytes) {
                    Decoded::Event(length, event) => {
                        events.push(event);
                        bytes = &bytes[length..];
                    }
                    Decoded::Nothing(length) => bytes = &bytes[length..],
                    Decoded::Incomplete => return events,
                }
            }
        }

        fn press(modifiers: KeyModifiers, code: KeyCode) -> Event {
            Event::Key(KeyEvent::new(code, modifiers))
        }

        #[test]
        fn test_keys() {
            use KeyCode::*;
            const NONE: KeyModifiers = KeyModifiers::NONE;
            const CTRL: KeyModifiers = KeyModifiers::CONTROL;
            const ALT: KeyModifiers = KeyModifiers::ALT;
            const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
            for (bytes, modifiers, code) in [
                ("a", NONE, Char('a')),
                ("A", SHIFT, Char('A')),
                (" ", NONE, Char(' ')),
                ("ñ", NONE, Char('ñ')),
                ("日", NONE, Char('日')),
                ("👍", NONE, Char('👍')),
                ("\r", NONE, Enter),
                ("\t", NONE, Tab),
                ("\x7f", NONE, Backspace),
                ("\x08", CTRL, Char('h')),
                ("\x03", CTRL, Char('c')),
                ("\x1a", CTRL, Char('z')),
                ("\0", CTRL, Char(' ')),
                ("\n", CTRL, Char('j')),
                ("\x1f", CTRL, Char('7')),
                ("\x1b", NONE, Esc),
                ("\x1b\x7f", ALT, Backspace),
                ("\x1ba", ALT, Char('a')),
                ("\x1bA", ALT | SHIFT, Char('A')),
                ("\x1bñ", ALT, Char('ñ')),
                ("\x1b[A", NONE, Up),
                ("\x1bOB", NONE, Down),
                ("\x1b[1;5C", CTRL, Right),
                ("\x1b[1;3D", ALT, Left),
                ("\x1b[H", NONE, Home),
                ("\x1b[4~", NONE, End),
                ("\x1b[3;5~", CTRL, Delete),
                ("\x1b[5~", NONE, PageUp),
                ("\x1b[6~", NONE, PageDown),
                ("\x1b[Z", SHIFT, BackTab),
                ("\x1bOP", NONE, F(1)),
                ("\x1b[[B", NONE, F(2)),
                ("\x1b[15~", NONE, F(5)),
                ("\x1b[17~", NONE, F(6)),
                ("\x1b[24~", NONE, F(12)),
                ("\x1b[127;5u", CTRL, Backspace),
            ] {
                let events = decode_all(bytes.as_bytes());
                assert_eq!(events, [press(modifiers, code)], "{bytes:?}");
            }
        }

        #[test]
        fn test_keys_that_arrive_together() {
            let codes: Vec<KeyCode> = decode_all("añ\x1b[A\x7f\x1b".as_bytes())
                .into_iter()
                .filter_map(|event| match event {
                    Event::Key(key) => Some(key.code),
                    _ => None,
                })
                .collect();
            let expected = [
                KeyCode::Char('a'),
                KeyCode::Char('ñ'),
                KeyCode::Up,
                KeyCode::Backspace,
                KeyCode::Esc,
            ];
            assert_eq!(codes, expected);
        }

        #[test]
        fn test_answers() {
            let is_fine = Event::CanShowImages(true);
            assert_eq!(decode_all(b"\x1b_Gi=7;OK\x1b\\"), [is_fine]);
            let is_not = Event::CanShowImages(false);
            assert_eq!(decode_all(b"\x1b_Gi=7;ENOTSUP:no\x1b\\"), [is_not]);
            for (bytes, color) in [
                (
                    &b"\x1b]11;rgb:1a1a/1b1b/2626\x1b\\"[..],
                    (11, (0x1a, 0x1b, 0x26)),
                ),
                (b"\x1b]12;rgb:ff/80/00\x07", (12, (0xff, 0x80, 0))),
                (b"\x1b]11;rgba:0000/0000/ffff/8000\x07", (11, (0, 0, 0xff))),
            ] {
                assert_eq!(decode_all(bytes), [Event::Color(color.0, color.1)]);
            }
            let events = decode_all(b"\x1b]11;rgb:what\x07\x1b]12;rgb:\x1b\\a");
            assert_eq!(events, [press(KeyModifiers::NONE, KeyCode::Char('a'))]);
            // others that nobody asked for
            assert_eq!(decode_all(b"\x1b[?62;22c\x1b[24;80R\x1b[I"), []);
        }

        #[test]
        fn test_mouse_does_nothing() {
            // a click, the wheel in both directions and with a key held down, and the old way
            for bytes in [
                &b"\x1b[<0;10;5M\x1b[<0;10;5m"[..],
                b"\x1b[<64;10;5M\x1b[<65;199;60M\x1b[<68;1;1M",
                b"\x1b[M A!\x1b[Ma\xff\xfe",
            ] {
                assert_eq!(decode_all(bytes), [], "{bytes:?}");
            }
            // what comes after it still counts
            let events = decode_all(b"\x1b[<64;10;5Ma\x1b[M`~~b");
            let letters = ['a', 'b'].map(|chr| press(KeyModifiers::NONE, KeyCode::Char(chr)));
            assert_eq!(events, letters);
        }

        /// A connection may split what belongs together anywhere but after the first byte, because
        /// that is a key of its own
        #[test]
        fn test_incomplete() {
            for bytes in [
                "ñ",
                "日",
                "\x1b[1;5C",
                "\x1bOA",
                "\x1b[3~",
                "\x1b[<64;10;5M",
                "\x1b[M A!",
                "\x1b_Gi=7;OK\x1b\\",
                "\x1b]11;rgb:1a1a/1b1b/2626\x1b\\",
                "\x1b]12;rgb:1a1a/1b1b/2626\x07",
            ] {
                let bytes = bytes.as_bytes();
                let first = if bytes[0] == ESC { 2 } else { 1 };
                for length in first..bytes.len() {
                    assert_eq!(decode(&bytes[..length]), Decoded::Incomplete, "{bytes:?}");
                }
            }
        }

        #[test]
        fn test_garbage_does_no_harm() {
            use rand::{Rng, SeedableRng, rngs::StdRng};
            let mut rng = StdRng::seed_from_u64(3);
            let common = [
                ESC, b'[', b'O', b'_', b'G', b']', b'1', b'\\', b';', b':', b'?', b'~', b'u', 0xc3,
                0xf0,
            ];
            for _ in 0..20_000 {
                let bytes: Vec<u8> = (0..rng.random_range(1..12))
                    .map(|_| match rng.random_bool(0.6) {
                        true => common[rng.random_range(0..common.len())],
                        false => rng.random(),
                    })
                    .collect();
                // each step takes at least one byte and not more than there are
                let mut rest = &bytes[..];
                while let Decoded::Event(length, _) | Decoded::Nothing(length) = decode(rest) {
                    assert!(length > 0, "{bytes:?}");
                    rest = rest.get(length..).expect("not more than there is");
                }
            }
        }
    }
}

/// Where to write to. Unlike the standard output it has no buffer, as `Screen` has one already
pub fn output() -> io::Result<impl io::Write> {
    #[cfg(unix)]
    {
        use std::os::fd::AsFd;
        let fd = io::stdout().as_fd().try_clone_to_owned()?;
        Ok(std::fs::File::from(fd))
    }
    #[cfg(not(unix))]
    Ok(io::stdout().lock())
}

/// The time that is left until the first of these happens. None if nothing ever will
pub fn first_of(times: impl IntoIterator<Item = Option<Duration>>) -> Option<Duration> {
    times.into_iter().flatten().min()
}
