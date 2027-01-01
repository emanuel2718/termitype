//! Reserve the longer of each pair of labels so following a goal or pinning
//! a badge never moves another shortcut.
use super::{Case, strong};
use crate::{
    actions::Action,
    input::InputContext::Stats,
    theme::Theme,
    tui::{
        helpers::{Hint, abbreviate_keys, width},
        screen::Frame,
    },
};
use ratatui::layout::Rect;

struct Control {
    hint: Hint,
    label_width: u16,
    priority: u8,
    enabled: bool,
}

impl Control {
    fn new(actions: &[Action], label: &'static str, priority: u8) -> Self {
        Self {
            hint: Hint::new(Stats, actions, label),
            label_width: width(label),
            priority,
            enabled: true,
        }
    }

    fn span(&self) -> u16 {
        width(&self.hint.key) + 1 + self.label_width
    }
}

pub(super) fn render(frame: &mut Frame, case: &Case<'_>, theme: &Theme, area: Rect) {
    use Action::*;
    let horizontal = [StatsPage(false), StatsPage(true)];
    let bottom = Rect::new(area.x, area.bottom() - 1, area.width, 1);
    if case.replacement.is_some() {
        let pick = Control::new(&horizontal, "slot", 1);
        let replace = Control::new(&[Challenge], "replace", 2);
        let cancel = Control::new(&[StatsClose], "cancel", 3);
        return row(frame, theme, bottom, vec![pick, replace, cancel]);
    }

    let badge = case.selected;
    let earned = case.collection.earned(badge);
    let nav = Control::new(
        &[
            StatsPage(false),
            StatsPage(true),
            StatsKey(false),
            StatsKey(true),
        ],
        "move",
        4,
    );
    let mut enter = Control::new(&[Challenge], "try", 5);
    if !case.can_save {
        enter.hint.label = "off";
        enter.enabled = false;
    }
    let mut follow = Control::new(&[FollowBadge], "unfollow", 2);
    follow.enabled = !earned;
    if case.goal != Some(badge) {
        follow.hint.label = "follow";
    }
    let mut pin = Control::new(&[PinBadge(None)], "unpin", 3);
    pin.enabled = earned;
    if !case.pins.contains(&badge) {
        pin.hint.label = "pin";
    }
    let mut slot = Control::new(
        &[PinBadge(Some(0)), PinBadge(Some(1)), PinBadge(Some(2))],
        "slot",
        1,
    );
    slot.enabled = earned;
    let back = Control::new(&[StatsClose], "back", 6);

    if area.height == 2 {
        row(
            frame,
            theme,
            Rect { height: 1, ..area },
            vec![follow, pin, slot],
        );
        row(frame, theme, bottom, vec![nav, enter, back]);
    } else {
        let mut controls = vec![nav, enter];
        if area.width >= 49 {
            controls.extend([follow, pin]);
        }
        if area.width >= 63 {
            controls.push(slot);
        }
        controls.push(back);
        row(frame, theme, bottom, controls);
    }
}

fn row(frame: &mut Frame, theme: &Theme, area: Rect, mut controls: Vec<Control>) {
    controls.retain(|c| !c.hint.key.is_empty());
    let fits = |items: &[Control]| {
        let gaps = items.len().saturating_sub(1) as u16;
        items.iter().map(Control::span).sum::<u16>() + gaps <= area.width
    };
    // Long user bindings must leave room for Back, even in a split pane.
    if !fits(&controls) {
        for item in &mut controls {
            item.hint.key = abbreviate_keys(&item.hint.key);
        }
    }
    while !fits(&controls) {
        let Some((idx, _)) = controls.iter().enumerate().min_by_key(|(_, c)| c.priority) else {
            return;
        };
        controls.remove(idx);
    }
    let extra = area.width - controls.iter().map(Control::span).sum::<u16>();
    let gaps = controls.len().saturating_sub(1) as u16;
    let mut x = area.x;
    for (i, control) in controls.iter().enumerate() {
        let offset = (extra * i as u16).checked_div(gaps).unwrap_or(0);
        let (key, label) = if control.enabled {
            (theme.shortcut(), theme.sub())
        } else {
            (theme.faint(), theme.faint())
        };
        control
            .hint
            .render(frame, x + offset, area.y, strong(key), label);
        x += control.span();
    }
}
