//! The results as `neofetch` would show them: a picture, and next to it what there is to know about
//! the computer and the test, in the colors of the picture.
//!
//! The text and the middle of the picture have a fixed place, so that nothing but the picture and the
//! colors change when another one is picked. If there is not enough space then the least important
//! lines go first, and then the picture.

use super::graph::{describe_race, describe_test, render_record};
use crate::{
    app::App,
    ascii,
    common::art::{ArtColor, Shade},
    config::Setting,
    constants::APP_NAME,
    system,
    theme::Theme,
    tracker::whole_wpm,
    tui::{
        helpers::{put, put_art, put_shortened, width},
        layout::centered_rect,
        screen::Frame,
    },
};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
};
use std::time::Duration;

/// Space between the picture and the text
const GAP: u16 = 4;
/// Enough for almost everything. A line that is longer is cut off if there is a picture next to it
const MAX_INFO_WIDTH: u16 = 32;
/// The largest pictures are this wide
const MAX_ART_WIDTH: u16 = 46;
/// Below that there is nothing to recognize
const MIN_ART_WIDTH: u16 = 18;
const MIN_ART_HEIGHT: u16 = 6;
/// The name with the line below it, and the colors with an empty line above them
const HEADER: u16 = 2;
const PALETTE: u16 = 2;
/// Eight colors with three columns each
const PALETTE_WIDTH: u16 = 24;
/// How many lines have to be left when a picture is above the text, and not next to it
const MIN_STACKED_LINES: u16 = 8;

pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect) {
    // the others line up with the text of the test, but this one is a picture of its own
    let screen = frame.area();
    let margin = if screen.width >= 60 { 2 } else { 1 };
    let area = Rect {
        x: screen.x + margin,
        width: screen.width.saturating_sub(2 * margin),
        ..area
    };
    let picture = ascii::Artwork::for_test(&app.config.current_ascii_art(), app, false);
    let fitting = |width, height| picture.as_ref()?.fit(width, height, theme);
    let accent = picture
        .as_ref()
        .map_or(Shade::new(ArtColor::Main), ascii::Artwork::accent);
    let mut lines = fitting_lines(describe(app, theme), area.height);

    // it is the same for every picture, so the text stays where it is
    let text_width = info_width(app, &lines, area.height).min(MAX_INFO_WIDTH);
    let art_width = area
        .width
        .saturating_sub(GAP + text_width)
        .min(MAX_ART_WIDTH)
        .min(area.height * 2 + 8);
    if art_width >= MIN_ART_WIDTH
        && let Some(art) = fitting(art_width, area.height)
    {
        // Center the picture in the space left by the text in one step. Centering
        // it inside the already centered pair can lose a column to rounding twice.
        let (width, height) = art.size();
        let bounds = centered_rect(width + GAP + text_width, height, screen);
        let art_area = Rect {
            width,
            ..bounds.clamp(area)
        };
        put_art(frame, art_area, &art, theme);
        let both = centered_rect(art_width + GAP + text_width, area.height, area);
        let info_area = Rect {
            x: both.right() - text_width,
            width: text_width,
            ..both
        };
        render_info(frame, app, theme, info_area, accent, lines);
        return;
    }

    let art_height = area
        .height
        .saturating_sub(HEADER + MIN_STACKED_LINES + PALETTE + 1);
    let art_area = Rect {
        height: art_height.min(area.width / 2),
        ..area
    };
    let mut info_area = area;
    if art_width < MIN_ART_WIDTH
        && art_height >= MIN_ART_HEIGHT
        && let Some(art) = fitting(art_area.width, art_area.height)
    {
        let (width, height) = art.size();
        let bounds = centered_rect(width, height, art_area);
        put_art(frame, bounds, &art, theme);
        info_area.y = art_area.bottom() + 1;
        info_area.height = area.bottom() - info_area.y;
    } else if let Some(value) = picture.as_ref().and_then(ascii::Artwork::compact_tier)
        && let Some(wpm) = lines.iter().position(|line| line.rank == 0)
    {
        lines.insert(
            wpm + 1,
            Line {
                label: "Tier",
                value,
                rank: 1,
            },
        );
    }
    // with nothing next to it, it is the text that has to be in the middle
    let lines = fitting_lines(lines, info_area.height);
    let info_area = centered_rect(
        info_width(app, &lines, info_area.height),
        info_area.height,
        info_area,
    );
    render_info(frame, app, theme, info_area, accent, lines);
}

struct Line {
    label: &'static str,
    value: String,
    /// The ones with the highest number are the first to go
    rank: u8,
}

/// The colors are worth more than the details, but not more than the results
const fn has_palette(height: u16) -> bool {
    height >= HEADER + 6 + PALETTE
}

/// The most important lines, as many as there is space for
fn fitting_lines(mut lines: Vec<Line>, height: u16) -> Vec<Line> {
    let palette = if has_palette(height) { PALETTE } else { 0 };
    let space = usize::from(height.saturating_sub(HEADER + palette));
    while lines.len() > space {
        let last = (0..lines.len()).max_by_key(|idx| lines[*idx].rank);
        lines.remove(last.unwrap_or_default());
    }
    lines
}

fn host(app: &App) -> &'static str {
    if app.config.should_hide_hostname() {
        APP_NAME
    } else {
        &system::facts().host
    }
}

/// How wide the text is, with everything that belongs to it
fn info_width(app: &App, lines: &[Line], height: u16) -> u16 {
    let palette = if has_palette(height) {
        PALETTE_WIDTH
    } else {
        0
    };
    let title = width(&system::facts().user) + 1 + width(host(app));
    // A record arrives after the first frame. Only the permanent text can
    // decide whether the picture fits and where the two columns start.
    let line_width = |line: &Line| width(line.label) + 2 + width(&line.value);
    lines
        .iter()
        .map(line_width)
        .fold(title.max(palette), u16::max)
}

fn render_info(
    frame: &mut Frame,
    app: &App,
    theme: &Theme,
    area: Rect,
    accent: Shade,
    lines: Vec<Line>,
) {
    let lines = fitting_lines(lines, area.height);
    let has_palette = has_palette(area.height);
    let height = lines.len() as u16 + HEADER + if has_palette { PALETTE } else { 0 };
    let has_bright_colors = has_palette && height < area.height;
    let height = height + u16::from(has_bright_colors);
    let area = centered_rect(area.width, height, frame.area()).clamp(area);

    // the same colors at about the same height as in the picture
    let last = f64::from(area.height.max(2) - 1);
    let color_at =
        |y: u16| -> Color { theme.art_color(accent, f64::from(y.saturating_sub(area.y)) / last) };
    let (left, end) = (area.x, area.right());
    let mut y = area.y;

    let facts = system::facts();
    let host = host(app);
    let bold = |y| Style::new().fg(color_at(y)).bold();
    let x = put(frame, left, y, end, &facts.user, bold(y));
    let x = put(frame, x, y, end, "@", theme.fg());
    put_shortened(frame, x, y, end, host, bold(y));
    y += 1;
    let title_width = (width(&facts.user) + 1 + width(host)).min(area.width);
    let rule = "─".repeat(usize::from(title_width));
    put(frame, left, y, end, &rule, theme.sub());
    y += 1;

    for line in &lines {
        let x = put(frame, left, y, end, line.label, bold(y));
        let x = put(frame, x, y, end, ": ", theme.sub());
        // this is what everybody looks for
        let style = if line.rank == 0 {
            bold(y)
        } else {
            Style::new().fg(theme.fg())
        };
        let x = put_shortened(frame, x, y, end, &line.value, style);
        if line.rank == 0 {
            render_record(frame, theme, x + 2, y, end, app.record);
        }
        y += 1;
    }

    if has_palette {
        y += 1;
        for first in [0, 8].into_iter().take(1 + usize::from(has_bright_colors)) {
            (first..first + 8).fold(left, |x, idx| {
                put(frame, x, y, end, "███", theme.palette(idx))
            });
            y += 1;
        }
    }
}

/// Everything that is known, in the order in which it is shown
fn describe(app: &App, theme: &Theme) -> Vec<Line> {
    let summary = app.tracker.summary();
    let facts = system::facts();
    let mut lines = Vec::with_capacity(18);
    let mut add = |rank, label, value: Option<String>| {
        if let Some(value) = value {
            lines.push(Line { label, value, rank });
        }
    };

    let memory = facts.memory.map(|all| match system::used_memory() {
        Some(used) => format!("{:.1} / {} GiB", gibibytes(used), gibibytes(all).round()),
        None => format!("{} GiB", gibibytes(all).round()),
    });
    add(5, "OS", facts.os.clone());
    add(14, "Kernel", facts.kernel.clone());
    add(11, "Uptime", system::uptime().map(describe_uptime));
    add(9, "Shell", facts.shell.clone());
    add(8, "Terminal", facts.terminal.clone());
    add(10, "CPU", facts.cpu.clone());
    add(13, "Memory", memory);
    add(12, "Theme", Some(theme.id().to_string()));

    let accuracy = format!("{:.0}%", (summary.accuracy * 100.0).floor());
    let keys = match summary.total_errors {
        0 => format!("{}, all correct", summary.keystrokes()),
        errors => format!("{}, {errors} wrong", summary.keystrokes()),
    };
    // nothing for a test that was over too soon
    let speeds = &summary.snapshots;
    let range = (!speeds.is_empty()).then(|| {
        let slowest = speeds.min().min(summary.wpm);
        let fastest = speeds.max().max(summary.wpm);
        format!("{}–{}", whole_wpm(slowest), whole_wpm(fastest))
    });
    let time = format!("{:.1}s", summary.elapsed_time.as_secs_f64());
    add(2, "Test", Some(describe_test(app)));
    let source = app.quote_source().map(String::from);
    add(16, "From", source);
    add(0, "WPM", Some(whole_wpm(summary.wpm).to_string()));
    add(3, "Raw WPM", Some(whole_wpm(summary.raw_wpm).to_string()));
    add(6, "WPM Range", range);
    add(1, "Accuracy", Some(accuracy));
    if app.config.is_enabled(Setting::ShowBadges) {
        let pins = app.visible_pins();
        if !pins.is_empty() {
            add(
                3,
                "Badges",
                Some(
                    pins.iter()
                        .map(|b| b.name())
                        .collect::<Vec<_>>()
                        .join(" · "),
                ),
            );
        }
    }
    let consistency = format!("{:.0}%", summary.consistency);
    add(4, "Consistency", Some(consistency));
    add(7, "Keystrokes", Some(keys));
    add(15, "Time", Some(time));
    add(4, "Race", describe_race(app, summary.wpm));
    lines
}

fn gibibytes(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 30)
}

fn describe_uptime(uptime: Duration) -> String {
    let minutes = uptime.as_secs() / 60;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    let count = |count, unit| match count {
        1 => format!("1 {unit}"),
        count => format!("{count} {unit}s"),
    };
    match (days, hours) {
        (0, 0) => count(minutes, "min"),
        (0, _) => format!("{}, {}", count(hours, "hour"), count(minutes, "min")),
        _ => format!("{}, {}", count(days, "day"), count(hours, "hour")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_describe_uptime() {
        let describe = |minutes: u64| describe_uptime(Duration::from_secs(minutes * 60));
        assert_eq!(describe(0), "0 mins");
        assert_eq!(describe(61), "1 hour, 1 min");
        assert_eq!(describe(5 * 60 + 12), "5 hours, 12 mins");
        assert_eq!(describe(3 * 1440 + 60), "3 days, 1 hour");
    }
}
