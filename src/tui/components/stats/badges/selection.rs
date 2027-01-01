//! The selected badge beside the full case, below a compact list, or in a
//! short strip below the illustrated rows. All use the same attempt and rule.
use super::{Case, cabinet, display_pic, strong};
use crate::{
    ascii::medals::accent,
    badges::{Badge, Entry, Gap, Trial},
    theme::Theme,
    tui::{
        helpers::{put, put_right, width},
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

/// Keep both constraints visible even in the smallest inspector.
fn gap_label(gap: Gap, room: u16) -> String {
    let full = gap.describe();
    if width(&full) <= room {
        return full;
    }
    if let Gap::Timed { missing, excess } = gap
        && missing > 0
        && excess > 0
    {
        let unit = if missing == 1 { "stroke" } else { "strokes" };
        let errors = if excess == 1 { "error" } else { "errors" };
        let shorter = format!("−{} {unit} · +{} {errors}", missing, excess);
        if width(&shorter) <= room {
            return shorter;
        }
    }
    gap.compact()
}

fn objective(badge: Badge, compact: bool) -> String {
    match badge {
        Badge::Pulse if compact => "100 strokes/10s · 30s".into(),
        Badge::Pulse => "100 strokes per 10s".into(),
        Badge::Seal => "100 wpm · 50 words".into(),
        Badge::Quill => "90 wpm · long quote".into(),
        Badge::Prompt => "300 characters in 45s".into(),
        _ => format!(
            "{}{}{}",
            badge.target(),
            if compact { " · " } else { " in " },
            badge.test_label()
        ),
    }
}

fn conditions(badge: Badge, compact: bool) -> &'static str {
    match badge {
        Badge::Pulse if compact => "each split must pass",
        Badge::Pulse => "english · 30s",
        Badge::Seal => "no errors or deletions",
        Badge::Quill => "exact finished text",
        Badge::Prompt if compact => "50 tokens · end clean",
        Badge::Prompt => "50 tokens · exact finish",
        Badge::Iris | Badge::Zero if compact => "no wrong keys",
        Badge::Iris | Badge::Zero => "english · no errors",
        Badge::Shift if compact => "99% · punctuation",
        Badge::Shift => "english · 99% · punct.",
        _ if compact => "fresh text · no pauses",
        _ => "english · no pauses",
    }
}

fn tip(badge: Badge) -> (String, &'static str, &'static str) {
    match badge {
        Badge::Pulse => (
            "3 separate splits".into(),
            "a faster split cannot",
            "cover a slower one",
        ),
        Badge::Seal => (
            "one clean pass".into(),
            "english · deleting a",
            "correct key counts too",
        ),
        Badge::Quill => (
            "longer than 300 chars".into(),
            "corrections allowed",
            "leave every word exact",
        ),
        Badge::Prompt => (
            "50 marks · 30 digits".into(),
            "paths, flags, names,",
            "numbers and settings",
        ),
        _ => {
            let (a, b) = match badge {
                Badge::Iris | Badge::Zero => ("corrected mistakes", "still count as errors"),
                Badge::Shift => ("punctuation on", "99% before rounding"),
                Badge::OneK | Badge::Rocket => ("based on strokes", "before WPM rounds up"),
                _ => ("correct words, spaces", "and clean partials"),
            };
            (
                format!("{} counted strokes", badge.strokes().unwrap()),
                a,
                b,
            )
        }
    }
}

/// The values in the case are from the same saved attempt, including all
/// three signed gains for Pulse. Use a tighter separator in a split pane.
fn count_label(badge: Badge, entry: &Entry, compact: bool) -> String {
    let run = &entry.evidence;
    if let Some(splits) = run.split_label(if compact { "/" } else { " · " }) {
        return splits;
    }
    match &run.trial {
        Some(trial @ Trial::Prompt { .. }) => trial.clock(),
        Some(Trial::Seal { .. }) if compact => format!("{} keys", run.strokes),
        Some(Trial::Quill { language, .. }) if compact => language.clone(),
        Some(Trial::Quill { chars, .. }) if !entry.earned && run.strokes != *chars => {
            format!("{} / {chars}", run.strokes)
        }
        _ => match badge.strokes() {
            Some(target) if !entry.earned => format!("{} / {target}", run.strokes),
            _ => format!("{} strokes", run.strokes),
        },
    }
}

fn record_info(badge: Badge, entry: &Entry) -> String {
    let run = &entry.evidence;
    match &run.trial {
        Some(Trial::Pulse { .. }) => {
            let count = run
                .splits()
                .unwrap()
                .iter()
                .filter(|&&gain| gain >= 100)
                .count();
            format!("{count} of 3 splits")
        }
        Some(Trial::Seal { deletions, .. }) => {
            let unit = if *deletions == 1 {
                "deletion"
            } else {
                "deletions"
            };
            format!("{} wrong · {deletions} {unit}", run.errors)
        }
        Some(trial @ Trial::Quill { language, .. }) => format!("{language} · {}", trial.clock()),
        Some(Trial::Prompt { .. }) => "50 marks · 30 digits".into(),
        _ => match badge {
            Badge::Shift => format!("{:.1}% acc", (run.accuracy() * 10.).floor() / 10.),
            Badge::Iris | Badge::Zero => format!("{} wrong", run.errors),
            _ if entry.earned => format!("{} wrong", run.errors),
            _ => "closest".into(),
        },
    }
}

pub(super) fn inspector(frame: &mut Frame, case: &Case<'_>, theme: &Theme, area: Rect) {
    let badge = case.selected;
    let earned = case.collection.earned(badge);
    let color = accent(badge, theme);
    let record = case.collection.0.get(&badge);
    let x = area.x;
    let end = area.right();
    let h = area.height;
    let rows = (h - 8).min(10);
    let pad = (h - rows - 8) / 2;
    let sy = area.y + pad;
    display_pic(
        frame,
        theme,
        Rect::new(x, sy, area.width, rows),
        badge,
        earned,
        true,
    );
    let head = sy + rows + 1;
    let at = put(frame, x, head, end, badge.name(), strong(color)) + 1;
    let kind = if badge.is_trial() {
        "trial"
    } else if Badge::SKILLS.contains(&badge) {
        "skill"
    } else {
        "rare feat"
    };
    put_right(
        frame,
        at,
        head,
        end,
        &case.status(end - at, kind),
        theme.sub(),
    );
    let text = objective(badge, false);
    let y = head + 1;
    put(frame, x, y, end, &text, theme.fg());
    put(frame, x, y + 1, end, conditions(badge, false), theme.sub());
    let y = y + 3;
    if let Some((slot, old)) = case.replacement {
        put(
            frame,
            x,
            y,
            end,
            &format!("Replace {}?", old.name()),
            strong(theme.main()),
        );
        put(
            frame,
            x,
            y + 1,
            end,
            &format!("banner slot {}", slot + 1),
            theme.sub(),
        );
        put(
            frame,
            x,
            y + 2,
            end,
            &format!("{} → {}", old.name(), badge.name()),
            theme.fg(),
        );
        return;
    }
    if let Some(e) = record {
        let evidence = &e.evidence;
        let label = if earned {
            "first earned".into()
        } else {
            gap_label(badge.gap(evidence), area.width)
        };
        let stop = put(
            frame,
            x,
            y,
            end,
            &label,
            strong(if earned { color } else { theme.main() }),
        );
        if earned && end >= stop + 11 {
            put_right(frame, stop, y, end, &e.date, theme.sub());
        }
        let left = count_label(badge, e, false);
        let right = format!("{:.1} wpm", evidence.speed(badge));
        let next = put(frame, x, y + 1, end, &left, theme.fg()) + 1;
        if next + width(&right) <= end {
            put_right(frame, next, y + 1, end, &right, theme.fg());
        }
        let info = record_info(badge, e);
        let next = put(frame, x, y + 2, end, &info, theme.sub()) + 1;
        let rem = end.saturating_sub(next).min(12);
        if rem > 3 {
            put_right(
                frame,
                next,
                y + 2,
                end,
                &evidence.trace(rem as usize),
                color,
            );
        }
    } else {
        let (goal, tip, tip2) = tip(badge);
        let info = if case.can_save {
            &goal
        } else {
            "saving is off"
        };
        put(frame, x, y, end, info, strong(theme.main()));
        put(
            frame,
            x,
            y + 1,
            end,
            if case.can_save {
                tip
            } else {
                "enable it in options"
            },
            theme.sub(),
        );
        if case.can_save {
            put(frame, x, y + 2, end, tip2, theme.sub());
        }
    }
}

pub(super) fn compact(
    frame: &mut Frame,
    case: &Case<'_>,
    theme: &Theme,
    body: Rect,
    head: u16,
    end: u16,
) {
    let room = end - head - 1;
    let top = head + 1 + u16::from(room >= 11);
    let rows = if room >= 10 { 6 } else { 4 };
    cabinet(
        frame,
        case,
        theme,
        Rect::new(body.x, top, body.width, rows),
        false,
    );
    let y = top + rows + u16::from(room == 9);
    let avail = end - y;
    let size = if avail >= 7 && body.width >= 38 {
        12
    } else if avail >= 6 && body.width >= 36 {
        10
    } else {
        8
    };
    let pic = Rect::new(body.x, y, size, if avail >= 5 { avail - 1 } else { avail });
    let badge = case.selected;
    let earned = case.collection.earned(badge);
    let color = accent(badge, theme);
    display_pic(frame, theme, pic, badge, earned, true);
    let x = pic.right() + 2;
    let right = body.right();
    let y = y + (pic.height - 4) / 2;
    let pos = put(frame, x, y, right, badge.name(), strong(color)) + 1;
    let status = case.status(
        right - pos,
        if earned {
            "earned"
        } else if matches!(badge, Badge::Quill | Badge::Prompt) {
            "trial"
        } else {
            "english"
        },
    );
    put_right(frame, pos, y, right, &status, theme.sub());
    let text = objective(badge, true);
    put(frame, x, y + 1, right, &text, theme.fg());
    if let Some((slot, old)) = case.replacement {
        let name = old.name();
        put(
            frame,
            x,
            y + 2,
            right,
            &format!("Replace {name}?"),
            strong(theme.main()),
        );
        put(
            frame,
            x,
            y + 3,
            right,
            &format!("slot {}", slot + 1),
            theme.fg(),
        );
        return;
    }
    let entry = case.collection.0.get(&badge);
    let sub = match entry {
        Some(e) if badge == Badge::Pulse => format!(
            "{}  {:.1} wpm",
            count_label(badge, e, true),
            e.evidence.speed(badge)
        ),
        _ => conditions(badge, true).into(),
    };
    put(frame, x, y + 2, right, &sub, theme.sub());
    let summary = if !case.can_save && !earned {
        "saving off".into()
    } else if let Some(record) = case.collection.0.get(&badge) {
        if earned && badge == Badge::Pulse {
            record_info(badge, record)
        } else if earned {
            format!(
                "{}  {:.1} wpm",
                count_label(badge, record, true),
                record.evidence.speed(badge)
            )
        } else {
            gap_label(badge.gap(&record.evidence), right - x)
        }
    } else {
        tip(badge).0
    };
    put(
        frame,
        x,
        y + 3,
        right,
        &summary,
        strong(if earned { color } else { theme.main() }),
    );
}

pub(super) fn detail(frame: &mut Frame, case: &Case<'_>, theme: &Theme, area: Rect) {
    let badge = case.selected;
    let entry = case.collection.0.get(&badge);
    let earned = case.collection.earned(badge);
    let color = accent(badge, theme);
    let x = area.x;
    let y = area.y;
    let right = area.right();
    if let Some((i, old)) = case.replacement {
        let text = format!("Replace {} with {}?", old.name(), badge.name());
        put(frame, x, y, right, &text, strong(theme.main()));
        let mut at = x;
        for (j, &badge) in case.pins.iter().enumerate() {
            let label = format!("{} {}", j + 1, badge.name());
            at = put(
                frame,
                at,
                y + 1,
                right,
                &label,
                if i == j {
                    strong(theme.bg()).bg(theme.main())
                } else {
                    Style::new().fg(theme.fg())
                },
            ) + 2;
        }
        return;
    }
    let condition = match badge {
        Badge::Shift if area.width >= 42 => badge.rule(),
        Badge::Quill if area.width < 34 => "90 wpm · long · exact".into(),
        _ => badge.compact_rule(),
    };
    let mut at = put(
        frame,
        x,
        y,
        right,
        badge.name(),
        strong(if earned { color } else { theme.fg() }),
    ) + 2;
    at = put(frame, at, y, right, &condition, theme.fg()) + 2;
    let status = if !case.can_save {
        "saving off".to_string()
    } else if earned {
        "first earned".to_string()
    } else if let Some(e) = entry {
        gap_label(
            badge.gap(&e.evidence),
            if badge.is_trial() && area.width < 52 {
                16
            } else {
                area.width
            },
        )
    } else if case.goal == Some(badge) {
        "following".to_string()
    } else {
        "unearned".to_string()
    };
    let ink = if earned { color } else { theme.main() };
    let fits = at + width(&status) <= right;
    let end = if fits {
        put_right(frame, at, y, right, &status, strong(ink))
    } else {
        right
    };
    if at + 10 <= end && !matches!(badge, Badge::Quill | Badge::Prompt) {
        put(frame, at, y, end, "english", theme.sub());
    }
    let y = y + 1;
    if let Some(record) = entry {
        let evidence = &record.evidence;
        let speed = evidence.speed(badge);
        let count = count_label(badge, record, area.width < 55);
        let mut cursor = if !fits {
            put(
                frame,
                x,
                y,
                right,
                if earned { "earned" } else { &status },
                strong(ink),
            ) + 2
        } else if earned {
            put(frame, x, y, right, &record.date, theme.sub()) + 2
        } else {
            put(frame, x, y, right, "closest", theme.sub()) + 2
        };
        for part in [
            count,
            format!("{speed:.1} wpm"),
            format!("{:.1}%", (evidence.accuracy() * 10.).floor() / 10.),
            format!("{} wrong", evidence.errors),
        ] {
            if cursor + width(&part) > right {
                break;
            }
            cursor = put(frame, cursor, y, right, &part, theme.fg()) + 2;
        }
        if cursor + 12 <= right {
            put_right(frame, cursor, y, right, &evidence.trace(12), color);
        }
    } else {
        let line = if !case.can_save {
            "enable saving to try".to_owned()
        } else if badge.is_trial() {
            match badge {
                Badge::Pulse => "english · each split must pass",
                Badge::Seal => "english · no errors or deletions",
                Badge::Quill => "long quote · corrections allowed",
                _ => "50 tokens · corrections allowed",
            }
            .into()
        } else if area.width < 47 {
            "english · fresh test · no pauses".to_owned()
        } else {
            format!(
                "{} counted strokes · fresh test · no pauses",
                badge.strokes().unwrap()
            )
        };
        put(frame, x, y, right, &line, theme.sub());
    }
    if area.height > 2 {
        let explain = match badge {
            Badge::Iris | Badge::Zero => "Corrected mistakes count as errors.",
            Badge::Shift => "Accuracy is measured before rounding.",
            Badge::Pulse => "Extra strokes do not carry to the next split.",
            Badge::Seal => "A deletion counts even if accuracy stays 100%.",
            Badge::Quill => "Finish a built-in passage over 300 characters.",
            Badge::Prompt => "50 marks and 30 digits in every exercise.",
            Badge::Rocket => "312 strokes round to 250 wpm. Rocket needs 313.",
            _ => "Spaces and clean partial words count.",
        };
        put(frame, x, y + 1, right, explain, theme.sub());
    }
}
