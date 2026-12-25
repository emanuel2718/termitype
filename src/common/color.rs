//! Arithmetic with colors

use ratatui::style::Color;

/// The color `amount` of the way from one color to the other, where 0 is the first one.
///
/// Colors out of the palette of the terminal can not be mixed because nobody knows what they look
/// like. There is no in-between for them.
pub fn mix(from: Color, to: Color, amount: f64) -> Color {
    let (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) = (from, to) else {
        return if amount < 0.5 { from } else { to };
    };
    let channel = |from: u8, to: u8| {
        let value = f64::from(from) + (f64::from(to) - f64::from(from)) * amount.clamp(0.0, 1.0);
        value.round() as u8
    };
    Color::Rgb(channel(r1, r2), channel(g1, g2), channel(b1, b2))
}

/// How well one color can be read on the other, from 1 to 21.
/// See <https://www.w3.org/TR/WCAG21/#dfn-contrast-ratio>
pub fn contrast(a: Color, b: Color) -> f64 {
    let (Some(a), Some(b)) = (luminance(a), luminance(b)) else {
        return 21.0;
    };
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance(color: Color) -> Option<f64> {
    let Color::Rgb(r, g, b) = color else {
        return None;
    };
    let linear = |channel: u8| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: Color = Color::Rgb(0, 0, 0);
    const WHITE: Color = Color::Rgb(255, 255, 255);

    #[test]
    fn test_mix() {
        assert_eq!(mix(BLACK, WHITE, 0.0), BLACK);
        assert_eq!(mix(BLACK, WHITE, 1.0), WHITE);
        assert_eq!(mix(BLACK, WHITE, 0.5), Color::Rgb(128, 128, 128));
        assert_eq!(mix(BLACK, WHITE, 7.0), WHITE);
        assert_eq!(mix(Color::Red, WHITE, 0.4), Color::Red);
        assert_eq!(mix(Color::Red, WHITE, 0.6), WHITE);
    }

    #[test]
    fn test_contrast() {
        assert!((contrast(BLACK, WHITE) - 21.0).abs() < 1e-9);
        assert!((contrast(WHITE, WHITE) - 1.0).abs() < 1e-9);
        assert_eq!(contrast(BLACK, WHITE), contrast(WHITE, BLACK));
    }
}
