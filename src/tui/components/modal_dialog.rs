use crate::{
    actions::Action,
    input::InputContext,
    modal::{InputBuffer, Modal, ModalContext, ModalKind},
    theme::Theme,
    tui::{
        helpers::{Hint, draw_box, put, put_centered, render_hints, width},
        layout::overlay_area,
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};
use unicode_width::UnicodeWidthChar;

const WIDTH: u16 = 50;

pub fn render(frame: &mut Frame, modal: &Modal, theme: &Theme, area: Rect) {
    let height = match modal.kind {
        ModalKind::Input => 11,
        ModalKind::Confirmation => 7,
    };
    let outer = overlay_area(WIDTH, height, area);
    draw_box(frame, outer, theme);
    let row = |offset| Rect::new(outer.x + 2, outer.y + offset, outer.width - 4, 1);
    let last = outer.height - 2;

    let title = Style::new().fg(theme.main()).bold();
    put_centered(frame, row(1), &modal.title.to_lowercase(), title);
    put_centered(
        frame,
        row(3),
        &modal.description.to_lowercase(),
        theme.sub(),
    );

    if let Some(buffer) = &modal.buffer {
        let y = 5.min(last - 1);
        render_input(frame, &modal.ctx, buffer, theme, row(y));
        if let Some(error) = &buffer.error {
            put_centered(frame, row((y + 1).min(last - 1)), error, theme.error());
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
    let total = digits + 2 + width(unit);
    let start = area.x + area.width.saturating_sub(total) / 2;
    let end = area.right();
    let x = put(frame, start, area.y, end, "›", theme.main()) + 1;
    let style = Style::new().fg(theme.fg()).bold();
    put(frame, x, area.y, end, &buffer.input, style);
    if buffer.input.is_empty() {
        put(frame, x, area.y, end, &buffer.placeholder, theme.sub());
    }
    put(frame, x + digits + 1, area.y, end, unit, theme.sub());
    frame.set_cursor_position((x + width(&buffer.input), area.y));
}

/// A line of text of which the end is visible, as that is where the typing happens
fn render_text(frame: &mut Frame, text: &str, theme: &Theme, area: Rect) {
    let x = put(frame, area.x, area.y, area.right(), "› ", theme.main());
    // the last cell is for the cursor
    let room = usize::from(area.right().saturating_sub(x + 1));
    let mut used = 0;
    let mut start = text.len();
    for (idx, chr) in text.char_indices().rev() {
        used += UnicodeWidthChar::width(chr).unwrap_or(0);
        if used > room {
            break;
        }
        start = idx;
    }
    let style = Style::new().fg(theme.fg()).bold();
    let x = put(frame, x, area.y, area.right(), &text[start..], style);
    frame.set_cursor_position((x.min(area.right().saturating_sub(1)), area.y));
}
