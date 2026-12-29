//! Which words slow you down, and what kind of mistakes you make

use super::{
    MIN_WIDTH_FOR_TWO, Part, describe, describe_share, describe_wpm, gap_for, join,
    render_sentence, sentence_part, stack,
    table::{Row, Table},
    two_columns,
};
use crate::{
    stats::{Order, Stats, typing::Typing},
    theme::Theme,
    tui::screen::Frame,
};
use ratatui::layout::Rect;

pub fn render(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let mut words: Vec<_> = stats.report.words.iter().collect();
    words.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    let worst: Vec<&str> = words
        .iter()
        .take(3)
        .map(|word| word.name.as_str())
        .collect();
    let answer = match worst.len() {
        0 => String::new(),
        1 => format!("{} costs you the most time.", worst[0]),
        _ => format!("{} cost you the most time.", join(&worst)),
    };
    let sentence = sentence_part(area, &answer);
    let typing = &stats.report.typing;
    let sentence = if area.width >= MIN_WIDTH_FOR_TWO {
        let [sentence, rest] = stack(area, 1, [sentence, Part::new(1, u16::MAX, 2)]);
        let [list, side] = two_columns(rest);
        render_list(frame, stats, theme, list);
        let parts = [Part::new(6, 7, 1), Part::new(6, 6, 2), Part::new(5, 8, 3)];
        let [mistakes, lengths, fastest] = stack(side, gap_for(side), parts);
        render_side(frame, typing, theme, [mistakes, lengths, fastest]);
        sentence
    } else {
        let list = area.height.saturating_sub(2).clamp(3, 10);
        let parts = [
            sentence,
            Part::new(list, 16, 1),
            Part::new(6, 7, 2),
            Part::new(6, 6, 3),
            Part::new(5, 8, 4),
        ];
        let [sentence, list, mistakes, lengths, fastest] = stack(area, 1, parts);
        render_list(frame, stats, theme, list);
        render_side(frame, typing, theme, [mistakes, lengths, fastest]);
        sentence
    };
    let advice = "The letters that hold you up have a color.";
    render_sentence(frame, theme, sentence, &answer, advice);
}

fn render_list(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let count = usize::from(area.height);
    let rows = stats.report.words.iter().take(count).map(|word| {
        let letters = word.name.chars().zip(&word.is_slow);
        let letters = letters.map(|(letter, is_slow)| {
            let color = if *is_slow { theme.main() } else { theme.fg() };
            (letter.to_string(), Some(color))
        });
        let seconds = word.seconds;
        Row::with_parts(
            letters.collect(),
            vec![
                word.tries.to_string(),
                describe_share(word.miss_rate),
                describe(word.wpm, describe_wpm),
                if seconds < 100.0 {
                    format!("{seconds:.0}s")
                } else {
                    format!("{:.0}m", seconds / 60.0)
                },
            ],
        )
    });
    let table = Table {
        title: "your words",
        columns: &["word", "typed", "missed", "wpm", "lost"],
        rows: rows.collect(),
        highlighted: if stats.order == Order::Cost { 3 } else { 0 },
        sorted_by: Some(match stats.order {
            Order::Missed => 2,
            Order::Slowest => 3,
            Order::Cost => 4,
        }),
        ..Table::default()
    };
    if area.height > 0 {
        table.render(frame, theme, area);
    }
}

fn render_side(frame: &mut Frame, typing: &Typing, theme: &Theme, areas: [Rect; 3]) {
    let slips = typing.slips();
    let slips = slips
        .iter()
        .map(|(slip, share)| Row::new(slip.name(), vec![describe_share(*share)]));
    let lengths = typing.by_word_length();
    let lengths = lengths.iter().map(|length| {
        Row::new(
            length.name,
            vec![
                describe_share(length.share),
                describe_share(length.accuracy),
                describe(length.wpm, describe_wpm),
            ],
        )
    });
    let fastest = typing.fastest_words();
    let fastest = fastest
        .iter()
        .take(6)
        .map(|(name, wpm)| Row::new(name, vec![describe_wpm(*wpm)]));
    let tables = [
        Table {
            title: "your mistakes",
            columns: &["kind", "share"],
            rows: slips.collect(),
            ..Table::default()
        },
        Table {
            title: "by length",
            columns: &["letters", "share", "accuracy", "wpm"],
            rows: lengths.collect(),
            ..Table::default()
        },
        Table {
            title: "fastest words",
            columns: &["word", "wpm"],
            rows: fastest.collect(),
            ..Table::default()
        },
    ];
    for (table, area) in tables.iter().zip(areas) {
        if area.height > 0 {
            table.render(frame, theme, area);
        }
    }
}
