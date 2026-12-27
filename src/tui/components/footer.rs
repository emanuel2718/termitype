//! The keys there are, and the version of the app. The same quiet line on every screen, which is
//! gone while somebody types.

use crate::{
    app::App,
    common::color::mix,
    constants::APP_VERSION,
    theme::Theme,
    tui::{
        helpers::{Hint, put_right},
        screen::Frame,
    },
    variants::ResultsVariant,
};
use ratatui::layout::Rect;

pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect) {
    // nothing here may be brighter than the text that is waiting to be typed
    let key = theme.sub();
    let label = mix(theme.background(), key, 0.75);

    let (y, end) = (area.y, area.right());
    let version = format!("v{APP_VERSION}");
    let end = put_right(frame, area.x, y, end, &version, label).saturating_sub(2);

    let gap = if area.width >= 80 { 3 } else { 2 };
    let mut x = area.x;
    for hint in hints(app) {
        if x + hint.width() > end {
            break;
        }
        hint.render(frame, x, y, key, label);
        x += hint.width() + gap;
    }
}

/// The most important ones are first. Those that are not always there are last, so that they do not
/// move the others.
fn hints(app: &App) -> Vec<Hint> {
    if !app.tracker.is_complete() {
        return vec![
            Hint::new("esc", "menu"),
            Hint::new("tab", "restart"),
            Hint::new("←→", "length"),
            Hint::new("↑↓", "mode"),
        ];
    }
    let mut hints = vec![
        Hint::new("esc", "menu"),
        Hint::new("tab", "next"),
        Hint::new("r", "repeat"),
        Hint::new("c", "copy"),
        Hint::new("←→", "view"),
    ];
    if app.config.current_results_variant() == ResultsVariant::Neofetch {
        hints.push(Hint::new("↑↓", "art"));
    }
    if app.missed_words().next().is_some() {
        hints.push(Hint::new("p", "practice"));
    }
    hints
}
