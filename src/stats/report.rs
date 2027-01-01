//! What is left of all results after the filter, as numbers that answer a question

use super::{
    Day, Length, Mean, Order, Range, SECONDS_PER_DAY, Test,
    typing::{KeyCost, Typing, WordCost},
};
use std::collections::HashMap;

/// Without a range the last month tells how it is going
const RECENT_DAYS: Day = 30;
/// For those who took a break
const RECENT_TESTS: usize = 10;
/// With fewer tests than this it may have been luck
const MIN_TESTS: u32 = 3;
const MIN_TESTS_TO_COMPARE: usize = 5;
/// It takes this many until there was a start that is over
const MIN_TESTS_SINCE_START: usize = 30;
/// Whoever waits for longer than this after a test took a break
const LONGEST_BREAK: i64 = 600;
/// Tests from a time when everything was different say nothing about speed and accuracy
pub const TESTS_FOR_ACCURACY: usize = 200;
/// The rows that it takes to compare them
const MAX_SPEEDS: usize = 6;
/// A key that costs less than this is fine, and there are always a few keys to look at
pub const MIN_GAIN: f64 = 0.15;
const MIN_KEYS: usize = 3;
/// A few keys to work on are enough at a time
const WORST_KEYS: usize = 3;

/// The numbers of a result, for a number of them
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Summary {
    pub tests: usize,
    pub seconds: f64,
    pub wpm: f64,
    pub accuracy: f64,
    pub consistency: f64,
}

impl Summary {
    fn new(tests: &[&Test]) -> Self {
        let average = |value: fn(&Test) -> f64| {
            tests.iter().map(|test| value(test)).sum::<f64>() / tests.len().max(1) as f64
        };
        Self {
            tests: tests.len(),
            seconds: tests.iter().map(|test| test.seconds()).sum(),
            wpm: average(|test| test.wpm),
            accuracy: average(|test| test.accuracy),
            consistency: average(|test| test.consistency),
        }
    }
}

/// All tests of the same length
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LengthReport {
    pub length: Length,
    pub tests: usize,
    pub average: f64,
    /// Of the last ten
    pub last: f64,
    /// None if they are too short to count
    pub best: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    Year,
    Quarter,
    Start,
}

/// Full words per minute, less than zero if it got slower
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub faster_by: i64,
    pub since: Since,
}

/// From monday to sunday
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Week {
    pub speed: Mean,
    pub slowest: f64,
    pub fastest: f64,
    pub seconds: f64,
}

/// Tests with a speed from the first number up to the one before the second one
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedReport {
    pub from: Option<u32>,
    pub to: Option<u32>,
    pub accuracy: Mean,
}

/// The first test, the 2nd, 3rd to 5th, 6th to 10th, and all after that
pub const TESTS_IN_A_ROW: usize = 5;
/// Morning, afternoon, evening and night
pub const TIMES_OF_DAY: usize = 4;

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub tests: usize,
    pub seconds: f64,
    /// The speed, and the day
    pub best: Option<(f64, Day)>,
    /// The last days, and as many days before them
    pub recent: Summary,
    pub before: Option<Summary>,
    pub lengths: Vec<LengthReport>,
    /// The average speed, as if everybody typed at their usual speed otherwise
    pub in_a_row: [Option<f64>; TESTS_IN_A_ROW],
    pub times_of_day: [Mean; TIMES_OF_DAY],
    pub speeds: Vec<SpeedReport>,
    /// The filter for the range does not apply to these, as they are about how it changes
    pub progress: Option<Progress>,
    pub tests_per_day: HashMap<Day, u32>,
    pub weeks: HashMap<Day, Week>,
    pub typing: Typing,
    /// A few months ago
    pub typing_before: Typing,
    /// Those that cost speed, and how many others there are
    pub keys: Vec<KeyCost>,
    pub other_keys: usize,
    /// The first few of them, and how much faster you would be without that
    pub worst_keys: Vec<char>,
    pub gain: f64,
    pub words: Vec<WordCost>,
}

/// Julian day numbers start on a monday, and so does every week
pub const fn week_of(day: Day) -> Day {
    day.div_euclid(7)
}

impl Report {
    /// Takes tests of all days in order
    pub fn new(all: &[&Test], range: Range, today: Day) -> Self {
        let within = |first: Day, last: Day| -> Vec<&Test> {
            let days = first..=last;
            let tests = all.iter().copied();
            tests.filter(|test| days.contains(&test.day)).collect()
        };
        let days = range.days().unwrap_or(RECENT_DAYS);
        // the clock may have been ahead
        let recent = within(today - days + 1, Day::MAX);
        let before = within(today - 2 * days + 1, today - days);
        // For a specific range the report and its recent summary cover the same tests.
        let tests = if range == Range::AllTime {
            all
        } else {
            &recent
        };
        let is_break = recent.is_empty();
        let last = &tests[tests.len().saturating_sub(RECENT_TESTS)..];

        let mut report = Self {
            tests: tests.len(),
            seconds: tests.iter().map(|test| test.seconds()).sum(),
            best: tests
                .iter()
                .filter(|test| test.counts())
                .map(|test| (test.wpm, test.day))
                .max_by(|a, b| a.0.total_cmp(&b.0)),
            recent: Summary::new(if is_break { last } else { &recent }),
            before: (!is_break && !before.is_empty()).then(|| Summary::new(&before)),
            lengths: lengths(tests),
            in_a_row: in_a_row(tests),
            speeds: speeds(&tests[tests.len().saturating_sub(TESTS_FOR_ACCURACY)..]),
            progress: progress(all, today),
            ..Self::default()
        };
        for test in tests {
            let time = match test.hour() {
                5..12 => 0,
                12..18 => 1,
                18..22 => 2,
                _ => 3,
            };
            report.times_of_day[time].add(test.wpm);
        }
        for test in all {
            *report.tests_per_day.entry(test.day).or_default() += 1;
            let week = report.weeks.entry(week_of(test.day)).or_insert(Week {
                slowest: f64::INFINITY,
                ..Week::default()
            });
            week.speed.add(test.wpm);
            week.slowest = week.slowest.min(test.wpm);
            week.fastest = week.fastest.max(test.wpm);
            week.seconds += test.seconds();
        }
        report
    }

    /// Finds what costs the most, after all replays are there
    pub fn rank(&mut self) {
        let mut keys = self.typing.costly_keys();
        for key in &mut keys {
            key.miss_rate_before = self.typing_before.key(key.letter).miss_rate();
        }
        let count = keys.iter().take_while(|key| key.gain >= MIN_GAIN).count();
        let count = count.max(MIN_KEYS).min(keys.len());
        self.other_keys = keys.len() - count;
        keys.truncate(count);
        self.worst_keys = keys
            .iter()
            .take(WORST_KEYS)
            .filter(|key| key.gain >= MIN_GAIN)
            .map(|key| key.letter)
            .collect();
        self.gain = self.typing.gain_with(self.worst_keys.iter().copied());
        self.keys = keys;
        self.words = self.typing.costly_words();
    }

    pub fn sort(&mut self, order: Order) {
        let is_first = |a: f64, b: f64| b.total_cmp(&a);
        let wait = |key: &KeyCost| key.wait.unwrap_or_default();
        self.keys.sort_by(|a, b| match order {
            Order::Cost => is_first(a.gain, b.gain),
            Order::Missed => is_first(a.miss_rate, b.miss_rate),
            Order::Slowest => is_first(wait(a), wait(b)),
        });
        let speed = |word: &WordCost| word.wpm.map_or(f64::NEG_INFINITY, |wpm| -wpm);
        self.words.sort_by(|a, b| match order {
            Order::Cost => is_first(a.seconds, b.seconds),
            Order::Missed => is_first(a.miss_rate, b.miss_rate),
            Order::Slowest => is_first(speed(a), speed(b)),
        });
    }

    pub fn time_of_day(&self, idx: usize) -> Option<f64> {
        self.times_of_day[idx].get(MIN_TESTS)
    }
}

fn lengths(tests: &[&Test]) -> Vec<LengthReport> {
    let mut lengths: HashMap<Length, Vec<&Test>> = HashMap::new();
    for test in tests {
        lengths.entry(test.length).or_default().push(test);
    }
    let mut lengths: Vec<LengthReport> = lengths
        .into_iter()
        .map(|(length, tests)| {
            let last = &tests[tests.len().saturating_sub(RECENT_TESTS)..];
            let counted = tests.iter().filter(|test| test.counts());
            LengthReport {
                length,
                tests: tests.len(),
                average: Summary::new(&tests).wpm,
                last: Summary::new(last).wpm,
                best: counted.map(|test| test.wpm).reduce(f64::max),
            }
        })
        .collect();
    // the usual ones first
    lengths.sort_by_key(|report| {
        let (kind, value) = report.length;
        (std::cmp::Reverse(report.tests), kind as usize, value)
    });
    lengths
}

/// Compares now to the longest time ago that there is something from
fn progress(tests: &[&Test], today: Day) -> Option<Progress> {
    let average = |tests: &[&Test]| {
        (tests.len() >= MIN_TESTS_TO_COMPARE).then(|| Summary::new(tests).wpm.round() as i64)
    };
    let around = |days_ago: Day| {
        let days = today - days_ago - RECENT_DAYS / 2..=today - days_ago + RECENT_DAYS / 2;
        let tests = tests.iter().copied();
        let tests: Vec<&Test> = tests.filter(|test| days.contains(&test.day)).collect();
        average(&tests)
    };
    let recent = tests
        .iter()
        .copied()
        .filter(|test| test.day > today - RECENT_DAYS);
    let recent: Vec<&Test> = recent.collect();
    let now =
        average(&recent).or_else(|| average(&tests[tests.len().saturating_sub(RECENT_TESTS)..]))?;
    let start = || {
        let is_over = tests.len() >= MIN_TESTS_SINCE_START;
        is_over.then(|| average(&tests[..RECENT_TESTS]))?
    };
    let (then, since) = around(365)
        .map(|then| (then, Since::Year))
        .or_else(|| Some((around(90)?, Since::Quarter)))
        .or_else(|| Some((start()?, Since::Start)))?;
    Some(Progress {
        faster_by: now - then,
        since,
    })
}

/// Everybody gets faster over the months, and some days are longer than others. So each test is only
/// compared to the others of its own row, or else this would say more about that.
fn in_a_row(tests: &[&Test]) -> [Option<f64>; TESTS_IN_A_ROW] {
    let end = |test: &Test| test.day * SECONDS_PER_DAY + test.second;
    let mut differences = [Mean::default(); TESTS_IN_A_ROW];
    let rows = tests.chunk_by(|a, b| {
        let wait = end(b) - b.seconds() as i64 - end(a);
        wait <= LONGEST_BREAK
    });
    for row in rows.filter(|row| row.len() > 1) {
        let usual = Summary::new(row).wpm;
        for (idx, test) in row.iter().enumerate() {
            let part = match idx {
                0 | 1 => idx,
                2..5 => 2,
                5..10 => 3,
                _ => 4,
            };
            differences[part].add(test.wpm - usual);
        }
    }
    let usual = Summary::new(tests).wpm;
    differences.map(|difference| Some(usual + difference.get(MIN_TESTS)?))
}

/// The usual speeds in equal steps, with everything below and above them in one row each
fn speeds(tests: &[&Test]) -> Vec<SpeedReport> {
    const STEPS: [u32; 5] = [5, 10, 20, 50, 100];
    let mut sorted: Vec<f64> = tests.iter().map(|test| test.wpm).collect();
    sorted.sort_by(f64::total_cmp);
    let (Some(low), Some(high)) = (
        sorted.get(sorted.len() / 10),
        sorted.get((sorted.len() * 9 / 10).min(sorted.len().saturating_sub(1))),
    ) else {
        return Vec::new();
    };
    let limits = |step: u32| {
        let limit = |speed: f64| (speed / f64::from(step)).round() as u32 * step;
        (limit(*low), limit(*high), step)
    };
    let fits = |(low, high, step): &(u32, u32, u32)| (high - low) / step <= MAX_SPEEDS as u32 - 2;
    let (low, high, step) = STEPS
        .map(limits)
        .into_iter()
        .find(fits)
        .unwrap_or((0, 0, 1));
    let mut limits: Vec<Option<u32>> = vec![None];
    limits.extend((low..=high).step_by(step as usize).map(Some));
    limits.push(None);
    let reports = limits.windows(2).map(|limits| {
        let (from, to) = (limits[0], limits[1]);
        let mut accuracy = Mean::default();
        for test in tests {
            // the way it is shown everywhere else
            let speed = test.wpm.round() as u32;
            if from.is_none_or(|from| speed >= from) && to.is_none_or(|to| speed < to) {
                accuracy.add(test.accuracy);
            }
        }
        SpeedReport { from, to, accuracy }
    });
    reports.filter(|report| report.accuracy.count > 0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ModeKind;

    const TODAY: Day = 1000;

    fn test(wpm: f64, day: Day, second: i64) -> Test {
        Test {
            length: (ModeKind::Time, 60),
            language: 0,
            wpm,
            accuracy: 95.0,
            consistency: 80.0,
            day,
            second,
        }
    }

    fn report(tests: &[Test], range: Range) -> Report {
        let tests: Vec<&Test> = tests.iter().collect();
        Report::new(&tests, range, TODAY)
    }

    #[test]
    fn test_now_and_before() {
        let tests = [
            test(200.0, TODAY - 90, 0),
            test(60.0, TODAY - 30, 0),
            test(80.0, TODAY - 29, 0),
            test(90.0, TODAY, 0),
        ];
        let all = report(&tests, Range::AllTime);
        assert_eq!((all.tests, all.seconds), (4, 240.0));
        assert_eq!(all.best, Some((200.0, TODAY - 90)));
        assert_eq!((all.recent.wpm, all.recent.tests), (85.0, 2));
        assert_eq!(all.before.unwrap().wpm, 60.0);

        let today = report(&tests, Range::Today);
        assert_eq!((today.tests, today.recent.wpm), (1, 90.0));
        // there was nothing yesterday
        assert_eq!(today.before, None);
        // but the calendar is still full
        assert_eq!(today.tests_per_day.len(), 4);

        // the last ones count for those who are back after a while
        let old = report(&tests[..1], Range::AllTime);
        assert_eq!((old.recent.wpm, old.before), (200.0, None));
        let none = report(&[], Range::AllTime);
        assert_eq!((none.recent.wpm, none.best), (0.0, None));
    }

    #[test]
    fn summary_and_recordings_use_the_same_range_even_after_a_clock_change() {
        let tests = [
            test(60.0, TODAY - 90, 0),
            test(80.0, TODAY - 29, 0),
            test(90.0, TODAY + 1, 0),
            test(70.0, TODAY - 7, 0),
            test(50.0, TODAY - 1, 0),
        ];
        for range in Range::ALL {
            let report = report(&tests, range);
            let expected = tests
                .iter()
                .filter(|t| range.includes(t.day, TODAY))
                .count();
            assert_eq!(report.tests, expected, "{range:?}");
            assert_eq!(report.tests_per_day.len(), tests.len());
            assert_eq!(report.best, Some((90.0, TODAY + 1)));
        }
    }

    #[test]
    fn test_lengths() {
        let mut tests: Vec<Test> = (0..20)
            .map(|idx| test(80.0 + f64::from(idx), 1, 0))
            .collect();
        // up to 0.0.11 these were saved as well
        tests.push(Test {
            length: (ModeKind::Words, 3),
            ..test(300.0, 1, 0)
        });
        let report = report(&tests, Range::AllTime);
        let [usual, short] = report.lengths[..] else {
            panic!("{:?}", report.lengths);
        };
        assert_eq!((usual.tests, usual.average, usual.last), (20, 89.5, 94.5));
        assert_eq!((usual.best, short.best), (Some(99.0), None));
        assert_eq!(report.best, Some((99.0, 1)));
    }

    #[test]
    fn test_progress() {
        let days = |days: &[(Day, f64, usize)]| {
            let tests: Vec<Test> = days
                .iter()
                .flat_map(|(ago, wpm, count)| vec![test(*wpm, TODAY - ago, 0); *count])
                .collect();
            report(&tests, Range::Week)
                .progress
                .map(|progress| (progress.faster_by, progress.since))
        };
        let quarter = [(90, 70.0, 5), (0, 85.4, 5)];
        assert_eq!(days(&quarter), Some((15, Since::Quarter)));
        let year = [(370, 90.0, 5), (90, 70.0, 5), (0, 85.4, 5)];
        assert_eq!(days(&year), Some((-5, Since::Year)));
        // a few tests say nothing, and neither do the first days
        assert_eq!(days(&[(370, 90.0, 4), (0, 85.0, 25)]), None);
        assert_eq!(days(&[(5, 60.0, 10), (0, 85.0, 9)]), None);
        assert_eq!(
            days(&[(200, 60.0, 10), (0, 85.0, 25)]),
            Some((25, Since::Start))
        );
        assert_eq!(days(&[]), None);
    }

    #[test]
    fn test_tests_in_a_row() {
        // three days with a slow first test, each faster than the day before
        let tests: Vec<Test> = (0..3)
            .flat_map(|day| {
                let usual = 70.0 + 10.0 * day as f64;
                (0..4).map(move |idx| {
                    let wpm = if idx == 0 { usual - 8.0 } else { usual };
                    test(wpm, day, 1000 + idx * 100)
                })
            })
            // and a single one much later, that nothing follows
            .chain([test(150.0, 5, 0)])
            .collect();
        let report = report(&tests, Range::AllTime);
        let [first, second, third, rest @ ..] = report.in_a_row;
        assert!((second.unwrap() - first.unwrap() - 8.0).abs() < 1e-9);
        assert_eq!(second, third);
        assert_eq!(rest, [None, None]);
    }

    #[test]
    fn test_a_break_starts_a_new_row() {
        let rows = |wait: i64| {
            // a test takes a minute itself
            let day = |day| [test(70.0, day, 1000), test(90.0, day, 1060 + wait)];
            let tests: Vec<Test> = (0..3).flat_map(day).collect();
            report(&tests, Range::AllTime).in_a_row[0].is_some()
        };
        assert!(rows(600));
        assert!(!rows(601));
        // midnight does not
        let late = SECONDS_PER_DAY - 30;
        let nights: Vec<Test> = [1, 11, 21]
            .into_iter()
            .flat_map(|day| [test(70.0, day, late), test(90.0, day + 1, 60)])
            .collect();
        assert!(report(&nights, Range::AllTime).in_a_row[1].is_some());
    }

    #[test]
    fn test_speeds() {
        let tests: Vec<Test> = (0..100)
            .map(|idx| test(70.0 + f64::from(idx) * 0.3, 1, 0))
            .collect();
        let speeds = report(&tests, Range::AllTime).speeds;
        let limits: Vec<_> = speeds.iter().map(|speed| (speed.from, speed.to)).collect();
        assert_eq!(limits.first(), Some(&(None, Some(75))));
        assert_eq!(limits[1], (Some(75), Some(80)));
        assert_eq!(limits.last(), Some(&(Some(95), None)));
        let count: u32 = speeds.iter().map(|speed| speed.accuracy.count).sum();
        assert_eq!(count, 100);
        // no matter how far apart they are
        for spread in [0.0, 1.0, 3.0, 40.0] {
            let tests: Vec<Test> = (0..50)
                .map(|idx| test(f64::from(idx) * spread, 1, 0))
                .collect();
            let count = report(&tests, Range::AllTime).speeds.len();
            assert!((1..=MAX_SPEEDS).contains(&count), "{spread} {count}");
        }
        assert!(report(&[], Range::AllTime).speeds.is_empty());
    }

    #[test]
    fn test_weeks_and_times() {
        // a sunday, and the monday after it
        let tests = [
            test(70.0, 6, 5 * 3600 - 1),
            test(80.0, 7, 5 * 3600),
            test(100.0, 7, 12 * 3600),
        ];
        let report = report(&tests, Range::AllTime);
        assert_eq!(report.weeks.len(), 2);
        let week = report.weeks[&week_of(7)];
        assert_eq!((week.slowest, week.fastest), (80.0, 100.0));
        assert_eq!((week.speed.get(1), week.seconds), (Some(90.0), 120.0));
        let counts = report.times_of_day.map(|time| time.count);
        assert_eq!(counts, [1, 1, 0, 1]);
        assert_eq!(report.time_of_day(0), None);
    }
}
