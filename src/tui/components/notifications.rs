use crate::{
    notifications::get_active_notifications,
    theme::Theme,
    tui::{
        helpers::{draw_box, put, width, wrap_text},
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

const MIN_TERMINAL_HEIGHT: u16 = 15;
const MAX_TEXT_WIDTH: u16 = 34;
const MAX_LINES: usize = 4;

/// Shows the messages in the upper right corner, and returns the part of the screen they cover
pub fn render(frame: &mut Frame, theme: &Theme, area: Rect) -> Rect {
    if area.height < MIN_TERMINAL_HEIGHT || area.width < MAX_TEXT_WIDTH + 8 {
        return Rect::ZERO;
    }
    let mut left = area.right();
    let mut y = area.y;
    for notification in get_active_notifications() {
        let mut lines = wrap_text(&notification.message, MAX_TEXT_WIDTH);
        lines.truncate(MAX_LINES);
        let text_width = lines.iter().map(|line| width(line)).max().unwrap_or(0);
        let toast = Rect {
            x: area.right() - text_width - 7,
            y,
            width: text_width + 6,
            height: lines.len() as u16 + 2,
        };
        if toast.bottom() > area.bottom() {
            break;
        }
        draw_box(frame, toast, theme);
        let marker = Style::new().fg(notification.color(theme));
        for (line, y) in lines.iter().zip(toast.y + 1..) {
            put(frame, toast.x, y, toast.right(), "▌", marker);
            put(frame, toast.x + 3, y, toast.right(), line, theme.fg());
        }
        left = left.min(toast.x);
        y = toast.bottom();
    }
    Rect::new(left, area.y, area.right() - left, y - area.y)
}
