//! Test actions on the left, menu and command palette on the right. The whole row fades
//! away while typing.

use crate::{
    actions::Action,
    app::App,
    input::InputContext::{Completed, Idle},
    menu::MenuContext,
    theme::Theme,
    tui::{helpers::Hint, screen::Frame},
    variants::ResultsVariant,
};
use ratatui::{layout::Rect, style::Style};

const GAP: u16 = 2;

/// Leave out actions with no key, including the space beside them.
fn group_width(hints: &[&Hint]) -> u16 {
    hints
        .iter()
        .filter(|hint| !hint.key.is_empty())
        .map(|hint| hint.width() + GAP)
        .sum::<u16>()
        .saturating_sub(GAP)
}

pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect) {
    if app.badges.result.preview.is_some() {
        let copy = Hint::new(Completed, &[Action::CopyResult], "copy banner");
        let cancel = Hint::new(Completed, &[Action::MenuOpen(MenuContext::Root)], "cancel");
        crate::tui::helpers::render_hints(
            frame,
            area,
            theme.shortcut(),
            theme.sub(),
            &[copy, cancel],
        );
        return;
    }
    let done = app.tracker.is_complete();
    let context = if done { Completed } else { Idle };
    let own = !done && app.config.cli.words.is_some();
    let next = Hint::new(
        context,
        &[Action::Restart],
        if app.config.challenge.is_some() {
            "back"
        } else if own {
            "redo"
        } else {
            "next"
        },
    );
    let menu = Hint::new(context, &[Action::MenuOpen(MenuContext::Root)], "menu");
    let mut commands = Hint::new(context, &[Action::CommandPaletteOpen], "commands");
    let repeat = if app.config.challenge.is_some() {
        Hint::new(Completed, &[Action::Challenge], "retry")
    } else {
        Hint::new(Completed, &[Action::Redo], "repeat")
    };
    let practice = Hint::new(Completed, &[Action::PracticeMissedWords], "practice");

    // Use the same label before and after a test so both navigation keys stay put.
    if group_width(&[&next, &repeat, &practice, &menu, &commands]) > area.width {
        commands.label = "more";
    }

    let mut draw = |x, hint: &Hint, enabled| {
        let (key, label) = if enabled {
            (Style::new().fg(theme.shortcut()).bold(), theme.sub())
        } else {
            (Style::new().fg(theme.faint()), theme.faint())
        };
        hint.render(frame, x, area.y, key, label);
    };

    let mut x = area.x;
    let mut end = area.right();
    if !next.key.is_empty() && next.width() <= area.width {
        draw(x, &next, true);
        x += next.width() + GAP;
    }
    for hint in [&commands, &menu] {
        if !hint.key.is_empty() && x + hint.width() <= end {
            let at = end - hint.width();
            draw(at, hint, true);
            end = at.saturating_sub(GAP);
        }
    }

    let room = end.saturating_sub(x);
    let mut add = |hint: &Hint, enabled| {
        if hint.key.is_empty() {
            return true;
        }
        if x + hint.width() <= end {
            draw(x, hint, enabled);
            x += hint.width() + GAP;
            return true;
        }
        false
    };
    if !done {
        let mode = Hint::new(Idle, &[false, true].map(Action::SwitchMode), "mode");
        let lengths = [Action::CycleNextLength, Action::CyclePreviousLength];
        let mut length = Hint::new(Idle, &lengths, "length");
        if group_width(&[&mode, &length]) > room {
            length.label = "size";
        }
        add(&mode, !own);
        add(&length, !own);
        return;
    }

    // With room for just one of the two, prefer practice if there were mistakes.
    let missed = app.missed_words().next().is_some();
    if group_width(&[&repeat, &practice]) > room {
        if missed && !practice.key.is_empty() && practice.width() <= room {
            add(&practice, true);
        } else {
            add(&repeat, true);
        }
        return;
    }
    add(&repeat, true);
    add(&practice, missed);

    // A shorter hint must not appear for a single column and then vanish as the window grows.
    let views = [Action::CyclePreviousResult, Action::CycleNextResult];
    if !add(&Hint::new(Completed, &views, "view"), true) {
        return;
    }
    if app.config.current_results_variant() == ResultsVariant::Neofetch {
        let arts = [Action::CycleNextArt, Action::CyclePreviousArt];
        add(&Hint::new(Completed, &arts, "art"), true);
    } else {
        add(&Hint::new(Completed, &[Action::CopyResult], "copy"), true);
    }
}
