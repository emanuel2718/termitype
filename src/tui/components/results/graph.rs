use crate::{
    app::{App, Record},
    config::Setting,
    theme::Theme,
    tracker::Summary,
    tui::{
        components::{
            chart::{self, Mark},
            digits::{self, Size},
        },
        helpers::{put, width},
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
    let main = Rect {
        height: (area.height - stats_height).min(17),
        ..area
    };
    let is_wide = area.width >= 64 && main.height >= 9;
    let chart_area = if is_wide {
        render_numbers(frame, app, theme, main, &summary, reveal);
        Rect {
            x: main.x + NUMBERS_WIDTH,
            width: main.width - NUMBERS_WIDTH,
            ..main
        }
    } else {
        let height = render_number_row(frame, app, theme, main, &summary, reveal) + 1;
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
        render_stats(frame, app, &theme.faded(1.0 - reveal), stats_area, &summary);
    }
}

/// The numbers that everybody looks at first, one above the other
fn render_numbers(
    frame: &mut Frame,
    app: &App,
    theme: &Theme,
    area: Rect,
    summary: &Summary,
    reveal: f64,
) {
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
    (value * reveal).round() as u32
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

/// How the result compares to the best one so far
pub fn render_record(
    frame: &mut Frame,
    theme: &Theme,
    x: u16,
    y: u16,
    end: u16,
    record: Option<Record>,
) {
    let Some(record) = record else {
        return;
    };
    match record.previous {
        Some(previous) if record.is_beaten() => {
            let style = Style::new().fg(theme.success()).bold();
            let text = format!("▲ {} new best", record.wpm - previous);
            put(frame, x, y, end, &text, style);
        }
        Some(previous) => {
            put(frame, x, y, end, &format!("best {previous}"), theme.sub());
        }
        None => {
            put(frame, x, y, end, "first result", theme.sub());
        }
    }
}

/// The settings of the test and what else there is to know, as far as there is space for it
fn render_stats(frame: &mut Frame, app: &App, theme: &Theme, area: Rect, summary: &Summary) {
    let chars = &summary.chars;
    let stats = [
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
    let widths = stats
        .each_ref()
        .map(|(label, value)| width(label).max(width(value)));

    let mut visible = stats.len();
    let total = |visible: usize| widths[..visible].iter().sum::<u16>();
    while visible > 1 && total(visible) + 3 * (visible as u16 - 1) > area.width {
        visible -= 1;
    }
    let gaps = area.width.saturating_sub(total(visible));
    let gap = gaps / (visible as u16 - 1).max(1);

    let mut x = area.x;
    for ((label, value), width) in stats.iter().zip(widths).take(visible) {
        put(frame, x, area.y, area.right(), label, theme.sub());
        put(frame, x, area.y + 1, area.right(), value, theme.fg());
        x += width + gap;
    }
}

/// Such as "time 30 english, numbers"
pub fn describe_test(app: &App) -> String {
    let mode = app.config.current_mode();
    let mut text = format!(
        "{} {} {}",
        mode.kind().to_display(),
        mode.value(),
        app.config.current_language()
    )
    .to_lowercase();
    for (setting, label) in [
        (Setting::Punctuation, ", punctuation"),
        (Setting::Numbers, ", numbers"),
        (Setting::Symbols, ", symbols"),
    ] {
        if app.config.is_enabled(setting) {
            text.push_str(label);
        }
    }
    text
}
