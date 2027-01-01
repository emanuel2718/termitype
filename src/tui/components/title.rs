use crate::{
    app::App,
    constants::APP_NAME,
    theme::Theme,
    tui::{
        helpers::{put, put_right, width},
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

/// Digits of a speed. The best one always takes up as much space, so that nothing next to it moves
/// when the settings change
const BEST_WIDTH: usize = 3;

/// The name of the app on the left, and what there is to keep up on the right
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect) {
    let (y, end) = (area.y, area.right());
    let (first, second) = APP_NAME.split_at("termi".len());
    let bold = Style::new().bold();
    let x = put(frame, area.x, y, end, first, bold.fg(theme.main()));
    let x = put(frame, x, y, end, second, bold.fg(theme.fg())) + 2;

    let best = Some(("best ", describe_best(app.best_wpm(), app.knows_history())));
    let streak = Some(app.streak.days)
        .filter(|days| *days > 0)
        .map(|days| ("streak ", days.to_string()));
    let mut end = end;
    for (label, value) in [best, streak].into_iter().flatten() {
        if end < x + width(label) + width(&value) {
            break;
        }
        end = put_right(frame, x, y, end, &value, theme.fg());
        end = put_right(frame, x, y, end, label, theme.sub()).saturating_sub(3);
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
