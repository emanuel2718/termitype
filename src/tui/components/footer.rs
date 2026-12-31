//! The keys there are, and the version of the app. The same quiet line on every screen, which is
//! gone while somebody types.

use crate::{
    actions::Action,
    app::App,
    common::color::mix,
    constants::APP_VERSION,
    input::InputContext,
    menu::MenuContext,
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
    for hint in hints(app).iter().filter(|hint| !hint.key.is_empty()) {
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
        let hint = |actions: &[Action], label| Hint::new(InputContext::Idle, actions, label);
        let lengths = [Action::CyclePreviousLength, Action::CycleNextLength];
        return vec![
            hint(&[Action::MenuOpen(MenuContext::Root)], "menu"),
            hint(&[Action::Restart], "restart"),
            hint(&lengths, "length"),
            hint(&[false, true].map(Action::SwitchMode), "mode"),
        ];
    }
    let hint = |actions: &[Action], label| Hint::new(InputContext::Completed, actions, label);
    let views = [Action::CyclePreviousResult, Action::CycleNextResult];
    let mut hints = vec![
        hint(&[Action::MenuOpen(MenuContext::Root)], "menu"),
        hint(&[Action::Restart], "next"),
        hint(&[Action::Redo], "repeat"),
        hint(&[Action::CopyResult], "copy"),
        hint(&views, "view"),
    ];
    if app.config.current_results_variant() == ResultsVariant::Neofetch {
        let arts = [Action::CycleNextArt, Action::CyclePreviousArt];
        hints.push(hint(&arts, "art"));
    }
    if app.missed_words().next().is_some() {
        hints.push(hint(&[Action::PracticeMissedWords], "practice"));
    }
    hints
}
