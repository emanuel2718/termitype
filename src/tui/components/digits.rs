//! Numbers that can be read from the other side of the room

use crate::tui::{helpers::put, screen::Frame};
use ratatui::style::Color;

type Glyphs<const HEIGHT: usize> = [[&'static str; HEIGHT]; 10];

#[rustfmt::skip]
const LARGE: Glyphs<5> = [
    ["▟████▙", "██  ██", "██  ██", "██  ██", "▜████▛"],
    ["▟██ ",   " ██ ",   " ██ ",   " ██ ",   "████"],
    ["█████▙", "    ██", "▟████▛", "██    ", "██████"],
    ["█████▙", "    ██", " ████▌", "    ██", "█████▛"],
    ["██  ██", "██  ██", "▜█████", "    ██", "    ██"],
    ["██████", "██    ", "█████▙", "    ██", "█████▛"],
    ["▟█████", "██    ", "█████▙", "██  ██", "▜████▛"],
    ["██████", "    ██", "   ▟█▛", "  ▟█▛ ", "  ██  "],
    ["▟████▙", "██  ██", "▐████▌", "██  ██", "▜████▛"],
    ["▟████▙", "██  ██", "▜█████", "    ██", "█████▛"],
];

/// They stand on the bottom of the last row, like the text next to them
#[rustfmt::skip]
const SMALL: Glyphs<3> = [
    ["▄▄▄", "█ █", "█▄█"],
    ["▄▄ ", " █ ", "▄█▄"],
    ["▄▄▄", "▄▄█", "█▄▄"],
    ["▄▄▄", " ▄█", "▄▄█"],
    ["▄ ▄", "█▄█", "  █"],
    ["▄▄▄", "█▄▄", "▄▄█"],
    ["▄▄▄", "█▄▄", "█▄█"],
    ["▄▄▄", "  █", "  █"],
    ["▄▄▄", "█▄█", "█▄█"],
    ["▄▄▄", "█▄█", "▄▄█"],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Small,
    Large,
}

impl Size {
    pub const fn height(self) -> u16 {
        match self {
            Self::Small => 3,
            Self::Large => 5,
        }
    }

    const fn gap(self) -> u16 {
        match self {
            Self::Small => 1,
            Self::Large => 2,
        }
    }

    fn glyph(self, digit: usize) -> &'static [&'static str] {
        match self {
            Self::Small => &SMALL[digit],
            Self::Large => &LARGE[digit],
        }
    }
}

fn glyphs(number: u32, size: Size) -> impl Iterator<Item = &'static [&'static str]> {
    number
        .to_string()
        .into_bytes()
        .into_iter()
        .map(move |digit| size.glyph(usize::from(digit - b'0')))
}

fn glyph_width(glyph: &[&str]) -> u16 {
    glyph[0].chars().count() as u16
}

pub fn width(number: u32, size: Size) -> u16 {
    let glyphs: u16 = glyphs(number, size)
        .map(|glyph| glyph_width(glyph) + size.gap())
        .sum();
    glyphs - size.gap()
}

/// Returns the column after the number
pub fn render(frame: &mut Frame, x: u16, y: u16, number: u32, size: Size, color: Color) -> u16 {
    let mut x = x;
    for glyph in glyphs(number, size) {
        render_glyph(frame, x, y, glyph, color);
        x += glyph_width(glyph) + size.gap();
    }
    x - size.gap()
}

fn render_glyph(frame: &mut Frame, x: u16, y: u16, glyph: &[&str], color: Color) {
    for (row, y) in glyph.iter().zip(y..) {
        put(frame, x, y, u16::MAX, row, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_glyphs_are_rectangular() {
        for size in [Size::Small, Size::Large] {
            for digit in 0..10 {
                let glyph = size.glyph(digit);
                assert_eq!(glyph.len(), usize::from(size.height()));
                for row in glyph {
                    assert_eq!(row.chars().count() as u16, glyph_width(glyph), "{digit}");
                }
            }
        }
    }

    #[test]
    fn test_width() {
        assert_eq!(width(104, Size::Large), 4 + 2 + 6 + 2 + 6);
        assert_eq!(width(7, Size::Small), 3);
        assert_eq!(width(98, Size::Small), 7);
    }
}
