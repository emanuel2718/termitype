//! What all results together tell about you

pub mod report;
pub mod typing;

use crate::{
    config::ModeKind,
    constants::{MIN_SECONDS_TO_COUNT, MIN_WORDS_TO_COUNT},
    db::Db,
    log_info,
    quotes::QuoteLength,
    replay::Recording,
};
use report::Report;
use std::time::{Duration, Instant};

/// Days are counted by their julian day number, which SQLite can do in the local time zone
pub type Day = i64;

pub const SECONDS_PER_DAY: i64 = 86_400;
/// What the last replays are compared to. Those have to be this many days old, and not much older
pub const DAYS_TO_COMPARE: Day = 90;
const OLDEST_DAYS_TO_COMPARE: Day = 180;
/// Group short recordings to avoid reacquiring a read lock for each one.
/// The database also stops early on batches of long recordings.
const RECORDINGS_PER_READ: usize = 128;
/// Room for the largest built-in word list plus four-digit numbers. For a
/// larger vocabulary, rebuild on demand instead of retaining two word tables.
const MAX_CACHED_WORDS: usize = 16_384;

/// What there is to look at
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Overview,
    Keys,
    Words,
    Habits,
    Badges,
}

impl Page {
    /// Left and right cycle through the reports. The case has its own navigation.
    pub const ALL: [Self; 4] = [Self::Overview, Self::Keys, Self::Words, Self::Habits];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Keys => "keys",
            Self::Words => "words",
            Self::Habits => "habits",
            Self::Badges => "badges",
        }
    }
}

/// How far back to look
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Range {
    #[default]
    AllTime,
    Quarter,
    Month,
    Week,
    Today,
}

impl Range {
    pub const ALL: [Self; 5] = [
        Self::AllTime,
        Self::Quarter,
        Self::Month,
        Self::Week,
        Self::Today,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::AllTime => "all time",
            Self::Quarter => "last 3 months",
            Self::Month => "last month",
            Self::Week => "last week",
            Self::Today => "today",
        }
    }

    pub const fn days(self) -> Option<Day> {
        match self {
            Self::AllTime => None,
            Self::Quarter => Some(90),
            Self::Month => Some(30),
            Self::Week => Some(7),
            Self::Today => Some(1),
        }
    }

    const fn includes(self, day: Day, today: Day) -> bool {
        match self.days() {
            Some(days) => day > today - days,
            None => true,
        }
    }
}

/// What comes first in the lists of keys and words
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Order {
    /// What costs the most time
    #[default]
    Cost,
    Missed,
    Slowest,
}

impl Order {
    pub const ALL: [Self; 3] = [Self::Cost, Self::Missed, Self::Slowest];
}

/// A number of words or a time
pub type Length = (ModeKind, usize);

/// Which of the tests count. None is all of them
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Filter {
    pub range: Range,
    pub length: Option<Length>,
    /// Its place in the list of all languages
    pub language: Option<usize>,
}

impl Filter {
    fn matches(self, test: &Test) -> bool {
        self.length.is_none_or(|length| length == test.length)
            && self
                .language
                .is_none_or(|language| language == test.language)
    }
}

/// The part of the filter to change
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterPart {
    Range,
    Length,
    Language,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Test {
    pub length: Length,
    /// Its place in the list of all languages
    pub language: usize,
    pub wpm: f64,
    pub accuracy: f64,
    pub consistency: f64,
    pub day: Day,
    /// Of the day, when it was over
    pub second: i64,
}

impl Test {
    /// From 0 to 23
    pub const fn hour(&self) -> i64 {
        self.second / 3600
    }

    /// How long it took. That is not stored for words, but it follows from the speed
    pub fn seconds(&self) -> f64 {
        match self.length {
            (ModeKind::Time, seconds) => seconds as f64,
            (ModeKind::Words, words) => words as f64 * 60.0 / self.wpm.max(1.0),
            (ModeKind::Quote, value) => {
                let words = QuoteLength::from_value(value).typical_words();
                words as f64 * 60.0 / self.wpm.max(1.0)
            }
        }
    }

    /// Whether it is long enough to be the best one. Nobody can beat the speed of a test with three words
    const fn counts(&self) -> bool {
        match self.length {
            (ModeKind::Time, seconds) => seconds >= MIN_SECONDS_TO_COUNT,
            (ModeKind::Words, words) => words >= MIN_WORDS_TO_COUNT,
            (ModeKind::Quote, _) => true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub page: Page,
    /// A visit from Stats preserves the current report, filters and selected key.
    pub(crate) before_case: Option<Page>,
    pub filter: Filter,
    pub today: Day,
    /// From the first one to the last one
    pub tests: Vec<Test>,
    pub languages: Vec<String>,
    /// What there is to choose from
    lengths: Vec<Length>,
    /// The last ones and some older ones, with the place of the test
    recordings: Vec<(usize, Recording)>,
    /// Replay ids and test indices still to be read, in ascending id order.
    pub(crate) pending: Vec<(i64, usize)>,
    pub(crate) replay_error: bool,
    /// Already analyzed for this filter. Changing the filter restarts only this pass.
    next_recording: usize,
    scratch: typing::Scratch,
    /// Clearing a filter takes you back here. Keep just this one completed report
    /// for the lifetime of the open Stats screen.
    unfiltered: Option<Box<Report>>,
    pub order: Order,
    /// The key to look at, by its place in the list of the report
    pub picked_key: usize,
    /// Days in a row until today, or until yesterday as there still is time today
    pub streak: u32,
    pub longest_streak: u32,
    /// What the filter leaves of all this
    pub report: Report,
}

impl Stats {
    pub fn new(
        tests: Vec<Test>,
        languages: Vec<String>,
        recordings: Vec<(usize, Recording)>,
        today: Day,
    ) -> Self {
        let mut days: Vec<Day> = tests.iter().map(|test| test.day).collect();
        days.sort_unstable();
        let mut lengths: Vec<Length> = Vec::new();
        for test in &tests {
            if !lengths.contains(&test.length) {
                lengths.push(test.length);
            }
        }
        lengths.sort_by_key(|(kind, value)| (*kind as usize, *value));
        let mut stats = Self {
            streak: current_streak(days.iter().rev().copied(), today),
            longest_streak: longest_streak(days),
            today,
            tests,
            languages,
            lengths,
            recordings,
            ..Self::default()
        };
        stats.start_report();
        stats.finish_report();
        stats
    }

    pub fn change_page(&mut self, is_next: bool) {
        if self.page != Page::Badges {
            self.page = neighbor(&Page::ALL, &self.page, is_next);
        }
    }

    pub fn change_filter(&mut self, part: FilterPart, is_next: bool) {
        self.start_filter(part, is_next);
        if self.is_loading() {
            self.finish_report();
        }
    }

    pub(crate) fn start_filter(&mut self, part: FilterPart, is_next: bool) {
        if self.page == Page::Badges {
            return;
        }
        let previous = self.filter;
        match part {
            FilterPart::Range => {
                self.filter.range = neighbor(&Range::ALL, &self.filter.range, is_next);
            }
            FilterPart::Length => {
                let lengths = with_all(self.lengths.iter().copied());
                self.filter.length = neighbor(&lengths, &self.filter.length, is_next);
            }
            FilterPart::Language => {
                let languages = with_all(0..self.languages.len());
                self.filter.language = neighbor(&languages, &self.filter.language, is_next);
            }
        }
        if self.filter == previous {
            return;
        }
        if previous == Filter::default()
            && !self.is_loading()
            && self.report.typing.word_count() + self.report.typing_before.word_count()
                <= MAX_CACHED_WORDS
        {
            self.unfiltered = Some(Box::new(std::mem::take(&mut self.report)));
        }
        if self.filter == Filter::default()
            && let Some(report) = self.unfiltered.take()
        {
            self.report = *report;
            self.next_recording = self.recordings.len();
            self.picked_key = 0;
            self.finish_report();
        } else {
            self.start_report();
        }
    }

    pub fn change_key(&mut self, is_next: bool) {
        let count = self.report.keys.len();
        if self.page == Page::Keys && count > 0 {
            let step = if is_next { 1 } else { count - 1 };
            self.picked_key = (self.picked_key + step) % count;
        }
    }

    pub fn change_order(&mut self) {
        if matches!(self.page, Page::Keys | Page::Words) {
            self.order = neighbor(&Order::ALL, &self.order, true);
            self.report.sort(self.order);
            self.picked_key = 0;
        }
    }

    fn start_report(&mut self) {
        let tests: Vec<_> = if self.filter.length.is_none() && self.filter.language.is_none() {
            self.tests.iter().collect()
        } else {
            self.tests
                .iter()
                .filter(|t| self.filter.matches(t))
                .collect()
        };
        self.report = Report::new(&tests, self.filter.range, self.today);
        self.next_recording = 0;
        self.picked_key = 0;
    }

    pub(crate) fn is_loading(&self) -> bool {
        !self.pending.is_empty() || self.next_recording < self.recordings.len()
    }

    fn add_next(&mut self) {
        let (idx, recording) = &self.recordings[self.next_recording];
        self.next_recording += 1;
        let Some(test) = self
            .tests
            .get(*idx)
            .filter(|test| self.filter.matches(test))
        else {
            return;
        };
        if self.filter.range.includes(test.day, self.today) {
            self.report.typing.add_with(recording, &mut self.scratch);
        }
        let age = self.today - test.day;
        if (DAYS_TO_COMPARE..OLDEST_DAYS_TO_COMPARE).contains(&age) {
            self.report
                .typing_before
                .add_with(recording, &mut self.scratch);
        }
    }

    fn finish_report(&mut self) {
        while self.next_recording < self.recordings.len() {
            self.add_next();
        }
        self.report.rank();
        self.report.sort(self.order);
        self.scratch = typing::Scratch::default();
    }

    /// Take a turn between input batches. Only the completed rankings are drawn.
    /// Reading a batch, analyzing one test and ranking are indivisible.
    pub(crate) fn advance(&mut self, db: &Db, budget: Duration) -> bool {
        if !self.is_loading() {
            return false;
        }
        let start = Instant::now();
        while self.is_loading() {
            if self.next_recording == self.recordings.len() {
                let split = self.pending.len().saturating_sub(RECORDINGS_PER_READ);
                let batch = &self.pending[split..];
                match db.read_recordings(batch, &mut self.recordings) {
                    Ok(remaining) => self.pending.truncate(split + remaining),
                    Err(err) => {
                        log_info!("DB: could not read replays: {err}");
                        // Never rank a partial sample as if it were the entire history.
                        self.replay_error = true;
                        self.pending.clear();
                        self.recordings.clear();
                        self.next_recording = 0;
                        self.report.typing = typing::Typing::default();
                        self.report.typing_before = typing::Typing::default();
                    }
                }
            } else {
                self.add_next();
            }
            if start.elapsed() >= budget && self.is_loading() {
                return false;
            }
        }
        self.finish_report();
        true
    }
}

fn with_all<T>(items: impl Iterator<Item = T>) -> Vec<Option<T>> {
    std::iter::once(None).chain(items.map(Some)).collect()
}

/// The one after or before it, where the first one follows the last one
fn neighbor<T: Copy + PartialEq>(items: &[T], item: &T, is_next: bool) -> T {
    let idx = items.iter().position(|other| other == item).unwrap_or(0);
    let step = if is_next { 1 } else { items.len() - 1 };
    items[(idx + step) % items.len()]
}

/// An average that things can be added to
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Mean {
    pub count: u32,
    sum: f64,
}

impl Mean {
    pub fn add(&mut self, value: f64) {
        self.count += 1;
        self.sum += value;
    }

    pub fn merge(&mut self, other: Self) {
        self.count += other.count;
        self.sum += other.sum;
    }

    pub fn scaled(self, factor: f64) -> Self {
        Self {
            sum: self.sum * factor,
            ..self
        }
    }

    /// None if there are fewer values than that, and always if there is none
    pub fn get(&self, min_count: u32) -> Option<f64> {
        (self.count >= min_count.max(1)).then(|| self.sum / f64::from(self.count))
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

    fn test(length: Length, wpm: f64, day: Day) -> Test {
        Test {
            length,
            language: 0,
            wpm,
            accuracy: 95.0,
            consistency: 80.0,
            day,
            second: 21 * 3600,
        }
    }

    #[test]
    fn a_large_word_table_is_rebuilt_instead_of_retained_twice() {
        let mut text = String::new();
        for idx in 0..=MAX_CACHED_WORDS {
            use std::fmt::Write;
            write!(text, "w{idx} ").unwrap();
        }
        let mut recording = Recording::default();
        for i in 1..=text.len() {
            recording.replay.record(Duration::from_millis(i as u64), i);
        }
        recording.text = Some(text);
        let tests = vec![test((ModeKind::Time, 30), 100.0, 100)];
        let mut stats = Stats::new(tests, vec!["english".to_owned()], vec![(0, recording)], 100);
        assert_eq!(stats.report.typing.word_count(), MAX_CACHED_WORDS + 1);
        stats.start_filter(FilterPart::Range, true);
        assert!(stats.unfiltered.is_none());
        stats.change_filter(FilterPart::Range, false);
        assert_eq!(stats.report.typing.word_count(), MAX_CACHED_WORDS + 1);
    }

    #[test]
    fn test_filter() {
        let (short, long) = ((ModeKind::Time, 15), (ModeKind::Words, 50));
        let mut spanish = test(short, 60.0, 100);
        spanish.language = 1;
        let tests = vec![test(long, 90.0, 5), test(short, 100.0, 95), spanish];
        let languages = vec!["english".to_string(), "spanish".to_string()];
        let mut stats = Stats::new(tests, languages, Vec::new(), 100);
        let best = |stats: &Stats| stats.report.best.map(|(wpm, _)| wpm);
        assert_eq!(stats.report.tests, 3);
        assert_eq!(best(&stats), Some(100.0));

        // everything but the oldest one, on any day
        for _ in 0..2 {
            stats.change_filter(FilterPart::Range, true);
        }
        assert_eq!(stats.filter.range, Range::Month);
        assert_eq!(stats.report.tests, 2);
        assert_eq!(stats.report.tests_per_day.len(), 3);

        stats.change_filter(FilterPart::Language, true);
        assert_eq!((stats.report.tests, best(&stats)), (1, Some(100.0)));
        stats.change_filter(FilterPart::Language, true);
        assert_eq!((stats.report.tests, best(&stats)), (1, Some(60.0)));
        stats.change_filter(FilterPart::Length, false);
        assert_eq!(stats.filter.length, Some(long));
        assert_eq!(stats.report.tests, 0);

        // and back to all of them
        stats.change_filter(FilterPart::Length, true);
        stats.change_filter(FilterPart::Language, true);
        for _ in 0..2 {
            stats.change_filter(FilterPart::Range, false);
        }
        assert_eq!(stats.filter, Filter::default());
        assert_eq!(stats.report.tests, 3);
    }

    #[test]
    fn test_keys_and_order_are_only_for_their_pages() {
        let mut stats = Stats::default();
        for _ in Page::ALL {
            // there is no key to go to
            stats.change_key(true);
            stats.change_key(false);
            assert_eq!(stats.picked_key, 0);
            stats.change_page(true);
        }
        assert_eq!(stats.page, Page::Overview);
        stats.change_order();
        assert_eq!(stats.order, Order::Cost);
        stats.change_page(true);
        stats.change_order();
        assert_eq!(stats.order, Order::Missed);
    }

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
