//! Everybody in the race on a lane of their own, below the text.
//!
//! Like the text this only ever renders what is different, because it does so many times per
//! second while somebody is typing.

use crate::{
    app::App,
    race::ordinal,
    theme::Theme,
    tui::{
        helpers::width,
        screen::{Canvas, Frame, Ink},
    },
};
use ratatui::{layout::Rect, style::Color};

pub use crate::race::MAX_RACERS;

const NAME_WIDTH: u16 = 9;
const VALUE_WIDTH: u16 = 9;

/// Remembers what the lanes look like
#[derive(Debug, Default)]
pub struct TrackView {
    shown: Option<Shown>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shown {
    revision: u64,
    your_wpm: u16,
    /// How far everybody is in halves of a column, starting with you
    heads: [u16; MAX_RACERS + 1],
}

/// The same colors mark each opponent's position in the text.
pub fn colors(theme: &Theme) -> [Color; MAX_RACERS] {
    theme.racers()
}

/// Renders all of the lanes
pub fn render(frame: &mut Frame, app: &mut App, theme: &Theme, area: Rect) {
    app.track_view.shown = None;
    render_changes(frame, app, theme, area);
}

/// Renders what is different from the last time
pub fn render_changes(canvas: &mut impl Canvas, app: &mut App, theme: &Theme, area: Rect) {
    let Some(race) = app.race.as_ref().filter(|race| race.has_track) else {
        return;
    };
    let lane_width = area.width.saturating_sub(NAME_WIDTH + VALUE_WIDTH);
    if area.height < 2 || lane_width < 10 {
        return;
    }
    let previous = app.track_view.shown;
    let is_live = app.tracker.in_progress() && !app.config.should_hide_live_wpm();
    let your_wpm = if is_live { app.tracker.wpm() as u16 } else { 0 };
    if previous.is_some_and(|shown| (shown.revision, shown.your_wpm) == (race.revision, your_wpm)) {
        return;
    }

    let length = race.track_length() as u64;
    let head = |position: usize| (position as u64 * u64::from(lane_width) * 2 / length) as u16;
    let mut shown = Shown {
        revision: race.revision,
        your_wpm,
        heads: [head(race.position); MAX_RACERS + 1],
    };
    for (shown, racer) in shown.heads[1..].iter_mut().zip(&race.racers) {
        *shown = head(racer.position);
    }

    let colors = colors(theme);
    let lanes = area.top()..area.bottom();
    for (idx, y) in (0..=race.racers.len().min(MAX_RACERS)).zip(lanes) {
        let racer = idx.checked_sub(1).map(|idx| &race.racers[idx]);
        let color = match racer {
            None => theme.main(),
            Some(_) => colors[idx - 1],
        };
        let lane = Rect::new(area.x + NAME_WIDTH, y, lane_width, 1);
        let head = shown.heads[idx].min(2 * lane_width);
        match previous {
            Some(previous) => {
                let previous = previous.heads[idx].min(2 * lane_width);
                let (from, to) = (head.min(previous), head.max(previous));
                render_lane(canvas, theme, lane, head, color, from / 2..to / 2 + 1);
            }
            None => {
                let name = racer.map_or("you", |racer| racer.name);
                put(canvas, area.x, y, name, Ink::new(color));
                render_lane(canvas, theme, lane, head, color, 0..lane_width);
            }
        }

        let value = match racer {
            None if your_wpm == 0 => String::new(),
            None => format!("{your_wpm} wpm"),
            Some(racer) => match racer.place {
                Some(place) => ordinal(place),
                None => format!("{} wpm", racer.wpm),
            },
        };
        let start = lane.right();
        let padding = VALUE_WIDTH.saturating_sub(width(&value));
        for x in start..start + padding {
            canvas.put(x, y, ' ', Ink::new(Color::Reset));
        }
        let is_done = racer.is_some_and(|racer| racer.place.is_some());
        let ink = Ink::new(if is_done { color } else { theme.sub() });
        put(canvas, start + padding, y, &value, ink);
    }
    app.track_view.shown = Some(shown);
}

/// Renders some columns of a lane. `head` is in halves of a column
fn render_lane(
    canvas: &mut impl Canvas,
    theme: &Theme,
    lane: Rect,
    head: u16,
    color: Color,
    columns: std::ops::Range<u16>,
) {
    for column in columns.start..columns.end.min(lane.width) {
        let (chr, color) = match head.saturating_sub(2 * column) {
            0 => ('┈', theme.faint()),
            1 => ('╸', color),
            _ => ('━', color),
        };
        canvas.put(lane.x + column, lane.y, chr, Ink::new(color));
    }
}

fn put(canvas: &mut impl Canvas, x: u16, y: u16, text: &str, ink: Ink) {
    for (chr, x) in text.chars().zip(x..) {
        canvas.put(x, y, chr, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        common::color::{contrast, difference},
        theme::{available_themes, theme_manager},
    };

    #[test]
    fn test_lanes_can_be_told_apart_in_every_theme() {
        for name in available_themes() {
            let theme = theme_manager().get_theme(&name).unwrap();
            let colors = colors(&theme);
            let main = theme.main();
            for (idx, color) in colors.iter().enumerate() {
                let ratio = contrast(*color, theme.background());
                assert!(ratio >= 3.0, "{name}: {color} has contrast {ratio}");
                let others = colors[..idx].iter().chain([&main]).copied();
                let closest = others.map(|other| difference(other, *color)).min().unwrap();
                assert!(
                    closest >= 50 * 50,
                    "{name}: {color} is too close to another"
                );
            }
        }
    }
}
