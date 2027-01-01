//! Whether it gets better: the numbers of now, a year of days, and how fast each of its weeks was

use super::{
    MIN_WIDTH_FOR_TWO, Part, below, date_of, describe, describe_length, describe_time,
    describe_wpm, month_of, shade, stack,
    table::{Row, Table},
    top, two_columns,
};
use crate::{
    common::color::mix,
    stats::{
        Day, Range, Stats,
        report::{Progress, Since, Week, week_of},
    },
    theme::Theme,
    tui::{
        helpers::{put, put_centered, put_right, width},
        screen::{Canvas, Frame, Ink},
    },
};
use chrono::Datelike;
use ratatui::{
    layout::Rect,
    style::{Color, Style},
};
use std::collections::HashMap;

const FIGURES_HEIGHT: u16 = 3;
/// The title and the months
const YEAR_HEADER_HEIGHT: u16 = 2;
const CALENDAR_HEIGHT: u16 = YEAR_HEADER_HEIGHT + 7;
/// With an empty line, and three rows for the speeds
const MIN_YEAR_HEIGHT: u16 = CALENDAR_HEIGHT + 4;
const WEEKS_IN_A_YEAR: u16 = 53;
/// The names of the days, and the speeds below them
const LABEL_WIDTH: u16 = 3;
/// How strong the color of a day is, from a few tests to a lot of them
const SHADES: [f64; 4] = [0.38, 0.58, 0.78, 1.0];
/// Between the slowest and the fastest test of a week, where the average stands out
const RANGE_SHADE: f64 = 0.3;

pub fn render(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let room = area.height.saturating_sub(FIGURES_HEIGHT + 1);
    let year = match room {
        MIN_YEAR_HEIGHT.. => Part::new(MIN_YEAR_HEIGHT, 21, 2),
        CALENDAR_HEIGHT.. => Part::new(CALENDAR_HEIGHT, CALENDAR_HEIGHT, 2),
        _ => Part::new(5, 8, 2),
    };
    let figures = if area.height >= 9 { 3 } else { 2 };
    let gap = if area.height >= 33 { 2 } else { 1 };
    let is_wide = area.width >= MIN_WIDTH_FOR_TWO;
    let [figures, year, first, second] = stack(
        area,
        gap,
        [
            Part::new(figures, FIGURES_HEIGHT, 1),
            year,
            Part::new(5, 7, 3),
            Part::new(if is_wide { 0 } else { 5 }, 7, 4),
        ],
    );
    render_figures(frame, stats, theme, figures);
    render_year(frame, stats, theme, year);
    let (tests, keys) = if is_wide {
        two_columns(first).into()
    } else {
        (second, first)
    };
    if tests.height > 0 {
        render_lengths(frame, stats, theme, tests);
    }
    if keys.height > 0 {
        render_costs(frame, stats, theme, keys);
    }
}

/// A label, its value, and how that changed
struct Figure {
    label: &'static str,
    value: String,
    note: String,
    is_better: bool,
}

impl Figure {
    const fn new(label: &'static str, value: String, note: String) -> Self {
        Self {
            label,
            value,
            note,
            is_better: false,
        }
    }

    /// Compares numbers the way they are shown, so that they add up
    fn change(label: &'static str, now: f64, before: Option<f64>, unit: &str, time: &str) -> Self {
        let change = before.map(|before| now.round() as i64 - before.round() as i64);
        let sign = if unit == "%" { unit } else { "" };
        Self {
            label,
            value: format!("{now:.0}{unit}"),
            note: match change {
                None => String::new(),
                Some(0) => "no change".to_string(),
                Some(change) => format!("{change:+}{sign} {time}"),
            },
            is_better: change.is_some_and(|change| change > 0),
        }
    }
}

fn figures(stats: &Stats) -> [Figure; 7] {
    let report = &stats.report;
    let time = match stats.filter.range {
        Range::AllTime | Range::Month => "in 30 days",
        Range::Quarter => "in 90 days",
        Range::Week => "in 7 days",
        Range::Today => "today",
    };
    let (recent, before) = (report.recent, report.before);
    let best_day = report.best.and_then(|(_, day)| date_of(day));
    let is_this_year = |year| date_of(stats.today).is_some_and(|today| today.year() == year);
    let best_day = best_day.map_or_else(String::new, |date| {
        let day = format!("{} {}", date.day(), month_of(date));
        if is_this_year(date.year()) {
            day
        } else {
            format!("{day} {}", date.year())
        }
    });
    // everything is in the same range already if there is one
    let is_all = stats.filter.range == Range::AllTime;
    let (tests, seconds) = if is_all {
        let has_recent = report
            .tests_per_day
            .keys()
            .any(|day| *day > stats.today - 30);
        let recent = if has_recent {
            recent
        } else {
            Default::default()
        };
        (
            format!("{} {time}", recent.tests),
            format!("{} {time}", describe_time(recent.seconds)),
        )
    } else {
        let before = before.unwrap_or_default();
        (
            format!("{} before", before.tests),
            format!("{} before", describe_time(before.seconds)),
        )
    };
    let days = |count| format!("{count} day{}", if count == 1 { "" } else { "s" });
    let streak = if stats.streak == stats.longest_streak {
        "the longest".to_string()
    } else {
        format!("longest {}", stats.longest_streak)
    };
    [
        Figure::change("speed", recent.wpm, before.map(|it| it.wpm), " wpm", time),
        Figure::new(
            "best",
            describe(report.best.map(|(wpm, _)| wpm), |wpm| {
                format!("{wpm:.0} wpm")
            }),
            best_day,
        ),
        Figure::change(
            "accuracy",
            recent.accuracy,
            before.map(|it| it.accuracy),
            "%",
            time,
        ),
        Figure::new("streak", days(stats.streak), streak),
        Figure::new("tests", report.tests.to_string(), tests),
        Figure::new("time", describe_time(report.seconds), seconds),
        Figure::change(
            "consistency",
            recent.consistency,
            before.map(|it| it.consistency),
            "%",
            time,
        ),
    ]
}

/// As many of them as there is space for, spread over the whole width
fn render_figures(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    const MIN_GAP: u16 = 3;
    if area.height < 2 {
        return;
    }
    let figures = figures(stats);
    let has_notes = area.height >= FIGURES_HEIGHT;
    let widths = figures.each_ref().map(|figure| {
        let note = if has_notes { width(&figure.note) } else { 0 };
        width(figure.label).max(width(&figure.value)).max(note)
    });
    let needed = |count: usize| {
        widths[..count]
            .iter()
            .map(|width| width + MIN_GAP)
            .sum::<u16>()
    };
    let count = (1..=figures.len())
        .rev()
        .find(|count| needed(*count) <= area.width + MIN_GAP)
        .unwrap_or(1);
    let total: u16 = widths[..count].iter().sum();
    let slack = area.width.saturating_sub(total);
    let mut used = 0;
    for (idx, figure) in figures[..count].iter().enumerate() {
        let gaps = (slack * idx as u16)
            .checked_div(count as u16 - 1)
            .unwrap_or(0);
        let x = area.x + used + gaps;
        let mut line = |row, text: &str, style: Style| {
            put(frame, x, area.y + row, area.right(), text, style);
        };
        line(0, figure.label, theme.sub().into());
        line(1, &figure.value, Style::new().fg(theme.fg()).bold());
        if has_notes {
            let color = if figure.is_better {
                theme.success()
            } else {
                theme.sub()
            };
            line(2, &figure.note, color.into());
        }
        used += widths[idx];
    }
}

/// The weeks that are visible, with one column for each of them and one between them
#[derive(Clone, Copy)]
struct Weeks {
    count: u16,
    x: u16,
    first: Day,
}

impl Weeks {
    fn new(area: Rect, today: Day) -> Self {
        let count = (area.width.saturating_sub(LABEL_WIDTH + 1) / 2).clamp(1, WEEKS_IN_A_YEAR);
        Self {
            count,
            x: (area.right() + 1).saturating_sub(count * 2),
            first: week_of(today) - Day::from(count - 1),
        }
    }

    /// Its column and its color
    fn iter(self, theme: &Theme) -> impl Iterator<Item = (Day, u16, Color)> {
        (0..self.count).map(move |idx| {
            let share = f64::from(idx) / f64::from((self.count - 1).max(1));
            (
                self.first + Day::from(idx),
                self.x + 2 * idx,
                theme.year(share),
            )
        })
    }
}

/// How much was typed on every day, and right below it how fast. Both share the weeks and their colors, so
/// that it is easy to see what the one does to the other
fn render_year(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    if area.height <= YEAR_HEADER_HEIGHT || area.width < 12 {
        return;
    }
    let has_calendar = area.height >= CALENDAR_HEIGHT;
    render_year_title(frame, stats, theme, top(area, 1), has_calendar);
    let weeks = Weeks::new(area, stats.today);
    render_months(frame, theme, below(area, 1), weeks, stats.today);
    let mut rest = below(area, YEAR_HEADER_HEIGHT);
    if has_calendar {
        render_days(frame, stats, theme, rest, weeks);
        rest = below(area, CALENDAR_HEIGHT + 1);
    }
    if rest.height >= 3 {
        render_speeds(frame, &stats.report.weeks, theme, rest, weeks);
    }
}

fn describe_progress(progress: Progress) -> String {
    let since = match progress.since {
        Since::Year => "a year ago",
        Since::Quarter => "3 months ago",
        Since::Start => "at the start",
    };
    match progress.faster_by {
        0 => format!("You are as fast as {since}."),
        change @ 1.. => format!("You are {change} wpm faster than {since}."),
        change => format!("You are {} wpm slower than {since}.", -change),
    }
}

fn render_year_title(
    frame: &mut Frame,
    stats: &Stats,
    theme: &Theme,
    area: Rect,
    has_calendar: bool,
) {
    const LEGEND_WIDTH: u16 = 19;
    let days = stats.report.tests_per_day.iter();
    let days = days.filter(|(day, _)| **day > stats.today - 365);
    let (tests, days) = days.fold((0, 0), |sum, (_, tests)| (sum.0 + tests, sum.1 + 1));
    let plural = |count| if count == 1 { "" } else { "s" };
    // Unlike the figures above, this count ignores the date filter.
    let mut count = format!(
        "past year  {tests} test{} on {days} day{}",
        plural(tests),
        plural(days)
    );
    if width(&count) > area.width {
        count = format!("past year  {tests} test{}", plural(tests));
    }

    let bold = Style::new().fg(theme.fg()).bold();
    let mut end = match stats.report.progress.map(describe_progress) {
        Some(progress) if width(&progress) <= area.width => {
            let x = put(frame, area.x, area.y, area.right(), &progress, bold) + 1;
            let reserve = if has_calendar { LEGEND_WIDTH + 3 } else { 0 };
            let space = area.right().saturating_sub(x + reserve);
            if width(&count) <= space {
                put(frame, x, area.y, area.right(), &count, theme.sub())
            } else {
                x
            }
        }
        _ => put(frame, area.x, area.y, area.right(), &count, bold),
    };
    if has_calendar && end + 3 + LEGEND_WIDTH <= area.right() {
        end = area.right() - LEGEND_WIDTH;
        end = put(frame, end, area.y, area.right(), "less ", theme.sub());
        let blank = blank_day(theme);
        for amount in [0.0].into_iter().chain(SHADES) {
            let color = shade(blank, theme.year(0.66), amount);
            end = put(frame, end, area.y, area.right(), "■", color) + 1;
        }
        put(frame, end, area.y, area.right(), "more", theme.sub());
    }
}

fn render_months(frame: &mut Frame, theme: &Theme, area: Rect, weeks: Weeks, today: Day) {
    let mut last = None;
    let mut free = weeks.x;
    for (week, x, _) in weeks.iter(theme) {
        // a week belongs to the month that it ends in, but this one is not over
        let Some(last_day) = date_of((week * 7 + 6).min(today)) else {
            continue;
        };
        let is_new = last != Some(last_day.month());
        // there is no space for a month that is nearly over
        let is_first_week = last.is_none() && last_day.day() > 21;
        last = Some(last_day.month());
        if is_new && !is_first_week && x >= free && x + 3 <= area.right() {
            put(
                frame,
                x,
                area.y,
                area.right(),
                &month_of(last_day),
                theme.sub(),
            );
            free = x + 4;
        }
    }
}

fn blank_day(theme: &Theme) -> Color {
    match theme.faint() {
        faint @ Color::Rgb(..) => mix(theme.background(), faint, 0.75),
        faint => faint,
    }
}

fn render_days(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect, weeks: Weeks) {
    for (weekday, name) in [(0, "mon"), (2, "wed"), (4, "fri"), (6, "sun")] {
        put(
            frame,
            area.x,
            area.y + weekday,
            area.right(),
            name,
            theme.sub(),
        );
    }
    let tests_per_day = &stats.report.tests_per_day;
    // a day with a lot more tests than all others does not make them look empty
    let mut counts: Vec<u32> = tests_per_day.values().copied().collect();
    counts.sort_unstable();
    let shades = SHADES.len() as u32;
    let busy = counts.get(counts.len() * 9 / 10).copied().unwrap_or(0);
    let busy = busy.max(shades);
    let blank = blank_day(theme);
    for (week, x, color) in weeks.iter(theme) {
        for weekday in 0..7 {
            let day = week * 7 + Day::from(weekday);
            if day > stats.today {
                break;
            }
            let count = tests_per_day.get(&day).copied().unwrap_or(0);
            let amount = match (count * shades).div_ceil(busy).min(shades) {
                0 => 0.0,
                idx => SHADES[idx as usize - 1],
            };
            let ink = Ink::new(shade(blank, color, amount));
            frame.put(x, area.y + weekday, '■', ink);
        }
    }
}

/// From the slowest to the fastest test of each week, with two steps in each row
fn render_speeds(
    frame: &mut Frame,
    speeds: &HashMap<Day, Week>,
    theme: &Theme,
    area: Rect,
    weeks: Weeks,
) {
    /// If all of them are the same, it is not because they are at the top or at the bottom
    const MIN_SPREAD: f64 = 10.0;
    let visible = weeks.iter(theme);
    let visible = visible.filter_map(|(week, x, color)| Some((x, color, speeds.get(&week)?)));
    let visible: Vec<_> = visible.collect();
    let low = visible.iter().map(|(_, _, week)| week.slowest);
    let high = visible.iter().map(|(_, _, week)| week.fastest);
    let (low, high) = (low.fold(f64::INFINITY, f64::min), high.fold(0.0, f64::max));
    if visible.is_empty() {
        return;
    }
    let missing = (MIN_SPREAD - (high - low)).max(0.0) / 2.0;
    let (low, high) = (low - missing, high + missing);
    let last = f64::from(area.height * 2 - 1);
    let step_of = |wpm: f64| ((high - wpm) / (high - low) * last).round() as u16;

    for (x, color, week) in visible {
        let (first, last) = (step_of(week.fastest), step_of(week.slowest));
        let middle = week.speed.get(1).map(step_of);
        let faded = match color {
            Color::Rgb(..) => shade(theme.background(), color, RANGE_SHADE),
            // the average has to stand out without any shades too
            _ => theme.faint(),
        };
        let color_of = |step: u16| {
            if middle == Some(step) {
                Some(color)
            } else {
                (first..=last).contains(&step).then_some(faded)
            }
        };
        for row in 0..area.height {
            let halves = (color_of(2 * row), color_of(2 * row + 1));
            put_halves(frame, x, area.y + row, halves);
        }
    }

    put(frame, area.x, area.y, area.right(), "wpm", theme.sub());
    // as many as there are rows for, with some space between them if possible
    let rows = f64::from(area.height);
    let rows_per_label = if area.height >= 5 { 1.6 } else { 1.0 };
    let step = [5.0, 10.0, 20.0, 50.0, 100.0]
        .into_iter()
        .find(|step| step / (high - low) * rows >= rows_per_label)
        .unwrap_or(200.0);
    let mut last_y = area.y;
    let mut wpm = (high / step).floor() * step;
    while wpm >= low {
        let y = area.y + step_of(wpm) / 2;
        if y > last_y {
            let end = area.x + LABEL_WIDTH;
            put_right(frame, area.x, y, end, &describe_wpm(wpm), theme.sub());
            last_y = y;
        }
        wpm -= step;
    }
}

/// Two colors in a single character. The background shines through where there is none
fn put_halves(frame: &mut Frame, x: u16, y: u16, halves: (Option<Color>, Option<Color>)) {
    match halves {
        (None, None) => {}
        (Some(upper), None) => frame.put(x, y, '▀', Ink::new(upper)),
        (Some(upper), Some(lower)) if upper == lower => frame.put(x, y, '█', Ink::new(upper)),
        (upper, Some(lower)) => {
            frame.put(x, y, '▄', Ink::new(lower));
            if let Some(upper) = upper {
                frame.tint(x, y, upper);
            }
        }
    }
}

/// The ones that you do most often
fn render_lengths(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let rows = usize::from(area.height.saturating_sub(2));
    let lengths = &stats.report.lengths;
    let mut lengths = lengths[..lengths.len().min(rows)].to_vec();
    lengths.sort_by_key(|report| (report.length.0 as usize, report.length.1));
    let rows = lengths.iter().map(|report| {
        Row::new(
            describe_length(report.length),
            vec![
                report.tests.to_string(),
                describe_wpm(report.average),
                describe_wpm(report.last),
                describe(report.best, describe_wpm),
            ],
        )
    });
    let table = Table {
        title: "your tests",
        columns: &["test", "tests", "average", "last 10", "best"],
        rows: rows.collect(),
        ..Table::default()
    };
    table.render(frame, theme, area);
}

/// See the page about the keys
fn render_costs(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    if let Some(message) = super::replay_message(stats) {
        put_centered(frame, area, message, theme.sub());
        return;
    }
    let typing = &stats.report.typing;
    let usual = typing.usual_key();
    // always by cost, no matter how the other page is sorted
    let mut keys = stats.report.keys.clone();
    keys.sort_by(|a, b| b.gain.total_cmp(&a.gain));
    let columns = ["key", "gain, wpm"];
    let space = area.width.saturating_sub(3 + 2 + width(columns[1]));
    let rows = keys.iter().filter(|key| key.gain > 0.0).map(|key| {
        let is_missed = usual
            .miss_rate()
            .is_some_and(|usual| key.miss_rate > usual * 1.5);
        let missed = format!("{:.0}% missed", key.miss_rate * 100.0);
        let reason = match (key.wait, typing.typed_instead_of(key.letter).first()) {
            (Some(wait), _) if !is_missed => format!("slow, {wait:.0}ms"),
            (_, Some((typed, _))) => format!("{missed}, mostly {typed}"),
            _ => missed.clone(),
        };
        let reason = if width(&reason) > space {
            missed
        } else {
            reason
        };
        let letter = (format!("{}  ", key.letter), None);
        Row::with_parts(
            vec![letter, (reason, Some(theme.sub()))],
            vec![format!("{:+.1}", key.gain)],
        )
    });
    let table = Table {
        title: "what costs you speed",
        columns: &columns,
        rows: rows.collect(),
        highlighted: stats.report.worst_keys.len(),
        ..Table::default()
    };
    table.render(frame, theme, area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_labels_its_own_date_range() {
        use crate::tui::screen::Screen;
        let mut stats = Stats::default();
        stats.filter.range = Range::Today;
        stats.report.tests_per_day.extend([
            (stats.today, 1),
            (stats.today - 364, 2),
            (stats.today - 365, 3),
        ]);
        for w in [33, 76, 112] {
            let mut screen = Screen::new(w, 1);
            let area = screen.area();
            screen.draw(|frame| render_year_title(frame, &stats, &Theme::fallback(), area, true));
            let text: String = (0..w).map(|x| screen.buffer()[(x, 0)].symbol()).collect();
            assert!(text.starts_with("past year  3 tests on 2 days"), "{text}");
            assert_eq!(text.ends_with("more"), w >= 76);
        }
    }

    #[test]
    fn test_describe_progress() {
        let describe = |faster_by, since| describe_progress(Progress { faster_by, since });
        assert_eq!(
            describe(13, Since::Year),
            "You are 13 wpm faster than a year ago."
        );
        assert_eq!(
            describe(-2, Since::Quarter),
            "You are 2 wpm slower than 3 months ago."
        );
        assert_eq!(
            describe(0, Since::Start),
            "You are as fast as at the start."
        );
    }

    #[test]
    fn test_figures_compare_what_they_show() {
        let figure = |now, before| {
            let figure = Figure::change("speed", now, before, " wpm", "today");
            (figure.value, figure.note, figure.is_better)
        };
        let strings =
            |value: &str, note: &str, is_better| (value.to_string(), note.to_string(), is_better);
        assert_eq!(
            figure(90.6, Some(90.4)),
            strings("91 wpm", "+1 today", true)
        );
        assert_eq!(
            figure(90.4, Some(89.6)),
            strings("90 wpm", "no change", false)
        );
        assert_eq!(
            figure(80.0, Some(90.0)),
            strings("80 wpm", "-10 today", false)
        );
        assert_eq!(figure(80.0, None), strings("80 wpm", "", false));
    }

    #[test]
    fn test_a_year_ends_with_this_week() {
        let weeks = Weeks::new(Rect::new(4, 0, 112, 20), 7 * 100 + 3);
        assert_eq!((weeks.count, weeks.first), (53, 48));
        // the last one is in the last column
        assert_eq!(weeks.x + 2 * 52, 4 + 112 - 1);
        assert_eq!(Weeks::new(Rect::new(0, 0, 1, 20), 700).count, 1);
    }
}
