use crate::{
    notifications::get_active_notifications,
    theme::Theme,
    tui::{
        helpers::{draw_box, fill, put, width, wrap_text},
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

const MIN_TERMINAL_HEIGHT: u16 = 15;
/// Short messages fit on one line, even on a screen with 80 columns
const MAX_TEXT_WIDTH: u16 = 70;
const MIN_TEXT_WIDTH: u16 = 34;
const MAX_LINES: usize = 4;

/// A separate buffer can hold one opaque message below the test. When it could
/// cover any part of the stage, draw everything together instead.
pub(in crate::tui) fn fits_below(room: u16) -> bool {
    crate::notifications::MAX_NOTIFICATION_COUNT == 1 && room >= MAX_LINES as u16 + 2
}

/// Shows messages in the lower right corner, below the shortcuts whenever they fit.
pub fn render(frame: &mut Frame, theme: &Theme, hints: Option<Rect>) {
    let area = frame.area();
    if area.height < MIN_TERMINAL_HEIGHT || area.width < MIN_TEXT_WIDTH + 8 {
        return;
    }
    let max_width = MAX_TEXT_WIDTH.min(area.width - 8);
    let mut bottom = area.bottom();
    for notification in get_active_notifications() {
        let mut lines = wrap_text(&notification.message, max_width);
        lines.truncate(MAX_LINES);
        let text_width = lines.iter().map(|line| width(line)).max().unwrap_or(0);
        let line_count = lines.len() as u16;
        let Some(toast) = place(text_width, line_count, bottom, area, hints) else {
            break;
        };
        frame.draw_popup(toast, |frame| {
            let start = if toast.height == line_count {
                fill(frame, toast, theme.surface());
                toast.y
            } else {
                draw_box(frame, toast, theme);
                toast.y + 1
            };
            let marker = Style::new().fg(notification.color(theme));
            for (line, y) in lines.iter().zip(start..) {
                put(frame, toast.x, y, toast.right(), "▌", marker);
                put(frame, toast.x + 3, y, toast.right(), line, theme.fg());
            }
        });
        bottom = toast.y;
    }
}

fn place(
    text_width: u16,
    lines: u16,
    bottom: u16,
    area: Rect,
    hints: Option<Rect>,
) -> Option<Rect> {
    // Keep the box only when there's room for both edges below the shortcuts.
    // In compact stats the last row holds the shortcuts, with a gap above them.
    let room = hints.map_or(0, |row| bottom.saturating_sub(row.bottom()));
    let height = if lines + 2 <= room { lines + 2 } else { lines };
    let bottom = match hints {
        Some(row) if bottom == row.bottom() && lines == 1 => row.y,
        _ => bottom,
    };
    (area.y + height <= bottom).then(|| Rect {
        x: area.right() - text_width - 7,
        y: bottom - height,
        width: text_width + 6,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::{
        layout::{create_main_layout, create_results_layout},
        screen::Screen,
    };

    #[test]
    fn only_drop_the_box_when_it_would_cover_the_shortcuts() {
        crate::notify_info!("Copied");
        let theme = Theme::fallback();
        for (height, message_row) in [(20, 19), (24, 23), (30, 29), (31, 30), (32, 30), (40, 38)] {
            let mut screen = Screen::new(80, height);
            let area = screen.area();
            let hints = create_results_layout(area).hints;
            screen.draw(|frame| render(frame, &theme, Some(hints)));
            let row: String = (0..80)
                .map(|x| screen.buffer()[(x, message_row)].symbol())
                .collect();
            assert_eq!(row.trim(), "▌  Copied", "{height} rows");
        }
    }

    #[test]
    fn single_line_messages_fit_around_the_shortcuts() {
        for width in 80..150 {
            for height in MIN_TERMINAL_HEIGHT..80 {
                let area = Rect::new(0, 0, width, height);
                let results = create_results_layout(area);
                let toast =
                    place(MAX_TEXT_WIDTH, 1, area.bottom(), area, Some(results.hints)).unwrap();
                assert_eq!(toast.intersection(area), toast);
                assert!(!toast.intersects(results.results), "{area}");
                let test = create_main_layout(area, 3, true);
                assert!(!toast.intersects(test.track), "{area}");
                assert!(!toast.intersects(results.hints), "{area}");
                let last = Rect::new(0, area.bottom() - 1, width, 1);
                let compact = place(MAX_TEXT_WIDTH, 1, area.bottom(), area, Some(last)).unwrap();
                assert_eq!(compact.bottom(), last.y);
            }
        }
    }
}
