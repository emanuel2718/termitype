//! The command palette: what is searched for, and below it what there is

use crate::{
    actions::Action,
    app::App,
    common::color::mix,
    input::InputContext,
    menu::MenuMotion,
    modal::{Modal, ModalContext},
    palette::{Entry, Kind, Palette, SEPARATOR},
    theme::{self, MenuColors, Theme},
    tui::{
        components::theme_preview,
        helpers::{
            Hint, draw_overlay, fill, put, put_right, put_shortened, render_hints, visible_tail,
            width,
        },
        layout::{menu_bounds, stage},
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
    // Anchor search to the top of the test, even in a very tall window.
    // Only the bottom of the list moves as the search narrows.
    let stage = stage(area);
    let bounds = menu_bounds(area);
    let top = (stage.y + stage.height / 10).max(bounds.y);
    let space = bounds.bottom() - top;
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
    draw_overlay(frame, outer, theme);
    let inner = Rect {
        x: outer.x + PADDING,
        y: outer.y + 1,
        width: outer.width.saturating_sub(2 * PADDING),
        height: outer.height.saturating_sub(2),
    };

    let colors = theme.menu_colors(false);
    let row = Rect { height: 1, ..inner };
    let has_hints = inner.height >= 5;
    if has_hints {
        let row = Rect {
            y: inner.bottom() - 1,
            ..row
        };
        render_hints(frame, row, colors.fg, colors.sub, &hints(palette));
        // Use the gap above the hints so that moving onto a theme never
        // displaces search results, hints or the actual cursor.
        if matches!(palette.previewed(), Some(Action::SetTheme(_))) {
            theme_preview::render_sample(
                frame,
                theme,
                Rect {
                    y: row.y - 1,
                    ..row
                },
            );
        }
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
        render_input(frame, input, group, colors, row, list);
        return;
    }
    render_search(frame, palette, colors, row);
    palette.height = usize::from(list.height);
    render_list(frame, palette, colors, theme.menu_colors(true), list);
}

fn render_search(frame: &mut Frame, palette: &Palette, colors: MenuColors, area: Rect) {
    let total = palette.len();
    let position = (palette.selected() + 1).min(total);
    let counter = format!("{position}/{total}");
    let end = put_right(frame, area.x, area.y, area.right(), &counter, colors.sub) - 1;
    let area = Rect {
        width: end.saturating_sub(area.x),
        ..area
    };
    let group = palette.group().map_or("", |group| &group.name);
    render_field(frame, &[group], palette.query(), "search…", colors, area);
}

/// A line to type in, after the names of where that is
fn render_field(
    frame: &mut Frame,
    place: &[&str],
    text: &str,
    placeholder: &str,
    colors: MenuColors,
    area: Rect,
) {
    let (y, end) = (area.y, area.right());
    let mut x = put(frame, area.x, y, end, "› ", colors.main);
    for name in place.iter().filter(|name| !name.is_empty()) {
        x = put(frame, x, y, end, name, colors.main);
        x = put(frame, x, y, end, SEPARATOR, colors.sub);
    }
    if text.is_empty() {
        put_shortened(frame, x, y, end, placeholder, colors.sub);
    }
    // the end is where the typing happens, so that has to be visible
    let visible = visible_tail(text, end.saturating_sub(x + 1));
    let x = put(frame, x, y, end, visible, colors.fg);
    frame.set_cursor_position((x.min(area.right().saturating_sub(1)), y));
}

/// The search turns into a field for the value, so that there is no need to look anywhere else
fn render_input(
    frame: &mut Frame,
    input: &Modal,
    group: &str,
    colors: MenuColors,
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
    let end = put_right(frame, area.x, area.y, area.right(), unit, colors.sub) - 1;
    let field = Rect {
        width: end.saturating_sub(area.x),
        ..area
    };
    // The whole allowed value and its cursor must fit, even at 35 columns.
    let digits = buffer.max_val.ilog10() as u16 + 1;
    let prefix = width("› ") + width(group) + width(SEPARATOR);
    let custom = if prefix + width("custom") + width(SEPARATOR) + digits < field.width {
        "custom"
    } else {
        ""
    };
    render_field(
        frame,
        &[group, custom],
        &buffer.input,
        &buffer.placeholder,
        colors,
        field,
    );
    let (text, color) = match &buffer.error {
        Some(error) => (error.to_lowercase(), colors.error),
        None => (
            format!("from {} to {}", buffer.min_val, buffer.max_val),
            colors.sub,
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

fn render_list(
    frame: &mut Frame,
    palette: &mut Palette,
    colors: MenuColors,
    highlight: MenuColors,
    area: Rect,
) {
    if palette.is_empty() {
        if area.height > 0 {
            let x = area.x + MARK_WIDTH;
            put(frame, x, area.y, area.right(), "nothing found", colors.sub);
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
        let ink = if is_selected { highlight } else { colors };
        render_entry(frame, entry, group, &positions, is_selected, ink, row);
    }
}

fn render_entry(
    frame: &mut Frame,
    entry: &Entry,
    group: Option<&Entry>,
    positions: &[usize],
    is_selected: bool,
    colors: MenuColors,
    area: Rect,
) {
    let (y, mut end) = (area.y, area.right());
    let bg = colors.bg;
    if is_selected {
        // the highlight goes on into the padding, so that the text stays where it is
        let bar = Rect::new(area.x - 2, y, area.width + 4, 1);
        fill(frame, bar, bg);
        let style = Style::new().fg(colors.main).bg(bg);
        put(frame, bar.x, y, end, "▌", style);
    }
    let style = |color| Style::new().fg(color).bg(bg);
    if entry.is_current {
        put(frame, area.x, y, end, "✓", style(colors.main));
    }

    let prefix = group.map_or(0, |group| width(&group.name) + width(SEPARATOR));
    let more = matches!(entry.kind, Kind::Group | Kind::Ask(_));
    let label = MARK_WIDTH + prefix + width(&entry.name) + u16::from(more);
    let room = area.width.saturating_sub(label + 2);
    if room >= 5
        && let Kind::Run(Action::SetTheme(name)) = &entry.kind
        && let Ok(theme) = theme::theme_manager().get_theme(name)
    {
        for color in [theme.fg(), theme.main(), theme.background()] {
            end = put_right(frame, area.x, y, end, "●", style(color)) - 1;
        }
        end -= 1;
    } else if !entry.about.is_empty() && width(&entry.about) <= room {
        end = put_right(frame, area.x, y, end, &entry.about, style(colors.sub)) - 2;
    }

    let mut x = area.x + MARK_WIDTH;
    let is_found = |idx| positions.binary_search(&idx).is_ok();
    if let Some(group) = group {
        // many entries have the same group, so it only hints at why they are here
        let found = mix(colors.sub, colors.fg, 0.5);
        x = put_found(frame, x, y, end, &group.name, |idx| {
            style(if is_found(idx) { found } else { colors.sub })
        });
        x = put(frame, x, y, end, SEPARATOR, style(colors.sub));
    }
    let start = entry.name_start();
    x = put_found(frame, x, y, end, &entry.name, |idx| {
        if is_found(start + idx) {
            style(colors.main).add_modifier(Modifier::BOLD)
        } else {
            style(colors.fg)
        }
    });
    // there is more to come
    if more {
        put(frame, x, y, end, "…", style(colors.sub));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::screen::Screen;

    #[test]
    fn search_stays_with_the_test_as_the_list_shrinks() {
        let mut app = App::new(&crate::config::Config::default());
        let theme = Theme::fallback();
        for height in [8, 24, 31, 80] {
            let mut screen = Screen::new(81, height);
            app.palette = Some(Palette::new(&app.config, false));
            let mut search_row = None;
            for query in ["", "theme", "zzzzzz"] {
                let palette = app.palette.as_mut().unwrap();
                query.chars().for_each(|c| palette.type_char(c));
                screen.draw(|frame| render(frame, &mut app, &theme, frame.area()));
                let row = screen.cursor().unwrap().y;
                assert!(stage(screen.area()).rows().any(|r| r.y == row));
                assert_eq!(*search_row.get_or_insert(row), row);
            }
        }
    }

    #[test]
    fn previewing_a_theme_leaves_search_and_hints_in_place() {
        let mut app = App::new(&crate::config::Config::default());
        let theme = theme::theme_manager().get_theme("Serika Dark").unwrap();
        for (w, h) in [(35, 8), (40, 12), (80, 24), (121, 41)] {
            let mut screen = Screen::new(w, h);
            let mut palette = Palette::new(&app.config, false);
            "theme".chars().for_each(|c| palette.type_char(c));
            app.palette = Some(palette);
            let row_of = |screen: &Screen, text: &str| {
                (0..h).find(|&y| {
                    let row: String = (0..w).map(|x| screen.buffer()[(x, y)].symbol()).collect();
                    row.contains(text)
                })
            };
            screen.draw(|frame| render(frame, &mut app, &theme, frame.area()));
            let cursor = screen.cursor().unwrap();
            let hints = row_of(&screen, "enter select").unwrap();
            assert!(row_of(&screen, "small steps").is_none());
            app.palette.as_mut().unwrap().navigate(MenuMotion::Down);
            screen.draw(|frame| render(frame, &mut app, &theme, frame.area()));
            assert_eq!(screen.cursor(), Some(cursor));
            assert_eq!(row_of(&screen, "enter select"), Some(hints));
            let y = row_of(&screen, "small steps▏every day").unwrap();
            let x = (0..w)
                .find(|&x| screen.buffer()[(x, y)].symbol() == "▏")
                .unwrap();
            for (x, color) in [
                (x - 11, theme.fg()),
                (x - 3, theme.error()),
                (x, theme.main()),
                (x + 1, theme.sub()),
            ] {
                let cell = &screen.buffer()[(x, y)];
                assert_eq!((cell.fg, cell.bg), (color, theme.bg()));
            }
        }
    }

    #[test]
    fn descriptions_never_displace_the_command_in_a_flat_search() {
        let mut palette = Palette::new(&crate::config::Config::default(), false);
        "race best".chars().for_each(|chr| palette.type_char(chr));
        let entry = palette.entry(0).unwrap();
        let group = palette.group_of(entry);
        let mut screen = Screen::new(35, 1);
        let theme = Theme::fallback();
        screen.draw(|frame| {
            render_entry(
                frame,
                entry,
                group,
                &[],
                true,
                theme.menu_colors(true),
                Rect::new(3, 0, 29, 1),
            );
        });
        let row: String = (0..35).map(|x| screen.buffer()[(x, 0)].symbol()).collect();
        assert!(row.contains("race › best"), "{row}");
    }

    #[test]
    fn the_largest_custom_values_fit_beside_the_cursor() {
        let theme = Theme::fallback();
        for (ctx, group) in [
            (ModalContext::CustomTime, "time"),
            (ModalContext::CustomWordCount, "words"),
            (ModalContext::CustomLineCount, "lines"),
        ] {
            let mut input = Modal::new(ctx);
            let buffer = input.buffer.as_mut().unwrap();
            buffer.input = buffer.max_val.to_string();
            let value = &input.buffer.as_ref().unwrap().input;
            for width in 29..=60 {
                let mut screen = Screen::new(width, 3);
                screen.draw(|frame| {
                    render_input(
                        frame,
                        &input,
                        group,
                        theme.menu_colors(false),
                        Rect::new(0, 0, width, 1),
                        Rect::default(),
                    )
                });
                let end = screen.cursor().unwrap().x;
                let shown: String = (0..end).map(|x| screen.buffer()[(x, 0)].symbol()).collect();
                assert!(shown.contains(group) && shown.ends_with(value), "{shown}");
                assert_eq!(screen.buffer()[(end, 0)].symbol(), " ");
            }
        }
    }
}
