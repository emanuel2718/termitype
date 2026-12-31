//! The menu and the command palette: a list, and next to it what the selected entry looks like

use crate::{
    actions::Action,
    app::App,
    ascii,
    common::color::mix,
    config::{Config, Mode},
    input::InputContext,
    menu::{Menu, MenuAction, MenuContent, MenuContext, MenuItem, MenuMotion, MenuVisualizer},
    theme::{self, Theme},
    tui::{
        components::theme_preview,
        helpers::{
            Hint, draw_box, fill, put, put_art, put_right, put_shortened, render_hints, width,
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
    draw_box(frame, outer, theme);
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

    render_header(frame, &app.menu, theme, Rect { height: 1, ..inner });
    let has_hints = inner.height >= 9;
    if has_hints {
        let hints = hints(&app.menu);
        let row = Rect::new(inner.x, inner.bottom() - 1, inner.width, 1);
        render_hints(frame, row, theme.fg(), theme.sub(), &hints);
    }
    let list = Rect {
        y: inner.y + 2,
        height: inner.height - 2 - if has_hints { 2 } else { 0 },
        ..inner
    };
    app.menu.ui_height = usize::from(list.height);
    render_list(frame, app, theme, list);
}

/// The title of the menu, or what is searched for in it
fn render_header(frame: &mut Frame, menu: &Menu, theme: &Theme, area: Rect) {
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
        put_right(frame, x, y, area.right(), &counter, theme.sub()) - 1
    };

    if !menu.is_searching() {
        let style = Style::new().fg(theme.main()).bold();
        put(frame, x, y, end, &content.title.to_lowercase(), style);
        return;
    }
    let x = put(frame, x, y, end, "› ", theme.main());
    let query = menu.search_query();
    if query.is_empty() {
        put(frame, x, y, end, "search", theme.sub());
    }
    // the end is where the typing happens, so that has to be visible
    let mut visible = query;
    while width(visible) + 1 > end - x {
        let mut chars = visible.chars();
        chars.next();
        visible = chars.as_str();
    }
    let x = put(frame, x, y, end, visible, theme.fg());
    frame.set_cursor_position((x, y));
}

fn render_list(frame: &mut Frame, app: &App, theme: &Theme, area: Rect) {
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
            theme.sub(),
        );
        return;
    }
    let height = usize::from(area.height);
    let selected = app.menu.current_index().unwrap_or(0);
    // the terminal may have got smaller since the last key press
    let lowest = (selected + 1).saturating_sub(height);
    let offset = content.scroll_offset.clamp(lowest, selected.max(lowest));
    for (idx, (item, y)) in items
        .iter()
        .skip(offset)
        .zip(area.y..area.bottom())
        .enumerate()
    {
        let is_selected = idx + offset == selected;
        let row = Rect {
            y,
            height: 1,
            ..area
        };
        render_item(frame, app, theme, content, item, is_selected, row);
    }
}

fn render_item(
    frame: &mut Frame,
    app: &App,
    theme: &Theme,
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
    let mut bg = theme.surface();
    // there is nothing to select in a text, but if it is long then it matters where one is
    if is_selected && (info.is_none() || content.len() > usize::from(MAX_LIST_HEIGHT)) {
        // the highlight goes on into the padding, so that the text stays where it is
        bg = mix(bg, theme.main(), 0.16);
        let bar = Rect::new(area.x - 2, y, area.width + 4, 1);
        fill(frame, bar, bg);
        put(
            frame,
            bar.x,
            y,
            end,
            "▌",
            Style::new().fg(theme.main()).bg(bg),
        );
    }
    let style = |color| Style::new().fg(color).bg(bg);

    if let Some((key, value)) = info {
        if key.is_empty() {
            let title = style(theme.main()).bold();
            put(frame, area.x, y, end, &value.to_lowercase(), title);
            return;
        }
        put(
            frame,
            area.x,
            y,
            end,
            &key.to_lowercase(),
            style(theme.sub()),
        );
        let is_keys = content.ctx == MenuContext::Keys;
        let column = if is_keys { 27 } else { 13 };
        put(frame, area.x + column, y, end, value, style(theme.fg()));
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
            style(theme.sub()),
        );
        end -= 4;
    }
    let (value, color) = describe_value(app, content, item, theme);
    if let MenuAction::Action(Action::SetTheme(name)) = &item.action
        && let Ok(theme) = theme::theme_manager().get_theme(name)
    {
        let background = theme.background();
        for color in [theme.fg(), theme.main(), background] {
            end = put_right(frame, area.x, y, end, "●", style(color)) - 1;
        }
    } else if !value.is_empty() {
        end = put_right(frame, area.x, y, end, &value, style(color));
    }
    let label = if content.is_cmd_palette {
        item.get_description()
    } else {
        item.name().to_string()
    };
    // everything is in lower case, apart from the names that others chose
    let label = match item.action {
        MenuAction::Action(Action::SetTheme(_)) => label,
        _ => label.to_lowercase(),
    };
    let color = if item.is_disabled {
        theme.sub()
    } else {
        theme.fg()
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

/// What a setting is set to, or whether an entry is the one that is in use
fn describe_value(
    app: &App,
    content: &MenuContent,
    item: &MenuItem,
    theme: &Theme,
) -> (String, ratatui::style::Color) {
    let config = &app.config;
    match &item.action {
        MenuAction::Action(Action::Toggle(setting)) => {
            if config.is_enabled(setting.clone()) {
                ("on".to_string(), theme.main())
            } else {
                ("off".to_string(), theme.sub())
            }
        }
        MenuAction::SubMenu(ctx) => (current_value(config, ctx), theme.sub()),
        MenuAction::Action(action @ Action::SetOpponent(opponent))
            if is_current(config, action) && !content.is_cmd_palette =>
        {
            (opponent.description(), theme.main())
        }
        MenuAction::Action(action) if is_current(config, action) => {
            ("current".to_string(), theme.main())
        }
        _ if content.is_cmd_palette => (item.get_tag(), theme.sub()),
        MenuAction::Action(Action::SetOpponent(opponent)) => (opponent.description(), theme.sub()),
        _ => (String::new(), theme.sub()),
    }
}

fn current_value(config: &Config, ctx: &MenuContext) -> String {
    match (ctx, config.current_mode()) {
        (MenuContext::Time, Mode::Time(value)) | (MenuContext::Words, Mode::Words(value)) => {
            value.to_string()
        }
        (MenuContext::Quote, Mode::Quote(length)) => length.name().to_string(),
        (MenuContext::Race, _) => config.current_opponent().name().to_string(),
        (MenuContext::Language, _) => config.current_language().to_lowercase(),
        (MenuContext::Themes, _) => theme::current_theme().id().to_string(),
        (MenuContext::Ascii, _) => config.current_ascii_art().to_lowercase(),
        (MenuContext::VisibleLines, _) => config.current_line_count().to_string(),
        (MenuContext::Cursor, _) => config.current_cursor_variant().label().to_lowercase(),
        _ => String::new(),
    }
}

fn is_current(config: &Config, action: &Action) -> bool {
    match action {
        Action::SetTime(secs) => config.current_mode() == Mode::Time(usize::from(*secs)),
        Action::SetWords(count) => config.current_mode() == Mode::Words(usize::from(*count)),
        Action::SetQuote(length) => config.current_mode() == Mode::Quote(*length),
        Action::SetOpponent(opponent) => config.current_opponent() == *opponent,
        Action::SetLanguage(language) => config.current_language() == *language,
        Action::SetLineCount(count) => config.current_line_count() == *count,
        Action::SetCursorVariant(variant) => config.current_cursor_variant() == *variant,
        Action::SetAsciiArt(art) => config.current_ascii_art() == *art,
        _ => false,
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
            let row = Rect {
                y: inner.y + inner.height / 2,
                height: 1,
                ..inner
            };
            if let Some(cursor) = render_sample(frame, theme, row) {
                frame.set_cursor_position(cursor);
            }
        }
        Some(MenuVisualizer::AsciiVisualizer) => {
            let name = app.menu.current_item().map(|item| item.name());
            let picture = name.and_then(ascii::get_preview);
            let art = picture.and_then(|it| ascii::fitting(&it, inner.width, inner.height));
            if let Some(art) = art {
                let area = centered_rect(ascii::width(&art), ascii::height(&art), inner);
                put_art(frame, area, &art, theme);
            }
        }
        None => {}
    }
}

/// Text in all states, centered. Returns where the cursor belongs
fn render_sample(frame: &mut Frame, theme: &Theme, area: Rect) -> Option<(u16, u16)> {
    let parts = [
        ("terminal ", theme.fg()),
        ("typ", theme.fg()),
        ("o", theme.error()),
        ("ng", theme.fg()),
        (" at its finest", theme.sub()),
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
