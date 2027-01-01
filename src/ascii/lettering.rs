//! Hand-drawn, nine-row lettering shared by the speedometer and the tier insignia.
use super::{Canvas, Rhythm};
use crate::common::color::{mix, mix_to_contrast};

// English leaderboard PBs. 15s and 60s are the measured anchors. The other
// durations are modeled, including the length of a words or quote test.
// See docs/ascii-art.md for the distribution and rationale.
const LETTERS: &[u8; 7] = b"FEDCBAS";
const SPRINT: [u32; 7] = [0, 40, 60, 90, 130, 180, 230];
const MINUTE: [u32; 7] = [0, 30, 50, 70, 110, 150, 200];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Grade {
    index: usize,
    next: Option<u32>,
}

impl Grade {
    pub(super) fn letter(self) -> char {
        LETTERS[self.index] as char
    }

    pub(super) fn compact(self) -> String {
        let letter = self.letter();
        match self.next {
            Some(n) => format!("{letter} · {} at {n} wpm", LETTERS[self.index + 1] as char),
            None => letter.to_string(),
        }
    }

    pub(super) fn label(self) -> String {
        match self.next {
            Some(n) => format!("next {} at {n} wpm", LETTERS[self.index + 1] as char),
            None => "S tier".to_owned(),
        }
    }
}

/// Every doubling takes the same amount off the target, from 15s through 120s.
pub(super) fn grade(wpm: u32, seconds: f64) -> Grade {
    let fraction = (seconds.clamp(15., 120.) / 15.).log2() / 2.;
    for i in 1..LETTERS.len() {
        let target =
            (f64::from(SPRINT[i]) - fraction * f64::from(SPRINT[i] - MINUTE[i])).round() as u32;
        if wpm < target {
            return Grade {
                index: i - 1,
                next: Some(target),
            };
        }
    }
    Grade {
        index: LETTERS.len() - 1,
        next: None,
    }
}

type Glyph = [&'static str; 9];

#[rustfmt::skip]
const RANKS: [Glyph; 7] = [
    ["#######","#######","##.....","##.....","######.","######.","##.....","##.....","##....."],
    ["#######","#######","##.....","##.....","######.","##.....","##.....","#######","#######"],
    ["#####..","######.","##...##","##...##","##...##","##...##","##...##","######.","#####.."],
    [".######","#######","##.....","##.....","##.....","##.....","##.....","#######",".######"],
    ["######.","#######","##...##","##...##","######.","##...##","##...##","#######","######."],
    ["..###..",".#####.","##...##","##...##","#######","#######","##...##","##...##","##...##"],
    [".######","#######","##.....","######.",".#####.",".######",".....##","#######","######."],
];

#[rustfmt::skip]
const DIGITS: [Glyph; 10] = [
    [".#####.","#######","##...##","##...##","##...##","##...##","##...##","#######",".#####."],
    ["..###",".####","#####","..###","..###","..###","..###","..###","..###"],
    ["######.","#######",".....##","....###",".#####.","###....","##.....","#######","#######"],
    ["######.","#######",".....##",".....##","..####.",".....##",".....##","#######","######."],
    ["...####","..#####",".###.##","###..##","##...##","#######","#######",".....##",".....##"],
    ["#######","#######","##.....","######.","#######",".....##",".....##","#######","######."],
    [".######","#######","##.....","######.","#######","##...##","##...##","#######",".#####."],
    ["#######","#######",".....##","....###","...###.","..###..",".###...","###....","##....."],
    [".#####.","#######","##...##","##...##",".#####.","##...##","##...##","#######",".#####."],
    [".#####.","#######","##...##","##...##","#######",".######",".....##","#######","######."],
];

/// Sample at pixel centers, so the two legs of a letter stay equally heavy.
fn glyph(rows: &Glyph, width: i32, height: i32, mut dot: impl FnMut(i32, i32)) {
    for y in 0..height {
        let row = rows[((2 * y + 1) * 9 / (2 * height)) as usize].as_bytes();
        for x in 0..width {
            let column = if width == 5 && row.len() == 7 {
                [0, 1, 3, 5, 6][x as usize]
            } else {
                (2 * x + 1) as usize * row.len() / (2 * width) as usize
            };
            if row[column] == b'#' {
                dot(x, y);
            }
        }
    }
}

pub(super) fn slipstream(c: &mut Canvas, wpm: u32, rhythm: &Rhythm) {
    let p = c.colors;
    let (w, h) = (c.width, c.height);
    let text = wpm.to_string();
    let n = text.len() as i32;
    let gap = if w >= 28 { 2 } else { 1 };
    let lean = (2 + wpm.min(180) as i32 / 30)
        .min(h / 4)
        .min(w / 6)
        .min((w - 7 * n).max(0));
    let width = ((w - lean - (n - 1) * gap - 1) / n).min(h * 7 / 16).max(1);
    let height = (width * 2).clamp(9, h * 2 / 3 + 1);
    let digit_width = |v| {
        if v == b'1' && width > 5 {
            (width * 5 + 3) / 7
        } else {
            width
        }
    };
    let span = text.bytes().map(digit_width).sum::<i32>() + (n - 1) * gap + lean;
    let mut left = ((w - span + 1) * 2 / 3).max(0);
    let top = (h - height) / 2;
    let band = height * 2 / 3;
    let accent = mix_to_contrast(p.main, p.fg, p.bg, 4.);
    for (i, digit) in text.bytes().enumerate() {
        let dw = digit_width(digit);
        if i == 0 {
            for y in (2..height).step_by(4) {
                let t = f64::from(y) / f64::from(height);
                let back = left + lean * (height - 1 - y) / (height - 1);
                let len = (f64::from(back - 1) * (0.80 + rhythm.at(t))).round() as i32;
                if len >= 2 {
                    c.line(
                        back - len - 1,
                        top + y,
                        len,
                        if y < band { p.dim } else { accent },
                    );
                }
            }
        }
        glyph(&DIGITS[(digit - b'0') as usize], dw, height, |x, y| {
            let xx = left + x + (lean * (height - 1 - y) + height / 2) / (height - 1);
            let color = if y < band { p.fg } else { accent };
            c.dot(xx, top + y, color);
        });
        left += dw + gap;
    }
}

/// A shield with a progressively larger set of wings. The central letter and
/// the next target remain readable independently of the theme's palette.
pub(super) fn badge(c: &mut Canvas, grade: Grade) {
    let p = c.colors;
    let w = c.width;
    let center = (w - 1) / 2;
    let rank = grade.index as i32;
    let gold = grade.next.is_none();
    let crown = gold && c.height >= 24;
    let top = if crown { 4 } else { 0 };
    let h = c.height - 4 - top; // a clear line before the next target
    let edge = match rank {
        0 | 1 => p.dim,
        2 | 3 => p.cool,
        4 => p.blue,
        5 => p.main,
        _ => mix_to_contrast(if p.light { p.warm } else { p.white }, p.main, p.bg, 4.0),
    };
    let color = if gold { p.main } else { p.fg };
    let glyph_height = match h {
        8 | 14 => 7, // preserve the middle bar of the E at the smallest sizes
        16.. => (h / 2).clamp(9, 19),
        _ => 9,
    };
    let glyph_width = ((glyph_height * 7 + 4) / 9) | 1;
    if h >= 14 {
        let radius = (glyph_width / 2 + 3 + (h / 10)).min(center);
        let base = h - 1;
        let shoulder = (base * 3 / 4).min(base - (radius + 1) / 2);
        if crown {
            for x in -5i32..=5 {
                let cut = x.abs().min(5 - x.abs());
                c.rect(center + x, cut, 1, 3 - cut, p.main);
            }
        }
        let thickness = if h >= 22 { 2 } else { 1 };
        for y in 0..=base {
            let slope = (y - shoulder).max(0);
            let r = if y <= shoulder {
                radius
            } else {
                radius - (radius * slope / (base - shoulder))
            };
            let border = if y > shoulder { 3 } else { thickness };
            let tone = if y < shoulder {
                edge
            } else {
                mix(edge, p.bg, 0.22)
            };
            let corner = (thickness - y).max(0);
            let y = y + top;
            if y < top + thickness || r < border {
                c.line(center - r + corner, y, 2 * (r - corner) + 1, tone);
            } else {
                c.line(center - r, y, border, tone);
                c.line(center + r - border + 1, y, border, tone);
            }
        }
        let feathers = (rank - 1).clamp(0, 4);
        let reach = (center - radius - 1).max(0);
        for i in 0..feathers {
            let len = (reach * (rank + 3) / 8 - i).clamp(reach.min(1), reach);
            let y = top + h / 4 + i * (h / 9).max(2);
            let feather = if gold && i % 2 == 0 { p.main } else { edge };
            for j in 0..(h / 12).max(1) {
                c.line(center - radius - len - 1 + j, y + j, len - j, feather);
                c.line(center + radius + 2, y + j, len - j, feather);
            }
        }
    }
    let start =
        top + (h - glyph_height) / 2 - i32::from(h >= 14) - i32::from(h >= 20 && h % 2 == 0);
    glyph(&RANKS[grade.index], glyph_width, glyph_height, |x, y| {
        c.dot(center - glyph_width / 2 + x, start + y, color);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_cutoffs_and_one_below() {
        for (seconds, targets) in [
            (15, SPRINT),
            (30, [0, 35, 55, 80, 120, 165, 215]),
            (60, MINUTE),
            (120, [0, 25, 45, 60, 100, 135, 185]),
        ] {
            for (i, target) in targets.into_iter().enumerate() {
                assert_eq!(grade(target, seconds as f64).index, i);
                if i > 0 {
                    let below = grade(target - 1, seconds as f64);
                    assert_eq!(below.index, i - 1);
                    assert_eq!(below.next, Some(target));
                }
            }
        }
        assert_eq!(grade(319, 15.).next, None);
        assert_eq!(grade(282, 60.).next, None);
        assert_eq!(grade(81, 30.).label(), "next B at 120 wpm");
        assert_eq!(grade(189, 300.).next, None);
        assert_eq!(grade(229, 3.).index, 5);
    }
}
