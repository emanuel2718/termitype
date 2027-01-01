use crate::{
    actions::Action,
    app::App,
    ascii::medals::accent,
    badges::{Badge, Miss},
    common::color::mix,
    constants::APP_NAME,
    input::InputContext::Completed,
    theme::Theme,
    tui::{
        helpers::{Hint, put, put_right, width},
        screen::Frame,
    },
    variants::ResultsVariant,
};
use ratatui::{layout::Rect, style::Style};

/// Digits of a speed. The best one always takes up as much space, so that nothing next to it moves
/// when the settings change
const BEST_WIDTH: usize = 3;

/// The name of the app on the left, and what there is to keep up on the right
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect, glint: f64) {
    let (y, end) = (area.y, area.right());
    let (first, second) = APP_NAME.split_at("termi".len());
    let bold = Style::new().bold();
    let x = put(frame, area.x, y, end, first, bold.fg(theme.main()));
    let x = put(frame, x, y, end, second, bold.fg(theme.fg())) + 2;

    let best = describe_best(app.best_wpm(), app.knows_history());
    let mut end = put_right(frame, x, y, end, &best, theme.fg());
    end = put_right(frame, x, y, end, "best ", theme.sub()).saturating_sub(3);

    let unlocked = &app.badges.result.unlocked;
    let gap = app.badge_gap();
    let label = BadgeLabel::new(unlocked, gap);
    // Make room for the actual short message and the gap before the streak.
    // Adding a column must never turn "Bolt −3" into just "Bolt".
    let reserve = label.as_ref().map_or(0, |label| width(&label.short) + 3);
    if app.streak.days > 0 {
        let days = app.streak.days.to_string();
        if x + reserve + width("streak ") + width(&days) <= end {
            end = put_right(frame, x, y, end, &days, theme.fg());
            end = put_right(frame, x, y, end, "streak ", theme.sub()).saturating_sub(3);
        }
    }

    if let Some(label) = label {
        // In a split pane, allow one space on either side before dropping
        // a badge name. This fits even "Eclipse −375" at 35 columns.
        let (x, end) = if width(&label.short) > end.saturating_sub(x) {
            (x - 1, end + 2)
        } else {
            (x, end)
        };
        let room = end.saturating_sub(x);
        let text = label.fit(room);
        let inspect = Hint::new(Completed, &[Action::OpenBadges], "badges");
        let show_hint = app.config.current_results_variant() != ResultsVariant::Banner
            && app.badges.result.preview.is_none()
            && !inspect.key.is_empty()
            && width(text) + 3 + inspect.width() <= room;
        let used = width(text) + if show_hint { 3 + inspect.width() } else { 0 };
        let mut at = x + room.saturating_sub(used) / 2;
        if let Some(&badge) = unlocked.first() {
            let color = accent(badge, theme);
            let sweep = (width(text) + 8) as f64 * glint - 4.0;
            for (i, ch) in text.chars().enumerate() {
                let shine = (1.0 - (i as f64 - sweep).abs() / 3.0).max(0.0);
                let ink = mix(color, theme.fg(), shine);
                at = put(frame, at, y, end, ch.encode_utf8(&mut [0; 4]), bold.fg(ink));
            }
        } else {
            let chosen = gap.is_some_and(|(badge, _)| {
                app.config.challenge.or(app.config.badge_goal()) == Some(badge)
            });
            let ink = if chosen { theme.fg() } else { theme.sub() };
            at = put(frame, at, y, end, text, ink);
        }
        if show_hint {
            inspect.render(frame, at + 3, y, theme.shortcut(), theme.sub());
        }
    }
}

/// The case holds the full attempt. Give an unlock the header to itself,
/// naming every award whenever the terminal permits.
struct BadgeLabel {
    full: String,
    short: String,
    tiny: String,
}

impl BadgeLabel {
    fn new(earned: &[Badge], gap: Option<(Badge, Miss)>) -> Option<Self> {
        if let Some((last, others)) = earned.split_last() {
            let mut names: Vec<_> = others.iter().map(|b| b.name()).collect();
            let phrase = if others.is_empty() {
                last.name().to_string()
            } else {
                format!("{} and {}", names.join(", "), last.name())
            };
            names.push(last.name());
            return Some(Self {
                full: format!("✦ {phrase} earned"),
                short: format!("✦ {}", names.join(" · ")),
                tiny: format!("{} earned", earned.len()),
            });
        }

        let (badge, miss) = gap?;
        let name = badge.name();
        let compact = miss.compact();
        Some(Self {
            full: format!("{name} · {}", miss.describe()),
            short: format!("{name} {compact}"),
            tiny: compact,
        })
    }

    fn fit(&self, room: u16) -> &str {
        if width(&self.full) <= room {
            &self.full
        } else if width(&self.short) <= room {
            &self.short
        } else if width(&self.tiny) <= room {
            &self.tiny
        } else {
            "see case"
        }
    }
}

fn describe_best(best: Option<u16>, is_known: bool) -> String {
    let best = match best {
        Some(best) => best.to_string(),
        None if is_known => "-".to_string(),
        // it is about to be there
        None => String::new(),
    };
    format!("{best:>BEST_WIDTH$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_header_gives_every_award_priority_over_a_miss() {
        let gap = crate::badges::Gap::Timed {
            missing: 1,
            excess: 0,
        };
        let miss = Some((Badge::OneK, Miss::Target(gap)));
        let pair = BadgeLabel::new(&[Badge::Zero, Badge::Iris], miss).unwrap();
        assert_eq!(pair.fit(37), "✦ Zero and Iris earned");
        assert_eq!(pair.fit(13), "✦ Zero · Iris");
        assert_eq!(pair.fit(9), "2 earned");
        let triple = BadgeLabel::new(&[Badge::Eclipse, Badge::Rocket, Badge::Bolt], None).unwrap();
        assert_eq!(triple.fit(40), "✦ Eclipse, Rocket and Bolt earned");
        assert_eq!(BadgeLabel::new(&[], miss).unwrap().fit(9), "1K −1");
        assert_eq!(
            BadgeLabel::new(&[Badge::Eclipse], None).unwrap().fit(9),
            "✦ Eclipse"
        );
    }

    #[test]
    fn test_the_best_result_always_has_the_same_width() {
        for (best, is_known, expected) in [
            (Some(7), true, "  7"),
            (Some(86), true, " 86"),
            (Some(104), true, "104"),
            (None, true, "  -"),
            (None, false, "   "),
        ] {
            assert_eq!(describe_best(best, is_known), expected);
        }
    }
}
