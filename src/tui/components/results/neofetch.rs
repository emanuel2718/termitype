//! The results as `neofetch` would show them: a picture, and next to it what there is to know.
//!
//! The right edge of the picture and the text have a fixed place, so that nothing but the picture
//! changes when another one is picked.

use crate::{
    app::App,
    ascii,
    constants::{APP_NAME, APP_VERSION},
    theme::Theme,
    tui::{
        helpers::{put, put_shortened, width},
        layout::centered_rect,
        motion::ease_out,
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};
use std::{process::Command, sync::OnceLock};

/// Space between the picture and the text
const GAP: u16 = 4;
/// Most pictures are smaller than this and are in the middle of it. Others reach further to the left
const ART_WIDTH: u16 = 40;

/// It takes a process to find out, so that is done once and not for every frame
fn hostname() -> &'static str {
    static HOSTNAME: OnceLock<String> = OnceLock::new();
    HOSTNAME.get_or_init(|| {
        let mut command = Command::new("hostname");
        if !cfg!(target_os = "windows") {
            command.arg("-s");
        }
        command
            .output()
            .ok()
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(|name| name.trim().to_string())
            .unwrap_or_else(|| "localhost".to_string())
    })
}

fn username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "user".to_string())
}

pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect, reveal: f64) {
    let theme = &theme.faded(1.0 - ease_out(reveal));
    let username = username();
    let hostname = if app.config.should_hide_hostname() {
        APP_NAME
    } else {
        hostname()
    };
    let title_width = width(&username) + 1 + width(hostname);
    let info = describe(app, theme);

    let info_width = info
        .iter()
        .map(|(label, value)| width(label) + 2 + width(value))
        .fold(title_width, u16::max)
        .min(area.width);
    // title, line, text, an empty line and the colors
    let info_height = info.len() as u16 + 4;
    let art = ascii::get_ascii(&app.config.current_ascii_art()).unwrap_or_default();
    let art = art.trim_end_matches(['\n', '\r']);
    let art_width = art.lines().map(width).max().unwrap_or(0);
    let art_height = art.lines().count() as u16;

    let mut info_area = centered_rect(info_width, info_height, area);
    let both = centered_rect(ART_WIDTH + GAP + info_width, area.height, area);
    let art_end = (both.right() - info_width).saturating_sub(GAP);
    let margin = ART_WIDTH.saturating_sub(art_width) / 2;
    // there may be a little space left next to the column of everything else
    if let Some(x) = art_end.checked_sub(margin + art_width)
        && x > 0
    {
        info_area.x = both.right() - info_width;
        let art_area = Rect {
            x,
            width: art_width,
            ..centered_rect(art_width, art_height, area)
        };
        for (line, y) in art.lines().zip(art_area.top()..art_area.bottom()) {
            put(frame, x, y, art_area.right(), line, theme.main());
        }
    }

    let (left, end) = (info_area.x, info_area.right());
    let mut rows = info_area.top()..info_area.bottom();
    let bold = Style::new().fg(theme.main()).bold();
    if let Some(y) = rows.next() {
        let x = put(frame, left, y, end, &username, bold);
        let x = put(frame, x, y, end, "@", theme.fg());
        put(frame, x, y, end, hostname, bold);
    }
    if let Some(y) = rows.next() {
        let line = "─".repeat(usize::from(title_width));
        put(frame, left, y, end, &line, theme.sub());
    }
    for ((label, value), y) in info.iter().zip(&mut rows) {
        let x = put(frame, left, y, end, label, theme.main());
        let x = put(frame, x, y, end, ": ", theme.main());
        put_shortened(frame, x, y, end, value, theme.fg());
    }
    rows.next();
    if let Some(y) = rows.next() {
        // the first one is black, which would look like a gap on most backgrounds
        (1..8).fold(left, |x, idx| {
            put(frame, x, y, end, "██", theme.palette(idx))
        });
    }
}

fn describe(app: &App, theme: &Theme) -> Vec<(&'static str, String)> {
    let summary = app.tracker.summary();
    let mode = app.config.current_mode();
    let mode = if mode.is_time_mode() {
        format!("Time ({}s)", mode.value())
    } else {
        format!("Words ({})", mode.value())
    };
    let (slowest, fastest) = if summary.snapshots.is_empty() {
        (summary.wpm, summary.wpm)
    } else {
        (summary.snapshots.min(), summary.snapshots.max())
    };
    let mut info = vec![
        ("OS", format!("{APP_NAME} {APP_VERSION}")),
        ("Theme", theme.id().to_string()),
        ("Mode", mode),
        ("Lang", app.config.current_language()),
        ("WPM", format!("{:.0}", summary.wpm)),
        ("Raw WPM", format!("{:.0}", summary.raw_wpm())),
        (
            "WPM Range",
            format!(
                "{:.0}–{:.0}",
                slowest.min(summary.wpm),
                fastest.max(summary.wpm)
            ),
        ),
        (
            "Accuracy",
            format!("{:.0}%", (summary.accuracy * 100.0).floor()),
        ),
        ("Consistency", format!("{:.0}%", summary.consistency)),
        (
            "Keystrokes",
            format!("{} ({})", summary.correct_chars, summary.keystrokes()),
        ),
        ("Errors", summary.total_errors.to_string()),
        (
            "Duration",
            format!("{:.1}s", summary.elapsed_time.as_secs_f64()),
        ),
    ];
    if let Some(race) = super::graph::describe_race(app, summary.wpm) {
        info.push(("Race", race));
    }
    info
}
