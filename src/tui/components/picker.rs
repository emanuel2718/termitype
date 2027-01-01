//! The menu: a list, and next to it what the selected entry looks like

use crate::{
    actions::Action,
    app::App,
    ascii,
    builders::menu_builder::{current_value, is_current},
    config::Config,
    input::InputContext,
    menu::{Menu, MenuAction, MenuContent, MenuContext, MenuItem, MenuMotion, MenuVisualizer},
    modal::ModalContext,
    theme::{self, MenuColors, Theme},
    tui::{
        components::theme_preview,
        helpers::{
            Hint, draw_overlay, fill, put, put_art, put_right, put_shortened, render_hints,
            visible_tail, width,
        },
        layout::{centered_rect, overlay_area},
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

const LIST_WIDTH: u16 = 54;
/// For texts that must not be cut off, such as links and paths
const LONG_LIST_WIDTH: u16 = 78;
const LIST_WIDTH_WITH_PREVIEW: u16 = 34;
const PREVIEW_WIDTH: u16 = 46;
const MAX_LIST_HEIGHT: u16 = 16;
const PREVIEW_LIST_HEIGHT: u16 = 18;
/// Space between the edge of the box and what is in it
const PADDING: u16 = 3;

fn hints(menu: &Menu) -> Vec<Hint> {
    let searching = menu.is_searching();
    let hint =
        |actions: &[Action], label| Hint::new(InputContext::Menu { searching }, actions, label);
    let up_and_down = [MenuMotion::Up, MenuMotion::Down].map(Action::MenuNav);
    let is_list = menu
        .current_menu()
        .is_some_and(|content| content.is_informational);
    let mut hints = Vec::new();
    if !is_list {
        hints.push(hint(&[Action::MenuSelect], "select"));
    }
    if searching {
        hints.push(hint(&up_and_down, "move"));
        hints.push(hint(&[Action::MenuExitSearch], "back"));
    } else {
        hints.push(hint(&[Action::MenuInitSearch], "search"));
        hints.push(hint(&[Action::MenuGoBack], "back"));
    }
    hints
}

pub fn render(frame: &mut Frame, app: &mut App, theme: &Theme, area: Rect) {
    let Some(content) = app.menu.current_menu() else {
        return;
    };
    let has_preview =
        content.has_visualizer() && area.width >= LIST_WIDTH_WITH_PREVIEW + PREVIEW_WIDTH / 2;
    let (box_width, list_height) = if has_preview {
        (LIST_WIDTH_WITH_PREVIEW + PREVIEW_WIDTH, PREVIEW_LIST_HEIGHT)
    } else {
        // the size only depends on the menu, so that it does not jump while searching
        let height = (content.len() as u16).min(MAX_LIST_HEIGHT);
        let width = if content.is_informational {
            LONG_LIST_WIDTH
        } else {
            LIST_WIDTH
        };
        (width, height)
    };
    // edges, title, hints, and an empty line above and below the list
    let outer = overlay_area(box_width, list_height + 6, area);
    draw_overlay(frame, outer, theme);
    let mut inner = Rect {
        x: outer.x + PADDING,
        y: outer.y + 1,
        width: outer.width - 2 * PADDING,
        height: outer.height - 2,
    };

    if has_preview {
        let list_width = LIST_WIDTH_WITH_PREVIEW - 2 * PADDING;
        // a column is about as wide as half a row is high, so the edge is the same on all sides
        let x = inner.x + list_width + PADDING;
        let preview = Rect {
            x,
            width: outer.right() - 1 - x,
            ..inner
        };
        inner.width = list_width;
        render_preview(frame, app, theme, preview);
    }

    let colors = theme.menu_colors(false);
    render_header(frame, &app.menu, colors, Rect { height: 1, ..inner });
    let has_hints = inner.height >= 9;
    if has_hints {
        let hints = hints(&app.menu);
        let row = Rect::new(inner.x, inner.bottom() - 1, inner.width, 1);
        render_hints(frame, row, colors.fg, colors.sub, &hints);
    }
    let list = Rect {
        y: inner.y + 2,
        height: inner.height - 2 - if has_hints { 2 } else { 0 },
        ..inner
    };
    app.menu.ui_height = usize::from(list.height);
    render_list(frame, app, colors, theme.menu_colors(true), list);
}

/// The title of the menu, or what is searched for in it
fn render_header(frame: &mut Frame, menu: &Menu, colors: MenuColors, area: Rect) {
    let Some(content) = menu.current_menu() else {
        return;
    };
    let (x, y) = (area.x, area.y);
    let total = menu.current_items().len();
    let position = menu.current_index().map_or(0, |idx| (idx + 1).min(total));
    let counter = format!("{position}/{total}");
    let end = if content.is_informational {
        area.right()
    } else {
        put_right(frame, x, y, area.right(), &counter, colors.sub) - 1
    };

    if !menu.is_searching() {
        let style = Style::new().fg(colors.main).bold();
        put(frame, x, y, end, &content.title.to_lowercase(), style);
        return;
    }
    let x = put(frame, x, y, end, "› ", colors.main);
    let query = menu.search_query();
    if query.is_empty() {
        put(frame, x, y, end, "search", colors.sub);
    }
    // the end is where the typing happens, so that has to be visible
    let visible = visible_tail(query, end.saturating_sub(x + 1));
    let x = put(frame, x, y, end, visible, colors.fg);
    frame.set_cursor_position((x, y));
}

fn render_list(
    frame: &mut Frame,
    app: &App,
    colors: MenuColors,
    highlight: MenuColors,
    area: Rect,
) {
    let Some(content) = app.menu.current_menu() else {
        return;
    };
    let items = app.menu.current_items();
    if items.is_empty() {
        put(
            frame,
            area.x,
            area.y,
            area.right(),
            "nothing found",
            colors.sub,
        );
        return;
    }
    let height = usize::from(area.height);
    let selected = app.menu.current_index().unwrap_or(0);
    // the terminal may have got smaller since the last key press
    let lowest = (selected + 1).saturating_sub(height);
    let offset = content
        .scroll_offset
        .clamp(lowest, selected)
        .min(items.len().saturating_sub(height));
    for (idx, (item, y)) in items
        .iter()
        .skip(offset)
        .zip(area.y..area.bottom())
        .enumerate()
    {
        // For long informational lists the bar is a scroll marker.
        let is_selected = idx + offset == selected
            && (!content.is_informational || content.len() > usize::from(MAX_LIST_HEIGHT));
        let row = Rect {
            y,
            height: 1,
            ..area
        };
        let ink = if is_selected { highlight } else { colors };
        render_item(frame, app, ink, content, item, is_selected, row);
    }
}

fn render_item(
    frame: &mut Frame,
    app: &App,
    colors: MenuColors,
    content: &MenuContent,
    item: &MenuItem,
    is_selected: bool,
    area: Rect,
) {
    let (y, end) = (area.y, area.right());
    let info = match &item.action {
        MenuAction::Info(key, value) => Some((key, value)),
        _ => None,
    };
    let bg = colors.bg;
    if is_selected {
        // the highlight goes on into the padding, so that the text stays where it is
        let bar = Rect::new(area.x - 2, y, area.width + 4, 1);
        fill(frame, bar, bg);
        put(
            frame,
            bar.x,
            y,
            end,
            "▌",
            Style::new().fg(colors.main).bg(bg),
        );
    }
    let style = |color| Style::new().fg(color).bg(bg);

    if let Some((key, value)) = info {
        if key.is_empty() {
            let title = style(colors.main).bold();
            put(frame, area.x, y, end, &value.to_lowercase(), title);
            return;
        }
        // Reserve enough room to read even a chord such as ctrl+backspace.
        let keys = content.ctx == MenuContext::Keys;
        let column = if keys { 27.min(area.width - 15) } else { 13 };
        let label = if keys && width(key) >= column {
            item.description.as_deref().unwrap_or(key)
        } else {
            key
        };
        put_shortened(
            frame,
            area.x,
            y,
            area.x + column - 1,
            &label.to_lowercase(),
            style(colors.sub),
        );
        let x = area.x + column;
        if keys && width(value) > end - x {
            let (keys, more) = compact_keys(value, end - x);
            let x = put(frame, x, y, end, &keys, style(colors.fg));
            if more {
                put(frame, x, y, end, "…", style(colors.sub));
            }
            return;
        }
        put_shortened(frame, x, y, end, value, style(colors.fg));
        return;
    }

    // from right to left: key, value, name
    let mut end = end;
    if let Some(shortcut) = item.shortcut {
        put(
            frame,
            end - 1,
            y,
            end,
            shortcut.encode_utf8(&mut [0; 4]),
            style(colors.sub),
        );
        end -= 4;
    }
    let (value, color) = describe_value(&app.config, item, colors);
    if let MenuAction::Action(Action::SetTheme(name)) = &item.action
        && let Ok(theme) = theme::theme_manager().get_theme(name)
    {
        let background = theme.background();
        for color in [theme.fg(), theme.main(), background] {
            end = put_right(frame, area.x, y, end, "●", style(color)) - 1;
        }
    } else if !value.is_empty() {
        // A long theme, picture or language name must leave the setting readable.
        let label = width(item.name()).min(area.width / 2);
        let start = end.saturating_sub(width(&value)).max(area.x + label + 1);
        put_shortened(frame, start, y, end, &value, style(color));
        end = start;
    }
    let label = item.name().to_string();
    // everything is in lower case, apart from the names that others chose
    let label = match item.action {
        MenuAction::Action(Action::SetTheme(_)) => label,
        _ => label.to_lowercase(),
    };
    let color = if item.is_disabled {
        colors.sub
    } else {
        colors.fg
    };
    put_shortened(
        frame,
        area.x,
        y,
        end.saturating_sub(1),
        &label,
        style(color),
    );
}

/// Keep as many complete shortcuts as possible, reserving the last cell
/// for an ellipsis when there are alternatives we couldn't show.
fn compact_keys(keys: &str, room: u16) -> (std::borrow::Cow<'_, str>, bool) {
    if let Some((at, _)) = keys
        .match_indices(' ')
        .take_while(|(at, _)| width(&keys[..*at]) < room)
        .last()
    {
        return ((&keys[..at]).into(), true);
    }
    // Even a single custom chord can fill the column with just modifiers.
    let (first, more) = keys.split_once(' ').unwrap_or((keys, ""));
    let chord = first
        .replace("ctrl+", "C-")
        .replace("alt+", "A-")
        .replace("shift+", "S-")
        .replace("backspace", "bksp");
    (chord.into(), !more.is_empty())
}

/// What a setting is set to, or whether an entry is the one that is in use
fn describe_value(
    config: &Config,
    item: &MenuItem,
    colors: MenuColors,
) -> (String, ratatui::style::Color) {
    match &item.action {
        MenuAction::Action(Action::Toggle(setting)) => {
            if config.is_enabled(setting.clone()) {
                ("on".to_string(), colors.main)
            } else {
                ("off".to_string(), colors.sub)
            }
        }
        MenuAction::SubMenu(ctx) => (current_value(config, ctx), colors.sub),
        MenuAction::Action(action @ Action::SetOpponent(opponent))
            if is_current(config, action) =>
        {
            (opponent.description(), colors.main)
        }
        MenuAction::Action(action @ Action::ModalOpen(ModalContext::CustomLineCount))
            if is_current(config, action) =>
        {
            (
                format!("current {}", config.current_line_count()),
                colors.main,
            )
        }
        MenuAction::Action(action) if is_current(config, action) => {
            ("current".to_string(), colors.main)
        }
        MenuAction::Action(Action::SetOpponent(opponent)) => (opponent.description(), colors.sub),
        _ => (String::new(), colors.sub),
    }
}

fn render_preview(frame: &mut Frame, app: &App, theme: &Theme, area: Rect) {
    fill(frame, area, theme.bg());
    let inner = Rect {
        x: area.x + PADDING,
        y: area.y + 1,
        width: area.width.saturating_sub(2 * PADDING),
        height: area.height.saturating_sub(2),
    };
    let visualizer = app
        .menu
        .current_menu()
        .and_then(|content| content.visualizer.as_ref());
    match visualizer {
        Some(MenuVisualizer::ThemeVisualizer) => {
            let cursor = theme_preview::render(frame, theme, inner);
            // it is in the search field if there is one
            if let Some(cursor) = cursor
                && !app.menu.is_searching()
            {
                frame.set_cursor_position(cursor);
            }
        }
        Some(MenuVisualizer::CursorVisualizer) => {
            let row = centered_rect(inner.width, 1, inner);
            if let Some(cursor) = render_sample(frame, theme, row) {
                frame.set_cursor_position(cursor);
            }
        }
        Some(MenuVisualizer::AsciiVisualizer) => {
            let name = app.menu.current_item().map(|item| item.name());
            if let Some(picture) =
                name.and_then(|n| ascii::Artwork::for_test(n, &app.tracker, true))
            {
                let sample = matches!(picture, ascii::Artwork::Generated(_))
                    && !app.tracker.is_complete()
                    && inner.height >= 9;
                let bounds = Rect {
                    height: inner.height - if sample { 2 } else { 0 },
                    ..inner
                };
                if let Some(art) = picture.fit(bounds.width, bounds.height, theme) {
                    let (width, height) = art.size();
                    let area = centered_rect(width, height, bounds);
                    put_art(frame, area, &art, theme);
                    if sample {
                        let label = format!("sample {} wpm", ascii::SAMPLE_WPM);
                        let x = inner.x + (inner.width - label.len() as u16) / 2;
                        put(
                            frame,
                            x,
                            inner.bottom() - 1,
                            inner.right(),
                            &label,
                            theme.sub(),
                        );
                    }
                }
            }
        }
        None => {}
    }
}

/// Text in all states, centered. Returns where the cursor belongs
fn render_sample(frame: &mut Frame, theme: &Theme, area: Rect) -> Option<(u16, u16)> {
    let (before, after) = if width("terminal typong at its finest") <= area.width {
        ("terminal ", " at its finest")
    } else {
        ("", " here")
    };
    let parts = [
        (before, theme.fg()),
        ("typ", theme.fg()),
        ("o", theme.error()),
        ("ng", theme.fg()),
        (after, theme.sub()),
    ];
    let total: u16 = parts.iter().map(|(text, _)| width(text)).sum();
    let mut x = area.x + area.width.checked_sub(total)? / 2;
    let mut cursor = x;
    for (idx, (text, color)) in parts.into_iter().enumerate() {
        if idx + 1 == parts.len() {
            cursor = x;
        }
        x = put(frame, x, area.y, area.right(), text, color);
    }
    Some((cursor, area.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::screen::Screen;

    #[test]
    fn key_help_keeps_action_names_and_key_chords_whole() {
        let mut app = App::new(&Config::default());
        app.menu.open(MenuContext::Keys, &app.config).unwrap();
        let content = app.menu.current_menu().unwrap();
        let colors = Theme::fallback().menu_colors(false);
        for (columns, column) in [(29, 14), (72, 27)] {
            let mut screen = Screen::new(columns, 1);
            for item in app.menu.current_items() {
                let MenuAction::Info(about, keys) = &item.action else {
                    unreachable!()
                };
                if about.is_empty() {
                    continue;
                }
                screen.draw(|frame| {
                    render_item(frame, &app, colors, content, item, false, frame.area());
                });
                let text = |range: std::ops::Range<u16>| {
                    range
                        .map(|x| screen.buffer()[(x, 0)].symbol())
                        .collect::<String>()
                };
                let label = text(0..column);
                assert!(!label.contains('…'), "{label}");
                if width(about) < column {
                    assert_eq!(label.trim(), about.to_lowercase());
                } else {
                    assert_eq!(
                        label.trim(),
                        item.description.as_ref().unwrap().to_lowercase()
                    );
                }
                let shown = text(column..columns);
                let shown = shown.trim_end().trim_end_matches('…');
                assert!(!shown.is_empty());
                assert!(
                    keys == shown || keys.strip_prefix(shown).is_some_and(|s| s.starts_with(' ')),
                    "{keys} cut at {shown}"
                );
            }
        }
    }

    #[test]
    fn compact_help_shows_the_key_after_long_modifier_prefixes() {
        let mut app = App::new(&Config::default());
        app.menu.open(MenuContext::Keys, &app.config).unwrap();
        let content = app.menu.current_menu().unwrap();
        let colors = Theme::fallback().menu_colors(false);
        let mut screen = Screen::new(29, 1);
        for (keys, expected) in [
            ("ctrl+alt+shift+backspace", "C-A-S-bksp"),
            ("ctrl+alt+shift+pagedown f5", "C-A-S-pagedown…"),
            ("ctrl+backspace ctrl+w", "ctrl+backspace…"),
        ] {
            let item = MenuItem::info("Shortcut", keys);
            screen.draw(|frame| {
                render_item(frame, &app, colors, content, &item, false, frame.area())
            });
            let row: String = (14..29).map(|x| screen.buffer()[(x, 0)].symbol()).collect();
            assert_eq!(row.trim_end(), expected);
        }
    }

    #[test]
    fn narrow_previews_keep_the_title_swatches_and_cursor() {
        let theme = Theme::fallback();
        let mut app = App::new(&Config::default());
        for ctx in [MenuContext::Cursor, MenuContext::Themes] {
            let cursor = ctx == MenuContext::Cursor;
            app.menu.open(ctx, &app.config).unwrap();
            for width in 57..=84 {
                let mut screen = Screen::new(width, 26);
                screen.draw(|frame| render(frame, &mut app, &theme, frame.area()));
                let outer = overlay_area(80, 24, screen.area());
                let x = outer.x + LIST_WIDTH_WITH_PREVIEW + PADDING;
                let row = |y| -> String {
                    (x..outer.right())
                        .map(|x| screen.buffer()[(x, y)].symbol())
                        .collect()
                };
                let pos = screen.cursor().unwrap();
                assert!(pos.x > x);
                if cursor {
                    assert!(row(pos.y).contains("typong"), "{width}");
                } else {
                    assert!(row(outer.y + 2).starts_with("termitype"), "{width}");
                    assert_eq!(row(outer.bottom() - 4).split_whitespace().count(), 5);
                }
            }
        }
    }
}
