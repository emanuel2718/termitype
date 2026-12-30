//! Draws the logos in `art` with letters, at several sizes, and writes them to `assets/ascii`.
//!
//! ```bash
//! cargo run --release --example draw_art
//! ```
//!
//! A cell of the terminal gets the character that looks the most like what is in that cell of the
//! picture. This happens here, and not in the app, because it takes far longer than a frame may. It
//! also means that every picture can be looked at, and compared, before it gets to anybody.

mod glyphs;
mod svg;

use glyphs::{COLUMNS, GLYPHS, ROWS};
use std::{error::Error, fmt::Write, fs, path::Path};
use svg::{Shape, Svg};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// How many rows to draw a logo with. The app takes the largest that there is space for
const HEIGHTS: [usize; 9] = [22, 20, 18, 16, 14, 12, 10, 8, 6];
/// Wide logos have fewer rows instead. Leaves enough for the text next to it
const MAX_WIDTH: usize = 46;
/// What the edges are made of. The others look like noise
const EDGES: &str = ".,'`:;-_\"^~|/\\()ilcoxdbqpkOKXNWMPYVA*+=mnu08";
const CELL: usize = COLUMNS * ROWS;

type Coverage = [f64; CELL];

fn main() -> Result<()> {
    let edges = edges();
    let list = fs::read_to_string("art/logos.txt")?;
    let lines = list.lines().filter(|line| !line.starts_with('#'));
    for line in lines.filter(|line| !line.is_empty()) {
        let (name, rest) = line.split_once(": ").ok_or("no name")?;
        let mut words = rest.splitn(3, ' ');
        let (Some(file), Some(letter), Some(colors)) = (words.next(), words.next(), words.next())
        else {
            return Err(format!("{name}: needs a file, a letter and colors").into());
        };
        let letter = letter.parse()?;
        let svg = fs::read_to_string(Path::new("art/logos").join(file).with_extension("svg"))?;
        let svg = Svg::parse(&svg).map_err(|err| format!("{name}: {err}"))?;

        let mut text = format!("colors: {colors}\n");
        let mut last_height = usize::MAX;
        for height in HEIGHTS {
            let height = height.min(max_height(&svg));
            if height < last_height {
                if last_height != usize::MAX {
                    text.push_str("---\n");
                }
                text.push_str(&draw(&svg, height, letter, &edges));
                last_height = height;
            }
        }
        fs::write(format!("assets/ascii/{name}.txt"), text)?;
    }
    Ok(())
}

/// A cell is about twice as high as it is wide
fn ideal_width(svg: &Svg, height: usize) -> usize {
    (svg.width() / svg.height() * height as f64 * 2.0).round() as usize
}

fn max_height(svg: &Svg) -> usize {
    (1..=HEIGHTS[0])
        .rev()
        .find(|height| ideal_width(svg, *height) <= MAX_WIDTH)
        .unwrap_or(1)
}

/// The best of a few pictures that differ in where the edges are in relation to the cells
fn draw(svg: &Svg, height: usize, letter: char, edges: &[(char, Coverage)]) -> String {
    let ideal = ideal_width(svg, height);
    let widths = ideal.saturating_sub(1).max(1)..=ideal + 1;
    let tries = widths.flat_map(|width| [0.0, 0.25, 0.5].map(|margin| (width, margin)));
    let (_, picture) = tries
        .map(|(width, margin)| draw_with(svg, (width, height), margin, letter, edges))
        .min_by(|(a, _), (b, _)| a.total_cmp(b))
        .expect("there are some");
    picture
}

/// Returns how far off it is, and the picture
fn draw_with(
    svg: &Svg,
    (width, height): (usize, usize),
    margin: f64,
    letter: char,
    edges: &[(char, Coverage)],
) -> (f64, String) {
    let layers: Vec<(char, Vec<f64>)> = svg
        .shapes
        .iter()
        .map(|shape: &Shape| {
            let coverage = svg.cover(
                shape,
                (width * COLUMNS, height * ROWS),
                margin * ROWS as f64,
            );
            (shape.color, coverage)
        })
        .collect();

    let (mut error, mut picture, mut color) = (0.0, String::new(), '1');
    for row in 0..height {
        let mut line = String::new();
        for column in 0..width {
            let cell_of = |layer: &[f64]| -> Coverage {
                std::array::from_fn(|idx| {
                    let (x, y) = (idx % COLUMNS, idx / COLUMNS);
                    layer[(row * ROWS + y) * width * COLUMNS + column * COLUMNS + x]
                })
            };
            let cells = layers.iter().map(|(color, layer)| (*color, cell_of(layer)));
            let (mut cell, mut best) = ([0.0; CELL], (0.0, color));
            for (color, layer) in cells {
                let sum: f64 = layer.iter().sum();
                if sum > best.0 {
                    best = (sum, color);
                }
                for (all, own) in cell.iter_mut().zip(layer) {
                    *all = f64::min(*all + own, 1.0);
                }
            }
            let share = cell.iter().sum::<f64>() / CELL as f64;
            if share < 0.04 {
                line.push(' ');
                continue;
            }
            if best.1 != color {
                color = best.1;
                write!(line, "${color}").expect("a string takes everything");
            }
            if share > 0.93 {
                line.push(letter);
                continue;
            }
            let cell = blur(&cell);
            let (difference, chr) = edges
                .iter()
                .map(|(chr, glyph)| {
                    let differences = glyph.iter().zip(&cell).map(|(a, b)| (a - b).powi(2));
                    (differences.sum::<f64>(), *chr)
                })
                .min_by(|(a, _), (b, _)| a.total_cmp(b))
                .expect("there are some");
            error += difference;
            line.push(chr);
        }
        picture.push_str(line.trim_end());
        picture.push('\n');
    }
    // no empty lines around it
    let lines: Vec<&str> = picture.lines().collect();
    let start = lines.iter().position(|line| !line.is_empty()).unwrap_or(0);
    let end = lines.iter().rposition(|line| !line.is_empty()).unwrap_or(0);
    let indent = lines[start..=end]
        .iter()
        .filter(|line| !line.is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    let lines = lines[start..=end]
        .iter()
        .map(|line| format!("{}\n", line.get(indent..).unwrap_or_default()));
    (error / width as f64, lines.collect())
}

/// The characters, as dense as if the heaviest letters would fill all of a cell
fn edges() -> Vec<(char, Coverage)> {
    let coverage = |text: &str| -> Coverage {
        let mut digits = text.chars().map(|digit| digit.to_digit(16).unwrap_or(0));
        blur(&std::array::from_fn(|_| {
            f64::from(digits.next().unwrap_or(0)) / 15.0
        }))
    };
    let glyphs = GLYPHS.map(|(chr, text)| (chr, coverage(text)));
    let heavy = glyphs.iter().filter(|(chr, _)| "MNWK".contains(*chr));
    let full = heavy.flat_map(|(_, glyph)| glyph).sum::<f64>() / (4 * CELL) as f64;
    glyphs
        .into_iter()
        .filter(|(chr, _)| EDGES.contains(*chr))
        .map(|(chr, glyph)| (chr, glyph.map(|share| (share / full).min(1.3))))
        .collect()
}

/// What counts is where there is something, and not whether the lines are exactly the same
fn blur(cell: &Coverage) -> Coverage {
    std::array::from_fn(|idx| {
        let (x, y) = (idx % COLUMNS, idx / COLUMNS);
        let (mut sum, mut weights) = (0.0, 0.0);
        for near_y in y.saturating_sub(1)..(y + 2).min(ROWS) {
            for near_x in x.saturating_sub(1)..(x + 2).min(COLUMNS) {
                let weight =
                    if near_x == x { 1.0 } else { 0.5 } * if near_y == y { 1.0 } else { 0.5 };
                sum += weight * cell[near_y * COLUMNS + near_x];
                weights += weight;
            }
        }
        sum / weights
    })
}
