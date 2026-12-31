//! When it goes well: how much you type, whether it helps to warm up, and the time of the day

use super::{
    MIN_WIDTH_FOR_TWO, Part, below, columns, date_of, describe, describe_time, describe_wpm,
    month_of, render_sentence, render_title, sentence_part, shade, stack,
    table::{Row, Table},
    top,
};
use crate::{
    stats::{
        Day, Stats,
        report::{Report, SpeedReport, TESTS_FOR_ACCURACY, week_of},
    },
    theme::Theme,
    tui::{
        helpers::{put, put_right, width},
        screen::{Canvas, Frame, Ink},
    },
};
use chrono::Datelike;
use ratatui::layout::Rect;

const IN_A_ROW: [&str; 5] = ["first", "2nd", "3rd to 5th", "6th to 10th", "after that"];
const TIMES: [(&str, &str); 4] = [
    ("morning", "in the morning"),
    ("afternoon", "in the afternoon"),
    ("evening", "in the evening"),
    ("night", "at night"),
];
/// Less than this can be anything
const MIN_DIFFERENCE: f64 = 1.5;
const LABEL_WIDTH: u16 = 5;
const MAX_WEEKS: u16 = 78;
const EIGHTHS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

pub fn render(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let report = &stats.report;
    let (answer, advice) = answer(report);
    // A headline should never displace the last remaining table on a short screen.
    let sentence = sentence_part(area, if area.height >= 8 { &answer } else { "" });
    let gap = if area.height >= 30 { 2 } else { 1 };
    let sentence = if area.width >= MIN_WIDTH_FOR_TWO {
        let parts = [sentence, Part::new(6, 14, 2), Part::new(6, 9, 1)];
        let [sentence, weeks, tables] = stack(area, gap, parts);
        render_weeks(frame, stats, theme, weeks);
        let gap = if area.width >= 100 { 8 } else { 5 };
        render_tables(frame, report, theme, columns(tables, gap));
        sentence
    } else {
        let parts = [
            sentence,
            Part::new(4, 14, 2),
            Part::new(area.height.min(6), 7, 1),
            Part::new(6, 9, 3),
        ];
        let [sentence, weeks, tables, speeds] = stack(area, gap, parts);
        render_weeks(frame, stats, theme, weeks);
        let [in_a_row, times] = if tables.width >= 40 {
            columns(tables, 4)
        } else {
            [tables, Rect::default()]
        };
        render_tables(frame, report, theme, [in_a_row, times, speeds]);
        sentence
    };
    render_sentence(frame, theme, sentence, &answer, advice);
}

/// Whatever makes the largest difference
fn answer(report: &Report) -> (String, &'static str) {
    let later = report.in_a_row.iter().enumerate().skip(1);
    let best = later
        .filter_map(|(idx, wpm)| Some((idx, (*wpm)?)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    if let (Some(first), Some((idx, best))) = (report.in_a_row[0], best) {
        let difference = best.round() - first.round();
        if difference >= MIN_DIFFERENCE {
            let later = match idx {
                1 => "2nd one",
                2 => "3rd to 5th",
                3 => "6th to 10th",
                _ => "last ones",
            };
            return (
                format!("Your first test is {difference:.0} wpm slower than your {later}."),
                "A few tests to warm up pay off.",
            );
        }
    }
    let times = TIMES.iter().enumerate();
    let mut times: Vec<_> = times
        .filter_map(|(idx, (_, name))| Some((*name, report.time_of_day(idx)?)))
        .collect();
    times.sort_by(|a, b| b.1.total_cmp(&a.1));
    if let [(name, fastest), .., (slowest_name, slowest)] = times[..] {
        let difference = fastest.round() - slowest.round();
        if difference >= MIN_DIFFERENCE {
            return (
                format!("You are {difference:.0} wpm faster {name} than {slowest_name}."),
                "",
            );
        }
    }
    (String::new(), "")
}

fn render_tables(frame: &mut Frame, report: &Report, theme: &Theme, areas: [Rect; 3]) {
    let in_a_row = IN_A_ROW.into_iter().zip(report.in_a_row);
    let in_a_row = in_a_row.filter_map(|(name, wpm)| {
        let wpm = describe_wpm(wpm?);
        Some(Row::new(name, vec![wpm]))
    });
    let times = TIMES.iter().enumerate();
    let times = times.filter_map(|(idx, (name, _))| {
        let count = report.times_of_day[idx].count;
        let values = vec![
            count.to_string(),
            describe(report.time_of_day(idx), describe_wpm),
        ];
        (count > 0).then(|| Row::new(*name, values))
    });
    let speeds = report.speeds.iter().map(|speed| {
        let accuracy = speed.accuracy.get(1).unwrap_or_default();
        let values = vec![speed.accuracy.count.to_string(), format!("{accuracy:.1}%")];
        Row::new(describe_limits(speed), values)
    });
    let tables = [
        Table {
            title: "tests in a row",
            columns: &["test", "wpm"],
            rows: in_a_row.collect(),
            ..Table::default()
        },
        Table {
            title: "time of day",
            columns: &["time", "tests", "wpm"],
            rows: times.collect(),
            ..Table::default()
        },
        Table {
            title: "speed and accuracy",
            columns: &["wpm", "tests", "accuracy"],
            rows: speeds.collect(),
            note: if report.tests > TESTS_FOR_ACCURACY {
                format!("your last {TESTS_FOR_ACCURACY} tests")
            } else {
                String::new()
            },
            ..Table::default()
        },
    ];
    for (table, area) in tables.iter().zip(areas) {
        if area.height > 0 {
            table.render(frame, theme, area);
        }
    }
}

fn describe_limits(speed: &SpeedReport) -> String {
    match (speed.from, speed.to) {
        (None, None) => "any".to_string(),
        (None, Some(to)) => format!("below {to}"),
        (Some(from), None) => format!("{from} or more"),
        (Some(from), Some(to)) => format!("{from} to {}", to - 1),
    }
}

fn render_weeks(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    if area.height < 4 || area.width < LABEL_WIDTH + 10 {
        return;
    }
    let space = area.width - LABEL_WIDTH;
    let pitch = (space / (space / 2).min(MAX_WEEKS)).min(4);
    // As on the overview, this week ends at the right edge. Only adjacent bars need a gap.
    let count = ((space + 1) / pitch).min(MAX_WEEKS);
    let first = area.right() + 1 - count * pitch;
    let this_week = week_of(stats.today);
    let minutes = |week: Day| {
        let week = stats.report.weeks.get(&week);
        week.map_or(0.0, |week| week.seconds / 60.0)
    };
    let weeks = (0..count).map(|idx| {
        let week = this_week - Day::from(count - 1 - idx);
        (week, first + idx * pitch, minutes(week))
    });

    let time = |week| describe_time(minutes(week) * 60.0);
    let note = format!(
        "{} this week, {} last week",
        time(this_week),
        time(this_week - 1)
    );
    render_title(frame, theme, top(area, 1), "minutes each week", &note);
    let bars = Rect {
        height: area.height - 2,
        ..below(area, 1)
    };
    let highest = weeks
        .clone()
        .map(|(_, _, minutes)| minutes)
        .fold(1.0, f64::max);
    let highest = round_up(highest);
    let bottom = bars.bottom() - 1;
    let label = format!("{highest:.0}");
    let end = area.x + width(&label).max(LABEL_WIDTH - 2);
    put_right(frame, area.x, bars.y, end, &label, theme.sub());
    put_right(frame, area.x, bottom, end, "0", theme.sub());

    let faded = shade(theme.background(), theme.main(), 0.45);
    let mut last_month = None;
    let mut free = area.x;
    for (week, x, minutes) in weeks {
        let eighths = (minutes / highest * f64::from(bars.height * 8)).ceil() as usize;
        let color = if week == this_week {
            theme.main()
        } else {
            faded
        };
        for row in 0..bars.height {
            let height = eighths.saturating_sub(8 * usize::from(row)).min(8);
            if height > 0 {
                for x in x..x + pitch - 1 {
                    frame.put(x, bottom - row, EIGHTHS[height - 1], Ink::new(color));
                }
            }
        }
        let Some(last_day) = date_of((week * 7 + 6).min(stats.today)) else {
            continue;
        };
        let is_new = last_month.is_some_and(|month| month != last_day.month());
        last_month = Some(last_day.month());
        if is_new && x >= free && x + 3 <= area.right() {
            let month = month_of(last_day);
            put(frame, x, bars.bottom(), area.right(), &month, theme.sub());
            free = x + 5;
        }
    }
}

/// To a number that is easy to read
fn round_up(minutes: f64) -> f64 {
    let step = match minutes as u32 {
        0..20 => 5.0,
        20..100 => 10.0,
        100..500 => 50.0,
        _ => 100.0,
    };
    (minutes / step).ceil() * step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekly_minutes_fit_their_label_and_end_in_the_last_column() {
        let theme = Theme::fallback();
        let mut stats = Stats::default();
        let week = stats.report.weeks.entry(week_of(stats.today)).or_default();
        week.seconds = 1200.0 * 60.0;
        for width in [75, 76] {
            let mut screen = crate::tui::screen::Screen::new(width, 6);
            let area = screen.area();
            screen.draw(|frame| render_weeks(frame, &stats, &theme, area));
            let row: String = (0..width)
                .map(|x| screen.buffer()[(x, 1)].symbol())
                .collect();
            assert!(row.starts_with("1200 ") && row.ends_with('█'), "{row}");
        }
    }

    #[test]
    fn test_answer() {
        let mut report = Report::default();
        assert_eq!(answer(&report).0, "");
        for wpm in [80.0; 3] {
            report.times_of_day[0].add(wpm);
            report.times_of_day[3].add(wpm + 5.0);
        }
        assert_eq!(
            answer(&report).0,
            "You are 5 wpm faster at night than in the morning."
        );
        // this is easier to change
        report.in_a_row = [Some(80.0), Some(81.0), Some(84.0), None, None];
        assert_eq!(
            answer(&report).0,
            "Your first test is 4 wpm slower than your 3rd to 5th."
        );
    }

    #[test]
    fn test_descriptions() {
        let describe = |from, to| {
            let accuracy = Default::default();
            describe_limits(&SpeedReport { from, to, accuracy })
        };
        assert_eq!(describe(None, Some(80)), "below 80");
        assert_eq!(describe(Some(80), Some(85)), "80 to 84");
        assert_eq!(describe(Some(100), None), "100 or more");
        assert_eq!((round_up(1.0), round_up(21.0)), (5.0, 30.0));
        assert_eq!((round_up(15.0), round_up(1234.0)), (15.0, 1300.0));
    }
}
