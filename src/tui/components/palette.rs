//! The command palette: what is searched for, and below it what there is

use crate::{
    actions::Action,
    app::App,
    common::color::mix,
    input::InputContext,
    menu::MenuMotion,
    modal::{Modal, ModalContext},
    palette::{Entry, Kind, Palette, SEPARATOR},
    theme::{self, Theme},
    tui::{
        helpers::{Hint, draw_box, fill, put, put_right, render_hints, width},
        screen::Frame,
    },
};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
};

const WIDTH: u16 = 66;
const MAX_LIST_HEIGHT: u16 = 14;
/// Space between the edge of the box and what is in it
const PADDING: u16 = 3;
/// For the mark at what is in use. Everything lines up after it, the search too
const MARK_WIDTH: u16 = 2;
/// Edges, search, hints, and an empty line above and below the list
const AROUND_LIST: u16 = 6;

fn hints(palette: &Palette) -> Vec<Hint> {
    let hint = |actions: &[Action], label| Hint::new(InputContext::Palette, actions, label);
    let up_and_down = [MenuMotion::Up, MenuMotion::Down].map(Action::PaletteNav);
    let is_inside = palette.input.is_some() || palette.group().is_some();
    let mut hints = vec![hint(&[Action::PaletteSelect], "select")];
    if palette.input.is_none() {
        hints.push(hint(&up_and_down, "move"));
    }
    let label = if is_inside { "back" } else { "close" };
    hints.push(hint(&[Action::PaletteBack], label));
    hints
}

pub fn render(frame: &mut Frame, app: &mut App, theme: &Theme, area: Rect) {
    let Some(palette) = &mut app.palette else {
        return;
    };
    // it hangs from the top, so that only its end moves when there is less to show
    let top = area.y + (area.height / 10).min(6);
    let space = area.bottom().saturating_sub(top + 1).max(AROUND_LIST + 1);
    // some of the test stays visible, to see what a theme does to it
    let list_height = (area.height / 3).clamp(4, MAX_LIST_HEIGHT);
    let rows = match palette.input {
        Some(_) => 1,
        None => u16::try_from(palette.len()).unwrap_or(u16::MAX).max(1),
    };
    let height = (rows.min(list_height) + AROUND_LIST).min(space);
    let box_width = WIDTH.min(area.width.saturating_sub(4).max(35));
    let outer = Rect {
        x: area.x + area.width.saturating_sub(box_width) / 2,
        y: top,
        width: box_width,
        height,
    }
    .intersection(area);
    draw_box(frame, outer, theme);
    let inner = Rect {
        x: outer.x + PADDING,
        y: outer.y + 1,
        width: outer.width.saturating_sub(2 * PADDING),
        height: outer.height.saturating_sub(2),
    };

    let row = Rect { height: 1, ..inner };
    let has_hints = inner.height >= 5;
    if has_hints {
        let row = Rect {
            y: inner.bottom() - 1,
            ..row
        };
        render_hints(frame, row, theme.fg(), theme.sub(), &hints(palette));
    }
    let list = Rect {
        y: inner.y + 2,
        height: inner.height.saturating_sub(if has_hints { 4 } else { 2 }),
        ..inner
    };
    if let Some(input) = &palette.input {
        let group = palette.entry(palette.selected());
        let group = group.and_then(|entry| palette.group_of(entry).or(palette.group()));
        let group = group.map_or("", |group| &group.name);
        render_input(frame, input, group, theme, row, list);
        return;
    }
    render_search(frame, palette, theme, row);
    palette.height = usize::from(list.height);
    render_list(frame, palette, theme, list);
}

fn render_search(frame: &mut Frame, palette: &Palette, theme: &Theme, area: Rect) {
    let total = palette.len();
    let position = (palette.selected() + 1).min(total);
    let counter = format!("{position}/{total}");
    let end = put_right(frame, area.x, area.y, area.right(), &counter, theme.sub()) - 1;
    let area = Rect {
        width: end.saturating_sub(area.x),
        ..area
    };
    let group = palette.group().map_or("", |group| &group.name);
    render_field(frame, &[group], palette.query(), "search…", theme, area);
}

/// A line to type in, after the names of where that is
fn render_field(
    frame: &mut Frame,
    place: &[&str],
    text: &str,
    placeholder: &str,
    theme: &Theme,
    area: Rect,
) {
    let (y, end) = (area.y, area.right());
    let mut x = put(frame, area.x, y, end, "› ", theme.main());
    for name in place.iter().filter(|name| !name.is_empty()) {
        x = put(frame, x, y, end, name, theme.main());
        x = put(frame, x, y, end, SEPARATOR, theme.sub());
    }
    if text.is_empty() {
        put(frame, x, y, end, placeholder, theme.sub());
    }
    // the end is where the typing happens, so that has to be visible
    let mut visible = text;
    while width(visible) + 1 > end.saturating_sub(x) && !visible.is_empty() {
        let mut chars = visible.chars();
        chars.next();
        visible = chars.as_str();
    }
    let x = put(frame, x, y, end, visible, theme.fg());
    frame.set_cursor_position((x.min(area.right().saturating_sub(1)), y));
}

/// The search turns into a field for the value, so that there is no need to look anywhere else
fn render_input(
    frame: &mut Frame,
    input: &Modal,
    group: &str,
    theme: &Theme,
    area: Rect,
    below: Rect,
) {
    let Some(buffer) = &input.buffer else {
        return;
    };
    let unit = match input.ctx {
        ModalContext::CustomTime => "seconds",
        ModalContext::CustomWordCount => "words",
        _ => "lines",
    };
    let end = put_right(frame, area.x, area.y, area.right(), unit, theme.sub()) - 1;
    let field = Rect {
        width: end.saturating_sub(area.x),
        ..area
    };
    let place = [group, "custom"];
    render_field(
        frame,
        &place,
        &buffer.input,
        &buffer.placeholder,
        theme,
        field,
    );
    let (text, color) = match &buffer.error {
        Some(error) => (error.to_lowercase(), theme.error()),
        None => (
            format!("from {} to {}", buffer.min_val, buffer.max_val),
            theme.sub(),
        ),
    };
    if below.height > 0 {
        put(
            frame,
            below.x + MARK_WIDTH,
            below.y,
            below.right(),
            &text,
            color,
        );
    }
}

fn render_list(frame: &mut Frame, palette: &mut Palette, theme: &Theme, area: Rect) {
    if palette.is_empty() {
        if area.height > 0 {
            let x = area.x + MARK_WIDTH;
            put(frame, x, area.y, area.right(), "nothing found", theme.sub());
        }
        return;
    }
    // what is selected stays in the middle, so that there is always something to see on both sides
    let (height, selected) = (usize::from(area.height), palette.selected());
    let last_offset = palette.len().saturating_sub(height);
    let offset = selected.saturating_sub(height / 2).min(last_offset);
    let mut positions = Vec::new();
    for (place, y) in (offset..palette.len()).zip(area.y..area.bottom()) {
        palette.highlight(place, &mut positions);
        let Some(entry) = palette.entry(place) else {
            break;
        };
        let row = Rect {
            y,
            height: 1,
            ..area
        };
        let is_selected = place == selected;
        let group = palette.group_of(entry);
        render_entry(frame, entry, group, &positions, is_selected, theme, row);
    }
}

fn render_entry(
    frame: &mut Frame,
    entry: &Entry,
    group: Option<&Entry>,
    positions: &[usize],
    is_selected: bool,
    theme: &Theme,
    area: Rect,
) {
    let (y, mut end) = (area.y, area.right());
    let mut bg = theme.surface();
    if is_selected {
        // the highlight goes on into the padding, so that the text stays where it is
        bg = mix(bg, theme.main(), 0.16);
        let bar = Rect::new(area.x - 2, y, area.width + 4, 1);
        fill(frame, bar, bg);
        let style = Style::new().fg(theme.main()).bg(bg);
        put(frame, bar.x, y, end, "▌", style);
    }
    let style = |color| Style::new().fg(color).bg(bg);
    if entry.is_current {
        put(frame, area.x, y, end, "✓", style(theme.main()));
    }

    if let Kind::Run(Action::SetTheme(name)) = &entry.kind
        && let Ok(theme) = theme::theme_manager().get_theme(name)
    {
        for color in [theme.fg(), theme.main(), theme.background()] {
            end = put_right(frame, area.x, y, end, "●", style(color)) - 1;
        }
    } else if !entry.about.is_empty() {
        // a long one must not hide what it is about
        let room = area
            .width
            .saturating_sub(MARK_WIDTH + width(&entry.name) + 3);
        if width(&entry.about) <= room {
            end = put_right(frame, area.x, y, end, &entry.about, style(theme.sub()));
        }
    }
    let end = end.saturating_sub(1);

    let mut x = area.x + MARK_WIDTH;
    let is_found = |idx| positions.binary_search(&idx).is_ok();
    if let Some(group) = group {
        // many entries have the same group, so it only hints at why they are here
        let found = mix(theme.sub(), theme.fg(), 0.5);
        x = put_found(frame, x, y, end, &group.name, |idx| {
            style(if is_found(idx) { found } else { theme.sub() })
        });
        x = put(frame, x, y, end, SEPARATOR, style(theme.sub()));
    }
    let start = entry.name_start();
    x = put_found(frame, x, y, end, &entry.name, |idx| {
        if is_found(start + idx) {
            style(theme.main()).add_modifier(Modifier::BOLD)
        } else {
            style(theme.fg())
        }
    });
    // there is more to come
    if matches!(entry.kind, Kind::Group | Kind::Ask(_)) {
        put(frame, x, y, end, "…", style(theme.sub()));
    }
}

/// Writes a text in which characters have different styles, and shows if it had to be cut off
fn put_found(
    frame: &mut Frame,
    mut x: u16,
    y: u16,
    end: u16,
    text: &str,
    style: impl Fn(usize) -> Style,
) -> u16 {
    let is_too_long = x + width(text) > end;
    let last = if is_too_long {
        end.saturating_sub(1)
    } else {
        end
    };
    for (idx, chr) in text.chars().enumerate() {
        let next = put(frame, x, y, last, chr.encode_utf8(&mut [0; 4]), style(idx));
        if next == x && is_too_long {
            return put(frame, x, y, end, "…", style(idx));
        }
        x = next;
    }
    x
}
