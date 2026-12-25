use super::graph::{render_record, render_wpm};
use crate::{
    app::App,
    theme::Theme,
    tui::{
        components::digits::{self, Size},
        helpers::put_centered,
        layout::centered_rect,
        motion::ease_out,
        screen::Frame,
    },
};
use ratatui::layout::Rect;

/// ResultsVariant::Minimal
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect, reveal: f64) {
    let summary = app.tracker.summary();
    let reveal = ease_out(reveal);
    let size = if area.height >= 9 {
        Size::Large
    } else {
        Size::Small
    };
    let area = centered_rect(area.width, size.height() + 3, area);
    // the place of the number must not depend on how far it got
    let width = digits::width(summary.wpm.round() as u32, size);
    let number = centered_rect(
        width,
        size.height(),
        Rect {
            height: size.height(),
            ..area
        },
    );
    render_wpm(frame, number.x, area.y, theme, &summary, size, reveal);

    let details = format!(
        "{:.0}% acc   {:.0} raw   {:.0}s",
        (summary.accuracy * 100.0).floor(),
        summary.raw_wpm,
        summary.elapsed_time.as_secs_f64()
    );
    let theme = theme.faded(1.0 - reveal);
    let row = |offset| Rect::new(area.x, area.y + size.height() + offset, area.width, 1);
    put_centered(frame, row(1), &details, theme.sub());
    if app.record.is_some() {
        let area = centered_rect(12, 1, row(2));
        render_record(frame, &theme, area.x, area.y, area.right() + 4, app.record);
    }
}
