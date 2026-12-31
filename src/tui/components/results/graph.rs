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
        helpers::{put, put_right, put_shortened, width},
        layout::centered_rect,
        motion::ease_out,
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

/// Space for three large digits
const NUMBERS_WIDTH: u16 = 25;
/// Labels above two numbers, when they fit better side by side
const ROW_HEIGHT: u16 = 1 + Size::Small.height();

/// ResultsVariant::Graph
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect, reveal: f64) {
    let summary = app.tracker.summary();
    let reveal = ease_out(reveal);
    // Use the best we already know while saving, so a high mark doesn't
    // rescale the chart on the second frame. The saved record takes precedence.
    let previous = match app.record {
        Some(record) => record.previous,
        None if app.is_saving_result() => app.best_wpm(),
        None => None,
    };
    let mark = previous.map(|previous| Mark {
        wpm: f64::from(previous),
        label: "best",
    });

    let stats_height = if area.height >= ROW_HEIGHT + 4 { 3 } else { 0 };
    let mut height = (area.height - stats_height).min(18);
    let is_wide = area.width >= 64 && height >= 9;
    if !is_wide && height < ROW_HEIGHT + 1 + chart::MIN_HEIGHT {
        height = ROW_HEIGHT + 1;
    }
    // The shortest windows only show the numbers. Center those without counting
    // the empty row where a record might appear.
    let content = if stats_height == 0 {
        ROW_HEIGHT
    } else {
        height + stats_height
    };
    let area = centered_rect(area.width, content, frame.area()).clamp(area);
    let main = Rect { height, ..area };
    let mut has_standings = false;
    let chart_area = if is_wide {
        has_standings = render_numbers(frame, app, theme, main, &summary, reveal);
        Rect {
            x: main.x + NUMBERS_WIDTH,
            width: main.width - NUMBERS_WIDTH,
            ..main
        }
    } else {
        render_number_row(frame, app, theme, main, &summary, reveal);
        let height = ROW_HEIGHT + 1;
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
    let size = if area.height >= 12 && count(summary.wpm, 1.0) < 1000 {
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

/// The same side by side, with room for the record when it fits
fn render_number_row(
    frame: &mut Frame,
    app: &App,
    theme: &Theme,
    area: Rect,
    summary: &Summary,
    reveal: f64,
) {
    let wpm = count(summary.wpm, 1.0);
    let acc_width = digits::width((summary.accuracy * 100.0).floor() as u32, Size::Small) + 2;
    let mut wpm_width = digits::width(wpm, Size::Small);
    let plain = wpm_width + acc_width >= area.width;
    if plain {
        wpm_width = width(&wpm.to_string()).max(3);
    }
    let gap = (area.width - wpm_width - acc_width).min(4);
    let numbers = wpm_width + gap + acc_width;
    let left = centered_rect(numbers, area.height, frame.area())
        .clamp(area)
        .x;
    let bottom = area.y + ROW_HEIGHT - 1;
    put(frame, left, area.y, area.right(), "wpm", theme.sub());
    if plain {
        let text = count(summary.wpm, reveal).to_string();
        put(frame, left, bottom, area.right(), &text, theme.main());
    } else {
        render_wpm(frame, left, area.y + 1, theme, summary, Size::Small, reveal);
    }
    let x = left + wpm_width + gap;
    put(frame, x, area.y, area.right(), "acc", theme.sub());
    render_accuracy(frame, x, area.y + 1, theme, summary, reveal);
    // The record arrives after the first frame. Give it the row below the numbers
    // when it would otherwise push them out of the center.
    if let Some((text, style)) = describe_record(theme, app.record) {
        let after = left + numbers + 4;
        if after + width(&text) <= area.right() {
            put(frame, after, bottom, area.right(), &text, style);
        } else {
            let row = centered_rect(width(&text), 1, frame.area()).clamp(area);
            put(frame, row.x, bottom + 1, row.right(), &text, style);
        }
    }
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

pub(super) fn render_record(
    frame: &mut Frame,
    theme: &Theme,
    x: u16,
    y: u16,
    end: u16,
    record: Option<Record>,
) {
    if let Some(record) = record {
        let room = end.saturating_sub(x);
        let (text, style) = record_label(theme, record, room);
        if width(&text) <= room {
            put(frame, x, y, end, &text, style);
        }
    }
}

/// How the result compares to the best one so far
pub fn describe_record(theme: &Theme, record: Option<Record>) -> Option<(String, Style)> {
    record.map(|record| record_label(theme, record, u16::MAX))
}

fn record_label(theme: &Theme, record: Record, room: u16) -> (String, Style) {
    let calm = Style::new().fg(theme.sub());
    match record.previous {
        Some(previous) if record.is_beaten() => {
            let style = Style::new().fg(theme.success()).bold();
            let mut gain = format!("▲ {}", record.wpm - previous);
            if width(&gain) + width(" new best") <= room {
                gain.push_str(" new best");
            }
            (gain, style)
        }
        Some(previous) => {
            let best = format!("best {previous}");
            let text = if width(&best) <= room {
                best
            } else {
                format!("pb {previous}")
            };
            (text, calm)
        }
        None if room < width("first result") => ("first".to_string(), calm),
        None => ("first result".to_string(), calm),
    }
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
    // Share the remainder across the gaps so the last column reaches the right edge.
    let slack = area.width.saturating_sub(total(visible));
    let gaps = (visible as u16 - 1).max(1);
    let mut used = 0;
    for (idx, ((label, value), width)) in stats.iter().zip(&widths).take(visible).enumerate() {
        let x = area.x + used + slack * idx as u16 / gaps;
        put(frame, x, area.y, area.right(), label, theme.sub());
        put_shortened(frame, x, area.y + 1, area.right(), value, theme.fg());
        used += width;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, tui::screen::Screen};

    #[test]
    fn stats_use_both_edges_even_when_the_gaps_are_uneven() {
        let app = App::new(&Config::default());
        let theme = Theme::fallback();
        let summary = Summary::default();
        for width in 70..=80 {
            let mut screen = Screen::new(width + 6, 4);
            let area = Rect::new(3, 1, width, 2);
            screen.draw(|frame| render_stats(frame, &app, &theme, area, &summary, None));
            let labels: String = (area.x..area.right())
                .map(|x| screen.buffer()[(x, area.y)].symbol())
                .collect();
            assert!(
                labels.starts_with("test") && labels.ends_with("time"),
                "{labels}"
            );
        }
    }

    #[test]
    fn compact_numbers_fit_and_are_centered() {
        let mut app = App::new(&Config::default());
        let theme = Theme::fallback();
        let mut screen = Screen::new(35, 8);
        for wpm in [9.0, 72.0, 116.0, 1200.0, 12345.0] {
            let summary = Summary {
                wpm,
                accuracy: 1.0,
                ..Summary::default()
            };
            let area = Rect::new(2, 2, 31, ROW_HEIGHT);
            app.record = None;
            screen.draw(|frame| render_number_row(frame, &app, &theme, area, &summary, 1.0));
            let at = |text: &str, y| {
                (0..35)
                    .find(|&x| screen.buffer()[(x, y)].symbol() == text)
                    .unwrap()
            };
            let left = at("w", area.y);
            let right = 34 - at("%", area.bottom() - 1);
            assert!(
                left >= 2 && right >= 2 && left.abs_diff(right) <= 1,
                "{wpm}"
            );
            let before = screen.buffer().clone();
            app.record = Some(Record {
                wpm: wpm as u16,
                previous: Some(72),
            });
            screen.draw(|frame| render_number_row(frame, &app, &theme, area, &summary, 1.0));
            for pos in area.positions() {
                assert_eq!(screen.buffer()[pos], before[pos], "{wpm}");
            }
        }
    }
}
