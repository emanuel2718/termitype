use crate::{
    theme::Theme,
    tui::{
        helpers::{put_centered, width},
        layout::{MIN_HEIGHT, MIN_WIDTH, centered_rect},
        screen::Frame,
    },
};
use ratatui::style::Style;

/// Always give the target in columns × rows, even in a one-line split.
pub fn render(frame: &mut Frame, theme: &Theme) {
    let area = frame.area();
    if area.is_empty() {
        return;
    }
    let size = format!("{MIN_WIDTH}×{MIN_HEIGHT}");
    let prompt = format!("resize to {size}");
    let minimum = format!("{size} min");
    let message = [prompt.as_str(), &minimum, &size, "!"]
        .into_iter()
        .find(|text| width(text) <= area.width)
        .unwrap_or("!");
    let current = format!("now {}×{}", area.width, area.height);
    let show_size = area.height >= 2 && width(&current) <= area.width;
    let mut row = centered_rect(area.width, 1 + u16::from(show_size), area);
    row.height = 1;
    put_centered(frame, row, message, Style::new().fg(theme.warning()).bold());
    if show_size {
        row.y += 1;
        put_centered(frame, row, &current, theme.fg());
    }
}
