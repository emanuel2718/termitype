//! How it is going so far. Takes up the whole screen, with a page for each question that somebody may
//! have. Every page shows the most important things first, and more of them if there is more space.
//!
//! It looks like the results: gray labels, plain values, and a single color for what is worth a look.

mod badges;
mod habits;
mod keys;
mod overview;
mod table;
mod words;

use crate::{
    actions::Action,
    app::App,
    common::color::mix,
    config::ModeKind,
    input::InputContext,
    stats::{Day, FilterPart, Length, Page, Stats},
    theme::Theme,
    tui::{
        helpers::{Hint, put, put_centered, put_right, put_shortened, width, wrap_text},
        layout::centered_rect,
        screen::Frame,
    },
};
use chrono::NaiveDate;
use ratatui::{
    layout::Rect,
    style::{Color, Style},
};

/// A year of weeks fits into this, and lines would be hard to follow if it was any wider
const MAX_WIDTH: u16 = 112;
const MAX_HEIGHT: u16 = 44;
/// It takes this many columns for two parts next to each other
const MIN_WIDTH_FOR_TWO: u16 = 72;

/// Grow the margins one cell at a time. Making the window larger should never shrink the report.
fn layout(area: Rect) -> (Rect, Rect, Option<Rect>) {
    let width = match area.width {
        100.. => (area.width - 8).max(99 - 4),
        60.. => (area.width - 4).max(59 - 2),
        _ => area.width.saturating_sub(2),
    };
    let height = area.height.min(MAX_HEIGHT);
    let stage = centered_rect(width.min(MAX_WIDTH), height, area);
    let above = u16::from(height >= 22) + u16::from(height >= 36);
    let below_hints = u16::from(height >= 23) + u16::from(height >= 37);
    let stage = Rect {
        height: height.saturating_sub(above + below_hints),
        y: stage.y + above,
        ..stage
    };
    let header = top(stage, 2 + u16::from(height >= 35));
    let hints = (height >= 10).then(|| Rect::new(stage.x, stage.bottom() - 1, stage.width, 1));
    let bottom = match height {
        34.. => 3,
        10.. => 2,
        9 => 1,
        _ => 0,
    };
    let mut content = below(stage, header.height);
    content.height = content.height.saturating_sub(bottom);
    (header, content, hints)
}

fn replay_message(stats: &Stats) -> Option<&'static str> {
    if stats.replay_error {
        Some("Could not read replays. Reopen stats to try again.")
    } else if stats.is_loading() {
        Some("Reading replays…")
    } else {
        None
    }
}

/// Draw the report and return the row to keep free for its shortcuts.
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect) -> Option<Rect> {
    let stats = app.stats.as_ref()?;
    let show_report = match stats.page {
        Page::Overview => overview::render,
        Page::Keys => keys::render,
        Page::Words => words::render,
        Page::Habits => habits::render,
        Page::Badges => return Some(badges::render(frame, app, theme, area)),
    };
    let (header, content, hints) = layout(area);
    render_header(frame, stats, theme, header);
    if let Some(row) = hints {
        render_hints(frame, theme, row, stats.page);
    }

    let report = &stats.report;
    let needs_replays = matches!(stats.page, Page::Keys | Page::Words);
    let message = if stats.tests.is_empty() {
        "Nothing here yet. It starts with your first test."
    } else if report.tests == 0 {
        "There are no tests like that"
    } else if needs_replays && let Some(message) = replay_message(stats) {
        message
    } else if needs_replays && report.typing.tests == 0 {
        "Nothing here yet. This comes from replays, so your next tests will fill it."
    } else if stats.page == Page::Keys && report.keys.is_empty() {
        "A few more tests, and your keys will be here"
    } else {
        show_report(frame, stats, theme, content);
        return hints;
    };
    let lines = wrap_text(message, content.width);
    // Center once, against the screen. Centering again inside a rounded column can drift a cell.
    let middle = centered_rect(area.width, lines.len() as u16, area).clamp(content);
    for (y, line) in (middle.y..middle.bottom()).zip(&lines) {
        put_centered(frame, Rect { y, ..area }, line, theme.sub());
    }
    hints
}

/// The pages on the left, and which tests they are about on the right
fn render_header(frame: &mut Frame, stats: &Stats, theme: &Theme, area: Rect) {
    let gap = if area.width >= 56 { 3 } else { 2 };
    let mut x = area.x;
    for page in Page::ALL {
        let style = if page == stats.page {
            Style::new().fg(theme.main()).bold()
        } else {
            Style::new().fg(theme.sub())
        };
        x = put(frame, x, area.y, area.right(), page.name(), style) + gap;
    }

    let filter = &stats.filter;
    let length = filter.length.map(describe_length);
    let language = filter.language.and_then(|idx| stats.languages.get(idx));
    let parts = [
        (filter.range.name(), filter.range != Default::default()),
        (length.as_deref().unwrap_or("all tests"), length.is_some()),
        (language.map_or("", String::as_str), language.is_some()),
    ];
    let parts = parts.iter().filter(|(name, _)| !name.is_empty());
    let needed = |parts: &[&(&str, bool)]| -> u16 {
        let widths = parts.iter().map(|(name, _)| width(name) + 2);
        widths.sum::<u16>().saturating_sub(2)
    };
    // those that hide something are always there, and the others if there is space
    let space = area.right().saturating_sub(x);
    let mut shown: Vec<_> = parts.collect();
    let mut y = area.y;
    if needed(&shown) > space {
        shown.retain(|(_, is_active)| *is_active);
        if needed(&shown) > space {
            y += 1;
        }
    }
    let mut x = area.right().saturating_sub(needed(&shown)).max(area.x);
    for (idx, (name, is_active)) in shown.iter().enumerate() {
        if idx > 0 {
            x = put(frame, x, y, area.right(), ", ", theme.sub());
        }
        let color = if *is_active {
            theme.main()
        } else {
            theme.sub()
        };
        x = put_shortened(frame, x, y, area.right(), name, color);
    }
}

/// Keep the shared shortcuts in place as the page changes. On the keyboard page the arrows
/// still need to fit, even if it means showing fewer filters.
fn render_hints(frame: &mut Frame, theme: &Theme, area: Rect, page: Page) {
    const GAP: u16 = 3;
    let hint = |actions: &[Action], label| Hint::new(InputContext::Stats, actions, label);
    let label = mix(theme.background(), theme.sub(), 0.75);
    let mut x = area.x;
    let mut add = |hint: Hint, end| {
        if hint.key.is_empty() {
            return true;
        }
        if x + hint.width() > end {
            return false;
        }
        hint.render(frame, x, area.y, theme.sub(), label);
        x += hint.width() + GAP;
        true
    };
    let end = area.right();
    if !add(hint(&[Action::StatsClose], "close"), end)
        || !add(
            hint(&[Action::StatsPage(false), Action::StatsPage(true)], "page"),
            end,
        )
    {
        return;
    }
    let key = (page == Page::Keys)
        .then(|| hint(&[Action::StatsKey(false), Action::StatsKey(true)], "key"))
        .filter(|hint| !hint.key.is_empty());
    let limit = end.saturating_sub(key.as_ref().map_or(0, |hint| hint.width() + GAP));
    add(hint(&[Action::OpenBadges], "badges"), limit);
    for (part, label) in [
        (FilterPart::Range, "time"),
        (FilterPart::Length, "tests"),
        (FilterPart::Language, "language"),
    ] {
        if !add(hint(&[Action::StatsFilter(part, true)], label), limit) {
            break;
        }
    }
    if matches!(page, Page::Keys | Page::Words) {
        add(hint(&[Action::StatsOrder], "sort"), limit);
    }
    if let Some(key) = key {
        add(key, end);
    }
    let all = hint(&[Action::LeaderboardToggle], "all results");
    if !all.key.is_empty() && x + all.width() <= end {
        all.render(frame, end - all.width(), area.y, theme.sub(), label);
    }
}

/// What is left of an area below its first rows
fn below(area: Rect, rows: u16) -> Rect {
    let rows = rows.min(area.height);
    Rect {
        y: area.y + rows,
        height: area.height - rows,
        ..area
    }
}

/// The first rows of an area
fn top(area: Rect, rows: u16) -> Rect {
    Rect {
        height: rows.min(area.height),
        ..area
    }
}

/// Rows that a part of a page needs, and what it can make use of. The ones with the lowest priority get
/// their space first
#[derive(Debug, Clone, Copy)]
struct Part {
    min: u16,
    max: u16,
    priority: u8,
}

impl Part {
    const fn new(min: u16, max: u16, priority: u8) -> Self {
        Self { min, max, priority }
    }
}

/// Puts parts below each other, always with the same gap between them. Those without enough space have no
/// rows, and the others grow in turns for as long as there is space left
fn stack<const COUNT: usize>(area: Rect, gap: u16, parts: [Part; COUNT]) -> [Rect; COUNT] {
    let mut order: Vec<usize> = (0..COUNT).collect();
    order.sort_by_key(|idx| parts[*idx].priority);
    let mut heights = [0; COUNT];
    let mut left = area.height + gap;
    for idx in order {
        let needed = parts[idx].min + gap;
        if parts[idx].min > 0 && needed <= left {
            heights[idx] = parts[idx].min;
            left -= needed;
        }
    }
    let mut has_grown = true;
    while has_grown {
        has_grown = false;
        for (height, part) in heights.iter_mut().zip(&parts) {
            if *height > 0 && *height < part.max && left > 0 {
                *height += 1;
                left -= 1;
                has_grown = true;
            }
        }
    }
    let mut y = area.y;
    heights.map(|height| {
        let part = Rect { y, height, ..area };
        y += if height > 0 { height + gap } else { 0 };
        part
    })
}

/// The gap between parts that are not next to each other but below each other
const fn gap_for(area: Rect) -> u16 {
    if area.height >= 26 { 2 } else { 1 }
}

/// Splits an area into columns of the same width
fn columns<const COUNT: usize>(area: Rect, gap: u16) -> [Rect; COUNT] {
    let count = COUNT as u16;
    // the last one ends where the area does
    let start = |idx: u16| {
        let total = u32::from(area.width + gap) * u32::from(idx);
        area.x + (total / u32::from(count)) as u16
    };
    std::array::from_fn(|idx| {
        let idx = idx as u16;
        let x = start(idx);
        Rect {
            x,
            width: (start(idx + 1) - x).saturating_sub(gap),
            ..area
        }
    })
}

/// The same for two of them, where the first one is a bit wider
fn two_columns(area: Rect) -> [Rect; 2] {
    const GAP: u16 = 8;
    let first = (area.width.saturating_sub(GAP) * 13).div_ceil(25);
    let second = area.width.saturating_sub(first + GAP);
    [
        Rect {
            width: first,
            ..area
        },
        Rect {
            x: area.right() - second,
            width: second,
            ..area
        },
    ]
}

/// The answer that a page starts with, and what to make of it if there is space for that
fn render_sentence(frame: &mut Frame, theme: &Theme, area: Rect, answer: &str, advice: &str) {
    if area.height == 0 {
        return;
    }
    let x = put(frame, area.x, area.y, area.right(), answer, theme.fg()) + 1;
    if x + width(advice) <= area.right() {
        put(frame, x, area.y, area.right(), advice, theme.sub());
    }
}

/// There is no space for half of a sentence
fn sentence_part(area: Rect, answer: &str) -> Part {
    let fits = !answer.is_empty() && width(answer) <= area.width;
    Part::new(u16::from(fits), 1, 1)
}

/// A title, and a note on the right if there is space for it
fn render_title(frame: &mut Frame, theme: &Theme, area: Rect, title: &str, note: &str) {
    if area.height == 0 {
        return;
    }
    let style = Style::new().fg(theme.fg()).bold();
    let x = put(frame, area.x, area.y, area.right(), title, style);
    if x + 4 + width(note) <= area.right() {
        put_right(frame, x, area.y, area.right(), note, theme.sub());
    }
}

fn describe_length((kind, value): Length) -> String {
    match kind {
        ModeKind::Time => format!("{value} sec"),
        ModeKind::Words => format!("{value} words"),
        ModeKind::Quote => kind.describe(value),
    }
}

fn describe_time(seconds: f64) -> String {
    let seconds = seconds.round() as u64;
    match (seconds / 3600, seconds / 60 % 60) {
        (0, 0) => format!("{seconds}s"),
        (0, minutes) => format!("{minutes}m"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

fn describe_share(share: f64) -> String {
    match (share * 100.0).round() as u32 {
        0 if share > 0.0 => "<1%".to_string(),
        percent => format!("{percent}%"),
    }
}

/// Something that may not be known
fn describe(value: Option<f64>, describe: impl Fn(f64) -> String) -> String {
    value.map_or_else(|| "-".to_string(), describe)
}

fn describe_wpm(wpm: f64) -> String {
    format!("{wpm:.0}")
}

/// `a, b and c`
fn join(names: &[impl ToString]) -> String {
    let names: Vec<String> = names.iter().map(ToString::to_string).collect();
    match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, names)) => format!("{} and {last}", names.join(", ")),
        None => String::new(),
    }
}

fn date_of(day: Day) -> Option<NaiveDate> {
    /// The day before the first one of the year 1
    const COMMON_ERA: Day = 1_721_425;
    NaiveDate::from_num_days_from_ce_opt(i32::try_from(day - COMMON_ERA).ok()?)
}

/// `dec`
fn month_of(date: NaiveDate) -> String {
    date.format("%b").to_string().to_lowercase()
}

/// A color on top of another one, where 0 leaves nothing of it. Terminals without true colors know no
/// shades, so there it is either one or the other
fn shade(behind: Color, color: Color, amount: f64) -> Color {
    match color {
        Color::Rgb(..) => mix(behind, color, amount),
        _ if amount > 0.0 => color,
        _ => behind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::screen::Screen;

    #[test]
    fn margins_are_balanced_and_growing_the_window_never_shrinks_the_report() {
        for width in 35..=140 {
            for height in 8..=60 {
                let area = Rect::new(2, 3, width, height);
                let (header, content, hints) = layout(area);
                let wider = layout(Rect::new(2, 3, width + 1, height)).1;
                let taller = layout(Rect::new(2, 3, width, height + 1)).1;
                assert!(wider.width >= content.width, "{area}");
                assert!(taller.height >= content.height, "{area}");
                assert!((content.x - area.x).abs_diff(area.right() - content.right()) <= 1);
                assert_eq!(header.bottom(), content.y);
                if let Some(hints) = hints {
                    assert!(content.bottom() < hints.y);
                    assert!((header.y - area.y).abs_diff(area.bottom() - hints.bottom()) <= 1);
                }
            }
        }
        let (_, content, hints) = layout(Rect::new(0, 0, 80, 24));
        assert_eq!(content.height, 18);
        assert_eq!(hints.unwrap().y, 22);
    }

    #[test]
    fn empty_reports_are_centered_on_the_screen() {
        let theme = Theme::fallback();
        let mut app = App::new(&crate::config::Config::default());
        app.stats = Some(Stats::default());
        for (width, height) in [(35, 8), (80, 24), (81, 25), (140, 50), (141, 51)] {
            let mut screen = Screen::new(width, height);
            let area = screen.area();
            screen.draw(|frame| {
                render(frame, &app, &theme, area);
            });
            let mut lines = Vec::new();
            let content = layout(area).1;
            for y in content.y..content.bottom() {
                let row: String = (0..width)
                    .map(|x| screen.buffer()[(x, y)].symbol())
                    .collect();
                if !row.trim().is_empty() {
                    let left = row.len() - row.trim_start().len();
                    let right = row.len() - row.trim_end().len();
                    assert!(left.abs_diff(right) <= 1, "{area}: {row}");
                    lines.push(y);
                }
            }
            let top = lines[0];
            let bottom = height - lines.last().unwrap() - 1;
            assert!(top.abs_diff(bottom) <= 1, "{area}");
        }
    }

    #[test]
    fn filters_keep_their_positions_across_pages() {
        let theme = Theme::fallback();
        let mut screen = Screen::new(76, 1);
        let area = screen.area();
        let mut places = Page::ALL
            .map(|page| {
                screen.draw(|frame| render_hints(frame, &theme, area, page));
                let cells = (0..area.width).map(|x| screen.buffer()[(x, 0)].symbol());
                let row: String = cells.collect();
                assert_eq!(row.contains("↑↓ key"), page == Page::Keys);
                ["time", "tests", "language"].map(|name| row.find(name).unwrap())
            })
            .into_iter();
        let first = places.next().unwrap();
        assert!(places.all(|pos| pos == first));
    }

    #[test]
    fn test_dates() {
        let date = |day| date_of(day).map(|date| date.to_string());
        assert_eq!(date(2_451_545).as_deref(), Some("2000-01-01"));
        assert_eq!(date(Day::MAX), None);
        assert_eq!(month_of(date_of(2_451_545).unwrap()), "jan");
    }

    #[test]
    fn test_descriptions() {
        assert_eq!(describe_time(42.0), "42s");
        assert_eq!(describe_time(660.0), "11m");
        assert_eq!(describe_time(7260.0), "2h 1m");
        assert_eq!(describe_share(0.0), "0%");
        assert_eq!(describe_share(0.004), "<1%");
        assert_eq!(describe_share(0.096), "10%");
        assert_eq!(join(&['a', 'b', 'c']), "a, b and c");
        assert_eq!(join(&["a", "b"]), "a and b");
        assert_eq!(join(&["a"]), "a");
    }

    #[test]
    fn test_columns_fill_the_area() {
        let area = Rect::new(3, 0, 80, 1);
        let [a, b, c] = columns(area, 5);
        assert_eq!((a.x, a.right() + 5), (3, b.x));
        assert_eq!(b.right() + 5, c.x);
        assert_eq!(c.right(), area.right());
        let [a, b] = two_columns(area);
        assert_eq!((a.x, a.right() + 8, b.right()), (3, b.x, area.right()));
        for width in 0..12 {
            two_columns(Rect::new(3, 0, width, 1));
        }
    }

    #[test]
    fn test_stack() {
        let heights = |height, gap| {
            let area = Rect::new(0, 5, 10, height);
            let parts = [Part::new(3, 3, 1), Part::new(4, 9, 3), Part::new(5, 6, 2)];
            stack(area, gap, parts).map(|part| (part.y - 5, part.height))
        };
        // the one in the middle can wait
        assert_eq!(heights(9, 1), [(0, 3), (4, 0), (4, 5)]);
        assert_eq!(heights(10, 1), [(0, 3), (4, 0), (4, 6)]);
        assert_eq!(heights(14, 1), [(0, 3), (4, 4), (9, 5)]);
        // both grow until one of them has enough
        assert_eq!(heights(18, 1), [(0, 3), (4, 7), (12, 6)]);
        assert_eq!(heights(50, 2), [(0, 3), (5, 9), (16, 6)]);
        assert_eq!(heights(2, 1), [(0, 0), (0, 0), (0, 0)]);
    }
}
