//! What a replay knows about mistakes.
//!
//! The text of a test is known, so there is no reason to remember what was typed. It is enough to
//! remember where that was something else. Nothing but the space that leaves a word early and the
//! letters that were wrong is in here, so a test without a mistake leaves nothing behind.
//!
//! Somebody who types into the wrong window may type something that is nobody's business. That looks
//! like a lot of mistakes in a row, so then the letters are left out. They would not say anything
//! about the way you type either.

use crate::replay::{push_number, read_number};
use std::time::Duration;

/// If there are more mistakes in a row than this, their letters are left out
const MAX_IN_A_ROW: usize = 3;
/// It takes this many right keys until the next mistake is a new one. A single one may be luck
const RIGHT_KEYS_BETWEEN: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// This was typed instead of the letter of the text. After the end of a word it is an extra letter.
    /// A space left the word before its end
    Typed(char),
    /// Something was typed that is left out
    Hidden,
    /// An extra letter was deleted again. Everything else that is deleted moves the cursor, so the
    /// replay knows about it
    DeletedExtra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mistake {
    /// Since the start of the test, in full milliseconds like the steps of a replay
    pub at: Duration,
    /// The letter of the text that was expected. Extra letters do not count
    pub position: usize,
    pub kind: Kind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mistakes {
    all: Vec<Mistake>,
    /// Wrong keys in a row, and right ones since the last of them
    in_a_row: usize,
    right_keys: usize,
}

impl Mistakes {
    pub fn add(&mut self, at: Duration, position: usize, typed: char) {
        self.in_a_row += 1;
        self.right_keys = 0;
        let is_hidden = self.in_a_row > MAX_IN_A_ROW;
        if self.in_a_row == MAX_IN_A_ROW + 1 {
            let typed = |mistake: &&mut Mistake| matches!(mistake.kind, Kind::Typed(_));
            for mistake in self.all.iter_mut().rev().filter(typed).take(MAX_IN_A_ROW) {
                mistake.kind = Kind::Hidden;
            }
        }
        let kind = if is_hidden {
            Kind::Hidden
        } else {
            Kind::Typed(typed)
        };
        self.push(at, position, kind);
    }

    /// Something was typed that is right
    pub const fn add_right_key(&mut self) {
        self.right_keys += 1;
        if self.right_keys >= RIGHT_KEYS_BETWEEN {
            self.in_a_row = 0;
        }
    }

    pub fn delete_extra(&mut self, at: Duration, position: usize) {
        self.push(at, position, Kind::DeletedExtra);
    }

    fn push(&mut self, at: Duration, position: usize, kind: Kind) {
        let at = Duration::from_millis(at.as_millis() as u64);
        self.all.push(Mistake { at, position, kind });
    }

    pub fn iter(&self) -> impl Iterator<Item = &Mistake> {
        self.all.iter()
    }

    /// The same mistakes without what was typed
    pub fn without_letters(&self) -> Self {
        let mut mistakes = self.clone();
        for mistake in &mut mistakes.all {
            if matches!(mistake.kind, Kind::Typed(_)) {
                mistake.kind = Kind::Hidden;
            }
        }
        mistakes
    }

    /// Three numbers for each: the time since the one before, the position, and what it is
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut last = 0;
        for mistake in &self.all {
            let millis = mistake.at.as_millis() as u64;
            push_number(&mut bytes, millis.saturating_sub(last));
            push_number(&mut bytes, mistake.position as u64);
            // there is no key for the first two characters of Unicode
            let kind = match mistake.kind {
                Kind::Hidden => 0,
                Kind::DeletedExtra => 1,
                Kind::Typed(chr) => u64::from(u32::from(chr)),
            };
            push_number(&mut bytes, kind);
            last = last.max(millis);
        }
        bytes
    }

    /// Restores them. What can not be understood is left out.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut mistakes = Self::default();
        let mut offset = 0;
        let mut millis = 0_u64;
        let mut read = || {
            let wait = read_number(bytes, &mut offset)?;
            let position = read_number(bytes, &mut offset)?;
            let kind = read_number(bytes, &mut offset)?;
            millis = millis.checked_add(wait)?;
            Some(Mistake {
                at: Duration::from_millis(millis),
                position: usize::try_from(position).ok()?,
                kind: match kind {
                    0 => Kind::Hidden,
                    1 => Kind::DeletedExtra,
                    _ => Kind::Typed(char::from_u32(u32::try_from(kind).ok()?)?),
                },
            })
        };
        while let Some(mistake) = read() {
            mistakes.all.push(mistake);
        }
        mistakes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `x` is a wrong key, and `.` a right one. Returns what is left of the wrong ones
    fn letters(keys: &str) -> String {
        let mut mistakes = Mistakes::default();
        for key in keys.chars() {
            match key {
                '.' => mistakes.add_right_key(),
                '<' => mistakes.delete_extra(Duration::ZERO, 0),
                _ => mistakes.add(Duration::ZERO, 0, key),
            }
        }
        let kinds = mistakes.iter().map(|mistake| match mistake.kind {
            Kind::Typed(chr) => chr,
            Kind::Hidden => '?',
            Kind::DeletedExtra => '<',
        });
        kinds.collect()
    }

    #[test]
    fn test_many_mistakes_in_a_row_are_hidden() {
        for (keys, expected) in [
            ("..a...bc..def..", "abcdef"),
            ("abc..d", "abcd"),
            // the ones before are hidden too
            ("a..hunter2..b", "a???????b"),
            // a single right key does not make it something else, and neither does a deleted letter
            ("hu.nte.r2", "???????"),
            ("abc<<d", "???<<?"),
            ("a.b.c.d", "????"),
        ] {
            assert_eq!(letters(keys), expected, "{keys}");
        }
    }

    #[test]
    fn test_round_trip() {
        let mut mistakes = Mistakes::default();
        assert!(mistakes.to_bytes().is_empty());
        for (idx, chr) in "xñ日👍 ".chars().enumerate() {
            mistakes.add(Duration::from_millis(idx as u64 * 700), idx * 90, chr);
            mistakes.add_right_key();
            mistakes.add_right_key();
        }
        mistakes.delete_extra(Duration::from_secs(9_000), 100_000);
        let restored = Mistakes::from_bytes(&mistakes.to_bytes());
        assert!(restored.iter().eq(mistakes.iter()));

        let hidden = mistakes.without_letters();
        assert_eq!(hidden.iter().count(), 6);
        assert!(!hidden.iter().any(|m| matches!(m.kind, Kind::Typed(_))));
    }

    #[test]
    fn test_garbage_does_no_harm() {
        for bytes in [
            &[0xff; 40][..],
            &[1, 2],
            &[1, 2, 0xff],
            // not a character
            &[1, 2, 0x80, 0xb0, 0x03],
        ] {
            assert_eq!(Mistakes::from_bytes(bytes).iter().count(), 0);
        }
    }
}
