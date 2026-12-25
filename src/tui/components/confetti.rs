use crate::{
    common::color::mix,
    theme::{Theme, ThemeColor},
    tui::{
        motion,
        screen::{Canvas, Frame, Ink},
    },
};

const SHAPES: [char; 6] = ['▪', '•', '+', '*', '·', '▴'];

/// Two bursts out of the lower corners, `progress` of the way from the first to the last frame.
///
/// The pieces only go where there is nothing else, so that the results stay readable. The space
/// between two words does not count as nothing.
pub fn render(frame: &mut Frame, theme: &Theme, progress: f64) {
    let area = frame.area();
    let (width, height) = (f64::from(area.width), f64::from(area.height));
    let colors = [
        theme.main(),
        theme.success(),
        theme.warning(),
        theme.error(),
        theme.info(),
    ];
    let seconds = progress * motion::CELEBRATE.as_secs_f64();
    let fading = ((progress - 0.65) / 0.35).clamp(0.0, 1.0);

    let count = (u32::from(area.width) * 3 / 2).min(240);
    for piece in 0..count {
        let random = |salt: u32| random(piece, salt);
        let time = seconds - random(0) * 0.25;
        if time <= 0.0 {
            continue;
        }
        // thrown, slowed down by the air, and then falling slowly like paper does
        let reach = width * (0.08 + 0.62 * random(1)) * (1.0 - (-3.0 * time).exp());
        let rise = height * (0.55 + 0.75 * random(2)) * (1.0 - (-4.0 * time).exp());
        let fall = height * (0.22 + 0.2 * random(3)) * time * time;
        let sway = (time * (3.0 + 4.0 * random(4)) + 6.0 * random(5)).sin() * time;
        let x = if piece % 2 == 0 {
            reach + sway
        } else {
            width - 1.0 - reach + sway
        };
        let y = height - rise + fall;
        if x < 0.0 || y < 0.0 || x >= width || y >= height {
            continue;
        }
        let (x, y) = (area.x + x as u16, area.y + y as u16);
        let buffer = frame.buffer_mut();
        let is_blank = |x: u16| {
            // tints of the chart have a different background
            let is_blank = |symbol: &str| symbol == " " || symbol.starts_with(SHAPES);
            buffer
                .cell((x, y))
                .is_none_or(|cell| is_blank(cell.symbol()) && cell.bg == theme.bg())
        };
        if is_blank(x) && is_blank(x + 1) && is_blank(x.wrapping_sub(1)) {
            let color = colors[piece as usize % colors.len()];
            let color = mix(color, theme.get(ThemeColor::Background), fading);
            let shape = SHAPES[piece as usize / 2 % SHAPES.len()];
            frame.put(x, y, shape, Ink::new(color));
        }
    }
}

/// Always the same number from 0 to 1 for the same input
fn random(piece: u32, salt: u32) -> f64 {
    let mut hash = (piece + 1).wrapping_mul(0x9E37_79B9) ^ (salt + 1).wrapping_mul(0x85EB_CA6B);
    hash = (hash ^ (hash >> 15)).wrapping_mul(0x2C1B_3C6D);
    hash = (hash ^ (hash >> 12)).wrapping_mul(0x297A_2D39);
    f64::from(hash ^ (hash >> 15)) / f64::from(u32::MAX)
}
