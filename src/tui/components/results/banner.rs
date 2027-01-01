//! The top belongs to the owner of the banner. Only the score below it
//! changes with each test. Flip to read the first runs behind the pins.
use crate::{
    actions::Action,
    app::App,
    ascii::{
        self,
        medals::{accent, emblem},
    },
    badges::{Badge, Trial},
    common::color::mix,
    input::InputContext::Completed,
    theme::Theme,
    tracker::whole_wpm,
    tui::{
        components::digits::{self, Size},
        helpers::{
            Hint, put, put_art, put_centered, put_right, put_shortened, render_hints, width,
        },
        layout::centered_rect,
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

pub(super) fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect, glint: f64) {
    let pins = app.banner_badges();
    let back = app.badges.result.flipped && !pins.is_empty();
    let controls = Rect::new(area.x, area.bottom() - 1, area.width, 1);
    let hint = |action, label| Hint::new(Completed, &[action], label);
    let mut hints = vec![hint(Action::OpenBadges, "badges")];
    if !pins.is_empty() {
        hints.push(hint(
            Action::FlipBanner,
            if back { "front" } else { "flip" },
        ));
    }
    hints.push(hint(Action::ShareBanner, "share"));
    let needed = hints.iter().map(Hint::width).sum::<u16>() + (hints.len() - 1) as u16 * 2;
    render_hints(
        frame,
        centered_rect(needed + 4, 1, controls),
        theme.shortcut(),
        theme.sub(),
        &hints,
    );

    let gap = u16::from(area.height >= 12);
    let body = Rect {
        height: area.height - 1 - gap,
        ..area
    };
    if back {
        proofs(frame, app, theme, body, &pins);
        return;
    }
    let scores = if area.height >= 13 && area.width >= 46 {
        3
    } else {
        2
    };
    let card = Rect {
        height: body.height - scores - gap,
        ..body
    };
    front(frame, app, theme, card, &pins, glint);
    let row = Rect {
        y: body.bottom() - scores,
        height: scores,
        ..body
    };
    score(frame, app, theme, row);
}

fn front(frame: &mut Frame, app: &App, theme: &Theme, area: Rect, shown: &[Badge], glint: f64) {
    let earned = &app.badges.result.unlocked;
    let title = Rect::new(area.x, area.bottom() - 1, area.width, 1);
    put_centered(
        frame,
        title,
        app.config.banner_name(),
        Style::new().fg(theme.fg()).bold(),
    );

    let art = Rect {
        height: area.height - 1,
        ..area
    };
    if shown.is_empty() {
        // A first run can still have a beautiful banner. Its tier is temporary.
        if let Some(crest) = ascii::Artwork::tier(&app.tracker).fit(art.width, art.height, theme) {
            let (w, h) = crest.size();
            put_art(frame, centered_rect(w, h, art), &crest, theme);
        } else {
            put_centered(
                frame,
                centered_rect(art.width, 1, art),
                "pin a badge in the case",
                theme.sub(),
            );
        }
        return;
    }
    let show_art = art.height >= 5 && art.width >= shown.len() as u16 * 10;
    let caption = if show_art {
        art.bottom() - 1
    } else {
        art.y + art.height.saturating_sub(1) / 2
    };
    for (i, &badge) in shown.iter().enumerate() {
        let slot = place(art, shown, i);
        if show_art && let Some(pic) = emblem(badge, slot.width - 2, art.height - 1, true, theme) {
            let (width, height) = pic.size();
            let bounds = centered_rect(
                width,
                height,
                Rect {
                    height: art.height - 1,
                    ..slot
                },
            );
            put_art(frame, bounds, &pic, theme);
            if glint < 1.0 && earned.first() == Some(&badge) && frame.has_colors {
                let sweep = (width + height + 6) as f64 * glint - 3.0;
                for p in bounds.positions() {
                    let d = f64::from(p.x - bounds.x + p.y - bounds.y);
                    let cell = &mut frame.buffer_mut()[p];
                    if cell.symbol() != " " {
                        let amount = (1.0 - (d - sweep).abs() / 3.0).max(0.0);
                        cell.set_fg(mix(cell.fg, theme.fg(), amount));
                    }
                }
            }
        }
        put_centered(
            frame,
            Rect { y: caption, ..slot },
            badge.name(),
            if show_art && shown.len() > 1 {
                Style::new().fg(theme.fg())
            } else {
                Style::new().fg(accent(badge, theme)).bold()
            },
        );
    }
}

fn place(area: Rect, badges: &[Badge], i: usize) -> Rect {
    let count = badges.len() as u16;
    // Leave room for the wings of 1K or the outer rays of Eclipse.
    let wide = count == 3 && matches!(badges[1], Badge::OneK | Badge::Eclipse) && area.width >= 66;
    let edge = |k: u16| {
        area.x
            + if wide {
                match k {
                    0 => 0,
                    1 => (area.width - 32) / 2,
                    2 => (area.width + 32) / 2,
                    _ => area.width,
                }
            } else {
                area.width * k / count
            }
    };
    let x = edge(i as u16);
    Rect {
        x,
        width: edge(i as u16 + 1) - x,
        ..area
    }
}

fn score(frame: &mut Frame, app: &App, theme: &Theme, row: Rect) {
    let summary = app.tracker.summary();
    let wpm = whole_wpm(summary.wpm);
    let grade = ascii::tier_letter(&app.tracker)
        .map(|c| format!("{c} tier"))
        .unwrap_or_else(|| "—".into());
    let accuracy = format!("{}%", (summary.accuracy * 100.0).floor() as u32);
    let raw = whole_wpm(summary.raw_wpm).to_string();
    let consistency = format!("{:.0}%", summary.consistency);
    let test = super::describe_test(app);
    let bold = Style::new().bold();
    let right = row.right();
    let digit_width = digits::width(wpm, Size::Small);
    if row.height < 3 || digit_width + 32 > row.width {
        let line = format!("{wpm} wpm · {accuracy} · {grade}");
        put_centered(frame, row, &line, bold.fg(theme.main()));
        let extra =
            super::graph::describe_record(theme, app.record).map(|(s, _)| format!("{test} · {s}"));
        let line = extra
            .as_deref()
            .filter(|s| width(s) <= row.width)
            .unwrap_or(&test);
        put_centered(
            frame,
            Rect {
                y: row.y + 1,
                ..row
            },
            line,
            theme.sub(),
        );
        return;
    }
    let x = digits::render(frame, row.x, row.y, wpm, Size::Small, theme.main()) + 2;
    put(frame, x, row.y, right, "wpm", theme.sub());
    put(frame, x, row.y + 1, right, &grade, bold.fg(theme.main()));
    let mut x = x + 9;
    let full = right - x >= 43;
    let end = right;
    for (i, (label, value)) in [
        ("acc", &accuracy),
        ("raw", &raw),
        ("consistency", &consistency),
        ("test", &test),
    ]
    .into_iter()
    .enumerate()
    {
        if i == 2 && !full {
            continue;
        }
        let last = i == 3;
        let span = if last {
            end - x
        } else if i == 2 {
            14
        } else if full {
            8
        } else {
            7
        };
        put(frame, x, row.y, x + span, label, theme.sub());
        put_shortened(frame, x, row.y + 1, x + span, value, bold.fg(theme.fg()));
        x += span;
    }
    let left = row.x + digit_width + 2;
    if let Some((text, style)) = super::graph::describe_record(theme, app.record) {
        put(frame, left, row.y + 2, right, &text, style);
    }
    if let Some(race) = super::graph::describe_race(app, summary.wpm)
        && left + 16 + width(&race) <= right
    {
        put_right(frame, left, row.y + 2, right, &race, theme.sub());
    }
}

fn proofs(frame: &mut Frame, app: &App, theme: &Theme, area: Rect, pins: &[Badge]) {
    let step = (area.height.saturating_sub(2) / pins.len() as u16).clamp(1, 4);
    let height = (step * pins.len() as u16 + 2).min(area.height);
    let area = centered_rect(70, height, area);
    let bold = Style::new().bold();
    put_centered(frame, area, "first earned · local records", theme.sub());
    let mut y = area.y + 1 + u16::from(height > step * pins.len() as u16 + 1);
    for &badge in pins {
        let entry = &app.badges.collection.0[&badge];
        let run = &entry.evidence;
        let color = accent(badge, theme);
        let x = area.x;
        let right = area.right();
        put(frame, x, y, right, badge.name(), bold.fg(color));
        let speed = format!("{:.1} wpm", run.speed(badge));
        let end = put(frame, x + 9, y, right, &speed, theme.fg());
        if step == 1
            && let Some(trial) = &run.trial
        {
            let label = match trial {
                Trial::Pulse { .. } => run.split_label("/").unwrap(),
                Trial::Seal { .. } => "50w clean".into(),
                Trial::Quill { language, .. } => language.clone(),
                Trial::Prompt { .. } => trial.clock(),
            };
            if right > end + width(&label) {
                put_right(frame, end, y, right, &label, theme.sub());
            }
        } else if right >= end + 11 {
            put_right(frame, end, y, right, &entry.date, theme.sub());
        }
        if right >= end + 27 {
            put(frame, end + 3, y, right, &run.trace(12), color);
        }
        if step > 1 {
            let finish = || {
                if run.errors == 0 {
                    "clean".into()
                } else {
                    format!("{} fixed", run.errors)
                }
            };
            let proof = match &run.trial {
                Some(Trial::Pulse { .. }) => {
                    format!("{} · 10s splits", run.split_label(" · ").unwrap())
                }
                Some(trial @ Trial::Seal { .. }) if area.width < 35 => {
                    format!("0 wrong · 0 deletions · {}", trial.clock())
                }
                Some(Trial::Seal { .. }) => {
                    format!("{} strokes · 0 wrong · 0 deletions", run.strokes)
                }
                Some(Trial::Quill { language, .. }) => {
                    format!("{language} · {} strokes · {}", run.strokes, finish())
                }
                Some(trial @ Trial::Prompt { .. }) => {
                    format!("{} · 300 chars · {}", trial.clock(), finish())
                }
                None => {
                    let detail = if step >= 4 {
                        format!("{:.1}%", (run.accuracy() * 10.).floor() / 10.)
                    } else {
                        badge.test_label()
                    };
                    format!("{} strokes · {} wrong · {detail}", run.strokes, run.errors)
                }
            };
            let line = if width(&proof) + 9 <= area.width {
                x + 9
            } else {
                x
            };
            put_shortened(frame, line, y + 1, right, &proof, theme.fg());
        }
        if step >= 4 {
            let rule = match badge {
                Badge::Quill | Badge::Prompt => badge.rule(),
                _ => format!("english · {}", badge.rule()),
            };
            let rule = if width(&rule) > area.width {
                badge.compact_rule()
            } else {
                rule
            };
            put_shortened(
                frame,
                if width(&rule) + 9 <= area.width {
                    x + 9
                } else {
                    x
                },
                y + 2,
                right,
                &rule,
                theme.sub(),
            );
        }
        y += step;
    }
}

pub(super) fn preview(frame: &mut Frame, text: &str, theme: &Theme, area: Rect) {
    let w = text.lines().map(width).max().unwrap_or_default();
    let lines = centered_rect(w, text.lines().count() as u16, area);
    for (i, line) in text.lines().enumerate() {
        let color = match i {
            0 => theme.sub(),
            1 => theme.main(),
            _ => theme.fg(),
        };
        put(
            frame,
            lines.x,
            lines.y + i as u16,
            lines.right(),
            line,
            color,
        );
    }
}
