use crate::{
    actions::Action,
    app::App,
    common::{color::mix, strings::truncate_to_width},
    config::ModeKind,
    db::{LeaderboardColumn, LeaderboardResult, SortOrder},
    input::InputContext,
    leaderboard::LeaderboardMotion,
    theme::Theme,
    tui::{
        helpers::{Hint, draw_box, fill, put, put_centered, put_right, render_hints, width},
        layout::overlay_area,
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

const MAX_WIDTH: u16 = 110;
const MAX_HEIGHT: u16 = 30;
const PADDING: u16 = 3;
const GAP: u16 = 3;
const BAR_WIDTH: u16 = 12;

fn hints() -> [Hint; 4] {
    let hint = |actions: &[Action], label| Hint::new(InputContext::Leaderboard, actions, label);
    let nav = |motions: [LeaderboardMotion; 2]| motions.map(Action::LeaderboardNav);
    [
        // the last ones are left out if there is no space
        hint(&[Action::LeaderboardClose], "close"),
        hint(
            &nav([LeaderboardMotion::Up, LeaderboardMotion::Down]),
            "move",
        ),
        hint(
            &nav([LeaderboardMotion::Home, LeaderboardMotion::End]),
            "first and last",
        ),
        Hint::text("letter", "sort"),
    ]
}

struct Column {
    /// Its first letter is the key to sort by it
    label: &'static str,
    sort_by: LeaderboardColumn,
    width: u16,
    is_number: bool,
    show: fn(&LeaderboardResult) -> String,
}

/// The most important ones first, as those on the right are left out if there is no space.
/// The date goes to the end.
const COLUMNS: [Column; 8] = [
    Column {
        label: "wpm",
        sort_by: LeaderboardColumn::Wpm,
        width: 5,
        is_number: true,
        show: |result| result.wpm.to_string(),
    },
    Column {
        label: "date",
        sort_by: LeaderboardColumn::CreatedAt,
        width: 17,
        is_number: false,
        show: |result| result.created_at.format("%d %b %Y %H:%M").to_string(),
    },
    Column {
        label: "accuracy",
        sort_by: LeaderboardColumn::Accuracy,
        width: 10,
        is_number: true,
        show: |result| format!("{}%", result.accuracy),
    },
    Column {
        label: "raw",
        sort_by: LeaderboardColumn::RawWpm,
        width: 5,
        is_number: true,
        show: |result| result.raw_wpm.to_string(),
    },
    Column {
        label: "consistency",
        sort_by: LeaderboardColumn::Consistency,
        width: 13,
        is_number: true,
        show: |result| format!("{}%", result.consistency),
    },
    Column {
        label: "mode",
        sort_by: LeaderboardColumn::ModeKind,
        width: 10,
        is_number: false,
        show: |result| {
            let value = usize::try_from(result.mode_value).unwrap_or_default();
            ModeKind::from_display(&result.mode_kind).describe(value)
        },
    },
    Column {
        label: "language",
        sort_by: LeaderboardColumn::Language,
        width: 14,
        is_number: false,
        show: |result| result.language.to_lowercase(),
    },
    Column {
        label: "errors",
        sort_by: LeaderboardColumn::ErrorCount,
        width: 8,
        is_number: true,
        show: |result| result.error_count.to_string(),
    },
];

pub fn render(frame: &mut Frame, app: &mut App, theme: &Theme, area: Rect) {
    let Some(leaderboard) = app.leaderboard.as_mut().filter(|board| board.is_open()) else {
        return;
    };
    let outer = overlay_area(MAX_WIDTH, MAX_HEIGHT, area);
    draw_box(frame, outer, theme);
    let inner = Rect {
        x: outer.x + PADDING,
        y: outer.y + 1,
        width: outer.width - 2 * PADDING,
        height: outer.height - 2,
    };
    let total = leaderboard.state.as_ref().map_or(0, |state| state.count);
    let selected = leaderboard.table.selected().unwrap_or(0);
    let title = Style::new().fg(theme.main()).bold();
    put(frame, inner.x, inner.y, inner.right(), "leaderboard", title);
    let status = match total {
        0 => "0 results".to_string(),
        total => format!("{}/{total}", selected + 1),
    };
    put_right(
        frame,
        inner.x + 12,
        inner.y,
        inner.right(),
        &status,
        theme.sub(),
    );

    let has_hints = inner.height >= 10;
    if has_hints {
        let row = Rect::new(inner.x, inner.bottom() - 1, inner.width, 1);
        render_hints(frame, row, theme.fg(), theme.sub(), &hints());
    }
    let table = Rect {
        y: inner.y + 2,
        height: inner.height - 2 - if has_hints { 2 } else { 0 },
        ..inner
    };
    if leaderboard.data().is_empty() {
        let row = Rect {
            y: table.y + table.height / 2,
            height: 1,
            ..table
        };
        put_centered(
            frame,
            row,
            "finish a test and it shows up here",
            theme.sub(),
        );
        return;
    }

    let sort = leaderboard.current_sort();
    let sort = (sort.0.to_value(), sort.1.clone());
    let (columns, with_bar) = visible_columns(table.width, sort.0);
    render_header(frame, theme, table, &columns, with_bar, &sort);

    let rows = Rect {
        y: table.y + 1,
        height: table.height - 1,
        ..table
    };
    let height = usize::from(rows.height);
    leaderboard.visible_rows = height;
    let lowest = (selected + 1).saturating_sub(height);
    let offset = leaderboard.table.offset().clamp(lowest, selected);
    *leaderboard.table.offset_mut() = offset;

    let fastest = leaderboard.data().iter().map(|result| result.wpm).max();
    let fastest = f64::from(fastest.unwrap_or(1).max(1));
    let results = leaderboard.data().iter().enumerate().skip(offset);
    for ((idx, result), y) in results.zip(rows.top()..rows.bottom()) {
        let mut bg = theme.surface();
        if idx == selected {
            bg = mix(bg, theme.main(), 0.16);
            let bar = Rect::new(rows.x - 2, y, rows.width + 4, 1);
            fill(frame, bar, bg);
            let marker = Style::new().fg(theme.main()).bg(bg);
            put(frame, bar.x, y, rows.right(), "▌", marker);
        }
        let mut x = rows.x;
        for column in &columns {
            let color = match column.sort_by {
                LeaderboardColumn::Wpm => theme.main(),
                LeaderboardColumn::CreatedAt => theme.sub(),
                _ => theme.fg(),
            };
            let style = Style::new().fg(color).bg(bg);
            let end = x + column.width;
            let value = truncate_to_width(&(column.show)(result), usize::from(column.width));
            if column.is_number {
                put_right(frame, x, y, end, &value, style);
            } else {
                put(frame, x, y, end, &value, style);
            }
            x = end + GAP;
            if with_bar && matches!(column.sort_by, LeaderboardColumn::Wpm) {
                let share = f64::from(result.wpm) / fastest;
                let color = mix(bg, theme.main(), 0.25 + 0.45 * share);
                render_bar(frame, x, y, share, Style::new().fg(color).bg(bg));
                x += BAR_WIDTH + GAP;
            }
        }
    }
}

/// Which columns there is space for, and whether there is some left for a bar. The one that they are
/// sorted by is always there, or the order would look random.
fn visible_columns(width: u16, sort_by: &str) -> (Vec<&'static Column>, bool) {
    let is_sorted_by = |column: &Column| column.sort_by.to_value() == sort_by;
    let mut left = width + GAP;
    let mut by_importance: Vec<usize> = (0..COLUMNS.len()).collect();
    // after the speed
    by_importance[1..].sort_by_key(|idx| !is_sorted_by(&COLUMNS[*idx]));
    let mut visible: Vec<usize> = by_importance
        .into_iter()
        .take_while(|idx| {
            let needed = COLUMNS[*idx].width + GAP;
            let fits = left >= needed;
            left = left.saturating_sub(needed);
            fits
        })
        .collect();
    let with_bar = visible.len() == COLUMNS.len() && left >= BAR_WIDTH + GAP;
    let is_date = |idx: &usize| matches!(COLUMNS[*idx].sort_by, LeaderboardColumn::CreatedAt);
    visible.sort_by_key(|idx| (is_date(idx), *idx));
    (visible.iter().map(|idx| &COLUMNS[*idx]).collect(), with_bar)
}

fn render_header(
    frame: &mut Frame,
    theme: &Theme,
    area: Rect,
    columns: &[&Column],
    with_bar: bool,
    (sort_by, order): &(&str, SortOrder),
) {
    let arrow = match order {
        SortOrder::Descending => "↓",
        SortOrder::Ascending => "↑",
    };
    let bg = theme.surface();
    let mut x = area.x;
    for column in columns {
        let end = x + column.width;
        let is_active = column.sort_by.to_value() == *sort_by;
        let color = if is_active { theme.main() } else { theme.sub() };
        let style = Style::new().fg(color).bg(bg);
        let start = if column.is_number {
            end - width(column.label)
        } else {
            x
        };
        let (key, rest) = column.label.split_at(1);
        let after_key = put(frame, start, area.y, end, key, style.underlined());
        let after = put(frame, after_key, area.y, end, rest, style);
        if is_active {
            // there is always space for it, either in the column or between two of them
            put(frame, after + 1, area.y, area.right() + 2, arrow, style);
        }
        x = end + GAP;
        if with_bar && matches!(column.sort_by, LeaderboardColumn::Wpm) {
            x += BAR_WIDTH + GAP;
        }
    }
}

fn render_bar(frame: &mut Frame, x: u16, y: u16, share: f64, style: Style) {
    const PARTS: [&str; 8] = ["", "▏", "▎", "▍", "▌", "▋", "▊", "▉"];
    let eighths = (share * f64::from(BAR_WIDTH) * 8.0).round() as usize;
    let end = x + BAR_WIDTH;
    let x = put(frame, x, y, end, &"█".repeat(eighths / 8), style);
    put(frame, x, y, end, PARTS[eighths % 8], style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_sorted_column_is_visible() {
        let labels = |width, sort_by: &LeaderboardColumn| -> Vec<&str> {
            let (columns, _) = visible_columns(width, sort_by.to_value());
            columns.iter().map(|column| column.label).collect()
        };
        // from the narrowest terminal there can be
        for width in 29..=MAX_WIDTH {
            for column in &COLUMNS {
                let shown = labels(width, &column.sort_by);
                assert!(shown.contains(&column.label), "{} in {width}", column.label);
                assert_eq!(shown[0], "wpm");
            }
        }
        let by_wpm = labels(50, &LeaderboardColumn::Wpm);
        assert_eq!(by_wpm, ["wpm", "accuracy", "raw", "date"]);
        let by_language = labels(50, &LeaderboardColumn::Language);
        assert_eq!(by_language, ["wpm", "language", "date"]);
    }
}
