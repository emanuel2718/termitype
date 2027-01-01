use crate::{
    actions::Action,
    ascii::Fitted,
    input::InputContext,
    keymap::keymap,
    terminal::is_terminal_app,
    theme::Theme,
    tui::screen::{Canvas, Frame, Ink},
};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Writes text up to the given column and returns the one after its end
pub fn put(
    frame: &mut Frame,
    x: u16,
    y: u16,
    end: u16,
    text: &str,
    style: impl Into<Style>,
) -> u16 {
    let area = frame.area();
    let end = end.min(area.right());
    if x >= end || y >= area.bottom() {
        return x;
    }
    let (x, _) = frame
        .buffer_mut()
        .set_stringn(x, y, text, usize::from(end - x), style);
    x
}

/// Draws a picture from the top left of the area, with the colors of the theme
pub(crate) fn put_art(frame: &mut Frame, area: Rect, art: &Fitted, theme: &Theme) {
    let art = match art {
        Fitted::File(art) => art,
        Fitted::Generated(canvas) => {
            let colors = frame.has_colors;
            return canvas.paint(frame.buffer_mut(), area, colors);
        }
    };
    let (mut x, mut last_row) = (area.x, 0);
    let last = art.height().saturating_sub(1).max(1) as f64;
    art.for_each_piece(|row, text, shade| {
        if row != last_row {
            (x, last_row) = (area.x, row);
        }
        if row < usize::from(area.height) {
            let y = area.y + row as u16;
            let color = theme.art_color(shade, row as f64 / last);
            // letters are only as dense as in a picture if they are bold
            x = put(
                frame,
                x,
                y,
                area.right(),
                text,
                Style::new().fg(color).bold(),
            );
        }
    });
}

/// Like `put`, but shows when there is not enough space for all of the text
pub fn put_shortened(
    frame: &mut Frame,
    x: u16,
    y: u16,
    end: u16,
    text: &str,
    style: impl Into<Style>,
) -> u16 {
    let style = style.into();
    if x + width(text) <= end {
        return put(frame, x, y, end, text, style);
    }
    let x = put(frame, x, y, end.saturating_sub(1), text, style);
    put(frame, x, y, end, "…", style)
}

/// Writes text that ends at the given column and returns the one where it starts
pub fn put_right(
    frame: &mut Frame,
    start: u16,
    y: u16,
    end: u16,
    text: &str,
    style: impl Into<Style>,
) -> u16 {
    let x = end.saturating_sub(width(text)).max(start);
    put(frame, x, y, end, text, style);
    x
}

pub fn put_centered(frame: &mut Frame, area: Rect, text: &str, style: impl Into<Style>) {
    let x = area.x + area.width.saturating_sub(width(text)) / 2;
    put(frame, x, area.y, area.right(), text, style);
}

/// Columns that the text takes up
pub fn width(text: &str) -> u16 {
    u16::try_from(text.width()).unwrap_or(u16::MAX)
}

/// Fit the end of a text field without repeatedly measuring a long paste.
pub(super) fn visible_tail(text: &str, columns: u16) -> &str {
    let room = usize::from(columns);
    let mut used = 0;
    let mut start = text.len();
    for (idx, chr) in text.char_indices().rev() {
        used += UnicodeWidthChar::width(chr).unwrap_or(0);
        if used > room {
            break;
        }
        start = idx;
    }
    &text[start..]
}

/// Clears an area and gives it a color
pub fn fill(frame: &mut Frame, area: Rect, color: Color) {
    let area = area.intersection(frame.area());
    let buffer = frame.buffer_mut();
    for position in area.positions() {
        let cell = &mut buffer[position];
        cell.reset();
        cell.bg = color;
    }
}

/// Hide slivers of the test beside a nearly full-width dialog. Keep the
/// backdrop on wider screens where whole words can still be seen.
pub(super) fn draw_overlay(frame: &mut Frame, area: Rect, theme: &Theme) {
    let stage = super::layout::stage(frame.area());
    let exposed = stage.width.saturating_sub(area.width);
    if exposed == 0 {
        return draw_box(frame, area, theme);
    }
    if exposed < 2 * width(crate::constants::APP_NAME) {
        fill(
            frame,
            Rect {
                y: area.y,
                height: area.height,
                ..stage
            },
            theme.bg(),
        );
    } else {
        // At minimum height the dialog itself may need the first or last row.
        let (title, _, hints) = super::layout::anchors(stage);
        for row in [title, hints] {
            if area.intersects(row) {
                fill(frame, row, theme.bg());
            }
        }
    }
    draw_box(frame, area, theme);
}

/// Clears an area and draws a box without lines. The first and the last row are half as high as
/// the others, so that the space around the content looks the same on all sides. Terminal.app can
/// not draw the last one without a line above or below it, so there all of them have the same height.
pub fn draw_box(frame: &mut Frame, area: Rect, theme: &Theme) {
    fill(frame, area, theme.surface());
    if is_terminal_app() {
        return;
    }
    for (y, edge) in [(area.y, '▄'), (area.bottom().saturating_sub(1), '▀')] {
        let row = Rect::new(area.x, y, area.width, 1);
        fill(frame, row, theme.bg());
        for x in area.left()..area.right() {
            frame.put(x, y, edge, Ink::new(theme.surface()));
        }
    }
}

/// What a key does
#[derive(Debug, Clone)]
pub struct Hint {
    /// Keys that go together, such as `←→`, are a single one
    pub key: String,
    pub label: &'static str,
}

/// Keep every key in a chord recognizable when its modifiers take up too much room.
pub(super) fn abbreviate_keys(keys: &str) -> String {
    keys.replace("ctrl+", "C-")
        .replace("alt+", "A-")
        .replace("shift+", "S-")
        .replace("backspace", "bksp")
}

impl Hint {
    /// The keys for these actions, which may be different ones for everybody
    pub fn new(ctx: InputContext, actions: &[Action], label: &'static str) -> Self {
        Self {
            key: keymap().hint(ctx, actions),
            label,
        }
    }

    /// For what is not about a single key
    pub fn text(key: &str, label: &'static str) -> Self {
        let key = key.to_string();
        Self { key, label }
    }

    pub fn width(&self) -> u16 {
        width(&self.key) + 1 + width(self.label)
    }

    pub fn render(&self, frame: &mut Frame, x: u16, y: u16, key: impl Into<Style>, label: Color) {
        let end = x + self.width();
        let x = put(frame, x, y, end, &self.key, key) + 1;
        put(frame, x, y, end, self.label, label);
    }
}

/// Renders as many of the hints as there is space for, starting with the first ones. Together they
/// reach from the left to the right edge, like everything else in the column.
pub fn render_hints(frame: &mut Frame, area: Rect, key: Color, label: Color, hints: &[Hint]) {
    const MIN_GAP: u16 = 2;
    let mut total = 0;
    let mut count = 0;
    // there may be nothing that does it
    let hints = hints.iter().filter(|hint| !hint.key.is_empty());
    for hint in hints.clone() {
        let gaps = MIN_GAP * count;
        if total + gaps + hint.width() > area.width {
            break;
        }
        total += hint.width();
        count += 1;
    }

    let slack = area.width - total;
    let mut used = 0;
    for (idx, hint) in (0..count).zip(hints) {
        // what is left over is spread out, so that no gap is more than one wider than another
        let gaps = (slack * idx).checked_div(count - 1).unwrap_or(0);
        hint.render(frame, area.x + used + gaps, area.y, key, label);
        used += hint.width();
    }
}

/// Splits text into lines at the spaces. A word that does not fit on a line is split too.
pub fn wrap_text(text: &str, max_width: u16) -> Vec<String> {
    let max_width = usize::from(max_width.max(1));
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = &mut lines[..].last_mut().expect("there is always a line");
        if !line.is_empty() {
            if line.width() + 1 + word.width() <= max_width {
                line.push(' ');
            } else {
                lines.push(String::new());
            }
        }
        for chr in word.chars() {
            let line = lines.last_mut().expect("there is always a line");
            if line.width() + chr.width().unwrap_or(0) > max_width && !line.is_empty() {
                lines.push(chr.to_string());
            } else {
                line.push(chr);
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_paste_keeps_the_last_complete_characters_in_view() {
        let text = format!("{}中文7", "8".repeat(70_000));
        assert_eq!(visible_tail(&text, 5), "中文7");
        assert_eq!(visible_tail(&text, 4), "文7");
        assert_eq!(visible_tail(&text, 0), "");
    }

    #[test]
    fn test_wrap_text() {
        assert_eq!(wrap_text("aa bb cc", 5), ["aa bb", "cc"]);
        assert_eq!(wrap_text("aa bbbbbbb", 4), ["aa", "bbbb", "bbb"]);
        assert_eq!(wrap_text("日本 語", 5), ["日本", "語"]);
        assert_eq!(wrap_text("", 5), [""]);
    }
}
