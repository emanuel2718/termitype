//! The badge case. Skills have a finish line. Feats can be earned independently.
mod controls;
mod selection;

use crate::{
    actions::Action,
    app::App,
    ascii::medals::{accent, case_emblem},
    badges::{Badge, Collection},
    common::color::mix,
    constants::APP_NAME,
    input::InputContext,
    keymap::keymap,
    theme::Theme,
    tui::{
        helpers::{put, put_art, put_centered, put_right, width},
        layout::centered_rect,
        screen::Frame,
    },
};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
};

const MAX_WIDTH: u16 = 100;
// Five thumbnails of eight columns each, a gap per cell and a border.
const ILLUSTRATED_WIDTH: u16 = 47;
// Two rows with a heading, four rows of art and a name, plus two rows of detail.
const ILLUSTRATED_HEIGHT: u16 = 14;

/// A single snapshot of the case per draw. Keep pin positions consistent
/// between the header, record, replacement preview and keyboard hints.
struct Case<'a> {
    collection: &'a Collection,
    selected: Badge,
    trials: bool,
    goal: Option<Badge>,
    pins: Vec<Badge>,
    replacement: Option<(usize, Badge)>,
    can_save: bool,
}

impl<'a> Case<'a> {
    fn new(app: &'a App) -> Self {
        let pins = app.visible_pins();
        let replacement = app
            .badges
            .slot
            .and_then(|slot| pins.get(slot).map(|&badge| (slot, badge)));
        Self {
            collection: &app.badges.collection,
            selected: app.badges.selected,
            trials: app.badges.shows_trials(),
            goal: app.config.badge_goal(),
            pins,
            replacement,
            can_save: app.config.can_save_results(),
        }
    }

    fn status(&self, room: u16, fallback: &str) -> String {
        if let Some(slot) = self.pins.iter().position(|&p| p == self.selected) {
            return format!("pinned {}", slot + 1);
        }
        if self.goal == Some(self.selected) && width("following") <= room {
            "following"
        } else {
            fallback
        }
        .to_string()
    }
}

fn strong(c: Color) -> Style {
    Style::new().fg(c).bold()
}

fn line(body: Rect, y: u16) -> Rect {
    Rect::new(body.x, y, body.width, 1)
}

pub(super) fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect) -> Rect {
    let case = &Case::new(app);
    let width = match area.width {
        64.. => (area.width - 4).max(61),
        _ => area.width - 2,
    }
    .min(MAX_WIDTH);
    let wide = width >= 74 && area.height >= 20;
    let limit = if wide {
        32
    } else if width >= ILLUSTRATED_WIDTH {
        28
    } else {
        21
    };
    let body = centered_rect(width, area.height.min(limit), area);
    let h = body.height;
    let two_rows = width < 49 && h >= 10;
    let margin =
        u16::from(h >= 22 || (!wide && h >= 18 + u16::from(two_rows))) + u16::from(h >= 30);
    let head = body.y + margin;
    let foot = body.bottom() - 1 - margin;
    let footer = Rect::new(
        body.x,
        foot - u16::from(two_rows),
        width,
        1 + u16::from(two_rows),
    );
    title(frame, case, theme, line(body, head));
    let room = footer.y - head - 1;
    if wide {
        let board = Rect::new(body.x, head + 2, width, foot - head - 3);
        let left_width = (board.width - 29).clamp(47, 62);
        let left = Rect::new(body.x, board.y, left_width, board.height);
        let right = Rect::new(
            left.right() + 3,
            left.y,
            board.width - left_width - 3,
            left.height,
        );
        cabinet(frame, case, theme, left, true);
        selection::inspector(frame, case, theme, right);
    } else if room >= 8 && (width < ILLUSTRATED_WIDTH || room < ILLUSTRATED_HEIGHT) {
        // If two illustrated rows won't fit, keep the names and draw the selection.
        selection::compact(frame, case, theme, body, head, footer.y);
    } else {
        let proof = if h >= 23 { 3 } else { 2 };
        let free = room - proof;
        let edge = free >= 13;
        let available = free - u16::from(edge);
        let art = ((available - 4) / 2).min(7);
        let space = available - 4 - art * 2;
        let top = u16::from(space >= 2);
        let gap = u16::from(space >= 1);
        let board_height = free - gap - top;
        let board = Rect::new(body.x, head + 1 + top, width, board_height);
        cabinet(frame, case, theme, board, edge);
        selection::detail(
            frame,
            case,
            theme,
            Rect::new(body.x, board.bottom(), width, proof),
        );
    }
    controls::render(frame, case, theme, footer);
    footer
}

fn title(frame: &mut Frame, case: &Case<'_>, theme: &Theme, area: Rect) {
    let y = area.y;
    let end = area.right();
    let (first, second) = APP_NAME.split_at("termi".len());
    let x = put(frame, area.x, y, end, first, strong(theme.main()));
    let gap = if area.width < 35 { 1 } else { 2 };
    let x = put(frame, x, y, end, second, strong(theme.fg())) + gap;
    let x = put(frame, x, y, end, "/", theme.sub()) + gap;
    let x = put(frame, x, y, end, "badge case", theme.fg()) + 3;
    let pins = &case.pins;
    let sep = "   ";
    if !pins.is_empty() {
        let w = pins.iter().map(|p| width(p.name()) + 2).sum::<u16>()
            + (pins.len() - 1) as u16 * width(sep);
        if x + w <= end {
            let left = end - w;
            if x + 8 <= left {
                put_right(frame, x, y, left - 2, "banner", theme.sub());
            }
            let mut x = left;
            for (i, &badge) in pins.iter().enumerate() {
                let marked = case.replacement.is_some_and(|(slot, _)| i == slot);
                if marked && !frame.has_colors {
                    put(frame, x - 1, y, x, "›", strong(theme.main()));
                }
                x = put(
                    frame,
                    x,
                    y,
                    end,
                    &(i + 1).to_string(),
                    if marked {
                        strong(theme.main())
                    } else {
                        Style::new().fg(theme.sub())
                    },
                ) + 1;
                x = put(
                    frame,
                    x,
                    y,
                    end,
                    badge.name(),
                    if marked {
                        strong(theme.bg()).bg(theme.main())
                    } else {
                        Style::new().fg(theme.fg())
                    },
                ) + width(sep);
            }
        } else {
            put_right(
                frame,
                x,
                y,
                end,
                &format!("{} pinned", pins.len()),
                theme.sub(),
            );
        }
    }
}

fn cabinet(frame: &mut Frame, case: &Case<'_>, theme: &Theme, body: Rect, edge: bool) {
    let height = body.height - u16::from(edge);
    let inset = u16::from(edge);
    let w = body.width - 2 * inset;
    let left = body.x + inset;
    let end = body.right();
    let size = height / 2;
    let illustrated = size >= 6;
    let art_height = if illustrated { size - 2 } else { 0 };
    let divider = if illustrated {
        body.bottom() - inset - size
    } else {
        body.y + size
    };
    let count = case.collection.completed();
    let gold = accent(Badge::OneK, theme);
    if edge {
        for y in body.y + 1..(body.bottom() - 1) {
            let lit = count == Badge::SKILLS.len() && y < divider;
            let c = if lit {
                mix(theme.bg(), gold, 0.55)
            } else {
                theme.faint()
            };
            for x in [body.x, end - 1] {
                put(frame, x, y, x + 1, "│", c);
            }
        }
        put(
            frame,
            body.x,
            body.bottom() - 1,
            end,
            &format!("╰{}╯", "─".repeat(w as usize)),
            theme.faint(),
        );
    }
    let (lower, heading, hint) = if case.trials {
        (&Badge::TRIALS[..], "trials", "rare feats")
    } else {
        (&Badge::FEATS[..], "rare feats", "trials")
    };
    for (i, group) in [&Badge::SKILLS[..], lower].iter().enumerate() {
        let skill = i == 0;
        let y = if skill { body.y } else { divider };
        let complete = skill && count == Badge::SKILLS.len();
        let rim = if complete {
            mix(theme.bg(), gold, 0.68)
        } else {
            theme.faint()
        };
        let title = if skill { "skills" } else { heading };
        let label = if complete { gold } else { theme.fg() };
        if edge {
            put(frame, body.x, y, end, if skill { "╭─" } else { "├─" }, rim);
            put_right(frame, left, y, end, if skill { "─╮" } else { "─┤" }, rim);
        }
        let start = put(frame, body.x + 3 * inset, y, end, title, strong(label)) + 1;
        let stop = if skill {
            let cap = if complete {
                "4/4 complete".to_string()
            } else {
                format!("{count}/4")
            };
            put_right(
                frame,
                start,
                y,
                end - 3 * inset,
                &cap,
                if complete {
                    strong(gold)
                } else {
                    Style::new().fg(theme.sub())
                },
            ) - 1
        } else {
            let key = keymap().hint(InputContext::Stats, &[Action::StatsKey(!case.trials)]);
            let right = end - 3 * inset;
            let label = if key.is_empty() || start + width(&key) + width(hint) + 4 > right {
                hint.to_string()
            } else {
                format!("{key} {hint}")
            };
            put_right(frame, start, y, right, &label, theme.sub()) - 1
        };
        put(
            frame,
            start,
            y,
            stop,
            &"─".repeat((stop - start) as usize),
            rim,
        );
        let n = group.len() as u16;
        if !skill && w < 45 {
            // Reserve a marker per name even when unearned. At 35 columns a
            // monochrome row uses both margins to keep a gap between badges.
            let mark = u16::from(!frame.has_colors);
            let used: u16 = group.iter().map(|badge| width(badge.name()) + mark).sum();
            let span = w.max(used + n - 1);
            let start = left - (span - w).div_ceil(2);
            let mut offset = 0;
            for (j, &badge) in group.iter().enumerate() {
                let x = start + offset + (span - used) * j as u16 / (n - 1);
                let label = Rect::new(x, y + 1, width(badge.name()) + mark, 1);
                tile(frame, case, theme, label, badge, 0);
                offset += label.width;
            }
            continue;
        }
        let cell = |j: u16| left + w * j / n;
        for (j, &badge) in group.iter().enumerate() {
            let j = j as u16;
            tile(
                frame,
                case,
                theme,
                Rect::new(cell(j), y + 1, cell(j + 1) - cell(j), art_height + 1),
                badge,
                w / n - 1,
            );
        }
    }
}

fn tile(
    frame: &mut Frame,
    case: &Case<'_>,
    theme: &Theme,
    space: Rect,
    badge: Badge,
    art_width: u16,
) {
    let earned = case.collection.earned(badge);
    let selected = badge == case.selected;
    let goal = case.goal == Some(badge);
    let hue = accent(badge, theme);
    let ink = if earned { hue } else { theme.main() };
    let y = space.bottom() - 1;
    if space.height > 1 {
        let height = space.height - 1;
        let pos = centered_rect(art_width, height, Rect { height, ..space });
        display_pic(frame, theme, pos, badge, earned, false);
    }
    let name = badge.name();
    let slack = space.width - width(name);
    let style = if selected {
        strong(theme.bg()).bg(ink)
    } else if earned {
        Style::new().fg(theme.fg())
    } else if goal {
        strong(theme.main())
    } else {
        Style::new().fg(theme.sub())
    };
    if !frame.has_colors {
        let marker = if selected {
            "›"
        } else if goal {
            "◆"
        } else if earned {
            "✓"
        } else {
            " "
        };
        put_centered(frame, line(space, y), &format!("{marker}{name}"), style);
    } else {
        // A focus change or following a goal must not move the name.
        let x = space.x + slack / 2;
        if selected && slack >= 3 {
            put(frame, x - 1, y, x, if goal { "◆" } else { " " }, style);
            put(frame, x + width(name), y, space.right(), " ", style);
        } else if goal {
            put(frame, x - 1, y, x, "◆", theme.main());
        }
        put(frame, x, y, space.right(), name, style);
    }
}

fn display_pic(
    frame: &mut Frame,
    theme: &Theme,
    art: Rect,
    badge: Badge,
    earned: bool,
    focus: bool,
) {
    let Some(pic) = case_emblem(badge, art.width, art.height, earned || focus, theme) else {
        return;
    };
    let (w, h) = pic.size();
    let bounds = centered_rect(w, h, art);
    put_art(frame, bounds, &pic, theme);
    if earned || (frame.has_colors && !focus) {
        return;
    }
    let mono = !frame.has_colors;
    for pos in bounds.positions() {
        let cell = &mut frame.buffer_mut()[pos];
        if mono {
            match cell.symbol() {
                "█" => cell.set_char('░'),
                "▀" => cell.set_char('⠒'),
                "▄" => cell.set_char('⣀'),
                _ => continue,
            };
        } else {
            if cell.fg != theme.bg() {
                cell.fg = mix(theme.bg(), cell.fg, 0.64);
            }
            if cell.bg != theme.bg() {
                cell.bg = mix(theme.bg(), cell.bg, 0.64);
            }
        }
    }
}
