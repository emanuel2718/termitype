//! What all results together tell about you

use crate::config::ModeKind;
use std::collections::HashMap;

/// Days are counted by their julian day number, which SQLite can do in the local time zone
pub type Day = i64;

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub tests: usize,
    pub seconds: u64,
    pub average_wpm: u16,
    pub best_wpm: u16,
    /// Days in a row until today, or until yesterday as there still is time today
    pub streak: u32,
    pub longest_streak: u32,
    /// The highest speed for each length of a test
    pub bests: Vec<(ModeKind, usize, u16)>,
    /// Speed of the last tests, the most recent one at the end
    pub recent: Vec<u16>,
    pub tests_per_day: HashMap<Day, u32>,
    pub today: Day,
}

impl Stats {
    pub fn best_of(&self, kind: ModeKind, value: usize) -> Option<u16> {
        self.bests
            .iter()
            .find(|best| (best.0, best.1) == (kind, value))
            .map(|best| best.2)
    }
}

/// The number of days in a row up to today, given the days with a test starting with the last one.
/// Stops to look at them as soon as it is clear.
pub fn current_streak(days: impl IntoIterator<Item = Day>, today: Day) -> u32 {
    let mut streak = 0;
    let mut previous = None;
    for day in days {
        match previous {
            None if day < today - 1 => break,
            // later than the one after it if somebody travelled to the west in between
            Some(previous) if day >= previous => continue,
            Some(previous) if day < previous - 1 => break,
            _ => {}
        }
        previous = Some(day);
        streak += 1;
    }
    streak
}

/// The highest number of days in a row, given the days in order
pub fn longest_streak(days: impl IntoIterator<Item = Day>) -> u32 {
    let (mut longest, mut streak) = (0, 0);
    let mut previous = None;
    for day in days {
        streak = match previous {
            Some(previous) if day == previous => streak,
            Some(previous) if day == previous + 1 => streak + 1,
            _ => 1,
        };
        previous = Some(day);
        longest = longest.max(streak);
    }
    longest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_current_streak() {
        let streak = |days: &[Day]| current_streak(days.iter().copied(), 100);
        assert_eq!(streak(&[]), 0);
        assert_eq!(streak(&[100, 100, 99, 97]), 2);
        // it is not lost before the day is over
        assert_eq!(streak(&[99, 98, 98, 97, 90]), 3);
        assert_eq!(streak(&[98, 97]), 0);
        assert_eq!(streak(&[100, 99, 100, 98]), 3);
    }

    #[test]
    fn test_longest_streak() {
        assert_eq!(longest_streak([]), 0);
        assert_eq!(longest_streak([1, 1, 2, 5, 6, 7, 7, 20]), 3);
    }
}
