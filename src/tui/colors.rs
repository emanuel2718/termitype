//! The colors of the cursor and of the background that the terminal had before us.
//!
//! They may come from its settings, or something like a prompt or `pywal` may have changed them. In
//! the first case it has to be a reset in the end, so that the terminal can still switch between
//! light and dark. In the second case that would lose them. So we ask twice, before and after a
//! reset, and there is something to bring back only if the answers differ.

use std::sync::atomic::{AtomicU32, Ordering};

/// The numbers of the sequences for the background and for the cursor
pub const BACKGROUND: u8 = 11;
pub const CURSOR: u8 = 12;

/// Values other than a color
const UNKNOWN: u32 = 1 << 24;
const UNTOUCHED: u32 = 1 << 25;

/// What there is to bring back. Global because a panic has to get at it
struct Original {
    code: u8,
    first_answer: AtomicU32,
    /// A color, `UNKNOWN` if a reset is what does it, or `UNTOUCHED`
    color: AtomicU32,
}

impl Original {
    const fn new(code: u8) -> Self {
        Self {
            code,
            first_answer: AtomicU32::new(UNKNOWN),
            color: AtomicU32::new(UNTOUCHED),
        }
    }

    fn answer(&self, color: u32) {
        let first = self.first_answer.load(Ordering::Relaxed);
        if first == UNKNOWN {
            self.first_answer.store(color, Ordering::Relaxed);
        } else if first != color {
            self.color.store(first, Ordering::Relaxed);
        }
    }

    fn restore(&self) -> String {
        let code = self.code;
        match self.color.load(Ordering::Relaxed) {
            UNTOUCHED => String::new(),
            UNKNOWN => format!("\x1b]1{code}\x1b\\"),
            color => format!("\x1b]{code};#{color:06x}\x1b\\"),
        }
    }
}

static ORIGINALS: [Original; 2] = [Original::new(BACKGROUND), Original::new(CURSOR)];

fn original(code: u8) -> &'static Original {
    &ORIGINALS[usize::from(code == CURSOR)]
}

/// What to send before the color gets changed for the first time
pub fn prepare(code: u8) -> String {
    original(code).color.store(UNKNOWN, Ordering::Relaxed);
    if cfg!(unix) {
        format!("\x1b]{code};?\x1b\\\x1b]1{code}\x1b\\\x1b]{code};?\x1b\\")
    } else {
        // there the answers would arrive as if somebody had typed them
        String::new()
    }
}

pub fn answer(code: u8, (r, g, b): (u8, u8, u8)) {
    original(code).answer(u32::from_be_bytes([0, r, g, b]));
}

/// What to send to get back what was there before. Nothing if it was never changed
pub fn restore(code: u8) -> String {
    original(code).restore()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_restore() {
        let original = Original::new(BACKGROUND);
        assert_eq!(original.restore(), "");
        original.color.store(UNKNOWN, Ordering::Relaxed);
        assert_eq!(original.restore(), "\x1b]111\x1b\\");
        // the settings say the same, so it is up to them
        original.answer(0x12);
        original.answer(0x12);
        assert_eq!(original.restore(), "\x1b]111\x1b\\");

        let original = Original::new(CURSOR);
        original.color.store(UNKNOWN, Ordering::Relaxed);
        original.answer(0xab);
        assert_eq!(original.restore(), "\x1b]112\x1b\\");
        original.answer(0xff_ffff);
        assert_eq!(original.restore(), "\x1b]12;#0000ab\x1b\\");
    }
}
