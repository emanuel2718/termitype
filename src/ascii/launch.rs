//! The same little terminal from the desk to orbit. A row here is half a character high.

use super::{Canvas, Palette, Rhythm};
use crate::common::color::mix;
use ratatui::style::Color;

const LIFT_KEYS: u32 = 35;
const TAKE_OFF: u32 = 55;
const CLIMB: u32 = 105;
const SPACE: u32 = 125;
const ORBIT: u32 = 150;
const RAINBOW: u32 = 250;

/// The case stays centered as the keyboard gives way to the two engines.
struct Monitor {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    face: Color,
    side: Color,
    seam: Color,
    prompt: Color,
}

pub(super) fn draw(canvas: &mut Canvas, wpm: u32, rhythm: &Rhythm) {
    let (w, h) = (canvas.width, canvas.height);
    let width = ((w * 5 + 6) / 12 + 8 + (w - 40).max(0) / 2).min(w - 4);
    let height = (h / 2).clamp(8, 20);
    let lift = wpm.saturating_sub(TAKE_OFF).min(70) as i32;
    let top = match wpm {
        ..LIFT_KEYS => h - height - (h / 5).max(if h >= 26 { 6 } else { 3 }),
        LIFT_KEYS..TAKE_OFF => h - height - h / 4,
        _ => (h / 4 - (h * lift + 175) / 350).min(h - height - 3),
    };
    let Palette {
        white,
        fg,
        bg,
        dim,
        main,
        ink,
        light,
        ..
    } = canvas.colors;
    let monitor = Monitor {
        x: (w - width) / 2,
        y: top.max(if h < 18 { 0 } else { 2 }),
        width,
        height,
        face: mix(white, fg, if light { 0.16 } else { 0.45 }),
        side: mix(bg, fg, if light { 0.57 } else { 0.44 }),
        seam: mix(ink, dim, if light { 0.4 } else { 0.68 }),
        prompt: if light { mix(main, white, 0.35) } else { main },
    };
    if wpm < TAKE_OFF {
        desk(canvas, &monitor, wpm, rhythm);
    } else {
        launch(canvas, &monitor, wpm, rhythm);
    }
    display(canvas, &monitor, wpm);
}

/// A one-pixel bevel at the smallest sizes, two on the full CRT.
fn bevel(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, radius: i32, color: Color) {
    for i in 0..h {
        let inset = (radius - i.min(h - 1 - i)).max(0);
        c.line(x + inset, y + i, w - 2 * inset, color);
    }
}

fn display(c: &mut Canvas, m: &Monitor, wpm: u32) {
    let p = c.colors;
    let (x, y, w, h) = (m.x, m.y, m.width, m.height);
    let detail = h >= 13 && w >= 19;
    let rim = mix(m.face, m.side, 0.25);
    let side = if detail { w / 6 } else { 2 };
    let radius = if detail { 2 } else { 1 };
    bevel(c, x, y, w, h, radius, p.ink);
    bevel(c, x, y, w, h - 1, radius, m.side);
    c.line(x + radius, y, w - 2 * radius, p.white);
    for i in (h / 3..h - 4).step_by(2) {
        c.line(x + 1, y + i, side - 1, m.seam);
    }
    let (x, w) = (x + side, w - side);
    bevel(c, x, y, w, h - 1, radius, rim);
    bevel(c, x, y, w, h - radius, radius, m.face);
    c.line(x + radius, y, w - 2 * radius, p.white);
    c.rect(x, y + radius, 1, h - 3 * radius, p.white);
    c.line(x + 1, y + h - 1, w - 2, m.seam);
    if detail {
        bevel(c, x + 1, y + 1, w - 2, h - 4, 2, p.white);
        bevel(c, x + 1, y + 1, w - 2, h - 5, 2, m.seam);
        c.line(x + 2, y + h - 3, 4, m.seam);
        c.dot(x + w - 4, y + h - 3, p.ink);
    }
    c.dot(
        x + w - 3,
        y + h - radius - 1,
        if wpm < LIFT_KEYS { p.red } else { p.cool },
    );

    // Inset glass and the reflection in its upper left corner.
    let (x, y, w, h) = (x + radius, y + radius, w - 2 * radius, h - 3 * radius);
    bevel(c, x, y, w, h, radius, p.ink);
    if detail && h >= 10 {
        let shine = mix(p.ink, p.cool, 0.20);
        c.line(x + 2, y + 1, 3, shine);
        c.dot(x + 1, y + 2, shine);
    }
    let r = if w >= 18 && h >= 12 { 3 } else { radius };
    let stride = 2 * r + 1;
    let arrows = if wpm >= SPACE { 2 } else { 1 };
    let pitch = stride.min(w - stride - 4);
    let offset = stride + (arrows - 1) * pitch;
    let cursor = (w - offset - 2).min(stride);
    let x = x + (w - offset - cursor) / 2;
    let y = y + (h - stride) / 2;
    for a in 0..arrows {
        for i in 0..stride {
            c.line(x + a * pitch + r - (i - r).abs(), y + i, r, m.prompt);
        }
    }
    c.line(x + offset, y + stride - 1, cursor, m.prompt);
}

fn star(c: &mut Canvas, x: i32, y: i32, color: Color) {
    c.line(x - 1, y, 3, color);
    c.rect(x, y - 1, 1, 3, color);
}

fn desk(c: &mut Canvas, m: &Monitor, wpm: u32, rhythm: &Rhythm) {
    let (w, h, p) = (c.width, c.height, c.colors);
    let y = h - if h >= 26 { 6 } else { 3 };
    let bottom = m.y + m.height;
    c.rect(m.x + 3, bottom, m.width - 6, y - bottom, m.seam);
    c.line(m.x, y, m.width, m.face);
    c.rect(m.x - 1, y + 1, m.width + 2, 2, m.side);
    for i in (0..m.width).step_by(2) {
        c.dot(m.x + i, y + 1, p.white);
        c.dot(m.x + i, y + 2, m.seam);
    }
    c.line(w / 2 - 4, y + 2, 7, p.white);
    c.line(m.x + m.width - 3, y + 2, 3, p.red);
    if h >= 26 {
        c.line(m.x - 1, y + 3, m.width + 2, m.side);
        c.line(1, h - 2, w - 2, m.seam);
        c.line(5, h - 1, w - 10, mix(p.bg, p.ink, 0.6));
    }
    if wpm < LIFT_KEYS && m.x >= 7 && h >= 26 {
        // Coffee to the left of the keyboard and a plant on the right.
        c.rect(1, h - 7, 5, 5, p.main);
        c.line(1, h - 7, 5, p.white);
        c.line(1, h - 3, 5, p.warm);
        c.rect(0, h - 6, 1, 3, p.main);
        c.dot(2, h - 9, p.dim);
        c.dot(3, h - 10, p.dim);
        c.dot(3, h - 11, p.dim);
        c.line(w - 7, h - 6, 7, m.face);
        c.rect(w - 6, h - 5, 5, 3, p.warm);
        c.line(w - 5, h - 3, 3, p.main);
        c.rect(w - 4, h - 11, 1, 5, p.cool);
        c.rect(w - 3, h - 13, 2, 3, p.cool);
        c.rect(w - 6, h - 10, 2, 2, p.cool);
        c.dot(w - 7, h - 11, p.cool);
        c.dot(w - 3, h - 8, p.cool);
        c.line(w - 2, h - 9, 2, p.cool);
    }
    if wpm < LIFT_KEYS && m.y >= 5 {
        star(c, (m.x - 2).max(1), m.y - 3, p.main);
    }
    // The lights above the desk become airborne keys.
    let keys = ((w - 4) / 4).min(6);
    for i in 0..keys {
        let t = f64::from(i) / f64::from(keys - 1);
        let rise = (rhythm.at(t) * 6.0).round() as i32;
        if wpm >= LIFT_KEYS && m.y >= 4 {
            let x = (t * f64::from(w - 8)).round() as i32 + 3;
            let y = (m.y - 5 - rise).clamp(0, m.y - 4);
            c.rect(x, y, 3, 3, m.side);
            c.rect(x, y, 3, 2, if i % 3 == 0 { p.main } else { m.face });
            c.dot(x + 1, y, p.ink);
        } else if m.y > 1 {
            let x = m.x + 1 + (t * f64::from(m.width - 3)).round() as i32;
            let len = (2 + rise).clamp(1, m.y - 1);
            c.rect(
                x,
                m.y - 1 - len,
                1,
                len,
                if i % 3 == 0 { p.main } else { p.dim },
            );
        }
    }
}

fn launch(c: &mut Canvas, m: &Monitor, wpm: u32, rhythm: &Rhythm) {
    let (w, h, p) = (c.width, c.height, c.colors);
    let bottom = m.y + m.height;
    let space = h - bottom;
    let planet = wpm >= ORBIT && m.x >= 7;
    if planet {
        c.line(2, 1, 3, m.prompt);
        c.line(1, 2, 5, m.prompt);
        c.line(1, 3, 5, p.warm);
        c.line(2, 4, 3, p.warm);
        c.line(0, 3, 5, p.fg);
        c.line(4, 2, 3, p.fg);
    } else if wpm >= ORBIT && m.x >= 4 {
        c.rect(1, 1, 2, 3, m.prompt);
        c.line(0, 2, 4, p.fg);
    } else if m.x >= 3 {
        star(c, m.x / 2, 3, p.main);
    }
    if m.x >= 4 {
        let streak = if wpm >= CLIMB { 3 } else { 1 };
        c.rect(w - 2, h / 4, 1, streak, p.dim);
        c.rect(w - m.x + 1, 1, 1, streak, p.fg);
        if m.x >= 5 && wpm < CLIMB {
            star(c, 2, h / 3, p.cool);
        } else if bottom >= 16 {
            c.rect(1, (h / 3).min(bottom - 10), 1, streak, p.cool);
        }
        if space >= 12 {
            star(c, w - 3, h - 5, p.cool);
        }
    }
    for sign in [-1, 1] {
        let edge = if sign < 0 { m.x } else { m.x + m.width - 1 };
        let fin = (m.x - 1).min(5);
        let depth = (if wpm >= CLIMB { 8 } else { 6 }).min(m.height - 3);
        for i in 1..=fin {
            let x = edge + sign * i;
            let y = bottom - depth + i;
            c.rect(x, y, 1, depth + 1 - (i * 3 + 2) / 5, p.red);
            c.rect(x, y, 1, 2, p.warm);
        }
        let jet = m.x + m.width / 2 + sign * (m.width / 4);
        exhaust(c, m, jet, sign, wpm, rhythm);
    }
    if wpm >= SPACE || space < 6 {
        return;
    }
    // Trace the run along the top of the cloud bank. Leave the nozzles clear.
    let clouds = 5.4 - f64::from(wpm - TAKE_OFF).min(65.0) * 4.0 / 65.0;
    for x in 0..w {
        let t = f64::from(x) / f64::from(w - 1);
        let crest = 0.57 + 0.43 * (t * std::f64::consts::TAU * 2.0).cos();
        let rise = (clouds * crest + rhythm.at(t) * 11.0 + 0.55).round() as i32;
        let z = rise.min(space - 4);
        if z > 0 {
            c.dot(x, h - z, mix(p.blue, p.fg, 0.55));
            if z > 1 {
                c.dot(x, h - z + 1, mix(p.blue, p.bg, 0.63));
                c.rect(x, h - z + 2, 1, z - 2, mix(p.blue, p.bg, 0.85));
            }
        }
    }
}

fn exhaust(c: &mut Canvas, m: &Monitor, x: i32, sign: i32, wpm: u32, rhythm: &Rhythm) {
    let p = c.colors;
    let y = m.y + m.height;
    let radius = if m.width >= 19 { 3 } else { 2 };
    let width = 2 * radius + 1;
    let lip = if c.height - y >= 6 { 3 } else { 1 };
    if lip == 3 {
        c.line(x - radius, y, width, m.seam);
        c.line(x - radius + 1, y + 1, width - 2, m.side);
        c.line(x - radius, y + 2, width, p.ink);
    }
    c.line(x - radius + 1, y + lip - 1, width - 2, m.prompt);
    let room = c.height - y - lip;
    for i in -radius..=radius {
        // The first half of the run feeds the left engine, the second feeds the right.
        let sample = i + radius + if sign > 0 { width } else { 0 };
        let t = f64::from(sample) / f64::from(2 * width - 1);
        let depth = f64::from(room) * (1.0 - f64::from(i.abs()) * 0.22);
        let len = (depth + 0.7 + rhythm.at(t) * 6.8).round() as i32;
        for j in 0..len.clamp(1, room) {
            let distance = f64::from(j) / depth;
            let color = if distance < 0.35 && i.abs() < 2 {
                p.white
            } else if distance < 0.74 {
                m.prompt
            } else if distance < 0.9 {
                p.warm
            } else {
                p.red
            };
            c.dot(x + i, y + lip + j, color);
        }
    }
    if wpm >= RAINBOW {
        let start = 2.min(room - 1);
        let stripe = radius - 1;
        for (i, color) in [(-1, p.red), (0, m.prompt), (1, p.cool)] {
            c.rect(
                x + stripe * i - stripe / 2,
                y + lip + start,
                stripe,
                room - start,
                color,
            );
        }
    }
}
