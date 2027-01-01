//! Black-box benchmark: runs real binaries inside a pseudo-terminal and measures what a person
//! (and their battery) would notice. It knows nothing about termitype's internals, so any two
//! builds can be compared, including ones from before this file existed:
//!
//! ```sh
//! cargo bench --bench tty -- old=/path/to/old/termitype new=/path/to/new/termitype
//! ```
//!
//! Arguments can follow the path, as in `race="/path/to/termitype --race colony"`.
//!
//! Without arguments it measures the current build. Runs of the binaries are interleaved, so
//! background load hits all of them alike. Every run gets a throwaway config directory.

#[cfg(unix)]
#[path = "tty/report.rs"]
mod report;

#[cfg(unix)]
fn main() {
    unix::main();
}

#[cfg(not(unix))]
fn main() {
    eprintln!("the tty benchmark needs a unix pseudo-terminal");
}

#[cfg(unix)]
mod unix {
    use super::report::{self, Row};
    use std::{
        fs::File,
        io::{self, Read, Write},
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::process::CommandExt,
        },
        path::Path,
        process::{Child, Command, Stdio},
        time::{Duration, Instant},
    };

    /// A key is answered once the terminal has been silent for this long.
    const QUIET: Duration = Duration::from_millis(5);
    const SIZES: [(u16, u16); 3] = [(80, 24), (200, 60), (250, 80)];

    struct Tty {
        child: Child,
        master: File,
        screen: vt100::Parser,
        _home: Option<tempfile::TempDir>,
    }

    #[derive(Default, Clone, Copy)]
    struct Burst {
        /// First observed cursor motion. A timer or a racer can repaint without moving it.
        echo: Option<Duration>,
        last: Duration,
        bytes: usize,
        reads: usize,
    }

    #[derive(Default, Clone, Copy, Debug)]
    struct Usage {
        cpu_ns: u64,
        instructions: u64,
        wakeups: u64,
        syscalls: u64,
        threads: u64,
        footprint: u64,
    }

    impl Tty {
        /// Runs with an empty home directory, like the first launch ever
        fn spawn(bin: &str, args: &[&str], size: (u16, u16)) -> Self {
            let home = tempfile::tempdir().unwrap();
            let mut tty = Self::spawn_in(home.path(), bin, args, size);
            tty._home = Some(home);
            tty
        }

        fn spawn_in(home: &Path, bin: &str, args: &[&str], (cols, rows): (u16, u16)) -> Self {
            let size = libc::winsize {
                ws_row: rows,
                ws_col: cols,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            let (mut master, mut slave) = (0, 0);
            // SAFETY: the out-pointers are valid, and name/termios may be null.
            let rc = unsafe {
                libc::openpty(
                    &mut master,
                    &mut slave,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    (&raw const size).cast_mut(),
                )
            };
            assert_eq!(rc, 0, "openpty failed");
            // SAFETY: openpty returned two descriptors that nothing else owns.
            let (master, slave) = unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) };
            // SAFETY: plain fcntl calls on a descriptor we own.
            unsafe {
                libc::fcntl(master.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK);
                libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
            }
            let mut words = bin.split_whitespace();
            let mut cmd = Command::new(words.next().unwrap_or_default());
            // Cargo sets variables that make the dynamic loader of macOS ten times slower, and what
            // the user has set must not matter either.
            cmd.env_clear()
                .args(words)
                .args(args)
                .env("HOME", home)
                .env("XDG_CONFIG_HOME", home)
                .env("TERM", "xterm-256color")
                .env("COLORTERM", "truecolor")
                .env("LANG", "en_US.UTF-8")
                .stdin(Stdio::from(slave.try_clone().unwrap()))
                .stdout(Stdio::from(slave.try_clone().unwrap()))
                .stderr(Stdio::from(slave));
            // SAFETY: only async-signal-safe calls between fork and exec.
            unsafe {
                cmd.pre_exec(|| {
                    libc::setsid();
                    libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                    Ok(())
                });
            }
            Self {
                child: cmd.spawn().unwrap_or_else(|e| panic!("{bin}: {e}")),
                master,
                screen: vt100::Parser::new(rows, cols, 0),
                _home: None,
            }
        }

        /// Reads until `quiet` passes without output, giving up on a first byte after `patience`.
        fn read_burst(&mut self, since: Instant, quiet: Duration, patience: Duration) -> Burst {
            let mut burst = Burst::default();
            let mut buf = [0u8; 65536];
            let place = self.screen.screen().cursor_position();
            let mut in_frame = false;
            let mut suffix = 0u64;
            loop {
                let wait = if in_frame {
                    patience.max(Duration::from_millis(100))
                } else if burst.reads == 0 {
                    patience
                } else {
                    quiet
                };
                let mut fd = libc::pollfd {
                    fd: self.master.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: one valid pollfd.
                let ready = unsafe { libc::poll(&mut fd, 1, wait.as_millis() as i32) };
                if ready < 0 {
                    let err = io::Error::last_os_error();
                    if err.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    panic!("poll: {err}");
                }
                if ready == 0 {
                    assert!(!in_frame, "timed out inside a synchronized update");
                    return burst;
                }
                match self.master.read(&mut buf) {
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                    // A closed PTY can give EIO on Linux or EOF on macOS.
                    Err(err) if err.raw_os_error() == Some(libc::EIO) => return burst,
                    Ok(0) => return burst,
                    Err(err) => panic!("read from pty: {err}"),
                    Ok(n) => {
                        burst.last = since.elapsed();
                        burst.reads += 1;
                        burst.bytes += n;
                        // A PTY can split a synchronized update anywhere, even in the
                        // eight-byte delimiters. Only the closing one makes it visible.
                        for &byte in &buf[..n] {
                            suffix = (suffix << 8) | u64::from(byte);
                            if suffix == u64::from_be_bytes(*b"\x1b[?2026h") {
                                in_frame = true;
                            } else if suffix == u64::from_be_bytes(*b"\x1b[?2026l") {
                                in_frame = false;
                            }
                        }
                        self.screen.process(&buf[..n]);
                        let has_moved = self.screen.screen().cursor_position() != place;
                        if !in_frame && has_moved && burst.echo.is_none() {
                            burst.echo = Some(burst.last);
                        }
                    }
                }
            }
        }

        fn settle(&mut self) -> Burst {
            self.read_burst(
                Instant::now(),
                Duration::from_millis(120),
                Duration::from_secs(3),
            )
        }

        fn send(&mut self, bytes: &[u8]) {
            self.master.write_all(bytes).unwrap();
        }

        fn quit(&mut self) -> Duration {
            let start = Instant::now();
            self.send(b"\x03");
            loop {
                // Drain the restore sequences so a blocked writer cannot delay exit.
                self.read_burst(start, Duration::ZERO, Duration::from_millis(2));
                if let Some(status) = self.child.try_wait().unwrap() {
                    assert!(status.success(), "shutdown failed: {status}");
                    return start.elapsed();
                }
                assert!(
                    start.elapsed() < Duration::from_secs(8),
                    "shutdown timed out"
                );
            }
        }

        /// The character under the cursor is the one the test expects next.
        fn expected(&self) -> u8 {
            let screen = self.screen.screen();
            let (row, col) = screen.cursor_position();
            screen
                .cell(row, col)
                .and_then(|c| c.contents().bytes().next())
                .unwrap_or(b' ')
        }

        fn usage(&self) -> Usage {
            usage(self.child.id())
        }
    }

    impl Drop for Tty {
        fn drop(&mut self) {
            let _ = self.child.kill();
            // on macOS a process can not end before somebody has read what it wrote last
            while let Ok(None) = self.child.try_wait() {
                let mut buf = [0u8; 4096];
                if !matches!(self.master.read(&mut buf), Ok(1..)) {
                    std::thread::sleep(Duration::from_micros(200));
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[allow(deprecated)] // libc points at another crate for the timebase calls
    fn usage(pid: u32) -> Usage {
        // SAFETY: both structs are plain data, filled by the kernel up to the size given.
        unsafe {
            let mut ru: libc::rusage_info_v4 = std::mem::zeroed();
            libc::proc_pid_rusage(pid as i32, libc::RUSAGE_INFO_V4, (&raw mut ru).cast());
            let mut ti: libc::proc_taskinfo = std::mem::zeroed();
            libc::proc_pidinfo(
                pid as i32,
                libc::PROC_PIDTASKINFO,
                0,
                (&raw mut ti).cast(),
                size_of::<libc::proc_taskinfo>() as i32,
            );
            let mut tb: libc::mach_timebase_info = std::mem::zeroed();
            libc::mach_timebase_info(&mut tb);
            Usage {
                cpu_ns: (ru.ri_user_time + ru.ri_system_time) * u64::from(tb.numer)
                    / u64::from(tb.denom),
                instructions: ru.ri_instructions,
                wakeups: ru.ri_pkg_idle_wkups + ru.ri_interrupt_wkups,
                syscalls: (ti.pti_syscalls_unix + ti.pti_syscalls_mach) as u64,
                threads: ti.pti_threadnum as u64,
                footprint: ru.ri_phys_footprint,
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn usage(pid: u32) -> Usage {
        let read =
            |f: &str| std::fs::read_to_string(format!("/proc/{pid}/{f}")).unwrap_or_default();
        let field = |text: &str, key: &str| -> u64 {
            text.lines()
                .find_map(|l| l.strip_prefix(key))
                .and_then(|v| v.split_whitespace().next()?.parse().ok())
                .unwrap_or(0)
        };
        let (status, smaps) = (read("status"), read("smaps_rollup"));
        Usage {
            cpu_ns: read("schedstat")
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            wakeups: field(&status, "voluntary_ctxt_switches:"),
            threads: field(&status, "Threads:"),
            footprint: field(&smaps, "Private_Dirty:") * 1024,
            ..Usage::default()
        }
    }

    fn percentile(samples: &mut [f64], p: f64) -> f64 {
        if samples.is_empty() {
            return f64::NAN;
        }
        samples.sort_by(f64::total_cmp);
        samples[(samples.len() as f64 * p).ceil() as usize - 1]
    }

    fn mean(samples: &[f64]) -> f64 {
        samples.iter().sum::<f64>() / samples.len() as f64
    }

    const fn us(d: Duration) -> f64 {
        d.as_nanos() as f64 / 1000.0
    }

    fn row(rows: &mut Vec<Row>, name: String, unit: &'static str, i: usize, value: f64) {
        match rows.iter_mut().find(|r| r.name == name) {
            Some(r) => r.values.push(value),
            None => {
                assert_eq!(i, 0);
                rows.push(Row {
                    name,
                    unit,
                    values: vec![value],
                });
            }
        }
    }

    // Even two copies of the same executable can appear to differ if one
    // always runs right after the control. Rotate the first slot every round.
    fn order(count: usize, round: usize) -> impl Iterator<Item = usize> {
        (0..count).map(move |i| (i + round) % count)
    }

    /// Spawn to a complete first frame.
    ///
    /// Opening a terminal and starting a process in it takes a while on its own. `echo` shows how
    /// long, because a launch can not be faster than that.
    fn startup(bins: &[(String, String)], rows: &mut Vec<Row>) {
        const ROUNDS: usize = 41;
        let homes: Vec<_> = bins.iter().map(|_| tempfile::tempdir().unwrap()).collect();
        let mut echo = Vec::new();
        let mut initial = vec![0.0; bins.len()];
        let mut fresh = vec![Vec::new(); bins.len()];
        let mut later = vec![Vec::new(); bins.len()];
        let mut cpu = vec![Vec::new(); bins.len()];
        let mut shutdown = vec![Vec::new(); bins.len()];
        let launch = |home: Option<&Path>, bin: &str| {
            let start = Instant::now();
            let mut tty = match home {
                Some(home) => Tty::spawn_in(home, bin, &[], (120, 40)),
                None => Tty::spawn(bin, &[], (120, 40)),
            };
            let burst = tty.read_burst(start, Duration::from_millis(60), Duration::from_secs(5));
            assert!(burst.reads > 0, "no startup output from {bin}");
            (
                us(burst.last) / 1000.0,
                tty.usage().cpu_ns as f64 / 1e6,
                us(tty.quit()) / 1000.0,
            )
        };
        for round in 0..ROUNDS {
            let start = Instant::now();
            let mut floor = Tty::spawn("/bin/echo", &["x"], (120, 40));
            let burst = floor.read_burst(start, QUIET, Duration::from_secs(5));
            // A short-lived child can close the slave before a byte reaches us.
            if burst.reads > 0 {
                echo.push(us(burst.last) / 1000.0);
            }
            for i in order(bins.len(), round) {
                let bin = &bins[i].1;
                let new_home = launch(None, bin).0;
                let (known_home, launch_cpu, exit) = launch(Some(homes[i].path()), bin);
                if round == 0 {
                    initial[i] = new_home;
                } else {
                    fresh[i].push(new_home);
                    later[i].push(known_home);
                    cpu[i].push(launch_cpu);
                    shutdown[i].push(exit);
                }
            }
        }
        let floor = percentile(&mut echo, 0.5);
        for i in 0..bins.len() {
            row(
                rows,
                "startup, missing echo responses".into(),
                "",
                i,
                (ROUNDS - echo.len()) as f64,
            );
            let mut add = |name: &str, value| row(rows, name.into(), "ms", i, value);
            add("startup, echo for comparison", floor);
            add("startup, first observed launch", initial[i]);
            add("startup, fresh home p50", percentile(&mut fresh[i], 0.5));
            add("startup, reused home p50", percentile(&mut later[i], 0.5));
            add("startup, reused home p95", percentile(&mut later[i], 0.95));
            add("startup, cpu", percentile(&mut cpu[i], 0.5));
            add(
                "shutdown, ctrl-c to exit p50",
                percentile(&mut shutdown[i], 0.5),
            );
            add(
                "shutdown, ctrl-c to exit p95",
                percentile(&mut shutdown[i], 0.95),
            );
        }
    }

    /// Key press to finished repaint, one key at a time.
    fn latency(bins: &[(String, String)], rows: &mut Vec<Row>) {
        for size in SIZES {
            for (label, args, wrong) in [
                ("30s test", ["-t", "30"], false),
                ("30s test, typos", ["-t", "30"], true),
                ("5000 words", ["-c", "5000"], false),
            ] {
                let mut samples = vec![Vec::new(); bins.len()];
                let mut echoes = vec![Vec::new(); bins.len()];
                let mut bytes = vec![Vec::new(); bins.len()];
                let mut reads = vec![Vec::new(); bins.len()];
                let mut cpu = vec![Vec::new(); bins.len()];
                for round in 0..3 {
                    for i in order(bins.len(), round) {
                        let mut tty = Tty::spawn(&bins[i].1, &args, size);
                        tty.settle();
                        // the first key starts the test and repaints the whole screen
                        let key = tty.expected();
                        tty.send(&[key]);
                        tty.settle();
                        let before = tty.usage();
                        let keys = 300;
                        for n in 0..keys {
                            let mut key = tty.expected();
                            if wrong && n % 6 == 3 && key != b' ' {
                                key = if key == b'x' { b'y' } else { b'x' };
                            }
                            let sent = Instant::now();
                            tty.send(&[key]);
                            let b = tty.read_burst(sent, QUIET, Duration::from_millis(100));
                            assert!(b.reads > 0, "{label}: key {n} was never echoed");
                            samples[i].push(us(b.last));
                            if let Some(echo) = b.echo {
                                echoes[i].push(us(echo));
                            }
                            bytes[i].push(b.bytes as f64);
                            reads[i].push(b.reads as f64);
                        }
                        let after = tty.usage();
                        cpu[i].push((after.cpu_ns - before.cpu_ns) as f64 / 1000.0 / keys as f64);
                    }
                }
                let id = format!("{}x{}, {label}", size.0, size.1);
                for i in 0..bins.len() {
                    let s = &mut samples[i];
                    for (name, p) in [("p50", 0.5), ("p95", 0.95), ("p99", 0.99), ("max", 1.0)] {
                        row(
                            rows,
                            format!("key to repaint {name}, {id}"),
                            "us",
                            i,
                            percentile(s, p),
                        );
                    }
                    row(
                        rows,
                        format!("keys without cursor motion, {id}"),
                        "",
                        i,
                        (s.len() - echoes[i].len()) as f64,
                    );
                    row(
                        rows,
                        format!("key to cursor motion p50, {id}"),
                        "us",
                        i,
                        percentile(&mut echoes[i], 0.5),
                    );
                    row(
                        rows,
                        format!("key to cursor motion p99, {id}"),
                        "us",
                        i,
                        percentile(&mut echoes[i], 0.99),
                    );
                    row(rows, format!("cpu per key, {id}"), "us", i, mean(&cpu[i]));
                    row(
                        rows,
                        format!("bytes per key p50, {id}"),
                        "B",
                        i,
                        percentile(&mut bytes[i], 0.5),
                    );
                    row(
                        rows,
                        format!("bytes per key mean, {id}"),
                        "B",
                        i,
                        mean(&bytes[i]),
                    );
                    row(
                        rows,
                        format!("pty reads per key mean, {id}"),
                        "",
                        i,
                        mean(&reads[i]),
                    );
                }
            }
        }
    }

    /// Resource use over a fixed span. Keep deadlines anchored even when a reply is late.
    fn sustained(
        bins: &[(String, String)],
        rows: &mut Vec<Row>,
        label: &str,
        args: &[&str],
        period: Option<Duration>,
    ) {
        const SPAN: Duration = Duration::from_secs(8);
        for (i, (_, bin)) in bins.iter().enumerate() {
            let mut tty = Tty::spawn(bin, args, (120, 40));
            tty.settle();
            if period.is_some() {
                let key = tty.expected();
                tty.send(&[key]);
            }
            tty.settle();
            let before = tty.usage();
            let start = Instant::now();
            let mut due = start;
            let mut delay = Vec::new();
            let mut scheduled = Vec::new();
            while start.elapsed() < SPAN {
                if let Some(period) = period {
                    let key = tty.expected();
                    let sent = Instant::now();
                    tty.send(&[key]);
                    let late = sent.saturating_duration_since(due);
                    delay.push(us(late));
                    if let Some(echo) = tty.read_burst(sent, QUIET, period).echo {
                        scheduled.push(us(late + echo));
                    }
                    due += period;
                    std::thread::sleep(due.saturating_duration_since(Instant::now()));
                } else {
                    tty.read_burst(
                        Instant::now(),
                        Duration::from_millis(1),
                        SPAN.saturating_sub(start.elapsed()),
                    );
                }
            }
            let secs = start.elapsed().as_secs_f64();
            let after = tty.usage();
            if period.is_some() {
                row(
                    rows,
                    format!("{label}: keys sent"),
                    "",
                    i,
                    delay.len() as f64,
                );
                row(
                    rows,
                    format!("{label}: keys without cursor motion"),
                    "",
                    i,
                    (delay.len() - scheduled.len()) as f64,
                );
                row(
                    rows,
                    format!("{label}: send delay p99"),
                    "us",
                    i,
                    percentile(&mut delay, 0.99),
                );
                row(
                    rows,
                    format!("{label}: scheduled to motion p99"),
                    "us",
                    i,
                    percentile(&mut scheduled, 0.99),
                );
            }
            let per_sec = |a: u64, b: u64| (a - b) as f64 / secs;
            row(
                rows,
                format!("{label}: cpu"),
                "us/s",
                i,
                per_sec(after.cpu_ns, before.cpu_ns) / 1000.0,
            );
            row(
                rows,
                format!("{label}: instructions"),
                "k/s",
                i,
                per_sec(after.instructions, before.instructions) / 1000.0,
            );
            row(
                rows,
                format!("{label}: wakeups"),
                "/s",
                i,
                per_sec(after.wakeups, before.wakeups),
            );
            row(
                rows,
                format!("{label}: system calls"),
                "/s",
                i,
                per_sec(after.syscalls, before.syscalls),
            );
            row(
                rows,
                format!("{label}: threads"),
                "",
                i,
                after.threads as f64,
            );
            row(
                rows,
                format!("{label}: memory footprint"),
                "KiB",
                i,
                after.footprint as f64 / 1024.0,
            );
        }
    }

    /// The first keys of a test, when the screen may still be busy with something else. The cursor
    /// only moves once the letter is there, whatever else is sent in the meantime.
    fn first_keys(bins: &[(String, String)], rows: &mut Vec<Row>) {
        const KEYS: usize = 20;
        let text = "the quick brown fox jumps over the lazy dog";
        for size in SIZES {
            let mut samples = vec![Vec::new(); bins.len()];
            for round in 0..15 {
                for i in order(bins.len(), round) {
                    let mut tty = Tty::spawn(&bins[i].1, &["-w", text], size);
                    tty.settle();
                    for key in &text.as_bytes()[..KEYS] {
                        let place = tty.screen.screen().cursor_position();
                        let sent = Instant::now();
                        tty.send(&[*key]);
                        let mut last = Duration::ZERO;
                        while tty.screen.screen().cursor_position() == place {
                            let burst =
                                tty.read_burst(sent, Duration::ZERO, Duration::from_millis(500));
                            assert!(burst.reads > 0, "a key was never echoed");
                            last = burst.last;
                        }
                        samples[i].push(us(last));
                        // goes through all moments between two frames
                        let pause = Duration::from_micros(9_700);
                        tty.read_burst(Instant::now(), pause, pause);
                    }
                }
            }
            for (name, p) in [("p50", 0.5), ("p99", 0.99)] {
                for (i, samples) in samples.iter_mut().enumerate() {
                    row(
                        rows,
                        format!("first {KEYS} keys, {name}, {}x{}", size.0, size.1),
                        "us",
                        i,
                        percentile(samples, p),
                    );
                }
            }
        }
    }

    /// A stalled ssh link catching up. Bracketed paste has a separate input path.
    fn flood(bins: &[(String, String)], rows: &mut Vec<Row>) {
        let text = "the quick brown fox jumps over the lazy dog ".repeat(50);
        let mut runs = vec![Vec::new(); bins.len()];
        for round in 0..9 {
            for i in order(bins.len(), round) {
                let mut tty = Tty::spawn(&bins[i].1, &["-w", text.trim()], (120, 40));
                tty.settle();
                // what moves when a test starts would hide when the letters are there
                tty.send(&text.as_bytes()[..1]);
                tty.settle();
                let sent = Instant::now();
                tty.send(&text.as_bytes()[1..=1000]);
                let b = tty.read_burst(sent, Duration::from_millis(40), Duration::from_secs(5));
                assert!(b.reads > 0, "no response to key flood");
                runs[i].push(us(b.last) / 1000.0);
            }
        }
        for (i, samples) in runs.iter_mut().enumerate() {
            row(
                rows,
                "1000 keys at once, median".into(),
                "ms",
                i,
                percentile(samples, 0.5),
            );
        }
    }

    /// The typing test ignores pasted text. Exercise paste where it is accepted. Ctrl+Space
    /// after the closing marker returns to the original screen once all input is processed.
    fn paste(bins: &[(String, String)], rows: &mut Vec<Row>) {
        let payload = format!("\x1b[200~{}\x1b[201~\0", "z".repeat(1000));
        let mut runs = vec![Vec::new(); bins.len()];
        for round in 0..9 {
            for i in order(bins.len(), round) {
                let mut tty = Tty::spawn(&bins[i].1, &["--no-animations"], (120, 40));
                tty.settle();
                let original = tty.screen.screen().contents();
                tty.send(b"\x10");
                tty.settle();
                assert_ne!(
                    tty.screen.screen().contents(),
                    original,
                    "palette did not open"
                );
                let sent = Instant::now();
                tty.send(payload.as_bytes());
                let burst = tty.read_burst(sent, Duration::from_millis(40), Duration::from_secs(5));
                assert!(
                    burst.reads > 0 && tty.screen.screen().contents() == original,
                    "paste did not finish and close the palette"
                );
                runs[i].push(us(burst.last) / 1000.0);
            }
        }
        for (i, samples) in runs.iter_mut().enumerate() {
            row(
                rows,
                "palette paste, 1000 characters and close, median".into(),
                "ms",
                i,
                percentile(samples, 0.5),
            );
        }
    }

    pub fn main() {
        let compare = std::env::args().any(|a| a == "--compare");
        let mut bins: Vec<(String, String)> = std::env::args()
            .skip(1)
            .filter_map(|a| a.split_once('=').map(|(n, p)| (n.into(), p.into())))
            .collect();
        if bins.is_empty() {
            bins.push(("current".into(), env!("CARGO_BIN_EXE_termitype").into()));
        }
        if compare {
            assert_eq!(bins.len(), 2, "--compare requires two binaries");
        }
        let only = std::env::var("TTY_BENCH_ONLY").unwrap_or_default();
        let wants = |name: &str| {
            let enabled = only.is_empty() || only.split(',').any(|o| o == name);
            if compare && enabled {
                eprintln!("Measuring {name}...");
            }
            enabled
        };

        let mut rows = Vec::new();
        for (i, (_, bin)) in bins.iter().enumerate() {
            let size = std::fs::metadata(bin.split_whitespace().next().unwrap_or_default())
                .map(|m| m.len())
                .unwrap_or(0);
            row(
                &mut rows,
                "binary size".into(),
                "KiB",
                i,
                size as f64 / 1024.0,
            );
        }
        if wants("startup") {
            startup(&bins, &mut rows);
        }
        if wants("latency") {
            latency(&bins, &mut rows);
        }
        if wants("sustained") {
            sustained(&bins, &mut rows, "idle", &[], None);
            for wpm in [60, 120, 250] {
                sustained(
                    &bins,
                    &mut rows,
                    &format!("typing {wpm} wpm"),
                    &["-t", "60"],
                    Some(Duration::from_millis(12_000 / wpm)),
                );
            }
            let wpm800 = Some(Duration::from_millis(15));
            sustained(
                &bins,
                &mut rows,
                "typing 800 wpm, 5000 words",
                &["-c", "5000"],
                wpm800,
            );
        }
        if wants("flood") {
            first_keys(&bins, &mut rows);
            flood(&bins, &mut rows);
        }
        if wants("paste") {
            paste(&bins, &mut rows);
        }

        if compare {
            let report = report::compare(&rows);
            println!("Changes are relative to the base. Lower costs are better.");
            print!("{}", report.table);
            if let Some(path) = std::env::var_os("GITHUB_STEP_SUMMARY") {
                let mut file = File::options()
                    .append(true)
                    .create(true)
                    .open(path)
                    .unwrap();
                writeln!(file, "{}", report.summary).unwrap();
                for warning in report.warnings {
                    println!("::warning title=Check performance::{warning}");
                }
            } else if !report.warnings.is_empty() {
                println!("! Possible regressions. Repeat the comparison to confirm.");
            }
            return;
        }

        print!("{:<62}", "");
        for (name, _) in &bins {
            print!("{name:>12}");
        }
        println!("{:>10}", if bins.len() == 2 { "ratio" } else { "" });
        for r in rows {
            print!("{:<55}{:>7}", r.name, r.unit);
            for v in &r.values {
                print!("{v:>12.1}");
            }
            if let [a, b] = r.values[..] {
                if b > 0.0 {
                    print!("{:>9.1}x", a / b);
                } else {
                    print!("{:>10}", "-");
                }
            }
            println!();
        }
    }
}
