//! How it is going so far: the streak, a calendar with all days, the best results and the trend

use crate::{
    common::color::mix,
    config::ModeKind,
    share,
    stats::{Day, Stats},
    theme::Theme,
    tui::{
        helpers::{Hint, draw_box, put, put_right, render_hints, width},
        layout::overlay_area,
        screen::Frame,
    },
};
use chrono::{Datelike, NaiveDate};
use ratatui::{layout::Rect, style::Style};

const WIDTH: u16 = 80;
const HEIGHT: u16 = 24;
const PADDING: u16 = 3;
/// Space for the names of the days, and of what is in the other rows
const LABEL_WIDTH: u16 = 7;

/// Title, numbers, and the hints with the empty lines between them
const FIXED_HEIGHT: u16 = 7;
const CALENDAR_HEIGHT: u16 = 8;
const BESTS_HEIGHT: u16 = 2;

/// Its height and what renders it
type Part = (u16, fn(&mut Frame, &Stats, &Theme, Rect));

const HINTS: [Hint; 2] = [
    Hint::new("esc", "close"),
    Hint::new("ctrl+l", "all results"),
];

pub fn render(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let outer = overlay_area(WIDTH, HEIGHT, area);
    draw_box(frame, outer, theme);
    let inner = Rect {
        x: outer.x + PADDING,
        y: outer.y + 1,
        width: outer.width - 2 * PADDING,
        height: outer.height - 2,
    };
    let title = Style::new().fg(theme.main()).bold();
    put(frame, inner.x, inner.y, inner.right(), "stats", title);
    let cap = mix(theme.surface(), theme.sub(), 0.25);
    let hints = Rect::new(inner.x, inner.bottom() - 1, inner.width, 1);
    render_hints(frame, hints, theme, cap, &HINTS);

    let mut y = inner.y + 2;
    render_numbers(
        frame,
        stats,
        theme,
        Rect {
            y,
            height: 2,
            ..inner
        },
    );
    y += 3;
    // the most important part first, and as many of them as there is space for
    let mut left = inner.height.saturating_sub(FIXED_HEIGHT);
    let parts: [Part; 3] = [
        (CALENDAR_HEIGHT, render_calendar),
        (BESTS_HEIGHT, render_bests),
        (1, render_trend),
    ];
    for (height, render) in parts {
        if left < height {
            continue;
        }
        render(frame, stats, theme, Rect { y, height, ..inner });
        y += height + 1;
        left = left.saturating_sub(height + 1);
    }
}

fn render_numbers(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let numbers = [
        ("day streak", stats.streak.to_string()),
        ("longest", stats.longest_streak.to_string()),
        ("tests", stats.tests.to_string()),
        ("time typing", describe_time(stats.seconds)),
        ("average", stats.average_wpm.to_string()),
        ("best", stats.best_wpm.to_string()),
    ];
    let total: u16 = numbers.iter().map(|(label, _)| width(label)).sum();
    let gap = (area.width.saturating_sub(total) / (numbers.len() as u16 - 1)).max(2);
    let mut x = area.x;
    for (label, value) in &numbers {
        if x + width(label) > area.right() {
            break;
        }
        put(frame, x, area.y, area.right(), label, theme.sub());
        let style = Style::new().fg(theme.fg()).bold();
        put(frame, x, area.y + 1, area.right(), value, style);
        x += width(label) + gap;
    }
}

fn describe_time(seconds: u64) -> String {
    match (seconds / 3600, seconds / 60 % 60) {
        (0, 0) => format!("{seconds}s"),
        (0, minutes) => format!("{minutes}m"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

/// A column for each week and a row for each day of it, with today in the last column
fn render_calendar(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let weeks = (area.width - LABEL_WIDTH) / 2;
    // julian day numbers start on a monday
    let this_week = stats.today - stats.today.rem_euclid(7);
    let first_week = this_week - 7 * (Day::from(weeks) - 1);
    for (weekday, label) in [(0, "mon"), (2, "wed"), (4, "fri")] {
        put(
            frame,
            area.x,
            area.y + 1 + weekday,
            area.right(),
            label,
            theme.sub(),
        );
    }

    let busiest = stats
        .tests_per_day
        .values()
        .copied()
        .max()
        .unwrap_or(0)
        .max(4);
    let mut label_end = area.x;
    for week in 0..weeks {
        let monday = first_week + 7 * Day::from(week);
        let x = area.x + LABEL_WIDTH + 2 * week;
        // the first week that is in this month from the start
        if let Some(date) = date_of(monday)
            && date.day() <= 7
            && x > label_end
            && x + 3 <= area.right()
        {
            let month = date.format("%b").to_string().to_lowercase();
            label_end = put(frame, x, area.y, area.right(), &month, theme.sub());
        }
        for weekday in 0..7 {
            let day = monday + Day::from(weekday);
            if day > stats.today {
                break;
            }
            let count = stats.tests_per_day.get(&day).copied().unwrap_or(0);
            let color = match count {
                0 => mix(theme.surface(), theme.sub(), 0.25),
                count => {
                    let share = (f64::from(count) / f64::from(busiest)).sqrt();
                    mix(theme.surface(), theme.main(), 0.35 + 0.65 * share)
                }
            };
            put(frame, x, area.y + 1 + weekday, area.right(), "■", color);
        }
    }
}

fn date_of(day: Day) -> Option<NaiveDate> {
    /// The day before the first one of the year 1
    const COMMON_ERA: Day = 1_721_425;
    NaiveDate::from_num_days_from_ce_opt(i32::try_from(day - COMMON_ERA).ok()?)
}

fn render_bests(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let rows = [
        ("time", ModeKind::Time, [15, 30, 60, 120]),
        ("words", ModeKind::Words, [10, 25, 50, 100]),
    ];
    for (y, (label, kind, lengths)) in (area.y..).zip(rows) {
        put(frame, area.x, y, area.right(), label, theme.sub());
        let column = (area.width - LABEL_WIDTH) / lengths.len() as u16;
        for (idx, length) in (0..).zip(lengths) {
            let x = area.x + LABEL_WIDTH + idx * column;
            put_right(frame, x, y, x + 3, &length.to_string(), theme.sub());
            let (best, color) = match stats.best_of(kind, length) {
                Some(best) => (best.to_string(), theme.main()),
                None => ("-".to_string(), theme.sub()),
            };
            put_right(frame, x + 4, y, x + 8, &best, color);
        }
    }
}

fn render_trend(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    put(frame, area.x, area.y, area.right(), "trend", theme.sub());
    let speeds: Vec<f64> = stats.recent.iter().copied().map(f64::from).collect();
    let bars = share::bars(&speeds, usize::from(area.width - LABEL_WIDTH));
    let x = area.x + LABEL_WIDTH;
    put(frame, x, area.y, area.right(), &bars, theme.main());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dates() {
        let date = date_of(2_451_545).unwrap();
        assert_eq!(date.to_string(), "2000-01-01");
        // which was a saturday
        assert_eq!(2_451_545 % 7, 5);
        assert_eq!(date.weekday().num_days_from_monday(), 5);
    }

    #[test]
    fn test_describe_time() {
        assert_eq!(describe_time(45), "45s");
        assert_eq!(describe_time(150), "2m");
        assert_eq!(describe_time(7_500), "2h 5m");
    }
}
