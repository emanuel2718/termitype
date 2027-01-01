use crate::{
    app::App,
    common::color::mix,
    config::{Mode, ModeKind, Setting},
    quotes::QuoteLength,
    theme::Theme,
    tui::{
        helpers::{draw_box, put, width},
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

const GAP: u16 = 2;
/// A line between two groups, with a space on both sides
const LINE_WIDTH: u16 = 3;

/// A word to choose, and whether it is the one in use
type Entry = (String, bool);

/// The three modifiers share the same space in every mode. Use examples when
/// even the abbreviations would run into the divider.
fn modifiers(space: u16) -> Option<([&'static str; 3], u16, u16)> {
    let labels = [
        (["punctuation", "numbers", "symbols"], GAP),
        (["punct", "numbers", "symbols"], GAP),
        (["punct", "nums", "syms"], GAP),
        (["punct", "nums", "syms"], 1),
        ([".,", "123", "@#"], GAP),
        ([".,", "123", "@#"], 1),
        ([",", "1", "@"], GAP),
        ([",", "1", "@"], 1),
    ];
    labels.into_iter().find_map(|(names, gap)| {
        let used = names.map(width).iter().sum::<u16>() + 2 * gap;
        // Two cells at the outside edge and one next to the divider.
        (used + 3 <= space).then(|| (names, gap, (space - used).div_ceil(2)))
    })
}

/// Practice temporarily replaces the test, leaving the user's settings intact.
pub(super) fn selected_mode(app: &App) -> Mode {
    if app.is_practice() {
        app.tracker.mode
    } else {
        app.config.current_mode()
    }
}

/// The settings of the test. What does not fit is left out, so that this always is a single line
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect) {
    let config = &app.config;
    let mode = selected_mode(app);
    let modes = [
        ("time", ModeKind::Time),
        ("words", ModeKind::Words),
        ("quote", ModeKind::Quote),
    ]
    .map(|(label, kind)| (label.to_string(), mode.kind() == kind));
    let modes_width = group_width(&modes, GAP);
    // Balance the side groups, keeping enough room for the longest set of
    // lengths. Tighten the quote gaps on narrow screens before abbreviating
    // the modifiers further. Both dividers stay fixed when switching modes.
    let quote = names(Mode::Quote(QuoteLength::Any));
    let sides = area.width.saturating_sub(modes_width + LINE_WIDTH + 1);
    let length_slot = (sides / 2).clamp(group_width(&quote, 1) + 2, group_width(&quote, GAP) + 2);
    let second_line = area
        .width
        .saturating_sub(length_slot + 1)
        .max(modes_width + 2);
    let first_line = second_line.saturating_sub(modes_width + LINE_WIDTH);
    let right = second_line + 1;
    let (lengths, length_gap) = fitting_lengths(mode, area.width - right - 2);
    let lengths_width = group_width(&lengths, length_gap);
    let lengths_at = right + (area.width - right - lengths_width) / 2;

    let has_box = area.height == 3;
    if has_box {
        draw_box(frame, area, theme);
    }
    let y = area.y + area.height / 2;
    let end = area.right();
    let divider = if has_box { theme.sub() } else { theme.faint() };
    let modes_at = if let Some((labels, gap, at)) = modifiers(first_line) {
        let enabled = config.makes_up_text() && !app.is_practice();
        let settings = [Setting::Punctuation, Setting::Numbers, Setting::Symbols];
        let mut x = area.x + at;
        let background = if has_box { theme.surface() } else { theme.bg() };
        for (label, setting) in labels.into_iter().zip(settings) {
            let style = if !enabled {
                Style::new().fg(mix(theme.sub(), background, 0.65))
            } else if config.is_enabled(setting) {
                Style::new().fg(theme.main()).bold()
            } else {
                Style::new().fg(theme.sub())
            };
            x = put(frame, x, y, end, label, style) + gap;
        }
        put(frame, area.x + first_line, y, end, "│", divider);
        first_line + 2
    } else {
        (second_line - modes_width) / 2
    };
    let mut put_group = |entries: &[Entry], at: u16, gap: u16| {
        let mut x = area.x + at;
        for (label, is_used) in entries {
            let style = if *is_used {
                Style::new().fg(theme.main()).bold()
            } else {
                Style::new().fg(theme.sub())
            };
            x = put(frame, x, y, end, label, style) + gap;
        }
    };
    put_group(&modes, modes_at, GAP);
    put_group(&lengths, lengths_at, length_gap);
    put(frame, area.x + second_line, y, end, "│", divider);
}

/// Tighten the spaces first. If the list still doesn't fit, show only the selected length.
fn fitting_lengths(mode: Mode, room: u16) -> (Vec<Entry>, u16) {
    let mut lengths = names(mode);
    if group_width(&lengths, GAP) <= room {
        return (lengths, GAP);
    }
    if group_width(&lengths, 1) > room {
        lengths.retain(|(_, selected)| *selected);
    }
    (lengths, 1)
}

/// The lengths of a test that there are for this kind of test
fn names(mode: Mode) -> Vec<Entry> {
    let choices = mode.choices().into_iter();
    choices
        .map(|choice| (choice.value_name(), choice == mode))
        .collect()
}

fn group_width(entries: &[Entry], gap: u16) -> u16 {
    let labels = entries.iter().map(|(label, _)| width(label) + gap);
    labels.sum::<u16>().saturating_sub(gap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        tui::{layout::create_main_layout, screen::Screen},
    };

    fn bar_at(app: &App, width: u16) -> (String, String) {
        let theme = Theme::fallback();
        let mut screen = Screen::new(width, 24);
        let bar = create_main_layout(screen.area(), 3, false)
            .mode_bar
            .unwrap();
        screen.draw(|frame| render(frame, app, &theme, bar));
        let row = bar.y + bar.height / 2;
        let cells = (0..width).map(|x| &screen.buffer()[(x, row)]);
        let text = cells.clone().map(|cell| cell.symbol()).collect();
        let selected = cells
            .filter(|cell| cell.fg == theme.main())
            .map(|cell| cell.symbol())
            .collect();
        (text, selected)
    }

    #[test]
    fn modifiers_shorten_without_moving_the_modes_when_the_label_changes() {
        let mut config = Config::default();
        for setting in [Setting::Punctuation, Setting::Numbers, Setting::Symbols] {
            config.toggle(&setting).unwrap();
        }
        let mut app = App::new(&config);
        let mut previous = None;
        for width in 60..=100 {
            app.config.change_mode(Mode::Time(120)).unwrap();
            let (text, selected) = bar_at(&app, width);
            let (extras, _) = text.split_once('│').unwrap();
            assert_eq!(extras.split_whitespace().count(), 3, "{width}: {text}");
            if width == 62 {
                assert_eq!(extras.trim(), "., 123 @#");
            }
            if width == 80 {
                assert_eq!(extras.trim(), "punct  numbers  symbols");
            }
            let active: String = extras.split_whitespace().collect();
            assert_eq!(selected, format!("{active}time120"), "{width}: {text}");
            let at = text.find("time").unwrap();
            if let Some(last) = previous {
                assert!(at.abs_diff(last) <= 1, "{width}: {text}");
            }
            previous = Some(at);
            app.config
                .change_mode(Mode::Quote(QuoteLength::Medium))
                .unwrap();
            let (quote, selected) = bar_at(&app, width);
            assert_eq!(selected, "quotemedium");
            assert_eq!(
                text.rsplit_once('│').unwrap().0,
                quote.rsplit_once('│').unwrap().0
            );
        }
    }

    #[test]
    fn practice_selects_the_actual_word_count_and_preserves_the_saved_test() {
        let mut config = Config::default();
        config.change_mode(Mode::Time(30)).unwrap();
        config.toggle(&Setting::Numbers).unwrap();
        let mut app = App::new(&config);
        app.tracker.words[0].was_missed = true;
        app.practice_missed_words().unwrap();
        let count = app.tracker.words.len();
        assert!(count > 0);
        for width in [35, 80, 86] {
            let (_, selected) = bar_at(&app, width);
            assert_eq!(selected, format!("words{count}"));
        }
        assert_eq!(app.config.current_mode(), Mode::Time(30));
        app.restart().unwrap();
        assert_eq!(bar_at(&app, 80).1, "numberstime30");
    }

    #[test]
    fn test_lengths_are_never_cut_short() {
        let mut app = App::new(&Config::default());
        let quote = Mode::Quote(QuoteLength::Medium);
        for (width, mode, expected) in [
            (35, Mode::Time(120), "120"),
            (35, quote, "medium"),
            (40, Mode::Time(120), "15 30 60 120"),
            (40, Mode::Words(25), "10 25 50 100"),
            (40, Mode::Time(45), "45"),
            (40, Mode::Words(5000), "5000"),
            (48, quote, "any short medium long"),
            (80, Mode::Time(120), "15  30  60  120"),
        ] {
            app.config.change_mode(mode).unwrap();
            let (text, _) = bar_at(&app, width);
            let (_, lengths) = text.rsplit_once('│').unwrap();
            assert_eq!(lengths.trim(), expected, "{width} columns, {mode:?}");
        }
    }
}
