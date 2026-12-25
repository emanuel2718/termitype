use crate::{
    constants::APP_NAME,
    theme::Theme,
    tui::{
        helpers::{put, put_right},
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

/// The name of the app on the left, the name of the theme on the right
pub fn render(frame: &mut Frame, theme: &Theme, area: Rect) {
    let (start, end) = APP_NAME.split_at("termi".len());
    let bold = Style::new().bold();
    let x = put(
        frame,
        area.x,
        area.y,
        area.right(),
        start,
        bold.fg(theme.main()),
    );
    let x = put(frame, x, area.y, area.right(), end, bold.fg(theme.fg()));
    put_right(frame, x + 2, area.y, area.right(), theme.id(), theme.sub());
}
