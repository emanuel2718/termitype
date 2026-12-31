use crate::{
    common::color::mix,
    config::{Config, Mode, ModeKind, Setting},
    quotes::QuoteLength,
    theme::Theme,
    tui::{
        helpers::{draw_box, put, width},
        screen::Frame,
    },
};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
};

const GAP: u16 = 2;
/// Space at both ends
const PADDING: u16 = 2;
/// A line between two groups, with a space on both sides
const LINE_WIDTH: u16 = 3;

/// A word to choose, and whether it is the one in use
type Entry = (String, bool);

/// Where each group of words starts, and the lines between them. Only the kind of the lengths depends
/// on the test, so nothing else may move when that changes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Places {
    /// None if there is not enough space
    extras: Option<u16>,
    first_line: u16,
    modes: u16,
    second_line: u16,
    lengths: u16,
}

impl Places {
    /// All of them are counted from the start of the bar
    fn new(bar: u16, extras: u16, modes: u16, lengths: u16, longest_lengths: u16) -> Self {
        let modes_at = PADDING + extras + LINE_WIDTH;
        let after_modes = modes_at + modes + LINE_WIDTH;
        if after_modes + longest_lengths < bar {
            // the lengths are in the middle of what is left after the line
            let space = bar - (after_modes - 1);
            return Self {
                extras: Some(PADDING),
                first_line: PADDING + extras + 1,
                modes: modes_at,
                second_line: after_modes - 2,
                lengths: after_modes - 1 + (space - lengths) / 2,
            };
        }
        let end = PADDING + modes;
        let start = bar.saturating_sub(PADDING + longest_lengths);
        Self {
            extras: None,
            first_line: 0,
            modes: PADDING,
            second_line: (end + start.saturating_sub(end) / 2).max(end + 1),
            lengths: bar.saturating_sub(PADDING + lengths).max(end + LINE_WIDTH),
        }
    }
}

/// The settings of the test. What does not fit is left out, so that this always is a single line
pub fn render(frame: &mut Frame, config: &Config, theme: &Theme, area: Rect) {
    let mode = config.current_mode();
    let modes = [
        ("time", ModeKind::Time),
        ("words", ModeKind::Words),
        ("quote", ModeKind::Quote),
    ]
    .map(|(label, kind)| (label.to_string(), mode.kind() == kind));
    // they do nothing for a text that is there already, but they stay where they are
    let has_extras = config.makes_up_text();
    let extras = [
        ("punctuation", Setting::Punctuation),
        ("numbers", Setting::Numbers),
        ("symbols", Setting::Symbols),
    ]
    .map(|(label, setting)| (label.to_string(), has_extras && config.is_enabled(setting)));
    let lengths = names(mode);

    let lengths_width = group_width(&lengths);
    let longest_lengths = group_width(&names(Mode::Quote(QuoteLength::Any))).max(lengths_width);
    let places = Places::new(
        area.width,
        group_width(&extras),
        group_width(&modes),
        lengths_width,
        longest_lengths,
    );

    let has_box = area.height == 3;
    if has_box {
        draw_box(frame, area, theme);
    }
    let y = area.y + area.height / 2;
    let end = area.right();
    let mut put_group = |entries: &[Entry], at: u16, color: Color| {
        let mut x = area.x + at;
        for (label, is_used) in entries {
            let style = if *is_used {
                Style::new().fg(theme.main()).bold()
            } else {
                Style::new().fg(color)
            };
            x = put(frame, x, y, end, label, style) + GAP;
        }
    };
    if let Some(at) = places.extras {
        let background = if has_box { theme.surface() } else { theme.bg() };
        let color = if has_extras {
            theme.sub()
        } else {
            mix(theme.sub(), background, 0.65)
        };
        put_group(&extras, at, color);
    }
    put_group(&modes, places.modes, theme.sub());
    put_group(&lengths, places.lengths, theme.sub());
    let color = if has_box { theme.sub() } else { theme.faint() };
    if places.extras.is_some() {
        put(frame, area.x + places.first_line, y, end, "│", color);
    }
    put(frame, area.x + places.second_line, y, end, "│", color);
}

/// The lengths of a test that there are for this kind of test
fn names(mode: Mode) -> Vec<Entry> {
    let choices = mode.choices().into_iter();
    choices
        .map(|choice| (choice.value_name(), choice == mode))
        .collect()
}

fn group_width(entries: &[Entry]) -> u16 {
    let labels = entries.iter().map(|(label, _)| width(label) + GAP);
    labels.sum::<u16>().saturating_sub(GAP)
}
