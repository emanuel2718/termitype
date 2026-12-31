use crate::{
    app::{App, Record},
    config::Setting,
    race::{Opponent, ordinal},
    theme::Theme,
    tracker::Summary,
    tui::{
        components::{
            chart::{self, Mark},
            digits::{self, Size},
        },
        helpers::{put, put_right, width},
        motion::ease_out,
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

/// Space for three large digits
const NUMBERS_WIDTH: u16 = 25;

/// ResultsVariant::Graph
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect, reveal: f64) {
    let summary = app.tracker.summary();
    let reveal = ease_out(reveal);
    let mark = app
        .record
        .and_then(|record| record.previous)
        .map(|previous| Mark {
            wpm: f64::from(previous),
            label: "best",
        });

    let stats_height = if area.height >= 9 { 3 } else { 0 };
    let mut main = Rect {
        height: (area.height - stats_height).min(18),
        ..area
    };
    let is_wide = area.width >= 64 && main.height >= 9;
    let mut has_standings = false;
    let chart_area = if is_wide {
        has_standings = render_numbers(frame, app, theme, main, &summary, reveal);
        Rect {
            x: main.x + NUMBERS_WIDTH,
            width: main.width - NUMBERS_WIDTH,
            ..main
        }
    } else {
        let height = render_number_row(frame, app, theme, main, &summary, reveal) + 1;
        if main.height < height + chart::MIN_HEIGHT {
            main.height = height.min(main.height);
        }
        Rect {
            y: main.y + height,
            height: main.height.saturating_sub(height),
            ..main
        }
    };
    chart::render(frame, theme, chart_area, &summary, mark, reveal);

    if stats_height > 0 {
        let stats_area = Rect {
            y: main.bottom() + 1,
            height: 2,
            ..area
        };
        let race = describe_race(app, summary.wpm).filter(|_| !has_standings);
        let theme = theme.faded(1.0 - reveal);
        render_stats(frame, app, &theme, stats_area, &summary, race);
    }
}

/// The numbers that everybody looks at first, one above the other, and then how the race went.
/// Returns whether there was space for that.
fn render_numbers(
    frame: &mut Frame,
    app: &App,
    theme: &Theme,
    area: Rect,
    summary: &Summary,
    reveal: f64,
) -> bool {
    let end = area.x + NUMBERS_WIDTH;
    let size = if area.height >= 12 {
        Size::Large
    } else {
        Size::Small
    };
    let mut y = area.y;
    put(frame, area.x, y, end, "wpm", theme.sub());
    y += 1;
    render_wpm(frame, area.x, y, theme, summary, size, reveal);
    y += size.height();
    if size == Size::Large {
        render_record(frame, theme, area.x, y, end, app.record);
        y += 2;
    } else {
        y += 1;
    }
    put(frame, area.x, y, end, "acc", theme.sub());
    render_accuracy(frame, area.x, y + 1, theme, summary, reveal);
    y += 2 + Size::Small.height();
    let standings = Rect::new(
        area.x,
        y,
        NUMBERS_WIDTH - 6,
        area.bottom().saturating_sub(y),
    );
    render_standings(frame, app, &theme.faded(1.0 - reveal), standings, summary)
}

/// Everybody in the race from the first to the last place, or nobody if they do not fit
fn render_standings(
    frame: &mut Frame,
    app: &App,
    theme: &Theme,
    area: Rect,
    summary: &Summary,
) -> bool {
    let Some(race) = app.race.as_ref().filter(|race| race.has_track) else {
        return false;
    };
    let standings = race.standings(summary.wpm);
    if standings.len() > usize::from(area.height) {
        return false;
    }
    for (idx, (standing, y)) in standings.iter().zip(area.top()..area.bottom()).enumerate() {
        let style = if standing.is_you {
            Style::new().fg(theme.main()).bold()
        } else {
            Style::new().fg(theme.sub())
        };
        let place = (idx + 1).to_string();
        let x = put(frame, area.x, y, area.right(), &place, style) + 1;
        put(frame, x, y, area.right(), standing.name, style);
        put_right(frame, x, y, area.right(), &standing.wpm.to_string(), style);
    }
    true
}

/// How the race went, in a few words. None if there was none, or if it was against the best result
/// so far, which is what a result is compared to in any case.
pub fn describe_race(app: &App, wpm: f64) -> Option<String> {
    let race = app.race.as_ref()?;
    let standings = race.standings(wpm);
    let place = standings.iter().position(|standing| standing.is_you)?;
    match race.racers.as_slice() {
        _ if app.config.current_opponent() == Opponent::Best => None,
        [racer] if place == 0 => Some(format!("beat {}", racer.name)),
        [racer] => Some(format!("lost to {}", racer.name)),
        _ => Some(format!("{} of {}", ordinal(place + 1), standings.len())),
    }
}

/// The same side by side. Returns the height
fn render_number_row(
    frame: &mut Frame,
    app: &App,
    theme: &Theme,
    area: Rect,
    summary: &Summary,
    reveal: f64,
) -> u16 {
    let wpm_width = digits::width(count(summary.wpm, 1.0), Size::Small);
    let x = area.x + wpm_width.max(3) + 4;
    put(frame, area.x, area.y, area.right(), "wpm", theme.sub());
    render_wpm(
        frame,
        area.x,
        area.y + 1,
        theme,
        summary,
        Size::Small,
        reveal,
    );
    put(frame, x, area.y, area.right(), "acc", theme.sub());
    render_accuracy(frame, x, area.y + 1, theme, summary, reveal);
    let after_accuracy = x + digits::width(100, Size::Small) + 6;
    if after_accuracy + 16 <= area.right() {
        let y = area.y + Size::Small.height();
        render_record(frame, theme, after_accuracy, y, area.right(), app.record);
    }
    1 + Size::Small.height()
}

fn count(value: f64, reveal: f64) -> u32 {
    // Rounds, as it is never negative. The compiler crashes with `round` here, in optimized builds
    // for Windows.
    (value * reveal + 0.5) as u32
}

pub fn render_wpm(
    frame: &mut Frame,
    x: u16,
    y: u16,
    theme: &Theme,
    summary: &Summary,
    size: Size,
    reveal: f64,
) {
    digits::render(frame, x, y, count(summary.wpm, reveal), size, theme.main());
}

fn render_accuracy(
    frame: &mut Frame,
    x: u16,
    y: u16,
    theme: &Theme,
    summary: &Summary,
    reveal: f64,
) {
    // never round up to 100%, that has to be earned
    let accuracy = (summary.accuracy * 100.0 * reveal).floor() as u32;
    let x = digits::render(frame, x, y, accuracy, Size::Small, theme.main());
    put(frame, x + 1, y + 2, x + 2, "%", theme.main());
}

fn render_record(
    frame: &mut Frame,
    theme: &Theme,
    x: u16,
    y: u16,
    end: u16,
    record: Option<Record>,
) {
    if let Some((text, style)) = describe_record(theme, record) {
        put(frame, x, y, end, &text, style);
    }
}

/// How the result compares to the best one so far
pub fn describe_record(theme: &Theme, record: Option<Record>) -> Option<(String, Style)> {
    let record = record?;
    let calm = Style::new().fg(theme.sub());
    Some(match record.previous {
        Some(previous) if record.is_beaten() => {
            let style = Style::new().fg(theme.success()).bold();
            (format!("▲ {} new best", record.wpm - previous), style)
        }
        Some(previous) => (format!("best {previous}"), calm),
        None => ("first result".to_string(), calm),
    })
}

/// The settings of the test and what else there is to know, as far as there is space for it
fn render_stats(
    frame: &mut Frame,
    app: &App,
    theme: &Theme,
    area: Rect,
    summary: &Summary,
    race: Option<String>,
) {
    let chars = &summary.chars;
    let mut stats = vec![
        ("test", describe_test(app)),
        ("raw", format!("{:.0}", summary.raw_wpm)),
        (
            "characters",
            format!(
                "{}/{}/{}/{}",
                chars.correct, chars.incorrect, chars.extra, chars.missed
            ),
        ),
        ("consistency", format!("{:.0}%", summary.consistency)),
        (
            "time",
            format!("{:.0}s", summary.elapsed_time.as_secs_f64()),
        ),
    ];
    if let Some(race) = race {
        stats.insert(1, ("race", race));
    }
    if let Some(source) = app.quote_source() {
        stats.push(("from", source.to_string()));
    }
    let widths: Vec<u16> = stats
        .iter()
        .map(|(label, value)| width(label).max(width(value)))
        .collect();

    let mut visible = stats.len();
    let total = |visible: usize| widths[..visible].iter().sum::<u16>();
    while visible > 1 && total(visible) + 3 * (visible as u16 - 1) > area.width {
        visible -= 1;
    }
    let gaps = area.width.saturating_sub(total(visible));
    let gap = gaps / (visible as u16 - 1).max(1);

    let mut x = area.x;
    for ((label, value), width) in stats.iter().zip(&widths).take(visible) {
        put(frame, x, area.y, area.right(), label, theme.sub());
        put(frame, x, area.y + 1, area.right(), value, theme.fg());
        x += width + gap;
    }
}

/// Such as "time 30 english, numbers"
pub fn describe_test(app: &App) -> String {
    if app.is_practice() {
        return "missed words".to_string();
    }
    let mode = app.config.current_mode();
    let mut text = format!(
        "{} {}",
        mode.kind().describe(mode.value()),
        app.config.test_language().to_lowercase()
    );
    for (setting, label) in [
        (Setting::Punctuation, ", punctuation"),
        (Setting::Numbers, ", numbers"),
        (Setting::Symbols, ", symbols"),
    ] {
        if app.config.adds(setting) {
            text.push_str(label);
        }
    }
    text
}
