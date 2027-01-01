//! Names on the left, and numbers on the right. The last number is what the table is about

use super::{below, render_title};
use crate::{
    theme::Theme,
    tui::{
        helpers::{put, put_right, put_shortened, width},
        screen::Frame,
    },
};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
};

/// Any more, and it is hard to see which numbers belong together
const MAX_GAP: u16 = 6;
const MIN_GAP: u16 = 2;

pub struct Row {
    /// Parts without a color look like any other name
    name: Vec<(String, Option<Color>)>,
    values: Vec<String>,
}

impl Row {
    pub fn new(name: impl Into<String>, values: Vec<String>) -> Self {
        Self::with_parts(vec![(name.into(), None)], values)
    }

    pub const fn with_parts(name: Vec<(String, Option<Color>)>, values: Vec<String>) -> Self {
        Self { name, values }
    }

    fn name_width(&self) -> u16 {
        self.name.iter().map(|(part, _)| width(part)).sum()
    }
}

#[derive(Default)]
pub struct Table<'a> {
    pub title: &'a str,
    /// The name of each column, starting with the one of the names
    pub columns: &'a [&'a str],
    pub rows: Vec<Row>,
    /// The first ones are what to look at
    pub highlighted: usize,
    /// Always visible
    pub picked: Option<usize>,
    /// The column that it is sorted by, if there is a choice
    pub sorted_by: Option<usize>,
    /// Below the last row, if there is space
    pub note: String,
}

impl Table<'_> {
    pub fn render(&self, frame: &mut Frame, theme: &Theme, area: Rect) {
        render_title(frame, theme, area, self.title, "");
        let area = below(area, 1);
        if area.height == 0 {
            return;
        }
        if self.rows.is_empty() {
            let text = "nothing so far";
            put(frame, area.x, area.y, area.right(), text, theme.sub());
            return;
        }

        let names = self.rows.iter().map(Row::name_width).max().unwrap_or(0);
        let names = names.max(width(self.columns[0]));
        let mut columns: Vec<(usize, u16)> = (1..self.columns.len())
            .map(|idx| {
                let values = self.rows.iter().map(|row| width(&row.values[idx - 1]));
                (idx, values.max().unwrap_or(0).max(width(self.columns[idx])))
            })
            .collect();
        let needed = |columns: &[(usize, u16)]| {
            let widths = columns.iter().map(|(_, width)| width + MIN_GAP);
            names + widths.sum::<u16>()
        };
        // Keep the last value and the one the rows are sorted by, even for a very long word.
        while needed(&columns) > area.width && columns.len() > 1 {
            let Some(remove) = columns.iter().rposition(|(idx, _)| {
                *idx != self.columns.len() - 1 && Some(*idx) != self.sorted_by
            }) else {
                break;
            };
            columns.remove(remove);
        }
        let slack = area.width.saturating_sub(needed(&columns));
        let gap = MIN_GAP + (slack / columns.len().max(1) as u16).min(MAX_GAP - MIN_GAP);
        let mut end = area.right();
        let mut start = area.right();
        for (_, width) in columns.iter_mut().rev() {
            start = end.saturating_sub(*width).max(area.x);
            (*width, end) = (end, start.saturating_sub(gap));
        }
        let ends = columns;

        let name_end = start.saturating_sub(MIN_GAP).max(area.x);
        put_shortened(
            frame,
            area.x,
            area.y,
            name_end,
            self.columns[0],
            theme.sub(),
        );
        for (idx, end) in &ends {
            let is_sorted = self.sorted_by == Some(*idx);
            let color = if is_sorted { theme.fg() } else { theme.sub() };
            put_right(frame, area.x, area.y, *end, self.columns[*idx], color);
        }

        let area = below(area, 1);
        let count = usize::from(area.height);
        let first = self
            .picked
            .map_or(0, |picked| (picked + 1).saturating_sub(count));
        let rows = self.rows.iter().enumerate().skip(first).take(count);
        for (y, (idx, row)) in (area.y..).zip(rows) {
            let is_highlighted = idx < self.highlighted || self.picked == Some(idx);
            let color = if is_highlighted {
                theme.main()
            } else {
                theme.fg()
            };
            let mut x = area.x;
            // Colored letters still form a single word. Reserve the ellipsis before drawing
            // the first part, otherwise the last visible letter can take its place.
            let shortened = row.name_width() > name_end - x;
            let end = name_end.saturating_sub(u16::from(shortened));
            for (part, own_color) in &row.name {
                let style = Style::new().fg(own_color.unwrap_or(color));
                let start = x;
                x = put(frame, x, y, end, part, style);
                if x - start < width(part) {
                    break;
                }
            }
            if shortened {
                put(frame, x, y, name_end, "…", color);
            }
            for (idx, end) in &ends {
                let is_last = *idx == self.columns.len() - 1;
                let color = if is_last { color } else { theme.sub() };
                put_right(frame, area.x, y, *end, &row.values[idx - 1], color);
            }
        }
        if self.rows.len() < count {
            let y = area.y + self.rows.len() as u16;
            put(frame, area.x, y, area.right(), &self.note, theme.sub());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::screen::Screen;

    #[test]
    fn long_words_leave_room_for_the_sort_column_and_the_last_value() {
        let theme = Theme::fallback();
        let mut screen = Screen::new(33, 3);
        for name in ["a".repeat(36), "中文".repeat(10)] {
            let letters = name.chars().map(|c| (c.to_string(), Some(theme.main())));
            let values = ["24", "17%", "68", "20s"].map(String::from);
            let table = Table {
                columns: &["word", "typed", "missed", "wpm", "lost"],
                rows: vec![Row::with_parts(letters.collect(), values.into())],
                sorted_by: Some(3),
                ..Table::default()
            };
            let area = screen.area();
            screen.draw(|frame| table.render(frame, &theme, area));
            let row = |y| -> String {
                (0..area.width)
                    .map(|x| screen.buffer()[(x, y)].symbol())
                    .collect()
            };
            assert!(row(1).ends_with("wpm  lost"));
            assert!(row(2).contains('…'));
            assert!(row(2).ends_with("68   20s"));
        }
    }
}
