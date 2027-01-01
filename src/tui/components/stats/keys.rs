//! What to work on: a keyboard where the keys that cost speed stand out, and all there is to know about one
//! of them

use super::{
    MIN_WIDTH_FOR_TWO, below, describe, join, render_sentence,
    table::{Row, Table},
    top,
};
use crate::{
    common::color::{contrast, mix},
    stats::{
        Order, Stats,
        report::MIN_GAIN,
        typing::{FINGERS, KEYBOARD, KeyCost, finger_of, wpm_of, wpm_with},
    },
    theme::Theme,
    tui::{
        helpers::{fill, put, put_centered, put_right, put_shortened, width},
        layout::centered_rect,
        screen::{Canvas, Frame, Ink},
    },
};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
};

/// Between the keyboard and what is next to it
const GAP: u16 = 4;

pub fn render(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let report = &stats.report;
    let Some(picked) = report.keys.get(stats.picked_key) else {
        return;
    };
    let mut area = area;
    let (answer, advice) = match report.worst_keys.len() {
        0 => (
            "No key costs you much speed.".to_string(),
            "They are all about as good as each other.",
        ),
        1 => (
            format!("{} costs you {:.1} wpm.", report.worst_keys[0], report.gain),
            "That is what you gain if it gets as good as your other keys.",
        ),
        _ => (
            format!(
                "{} cost you {:.1} wpm.",
                join(&report.worst_keys),
                report.gain
            ),
            "That is what you gain if they get as good as your other keys.",
        ),
    };
    if area.height >= 12 && width(&answer) <= area.width {
        render_sentence(frame, theme, top(area, 1), &answer, advice);
        area = below(area, if area.height >= 30 { 3 } else { 2 });
    }

    // Let the side panel grow only after the keyboard fits at a pitch of seven. Widening
    // the panel all at once would make the keys shrink as the window grows.
    let side_width = if area.width >= MIN_WIDTH_FOR_TWO {
        area.width
            .saturating_sub(Board::width(7) + GAP)
            .clamp(23, 30)
    } else {
        0
    };
    let main = Rect {
        width: if side_width > 0 {
            area.width - side_width - GAP
        } else {
            area.width
        },
        ..area
    };
    let side = Rect {
        x: area.right() - side_width,
        width: side_width,
        ..area
    };

    let board = if report.typing.has_keyboard() {
        Board::for_space(main)
    } else {
        None
    };
    if let Some(board) = board {
        board.render(frame, stats, theme, main, picked);
    }
    // the one next to the keyboard is as high as that, or else there is a lot of space for it
    let height = board.map_or(12, Board::height).min(area.height);
    let gap = if area.height - height >= 14 { 2 } else { 1 };
    let mut list = match board {
        Some(_) => below(main, height + gap),
        None => main,
    };
    if side_width > 0 {
        render_key(frame, stats, theme, top(side, height), picked);
        render_pairs(frame, stats, theme, below(side, height + gap));
    } else if list.height >= 13 {
        let gap = if list.height >= 16 { 2 } else { 1 };
        render_key(frame, stats, theme, top(list, 6), picked);
        list = below(list, 6 + gap);
    }
    render_list(frame, stats, theme, list);
}

/// How large the keys are
#[derive(Debug, Clone, Copy, PartialEq)]
struct Board {
    /// Columns from one key to the next one
    pitch: u16,
    rows: u16,
    /// Rows between them
    gap: u16,
    /// Rows for the fingers below the keys
    fingers: u16,
}

impl Board {
    /// As large as possible, but the list below it is more important
    fn for_space(area: Rect) -> Option<Self> {
        let pitch = (3..=8)
            .rev()
            .find(|pitch| Self::width(*pitch) <= area.width)?;
        let list = match area.height {
            26.. => 8,
            16.. => 7,
            _ => 5,
        };
        [
            (3, 1, true),
            (3, 1, false),
            (2, 1, true),
            (2, 1, false),
            (1, 1, false),
            (1, 0, false),
        ]
        .into_iter()
        .filter(|(_, _, has_fingers)| !has_fingers || pitch >= 4)
        .map(|(rows, gap, has_fingers)| Self {
            pitch,
            rows,
            gap,
            fingers: match pitch {
                _ if !has_fingers => 0,
                // with their names
                8 => 3,
                _ => 2,
            },
        })
        .find(|board| board.height() + 1 + list <= area.height)
    }

    const fn width_of_key(pitch: u16) -> u16 {
        pitch - if pitch >= 7 { 2 } else { 1 }
    }

    const fn width(pitch: u16) -> u16 {
        9 * pitch + Self::width_of_key(pitch)
    }

    const fn height(self) -> u16 {
        let fingers = if self.fingers > 0 {
            self.fingers + 1
        } else {
            0
        };
        3 * self.rows + 2 * self.gap + fingers
    }

    /// The more a key costs, the more color it has
    fn render(self, frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect, picked: &KeyCost) {
        let area = centered_rect(Self::width(self.pitch), area.height, area);
        let key_width = Self::width_of_key(self.pitch);
        let keys = &stats.report.keys;
        let highest = keys.iter().map(|key| key.gain).fold(0.0, f64::max);
        for (row, (letters, start)) in (0..).zip(KEYBOARD) {
            let y = area.y + row * (self.rows + self.gap);
            let start = area.x + (start * f64::from(self.pitch)).round() as u16;
            for (idx, letter) in (0..).zip(letters.chars()) {
                let x = start + idx * self.pitch;
                let cost = keys.iter().find(|key| key.letter == letter);
                let gain = cost.map(|key| key.gain).filter(|gain| *gain >= MIN_GAIN);
                let is_picked = letter == picked.letter;
                let color = match gain {
                    _ if is_picked => theme.main(),
                    Some(gain) => {
                        let amount = 0.12 + 0.42 * gain / highest;
                        shade_of_key(theme, amount)
                    }
                    None => theme.surface(),
                };
                fill(frame, Rect::new(x, y, key_width, self.rows), color);
                let ink = match gain {
                    _ if is_picked => readable_on(theme, color),
                    // there are no shades to see this by
                    Some(_) if color == theme.surface() => theme.main(),
                    Some(_) => readable_on(theme, color),
                    None => theme.sub(),
                };
                let ink = Ink::new(ink);
                let ink = if gain.is_some() { ink.bold() } else { ink };
                let pad = (key_width - 1) / 2;
                frame.put(x + pad, y, letter, ink);
                if let Some(gain) = gain.filter(|_| self.rows >= 2 && key_width >= 3) {
                    let text = match key_width {
                        6.. => format!("{gain:+.1}"),
                        _ if gain < 9.95 => format!("{gain:.1}"),
                        _ => format!("{gain:.0}"),
                    };
                    let row = Rect::new(x, y + self.rows - 1, key_width, 1);
                    put_centered(frame, row, &text, ink.fg);
                }
            }
        }
        if self.fingers > 0 {
            let y = area.y + 3 * (self.rows + self.gap);
            self.render_fingers(frame, stats, theme, area.x, y);
        }
    }

    /// The speed of each finger, below the keys that belong to it
    fn render_fingers(self, frame: &mut Frame, stats: &Stats, theme: &Theme, x: u16, y: u16) {
        let key_width = Self::width_of_key(self.pitch);
        let speeds = FINGERS.map(|(_, keys)| stats.report.typing.all_of(keys).wait().map(wpm_of));
        let slowest = speeds.iter().flatten().copied().reduce(f64::min);
        let mut x = x;
        for ((name, keys), speed) in FINGERS.into_iter().zip(speeds) {
            let columns = keys
                .chars()
                .filter(|key| KEYBOARD[0].0.contains(*key))
                .count() as u16;
            let end = x + columns * self.pitch - (self.pitch - key_width);
            for x in x..end {
                frame.put(x, y, '─', Ink::new(theme.faint()));
            }
            let mut row = Rect::new(x, y + 1, end - x, 1);
            if self.fingers == 3 {
                put_centered(frame, row, name, theme.sub());
                row.y += 1;
            }
            let style = if speed.is_some() && speed == slowest {
                Style::new().fg(theme.fg()).bold()
            } else if self.fingers == 3 {
                Style::new().fg(theme.fg())
            } else {
                Style::new().fg(theme.sub())
            };
            put_centered(frame, row, &describe(speed, super::describe_wpm), style);
            x += columns * self.pitch;
        }
    }
}

/// Without true colors there is nothing between a key that is fine and one that is picked
fn shade_of_key(theme: &Theme, amount: f64) -> Color {
    match theme.main() {
        main @ Color::Rgb(..) => mix(theme.surface(), main, amount),
        _ => theme.surface(),
    }
}

/// The usual color of text for as long as possible, so that similar keys do not look different
fn readable_on(theme: &Theme, color: Color) -> Color {
    const MIN_CONTRAST: f64 = 3.0;
    let [text, background] = [theme.fg(), theme.background()];
    match color {
        Color::Rgb(..)
            if contrast(text, color) >= contrast(background, color).min(MIN_CONTRAST) =>
        {
            text
        }
        _ => background,
    }
}

/// All there is to know about a key
fn render_key(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect, key: &KeyCost) {
    if area.height == 0 {
        return;
    }
    let typing = &stats.report.typing;
    let style = Style::new().fg(theme.main()).bold();
    let name = key.letter.to_string();
    put(frame, area.x, area.y, area.right(), &name, style);
    let gain = format!("{:+.1} wpm", key.gain);
    put_right(frame, area.x, area.y, area.right(), &gain, style);

    let percent = |share: f64| format!("{:.1}%", share * 100.0);
    let millis = |wait: f64| format!("{wait:.0}ms");
    let is_short = area.height < 12;
    let mut rows = vec![("missed", percent(key.miss_rate))];
    if let Some(before) = key.miss_rate_before {
        rows.push(("3 months ago", percent(before)));
    }
    if let Some(wait) = key.wait {
        rows.push(("wait", millis(wait)));
        if let Some(usual) = typing.usual_key().wait().filter(|_| !is_short) {
            rows.push(("other keys", millis(usual)));
        }
    }
    if let Some((hand, finger)) = finger_of(key.letter) {
        rows.push(("finger", format!("{hand} {finger}")));
    }
    let blank = || ("", String::new());
    let instead = typing.typed_instead_of(key.letter);
    if !instead.is_empty() && !is_short {
        rows.push(blank());
    }
    let count = if is_short { 1 } else { 3 };
    for (idx, (typed, share)) in instead.iter().take(count).enumerate() {
        let label = if idx == 0 { "you hit" } else { "" };
        rows.push((label, format!("{typed} {:>4.0}%", share * 100.0)));
    }
    if !is_short {
        rows.push(blank());
    }
    let after = typing.hardest_after(key.letter);
    if !after.is_empty() {
        rows.push(("hardest after", join(&after[..after.len().min(2)])));
    }
    let words = words_with(stats, key.letter);
    if !words.is_empty() {
        let label = "words";
        let space = area.width.saturating_sub(width(label) + 1);
        let both = words.join(", ");
        let text = if width(&both) <= space {
            both
        } else {
            words[0].to_string()
        };
        rows.push((label, text));
    }
    for (y, (label, value)) in (area.y + 1..area.bottom()).zip(rows) {
        let x = put(frame, area.x, y, area.right(), label, theme.sub());
        if x + 1 + width(&value) <= area.right() {
            put_right(frame, x + 1, y, area.right(), &value, theme.fg());
        } else {
            put_shortened(frame, x + 1, y, area.right(), &value, theme.fg());
        }
    }
}

/// The two that cost the most because of this letter
fn words_with(stats: &Stats, letter: char) -> Vec<&str> {
    let mut words: Vec<_> = stats
        .report
        .words
        .iter()
        .filter(|word| {
            let mut letters = word.name.chars().zip(&word.is_slow);
            letters.any(|(other, is_slow)| other == letter && *is_slow)
        })
        .collect();
    words.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    words
        .iter()
        .take(2)
        .map(|word| word.name.as_str())
        .collect()
}

fn render_list(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let report = &stats.report;
    let has_before = report.keys.iter().any(|key| key.miss_rate_before.is_some());
    let percent = |share: f64| format!("{:.1}%", share * 100.0);
    let rows = report.keys.iter().map(|key| {
        let instead = report.typing.typed_instead_of(key.letter);
        let instead = instead.first().map_or('-', |(typed, _)| *typed);
        let mut values = vec![
            percent(key.miss_rate),
            instead.to_string(),
            describe(key.wait, |wait| format!("{wait:.0}ms")),
            format!("{:+.1}", key.gain),
        ];
        if has_before {
            values.insert(1, describe(key.miss_rate_before, percent));
        }
        Row::new(key.letter, values)
    });
    let columns: &[&str] = if has_before {
        &["key", "missed", "3 months ago", "you hit", "wait", "gain"]
    } else {
        &["key", "missed", "you hit", "wait", "gain"]
    };
    let name = match stats.order {
        Order::Cost => "gain",
        Order::Missed => "missed",
        Order::Slowest => "wait",
    };
    let table = Table {
        title: "what to work on",
        columns,
        rows: rows.collect(),
        picked: Some(stats.picked_key),
        sorted_by: columns.iter().position(|column| *column == name),
        note: match report.other_keys {
            0 => String::new(),
            1 => "the other one is fine".to_string(),
            count => format!("the other {count} are fine"),
        },
        ..Table::default()
    };
    table.render(frame, theme, area);
}

fn render_pairs(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let pairs = stats.report.typing.slowest_pairs();
    let rows = pairs
        .iter()
        .take(usize::from(area.height).min(8))
        .map(|((first, second), wait)| {
            let wpm = wpm_with(*wait, &second.to_string());
            Row::new(
                format!("{first}{second}"),
                vec![format!("{wait:.0}ms"), super::describe_wpm(wpm)],
            )
        });
    let table = Table {
        title: "slowest pairs",
        columns: &["pair", "wait", "wpm"],
        rows: rows.collect(),
        ..Table::default()
    };
    table.render(frame, theme, area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_and_its_key_labels_are_centered() {
        use crate::tui::screen::Screen;
        let theme = Theme::fallback();
        let mut stats = Stats::default();
        let key = KeyCost {
            letter: 'p',
            gain: 1.2,
            miss_rate: 0.1,
            miss_rate_before: None,
            wait: None,
        };
        stats.report.keys.push(key);
        for width in 29..=78 {
            let mut screen = Screen::new(width, 30);
            let area = screen.area();
            let board = Board::for_space(area).unwrap();
            screen.draw(|frame| board.render(frame, &stats, &theme, area, &key));
            let edge = |letter| {
                (0..width)
                    .find(|x| screen.buffer()[(*x, 0)].symbol() == letter)
                    .unwrap()
            };
            let cap = Board::width_of_key(board.pitch);
            let pad = (cap - 1) / 2;
            let left = edge("q") - pad;
            let right = width - edge("p") - (cap - pad);
            assert!(left.abs_diff(right) <= 1, "{width}");
        }
    }

    #[test]
    fn test_the_keyboard_leaves_space_for_the_list() {
        for width in 0..120 {
            for height in 0..60 {
                let area = Rect::new(0, 0, width, height);
                let Some(board) = Board::for_space(area) else {
                    assert!(width < 29 || height < 9, "{width} {height}");
                    continue;
                };
                assert!(board.height() + 6 <= height);
                assert!(9 * board.pitch + Board::width_of_key(board.pitch) <= width);
            }
        }
        let large = Board::for_space(Rect::new(0, 0, 78, 30)).unwrap();
        assert_eq!((large.pitch, large.rows, large.fingers), (8, 3, 3));
    }

    /// The fingers are right below their keys
    #[test]
    fn test_fingers_fill_the_row() {
        let keys = KEYBOARD.map(|(row, _)| row).concat();
        let fingers: String = FINGERS.iter().map(|(_, keys)| *keys).collect();
        assert_eq!(keys.len(), fingers.len());
        assert!(keys.chars().all(|key| fingers.contains(key)));
    }
}
