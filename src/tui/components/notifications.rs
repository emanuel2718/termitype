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
/// Short messages fit on one line, even on a screen with 80 columns
const MAX_TEXT_WIDTH: u16 = 70;
const MIN_TEXT_WIDTH: u16 = 34;
const MAX_LINES: usize = 4;

/// Shows the messages in the lower right corner. There is nothing below the keys, so a message with one
/// line covers nothing at all, or only the keys on a small screen.
pub fn render(frame: &mut Frame, theme: &Theme, area: Rect) {
    if area.height < MIN_TERMINAL_HEIGHT || area.width < MIN_TEXT_WIDTH + 8 {
        return;
    }
    let max_width = MAX_TEXT_WIDTH.min(area.width - 8);
    let mut bottom = area.bottom();
    for notification in get_active_notifications() {
        let mut lines = wrap_text(&notification.message, max_width);
        lines.truncate(MAX_LINES);
        let text_width = lines.iter().map(|line| width(line)).max().unwrap_or(0);
        let height = lines.len() as u16 + 2;
        if area.y + height > bottom {
            break;
        }
        let toast = place(text_width, height, bottom, area);
        draw_box(frame, toast, theme);
        let marker = Style::new().fg(notification.color(theme));
        for (line, y) in lines.iter().zip(toast.y + 1..) {
            put(frame, toast.x, y, toast.right(), "▌", marker);
            put(frame, toast.x + 3, y, toast.right(), line, theme.fg());
        }
        bottom = toast.y;
    }
}

fn place(text_width: u16, height: u16, bottom: u16, area: Rect) -> Rect {
    Rect {
        x: area.right() - text_width - 7,
        y: bottom - height,
        width: text_width + 6,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::layout::{create_main_layout, create_results_layout};

    #[test]
    fn test_nothing_important_is_covered() {
        for width in 80..150 {
            for height in MIN_TERMINAL_HEIGHT..80 {
                let area = Rect::new(0, 0, width, height);
                let toast = place(MAX_TEXT_WIDTH, 3, area.bottom(), area);
                assert_eq!(toast.intersection(area), toast);
                let results = create_results_layout(area);
                assert!(!toast.intersects(results.results), "{area}");
                let test = create_main_layout(area, 3);
                assert!(!toast.intersects(test.track), "{area}");
                if height >= 24 {
                    assert!(!toast.intersects(results.hints), "{area}");
                }
            }
        }
    }
}
