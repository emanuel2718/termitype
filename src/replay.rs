//! Remembers a whole test, so that it can be raced against later.
//!
//! What counts is where the cursor was at what time. A letter typed within 64 milliseconds after
//! the previous one takes a single byte, and nearly all others take two. So a minute of typing
//! needs less than a kilobyte, and recording one costs next to nothing.
//!
//! What was typed is not in here, and neither is the text. See [`Recording`] for the rest.

use crate::mistakes::{Kind, Mistakes};
use std::time::Duration;

/// Where the cursor was, in letters of the text, and when it got there
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Step {
    pub at: Duration,
    pub position: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Replay {
    bytes: Vec<u8>,
    last_millis: u64,
    last_position: usize,
}

impl Replay {
    /// Adds a step. Does nothing if the cursor did not move.
    pub fn record(&mut self, at: Duration, position: usize) {
        if position == self.last_position {
            return;
        }
        let millis = (at.as_millis() as u64).max(self.last_millis);
        let wait = millis - self.last_millis;
        // the lowest bit tells whether it is anything else than one letter further
        if position == self.last_position + 1 {
            push_number(&mut self.bytes, wait << 1);
        } else {
            push_number(&mut self.bytes, wait << 1 | 1);
            let moved = position as i64 - self.last_position as i64;
            // small numbers stay small, whichever direction they go
            push_number(&mut self.bytes, (moved << 1 ^ moved >> 63) as u64);
        }
        self.last_millis = millis;
        self.last_position = position;
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Restores a replay. What can not be understood is left out.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        let mut replay = Self {
            bytes,
            ..Self::default()
        };
        let mut cursor = Cursor::default();
        while let Some(step) = replay.next_step(&mut cursor) {
            replay.last_millis = step.at.as_millis() as u64;
            replay.last_position = step.position;
        }
        replay
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Where the cursor was at the end
    pub const fn end_position(&self) -> usize {
        self.last_position
    }

    /// The letters of the text that anybody ever saw behind the cursor
    pub fn furthest_position(&self) -> usize {
        let mut cursor = Cursor::default();
        std::iter::from_fn(|| self.next_step(&mut cursor))
            .map(|step| step.position)
            .max()
            .unwrap_or_default()
    }

    /// Returns the step after the cursor and moves the cursor there
    pub fn next_step(&self, cursor: &mut Cursor) -> Option<Step> {
        let wait = read_number(&self.bytes, &mut cursor.offset)?;
        cursor.millis = cursor.millis.checked_add(wait >> 1)?;
        let moved = if wait & 1 == 0 {
            1
        } else {
            let moved = read_number(&self.bytes, &mut cursor.offset)?;
            (moved >> 1) as i64 ^ -((moved & 1) as i64)
        };
        cursor.position = cursor.position.checked_add_signed(moved as isize)?;
        Some(Step {
            at: Duration::from_millis(cursor.millis),
            position: cursor.position,
        })
    }
}

/// Seven bits per byte. The highest one tells that there are more
pub fn push_number(bytes: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        bytes.push(value as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
}

/// Returns the number at the offset and moves the offset behind it
pub fn read_number(bytes: &[u8], offset: &mut usize) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*offset)?;
        *offset += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

/// Everything that is saved to see a test again
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recording {
    pub replay: Replay,
    pub mistakes: Mistakes,
    /// What there was to type, as far as anybody got. None if it is one of your own texts, which may
    /// be private
    pub text: Option<String>,
}

impl Recording {
    /// Goes through all steps: the step, where the cursor was before, what went wrong with the letter, and
    /// whether there were extra letters in between
    pub fn for_each_step(&self, mut look_at: impl FnMut(Step, usize, Option<Kind>, bool)) {
        let mut mistakes = self.mistakes.iter().peekable();
        let mut cursor = Cursor::default();
        let mut position = 0;
        while let Some(step) = self.replay.next_step(&mut cursor) {
            // extra letters come and go without a step
            let mut mistake = None;
            let mut is_disturbed = false;
            while let Some(next) = mistakes.next_if(|next| next.at <= step.at) {
                let is_here = next.at == step.at && next.position == position;
                if is_here && next.kind != Kind::DeletedExtra {
                    mistake = Some(next.kind);
                } else {
                    is_disturbed = true;
                }
            }
            look_at(step, position, mistake, is_disturbed);
            position = step.position;
        }
    }
}

/// A place in a replay
#[derive(Debug, Clone, Default)]
pub struct Cursor {
    offset: usize,
    millis: u64,
    position: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(replay: &Replay) -> Vec<(u64, usize)> {
        let mut cursor = Cursor::default();
        std::iter::from_fn(|| replay.next_step(&mut cursor))
            .map(|step| (step.at.as_millis() as u64, step.position))
            .collect()
    }

    #[test]
    fn test_round_trip() {
        // a backspace, a skipped word, a long break and a very long one
        let expected = [
            (0, 1),
            (90, 2),
            (180, 1),
            (400, 2),
            (450, 9),
            (450, 10),
            (31_000, 11),
            (9_000_000, 3),
        ];
        let mut replay = Replay::default();
        for (millis, position) in expected {
            replay.record(Duration::from_millis(millis), position);
        }
        assert_eq!(steps(&replay), expected);
        assert_eq!(replay.end_position(), 3);
        assert_eq!(Replay::from_bytes(replay.as_bytes().to_vec()), replay);
    }

    #[test]
    fn test_a_key_takes_one_or_two_bytes() {
        let mut replay = Replay::default();
        for key in 1..=100 {
            replay.record(Duration::from_millis(key * 60), key as usize);
        }
        assert_eq!(replay.as_bytes().len(), 100);
        for key in 101..=200 {
            replay.record(Duration::from_millis(key * 100), key as usize);
        }
        assert!(replay.as_bytes().len() <= 310);
    }

    #[test]
    fn test_garbage_does_no_harm() {
        for bytes in [vec![0xff; 40], vec![1, 0xff], vec![1, 3], vec![0x81]] {
            let replay = Replay::from_bytes(bytes);
            assert_eq!(steps(&replay).len(), 0);
        }
        assert!(Replay::from_bytes(Vec::new()).is_empty());
    }
}
