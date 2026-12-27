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

/// As little of the way from one color to the other as it takes to get this contrast to the
/// background. All of it if even that is not enough.
pub fn mix_to_contrast(from: Color, to: Color, bg: Color, wanted: f64) -> Color {
    if contrast(from, bg) >= wanted {
        return from;
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..8 {
        let middle = (low + high) / 2.0;
        if contrast(mix(from, to, middle), bg) < wanted {
            low = middle;
        } else {
            high = middle;
        }
    }
    mix(from, to, high)
}

/// How far apart two colors are, squared
pub fn difference(a: Color, b: Color) -> u32 {
    match (a, b) {
        (Color::Rgb(r, g, b), Color::Rgb(r2, g2, b2)) => [(r, r2), (g, g2), (b, b2)]
            .map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
            .iter()
            .sum(),
        (a, b) => u32::from(a != b),
    }
}

/// How far a color is from being gray
pub fn colorfulness(color: Color) -> u8 {
    match color {
        Color::Rgb(r, g, b) => r.max(g).max(b) - r.min(g).min(b),
        _ => u8::MAX,
    }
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

    #[test]
    fn test_mix_to_contrast() {
        for wanted in [1.2, 3.0, 7.0, 20.0] {
            let color = mix_to_contrast(BLACK, WHITE, BLACK, wanted);
            let contrast = contrast(color, BLACK);
            assert!(contrast >= wanted && contrast < wanted * 1.1, "{contrast}");
        }
        assert_eq!(mix_to_contrast(WHITE, BLACK, BLACK, 3.0), WHITE);
        assert_eq!(mix_to_contrast(BLACK, WHITE, WHITE, 3.0), BLACK);
        assert_eq!(mix_to_contrast(BLACK, BLACK, BLACK, 3.0), BLACK);
    }
}
