use crate::{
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

/// Clears an area and draws a box without lines. The first and the last row are half as high as
/// the others, so that the space around the content looks the same on all sides.
pub fn draw_box(frame: &mut Frame, area: Rect, theme: &Theme) {
    fill(frame, area, theme.surface());
    for (y, edge) in [(area.y, '▄'), (area.bottom().saturating_sub(1), '▀')] {
        let row = Rect::new(area.x, y, area.width, 1);
        fill(frame, row, theme.bg());
        for x in area.left()..area.right() {
            frame.put(x, y, edge, Ink::new(theme.surface()));
        }
    }
}

/// What a key does
#[derive(Debug, Clone, Copy)]
pub struct Hint {
    pub keys: &'static [&'static str],
    pub label: &'static str,
    /// It is what is going on already
    pub is_active: bool,
}

impl Hint {
    pub const fn new(keys: &'static [&'static str], label: &'static str) -> Self {
        Self {
            keys,
            label,
            is_active: false,
        }
    }

    fn width(&self) -> u16 {
        let keys: u16 = self.keys.iter().map(|key| width(key) + 3).sum();
        keys + width(self.label)
    }
}

/// Renders as many of the hints as there is space for, starting with the first ones.
///
/// Keys look like the caps of a keyboard, for which it takes a color that is not the background.
pub fn render_hints(frame: &mut Frame, area: Rect, theme: &Theme, cap: Color, hints: &[Hint]) {
    const GAP: u16 = 3;
    let mut total = 0;
    let mut count = 0;
    for hint in hints {
        let gap = if count > 0 { GAP } else { 0 };
        if total + gap + hint.width() > area.width {
            break;
        }
        total += gap + hint.width();
        count += 1;
    }

    let end = area.right();
    let mut x = area.x + (area.width - total) / 2;
    for hint in &hints[..count] {
        let color = if hint.is_active {
            theme.main()
        } else {
            theme.sub()
        };
        for key in hint.keys {
            let cap = Style::new().fg(color).bg(cap);
            x = put(frame, x, area.y, end, " ", cap);
            x = put(frame, x, area.y, end, key, cap);
            x = put(frame, x, area.y, end, " ", cap) + 1;
        }
        x = put(frame, x, area.y, end, hint.label, color) + GAP;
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
    fn test_wrap_text() {
        assert_eq!(wrap_text("aa bb cc", 5), ["aa bb", "cc"]);
        assert_eq!(wrap_text("aa bbbbbbb", 4), ["aa", "bbbb", "bbb"]);
        assert_eq!(wrap_text("日本 語", 5), ["日本", "語"]);
        assert_eq!(wrap_text("", 5), [""]);
    }
}
