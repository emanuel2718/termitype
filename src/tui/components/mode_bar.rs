use crate::{
    config::{Config, Mode, Setting},
    theme::Theme,
    tui::{
        helpers::{draw_box, put, width},
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

const GAP: u16 = 2;
/// Space at both ends
const PADDING: u16 = 2;

/// A word to choose, or None for a line between two groups of them
type Entry = Option<(String, bool)>;

/// The settings of the test. What does not fit is left out, so that this always is a single line
pub fn render(frame: &mut Frame, config: &Config, theme: &Theme, area: Rect) {
    let mode = config.current_mode();
    let modes = [
        Some(("time".to_string(), mode.is_time_mode())),
        Some(("words".to_string(), mode.is_words_mode())),
        None,
    ];
    let extras = [
        ("punctuation", Setting::Punctuation),
        ("numbers", Setting::Numbers),
        ("symbols", Setting::Symbols),
    ]
    .map(|(label, setting)| Some((label.to_string(), config.is_enabled(setting))));

    let mut entries: Vec<Entry> = Vec::from(modes);
    entries.extend(values(mode).map(|value| Some((value.to_string(), value == mode.value()))));
    let with_extras: Vec<Entry> = extras
        .into_iter()
        .chain([None])
        .chain(entries.clone())
        .collect();
    if bar_width(&with_extras) <= area.width {
        entries = with_extras;
    }

    // the lines between the groups are in the middle of the space that is left over
    let slack = area.width.saturating_sub(bar_width(&entries));
    let lines = entries.iter().filter(|entry| entry.is_none()).count() as u16;
    let mut sides =
        (0..2 * lines).map(|side| slack * (side + 1) / (2 * lines) - slack * side / (2 * lines));
    let has_box = area.height == 3;
    if has_box {
        draw_box(frame, area, theme);
    }
    let y = area.y + area.height / 2;
    let mut x = area.x + PADDING;
    for entry in entries {
        if entry.is_none() {
            x += sides.next().unwrap_or(0);
        }
        let is_line = entry.is_none();
        x = match entry {
            Some((label, true)) => {
                let style = Style::new().fg(theme.main()).bold();
                put(frame, x, y, area.right(), &label, style)
            }
            Some((label, false)) => put(frame, x, y, area.right(), &label, theme.sub()),
            None => {
                let color = if has_box { theme.sub() } else { theme.faint() };
                put(frame, x, y, area.right(), "│", color)
            }
        } + GAP;
        if is_line {
            x += sides.next().unwrap_or(0);
        }
    }
}

/// The usual values of a mode, and the current one if it is not one of them
pub fn values(mode: Mode) -> impl Iterator<Item = usize> {
    let presets = match mode {
        Mode::Time(_) => [15, 30, 60, 120],
        Mode::Words(_) => [10, 25, 50, 100],
    };
    let custom = Some(mode.value()).filter(|value| !presets.contains(value));
    presets.into_iter().chain(custom)
}

fn bar_width(entries: &[Entry]) -> u16 {
    let labels: u16 = entries
        .iter()
        .map(|entry| entry.as_ref().map_or(1, |(label, _)| width(label)) + GAP)
        .sum();
    labels - GAP + 2 * PADDING
}
