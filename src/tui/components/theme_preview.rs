//! What a theme looks like in use: the app itself, only smaller

use crate::{
    common::color::mix,
    theme::Theme,
    tui::{
        helpers::{fill, put, put_centered, put_right, width, wrap_text},
        layout::centered_rect,
        screen::{Canvas, Frame, Ink},
    },
};
use ratatui::{layout::Rect, style::Style};

const TEXT: &str = "small steps every day will take you further than one great leap, so breathe \
                    and look ahead";
/// How much of the text is typed, and the letter that was wrong
const TYPED: usize = 57;
const TYPO: usize = 39;

/// Speeds of a test that went well, relative to the height of the chart
const SPEEDS: [f64; 12] = [
    0.22, 0.46, 0.56, 0.50, 0.62, 0.74, 0.70, 0.66, 0.80, 0.93, 0.90, 0.97,
];
/// How strong the color of the chart is at its edge, and one, two, … rows below that
const GLOW: [f64; 7] = [0.9, 0.5, 0.38, 0.28, 0.19, 0.12, 0.07];
const MIN_CHART_HEIGHT: u16 = 3;
const MAX_CHART_HEIGHT: u16 = 8;

/// The gap between two swatches
const GAP: u16 = 2;

/// A single line on the test background. The real cursor stays in the search field.
pub(super) fn render_sample(frame: &mut Frame, theme: &Theme, area: Rect) {
    let typed = Ink::new(theme.fg());
    let mistake = typed.underlined(theme.error());
    let parts = [
        ("small ", typed),
        ("st", mistake),
        ("e", Ink::new(theme.error()).underlined(theme.error())),
        ("ps", mistake),
        ("▏", Ink::new(theme.main())),
        ("every day", Ink::new(theme.sub())),
    ];
    let total = parts.iter().map(|(part, _)| width(part)).sum::<u16>();
    let sample = centered_rect(total + 4, 1, area);
    fill(frame, sample, theme.bg());
    let mut x = sample.x + 2;
    for (part, ink) in parts {
        for chr in part.chars() {
            frame.put(x, area.y, chr, ink);
            x += 1;
        }
    }
}

/// Returns where the cursor belongs
pub fn render(frame: &mut Frame, theme: &Theme, area: Rect) -> Option<(u16, u16)> {
    let (x, end) = (area.x, area.right());
    let lines = wrap_text(TEXT, area.width);
    // title, progress and text, each with an empty line after it
    let text_height = lines.len() as u16 + 1;
    let mut left = area.height;
    let mut y = area.y;
    let mut has_space = |height: u16| {
        let has_space = left >= height;
        left -= if has_space { height } else { 0 };
        has_space
    };

    let has_text = has_space(2 + text_height);
    let has_title = has_space(2);
    let has_swatches = has_space(3);
    if has_title {
        let title = Style::new().fg(theme.main()).bold();
        let after = put(frame, x, y, end, "termi", title);
        put(frame, after, y, end, "type", title.fg(theme.fg()));
        if area.width >= width("termitype  best 98") {
            let start = put_right(frame, x, y, end, "98", theme.fg());
            put_right(frame, x, y, start - 1, "best", theme.sub());
        }
        y += 2;
        // the space around it is worth more than an even higher chart
        if left > MAX_CHART_HEIGHT {
            y += 1;
            left -= 1;
        }
    }
    let mut cursor = None;
    if has_text {
        let after = put(frame, x, y, end, "12", Style::new().fg(theme.main()).bold());
        put(frame, after + 2, y, end, "96", theme.sub());
        cursor = render_text(frame, theme, Rect { y: y + 2, ..area }, &lines);
        y += 2 + text_height;
    }
    if left > MIN_CHART_HEIGHT {
        let height = (left - 1).min(MAX_CHART_HEIGHT);
        render_chart(frame, theme, Rect { y, height, ..area });
    }
    if has_swatches {
        let y = area.bottom() - 2;
        render_swatches(frame, theme, Rect { y, ..area });
    }
    cursor
}

fn render_text(
    frame: &mut Frame,
    theme: &Theme,
    area: Rect,
    lines: &[String],
) -> Option<(u16, u16)> {
    let word_start = TEXT[..TYPO].rfind(' ').map_or(0, |space| space + 1);
    let word_end = TEXT[TYPO..]
        .find(' ')
        .map_or(TEXT.len(), |space| TYPO + space);
    let mut cursor = None;
    let mut idx = 0;
    for (line, y) in lines.iter().zip(area.y..area.bottom()) {
        for (chr, x) in line.chars().zip(area.x..) {
            let color = match idx {
                TYPO => theme.error(),
                idx if idx < TYPED => theme.fg(),
                _ => theme.sub(),
            };
            let mut ink = Ink::new(color);
            if (word_start..word_end).contains(&idx) {
                ink = ink.underlined(theme.error());
            }
            if idx == TYPED {
                cursor = Some((x, y));
            }
            frame.put(x, y, chr, ink);
            idx += 1;
        }
        // the space that the line break took the place of
        idx += 1;
    }
    cursor
}

/// The speed as a hill that glows at its edge.
///
/// A cell can only have two colors, but block characters split it at any eighth of its height. So
/// the hill is made of layers that are exactly one row thick and all have the shape of its edge.
/// Then no cell ever has to show more than two of them.
fn render_chart(frame: &mut Frame, theme: &Theme, area: Rect) {
    const EIGHTHS: [char; 8] = ['█', '▁', '▂', '▃', '▄', '▅', '▆', '▇'];
    let bg = theme.background();
    let layer = |idx: usize| {
        let strength = GLOW.get(idx).or(GLOW.last()).copied().unwrap_or_default();
        mix(bg, theme.main(), strength)
    };
    for column in 0..area.width {
        let position = f64::from(column) / f64::from(area.width - 1).max(1.0);
        let height = speed_at(position) * f64::from(area.height * 8);
        let height = (height.round() as u16).clamp(1, area.height * 8);
        let x = area.x + column;
        // the edge is this far above the bottom of its row
        let split = EIGHTHS[usize::from(height % 8)];
        for row in 0..height.div_ceil(8) {
            let depth = usize::from(height.div_ceil(8) - 1 - row);
            let y = area.bottom() - 1 - row;
            if let Some(above) = depth.checked_sub(1)
                && split != '█'
            {
                frame.buffer_mut()[(x, y)].bg = layer(above);
            }
            frame.put(x, y, split, Ink::new(layer(depth)));
        }
    }
}

/// Between two speeds it takes the shape of a cosine
fn speed_at(position: f64) -> f64 {
    let position = position.clamp(0.0, 1.0) * (SPEEDS.len() - 1) as f64;
    let idx = (position as usize).min(SPEEDS.len() - 2);
    let share = (1.0 - ((position - idx as f64) * std::f64::consts::PI).cos()) / 2.0;
    SPEEDS[idx] + (SPEEDS[idx + 1] - SPEEDS[idx]) * share
}

/// The colors that matter, and what they are for
fn render_swatches(frame: &mut Frame, theme: &Theme, area: Rect) {
    let swatches = [
        ("main", theme.main()),
        ("text", theme.fg()),
        ("sub", theme.sub()),
        ("error", theme.error()),
        ("best", theme.success()),
    ];
    let count = swatches.len() as u16;
    let longest = swatches
        .iter()
        .map(|(name, _)| width(name))
        .max()
        .unwrap_or_default();
    let gap = (area.width.saturating_sub(longest * count) / (count - 1)).clamp(1, GAP);
    let total = area.width.saturating_sub(gap * (count - 1));
    // Either label all five colors or let the swatches stand on their own.
    let show_labels = total / count >= longest;
    let mut x = area.x;
    for (idx, (name, color)) in (0..count).zip(swatches) {
        // what is left over is spread out, so that the last one ends at the edge
        let end = area.x + total * (idx + 1) / count + gap * idx;
        for x in x..end {
            frame.put(x, area.y, '▄', Ink::new(color));
        }
        if show_labels {
            put_centered(
                frame,
                Rect::new(x, area.y + 1, end - x, 1),
                name,
                theme.sub(),
            );
        }
        x = end + gap;
    }
}
