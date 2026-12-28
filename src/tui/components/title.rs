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

/// The name of the app on the left, and what there is to keep up on the right
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect) {
    let (y, end) = (area.y, area.right());
    let (first, second) = APP_NAME.split_at("termi".len());
    let bold = Style::new().bold();
    let x = put(frame, area.x, y, end, first, bold.fg(theme.main()));
    let x = put(frame, x, y, end, second, bold.fg(theme.fg())) + 2;

    let best = app.best_wpm().map(|best| ("best ", best.to_string()));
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
