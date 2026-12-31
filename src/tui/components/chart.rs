//! The speed over the time of the test, drawn with braille dots

use crate::{
    common::color::mix,
    theme::Theme,
    tracker::Summary,
    tui::{
        helpers::{put, put_right, width},
        screen::{Canvas, Frame, Ink},
    },
};
use ratatui::layout::Rect;

/// Legend, plot, mistakes, seconds
pub const MIN_HEIGHT: u16 = 6;
/// Dots in a cell
const DOTS: (usize, usize) = (2, 4);

/// Those in the upper half of a cell
const UPPER_DOTS: u8 = 0x1B;

/// The result to beat
#[derive(Debug, Clone, Copy)]
pub struct Mark {
    pub wpm: f64,
    pub label: &'static str,
}

/// Renders the first part of the chart, up to `reveal` of its width
pub fn render(
    frame: &mut Frame,
    theme: &Theme,
    area: Rect,
    summary: &Summary,
    mark: Option<Mark>,
    reveal: f64,
) {
    if area.height < MIN_HEIGHT || area.width < 20 {
        return;
    }
    render_legend(frame, theme, Rect { height: 1, ..area });
    let wpm: Vec<f64> = summary.snapshots.iter().copied().collect();
    let raw: Vec<f64> = summary.raw_snapshots.iter().copied().collect();
    let highest = [summary.snapshots.max(), summary.raw_snapshots.max()]
        .into_iter()
        .chain(mark.map(|mark| mark.wpm))
        .fold(10.0, f64::max);
    let height = area.height - 3;
    let grid = Grid::new(highest, height - 1);
    let top = grid.top;
    // Leave a space after the scale, even for a burst of more than 999 wpm.
    let labels = width(&format!("{top:.0}")).max(3) + 1;
    let plot = Rect {
        x: area.x + labels,
        y: area.y + 1,
        width: area.width - labels,
        height,
    };

    render_grid(frame, theme, area.x, plot, grid);
    if let Some(mark) = mark {
        render_mark(frame, theme, plot, top, mark);
    }

    let visible = (f64::from(plot.width) * reveal).round() as u16;
    let raw_line = Curve::new(&raw).draw(plot, top, 1);
    let wpm_line = Curve::new(&wpm).draw(plot, top, 2);
    let bg = theme.background();
    for column in 0..visible {
        let x = plot.x + column;
        let mut is_below = false;
        for row in 0..plot.height {
            let y = plot.y + row;
            let idx = usize::from(row) * usize::from(plot.width) + usize::from(column);
            let (dots, color) = match (wpm_line[idx], raw_line[idx]) {
                (0, dots) => (dots, theme.sub()),
                (dots, _) => (dots, theme.main()),
            };
            // the cell with the line belongs to the area too if the line is in its upper half
            let is_line_high = wpm_line[idx] & UPPER_DOTS != 0;
            if is_below && wpm_line[idx] == 0 || is_line_high {
                // gets lost towards the bottom
                let height = 1.0 - f64::from(row) / f64::from(plot.height);
                let tint = mix(bg, theme.main(), 0.03 + 0.2 * height);
                frame.buffer_mut()[(x, y)].bg = tint;
            }
            is_below |= wpm_line[idx] != 0;
            if dots != 0 {
                frame.put(x, y, braille(dots), Ink::new(color));
            }
        }
    }

    if let Some(mark) = mark {
        render_mark_label(frame, theme, plot, top, mark);
    }
    render_errors(frame, theme, plot, &summary.error_snapshots, visible);
    render_seconds(frame, theme, plot, summary);
}

fn render_legend(frame: &mut Frame, theme: &Theme, area: Rect) {
    let entries = [
        ("━", theme.main(), "wpm"),
        ("━", theme.sub(), "raw"),
        ("×", theme.error(), "errors"),
    ];
    let gap = if area.width >= 24 { 3 } else { 1 };
    let mut end = area.right();
    for (symbol, color, label) in entries.into_iter().rev() {
        let start = put_right(frame, area.x, area.y, end, label, theme.sub());
        end = put_right(frame, area.x, area.y, start - 1, symbol, color).saturating_sub(gap);
    }
}

/// Lines with a round number each, and the same number of rows between any two of them
#[derive(Debug, Clone, Copy)]
struct Grid {
    /// The value of the first row
    top: f64,
    step: f64,
    rows_per_step: u16,
}

impl Grid {
    /// The one that leaves the least space unused above the highest value
    fn new(highest: f64, rows: u16) -> Self {
        let steps = [
            5.0, 10.0, 20.0, 25.0, 40.0, 50.0, 100.0, 200.0, 500.0, 1000.0,
        ];
        let grids = steps.into_iter().filter_map(|step| {
            let lines = (highest / step).ceil() as u16;
            let rows_per_step = rows.checked_div(lines)?;
            (rows_per_step >= 2 && lines <= 6).then(|| Self {
                top: f64::from(rows) / f64::from(rows_per_step) * step,
                step,
                rows_per_step,
            })
        });
        let fallback = Self {
            top: highest,
            step: highest,
            rows_per_step: rows.max(1),
        };
        grids
            .min_by(|a, b| a.top.total_cmp(&b.top))
            .unwrap_or(fallback)
    }
}

fn row_of(value: f64, top: f64, plot: Rect) -> u16 {
    let rows = f64::from(plot.height) - 1.0;
    plot.y + ((1.0 - value / top).clamp(0.0, 1.0) * rows).round() as u16
}

fn render_grid(frame: &mut Frame, theme: &Theme, start: u16, plot: Rect, grid: Grid) {
    let rows = (0..plot.height).step_by(usize::from(grid.rows_per_step));
    for (line, row) in rows.enumerate() {
        let y = plot.bottom() - 1 - row;
        let label = format!("{:.0}", line as f64 * grid.step);
        put_right(frame, start, y, plot.x - 1, &label, theme.sub());
        for x in plot.left()..plot.right() {
            frame.put(x, y, '┈', Ink::new(theme.faint()));
        }
    }
}

fn render_mark(frame: &mut Frame, theme: &Theme, plot: Rect, top: f64, mark: Mark) {
    let y = row_of(mark.wpm, top, plot);
    let color = mix(theme.sub(), theme.main(), 0.35);
    for x in plot.left()..plot.right() {
        frame.put(x, y, '╌', Ink::new(color));
    }
}

/// Goes on top of the curves, or else they would cross it out
fn render_mark_label(frame: &mut Frame, theme: &Theme, plot: Rect, top: f64, mark: Mark) {
    let y = row_of(mark.wpm, top, plot);
    let color = mix(theme.sub(), theme.main(), 0.35);
    let label = format!(" {} {:.0} ", mark.label, mark.wpm);
    let x = plot.right().saturating_sub(width(&label) + 1).max(plot.x);
    put(frame, x, y, plot.right(), &label, color);
}

/// Column of the snapshot with the given index
fn column_of(idx: usize, count: usize, plot: Rect) -> u16 {
    let share = idx as f64 / (count - 1).max(1) as f64;
    plot.x + (share * f64::from(plot.width - 1)).round() as u16
}

fn render_errors(frame: &mut Frame, theme: &Theme, plot: Rect, errors: &[usize], visible: u16) {
    for (idx, _) in errors.iter().enumerate().filter(|(_, errors)| **errors > 0) {
        let x = column_of(idx, errors.len(), plot);
        if x < plot.x + visible {
            frame.put(x, plot.bottom(), '×', Ink::new(theme.error()));
        }
    }
}

fn render_seconds(frame: &mut Frame, theme: &Theme, plot: Rect, summary: &Summary) {
    let count = summary.snapshots.len();
    if count < 2 {
        return;
    }
    // A label at the right edge is shifted left. Check the actual gaps before drawing any.
    let steps = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, count];
    let mut labels = Vec::new();
    'steps: for step in steps {
        if count / step > 8 {
            continue;
        }
        labels.clear();
        let mut start = plot.left();
        let first = (step > 2).then_some(1);
        for second in first.into_iter().chain((step..=count).step_by(step)) {
            let label = second.to_string();
            let x = column_of(second - 1, count, plot)
                .saturating_sub(width(&label) / 2)
                .min(plot.right() - width(&label));
            if x < start {
                continue 'steps;
            }
            start = x + width(&label) + 1;
            labels.push((x, label));
        }
        for (x, label) in labels {
            put(
                frame,
                x,
                plot.bottom() + 1,
                plot.right(),
                &label,
                theme.sub(),
            );
        }
        break;
    }
}

/// A smooth line through all of the values that never goes higher or lower than they do
struct Curve<'a> {
    values: &'a [f64],
    slopes: Vec<f64>,
}

impl<'a> Curve<'a> {
    /// See <https://en.wikipedia.org/wiki/Monotone_cubic_interpolation>
    fn new(values: &'a [f64]) -> Self {
        let deltas: Vec<f64> = values.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let slopes = (0..values.len())
            .map(|idx| {
                let before = idx.checked_sub(1).and_then(|idx| deltas.get(idx));
                match (before, deltas.get(idx)) {
                    (Some(before), Some(after)) if before * after > 0.0 => {
                        // the harmonic mean is never too steep
                        2.0 * before * after / (before + after)
                    }
                    (Some(_), Some(_)) => 0.0,
                    (Some(delta), None) | (None, Some(delta)) => *delta,
                    (None, None) => 0.0,
                }
            })
            .collect();
        Self { values, slopes }
    }

    /// The value at a position from 0 to 1
    fn at(&self, position: f64) -> f64 {
        let position = position * (self.values.len() - 1) as f64;
        let idx = (position as usize).min(self.values.len().saturating_sub(2));
        let Some(end) = self.values.get(idx + 1) else {
            return self.values[0];
        };
        let t = position - idx as f64;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * self.values[idx]
            + (t3 - 2.0 * t2 + t) * self.slopes[idx]
            + (3.0 * t2 - 2.0 * t3) * end
            + (t3 - t2) * self.slopes[idx + 1]
    }

    /// The dots of each cell, row by row
    fn draw(&self, plot: Rect, top: f64, thickness: usize) -> Vec<u8> {
        let (width, height) = (usize::from(plot.width), usize::from(plot.height));
        let mut cells = vec![0; width * height];
        if self.values.is_empty() {
            return cells;
        }
        let (columns, rows) = (width * DOTS.0, height * DOTS.1);
        // The grid goes through the middle of the first and last cells. Keep both dots
        // of the thick curve on screen even at zero or at the very top of the scale.
        let inset = (DOTS.1 - thickness) as f64 / 2.0;
        let mut last_row = None;
        for column in 0..columns {
            let value = self.at(column as f64 / (columns - 1) as f64);
            let share = (1.0 - value / top).clamp(0.0, 1.0);
            let row = (inset + share * (rows - DOTS.1) as f64).round() as usize;
            // no gaps where it is steep
            let from = last_row.map_or(row, |last: usize| match last.cmp(&row) {
                std::cmp::Ordering::Less => last + 1,
                std::cmp::Ordering::Equal => row,
                std::cmp::Ordering::Greater => last - 1,
            });
            for row in from.min(row)..(from.max(row) + thickness).min(rows) {
                cells[row / DOTS.1 * width + column / DOTS.0] |= dot(column % DOTS.0, row % DOTS.1);
            }
            last_row = Some(row);
        }
        cells
    }
}

const fn dot(column: usize, row: usize) -> u8 {
    match (column, row) {
        (0, 3) => 0x40,
        (_, 3) => 0x80,
        (column, row) => 1 << (column * 3 + row),
    }
}

fn braille(dots: u8) -> char {
    char::from_u32(0x2800 + u32::from(dots)).unwrap_or(' ')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::screen::Screen;

    #[test]
    fn the_chart_keeps_its_legend_and_separates_the_labels() {
        let mut summary = Summary::default();
        for _ in 0..240 {
            summary.snapshots.push(1000.0);
        }
        let mut screen = Screen::new(35, 12);
        let area = Rect::new(2, 1, 31, 10);
        screen.draw(|frame| render(frame, &Theme::fallback(), area, &summary, None, 1.0));
        let row = |y| -> String {
            (area.x..area.right())
                .map(|x| screen.buffer()[(x, y)].symbol())
                .collect()
        };
        assert_eq!(row(area.y).trim(), "━ wpm   ━ raw   × errors");
        assert!(row(area.y + 1).starts_with("1000 "));
        let seconds = row(area.bottom() - 1);
        assert_eq!(
            seconds.split_whitespace().collect::<Vec<_>>(),
            ["1", "60", "120", "180", "240"]
        );
    }

    #[test]
    fn the_curve_keeps_its_thickness_at_both_ends_of_the_scale() {
        let plot = Rect::new(0, 0, 10, 4);
        for (speed, row) in [(100.0, 0), (0.0, 3)] {
            let cells = Curve::new(&[speed]).draw(plot, 100.0, 2);
            let line = &cells[row * 10..(row + 1) * 10];
            assert!(line.iter().all(|dots| dots.count_ones() == 4));
        }
    }

    #[test]
    fn test_curve_goes_through_the_values_and_not_beyond() {
        let values = [10.0, 80.0, 80.0, 20.0, 90.0];
        let curve = Curve::new(&values);
        for (idx, value) in values.iter().enumerate() {
            assert!((curve.at(idx as f64 / 4.0) - value).abs() < 1e-9);
        }
        for step in 0..=1000 {
            let value = curve.at(f64::from(step) / 1000.0);
            assert!((10.0..=90.0).contains(&value), "{value}");
        }
    }

    #[test]
    fn test_curve_of_few_values() {
        let plot = Rect::new(0, 0, 10, 4);
        assert!(
            Curve::new(&[])
                .draw(plot, 100.0, 1)
                .iter()
                .all(|dots| *dots == 0)
        );
        let line = Curve::new(&[50.0]).draw(plot, 100.0, 1);
        assert_eq!(line.iter().filter(|dots| **dots != 0).count(), 10);
    }

    #[test]
    fn test_line_has_no_gaps() {
        let plot = Rect::new(0, 0, 10, 10);
        let line = Curve::new(&[0.0, 100.0]).draw(plot, 100.0, 1);
        for row in line.chunks(10) {
            assert!(row.iter().any(|dots| *dots != 0));
        }
    }

    #[test]
    fn test_grid() {
        for rows in 2..40 {
            for highest in 10..400 {
                let highest = f64::from(highest);
                let grid = Grid::new(highest, rows);
                assert!(grid.top >= highest, "{highest} in {rows} rows");
                assert!(grid.rows_per_step <= rows);
            }
        }
        let grid = Grid::new(98.0, 12);
        assert_eq!((grid.top, grid.step, grid.rows_per_step), (100.0, 25.0, 3));
    }
}
