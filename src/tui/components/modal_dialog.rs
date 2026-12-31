use crate::{
    actions::Action,
    input::InputContext,
    modal::{InputBuffer, Modal, ModalContext, ModalKind},
    theme::Theme,
    tui::{
        helpers::{
            Hint, draw_overlay, put, put_centered, render_hints, visible_tail, width, wrap_text,
        },
        layout::{centered_rect, dialog_area},
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

const WIDTH: u16 = 50;

pub fn render(frame: &mut Frame, modal: &Modal, theme: &Theme, area: Rect) {
    let height = match modal.kind {
        ModalKind::Input => 10,
        ModalKind::Confirmation => 7,
    };
    let mut outer = dialog_area(WIDTH, height, area);
    let description = wrap_text(&modal.description.to_lowercase(), outer.width - 4);
    let extra = description.len() as u16 - 1;
    if extra > 0 {
        outer = dialog_area(WIDTH, height + extra, area);
    }
    draw_overlay(frame, outer, theme);
    let row = |offset| Rect::new(outer.x + 2, outer.y + offset, outer.width - 4, 1);
    // Align the short, wrapped lines directly with the screen's center, including
    // when the box itself falls half a column to the left of it.
    let full_row = |offset| Rect::new(area.x, outer.y + offset, area.width, 1);
    let last = outer.height - 2;

    let title = Style::new().fg(theme.main()).bold();
    put_centered(frame, full_row(1), &modal.title.to_lowercase(), title);
    // Even at eight rows the prompt, value, validation and actions need separate lines.
    let input_y = (5 + extra).min(last - 2);
    let after = if modal.buffer.is_some() {
        input_y
    } else {
        last
    };
    let start = after.saturating_sub(description.len() as u16).clamp(2, 3);
    for (y, line) in (start..after).zip(&description) {
        put_centered(frame, full_row(y), line, theme.sub());
    }

    if let Some(buffer) = &modal.buffer {
        render_input(frame, &modal.ctx, buffer, theme, row(input_y));
        if let Some(error) = &buffer.error {
            put_centered(frame, full_row(input_y + 1), error, theme.error());
        }
    }

    let confirm = match modal.kind {
        ModalKind::Input => "ok",
        ModalKind::Confirmation => "yes",
    };
    let hint = |action, label| Hint::new(InputContext::Modal, &[action], label);
    let hints = [
        hint(Action::ModalConfirm, confirm),
        hint(Action::ModalClose, "cancel"),
    ];
    render_hints(frame, row(last), theme.fg(), theme.sub(), &hints);
}

fn render_input(
    frame: &mut Frame,
    ctx: &ModalContext,
    buffer: &InputBuffer,
    theme: &Theme,
    area: Rect,
) {
    // digits of the largest number that is accepted
    let (digits, unit) = match ctx {
        ModalContext::CustomTime => (3, "seconds"),
        ModalContext::CustomWordCount => (4, "words"),
        ModalContext::CustomLineCount => (2, "lines"),
        _ => return render_text(frame, &buffer.input, theme, area),
    };
    let total = width("› ") + digits + 1 + width(unit);
    let start = centered_rect(total, 1, frame.area()).clamp(area).x;
    let unit_x = start + width("› ") + digits + 1;
    // Extra digits in an invalid number extend to the left. Keep the unit
    // fixed and leave a cell for the cursor, even after a long paste.
    let available = unit_x - area.x - width("› ") - 1;
    let shown = width(&buffer.input).clamp(digits, available);
    let start = unit_x - shown - 1 - width("› ");
    let x = put(frame, start, area.y, unit_x, "› ", theme.main());
    let style = Style::new().fg(theme.fg()).bold();
    let cursor = if buffer.input.is_empty() {
        put(frame, x, area.y, unit_x, &buffer.placeholder, theme.sub());
        x
    } else if buffer.input.len() > usize::from(shown) {
        let tail = &buffer.input[buffer.input.len() + 1 - usize::from(shown)..];
        put(frame, x, area.y, unit_x, "…", theme.sub());
        put(frame, x + 1, area.y, unit_x, tail, style)
    } else {
        put(frame, x, area.y, unit_x, &buffer.input, style)
    };
    put(frame, unit_x, area.y, area.right(), unit, theme.sub());
    frame.set_cursor_position((cursor, area.y));
}

/// A line of text of which the end is visible, as that is where the typing happens
fn render_text(frame: &mut Frame, text: &str, theme: &Theme, area: Rect) {
    let x = put(frame, area.x, area.y, area.right(), "› ", theme.main());
    // the last cell is for the cursor
    let visible = visible_tail(text, area.right().saturating_sub(x + 1));
    let style = Style::new().fg(theme.fg()).bold();
    let x = put(frame, x, area.y, area.right(), visible, style);
    frame.set_cursor_position((x.min(area.right().saturating_sub(1)), area.y));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::screen::Screen;

    #[test]
    fn invalid_numbers_leave_room_for_the_cursor_and_unit() {
        let theme = Theme::fallback();
        for width in [35, 80] {
            let mut screen = Screen::new(width, 8);
            let mut modal = Modal::new(ModalContext::CustomTime);
            let mut unit = None;
            for number in ["600", "6000", "123456789012345678901234567890"] {
                modal.buffer.as_mut().unwrap().input.clear();
                for c in number.chars() {
                    modal.handle_input(c);
                }
                screen.draw(|frame| render(frame, &modal, &theme, frame.area()));
                let cursor = screen.cursor().unwrap();
                let text: String = (0..width)
                    .map(|x| screen.buffer()[(x, cursor.y)].symbol())
                    .collect();
                let suffix = if number.len() > 10 { "567890" } else { number };
                assert!(
                    text.trim_end().ends_with(&format!("{suffix} seconds")),
                    "{text}"
                );
                assert_eq!(screen.buffer()[(cursor.x, cursor.y)].symbol(), " ");
                assert_eq!(screen.buffer()[(cursor.x + 1, cursor.y)].symbol(), "s");
                assert_eq!(*unit.get_or_insert(cursor.x), cursor.x);
            }
        }
    }

    #[test]
    fn small_dialogs_keep_the_whole_prompt_and_the_input_visible() {
        let theme = Theme::fallback();
        for ctx in [
            ModalContext::CustomTime,
            ModalContext::CustomWordCount,
            ModalContext::CustomLineCount,
            ModalContext::OwnWords,
            ModalContext::Reset,
            ModalContext::DeleteReplays,
            ModalContext::ExitConfirmation,
        ] {
            let mut modal = Modal::new(ctx);
            if let Some(buffer) = modal.buffer.as_mut() {
                buffer.input = "10".into();
                buffer.error = Some("Input field cannot be empty".into());
            }
            for width in 35..=54 {
                for height in 8..=13 {
                    let mut screen = Screen::new(width, height);
                    screen.draw(|frame| render(frame, &modal, &theme, frame.area()));
                    let outer = dialog_area(WIDTH, 11, screen.area());
                    let row = |y| -> String {
                        (outer.x..outer.right())
                            .map(|x| screen.buffer()[(x, y)].symbol())
                            .collect()
                    };
                    let lines: Vec<_> = (0..height).map(row).collect();
                    let text = lines
                        .iter()
                        .flat_map(|line| line.split_whitespace())
                        .collect::<Vec<_>>()
                        .join(" ");
                    assert!(text.contains(&modal.description.to_lowercase()), "{text}");
                    if let Some(buffer) = &modal.buffer {
                        let cursor = screen.cursor().unwrap();
                        assert!(row(cursor.y).contains("› 10"), "{text}");
                        assert!(row(cursor.y + 1).contains(buffer.error.as_ref().unwrap()));
                        if buffer.is_numeric {
                            let input = row(cursor.y);
                            let left = input.len() - input.trim_start().len();
                            let right = input.len() - input.trim_end().len();
                            assert!(left.abs_diff(right) <= 1, "{input}");
                        }
                    }
                }
            }
        }
    }
}
