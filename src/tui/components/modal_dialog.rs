use crate::{
    actions::Action,
    input::InputContext,
    modal::{Modal, ModalContext, ModalKind},
    theme::Theme,
    tui::{
        helpers::{Hint, draw_box, put, put_centered, render_hints, width},
        layout::overlay_area,
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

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
        render_input(
            frame,
            modal,
            &buffer.input,
            buffer.cursor_pos,
            theme,
            row(y),
        );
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
    modal: &Modal,
    input: &str,
    cursor: usize,
    theme: &Theme,
    area: Rect,
) {
    // digits of the largest number that is accepted
    let (digits, unit) = match modal.ctx {
        ModalContext::CustomTime => (3, "seconds"),
        ModalContext::CustomWordCount => (4, "words"),
        ModalContext::CustomLineCount => (2, "lines"),
        ModalContext::ExitConfirmation => return,
    };
    let total = digits + 2 + width(unit);
    let start = area.x + area.width.saturating_sub(total) / 2;
    let x = put(frame, start, area.y, area.right(), "›", theme.main()) + 1;
    put(
        frame,
        x,
        area.y,
        area.right(),
        input,
        Style::new().fg(theme.fg()).bold(),
    );
    put(
        frame,
        x + digits + 1,
        area.y,
        area.right(),
        unit,
        theme.sub(),
    );
    frame.set_cursor_position((x + cursor as u16, area.y));
}
