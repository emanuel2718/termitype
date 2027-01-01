use super::graph::{describe_race, describe_record};
use crate::{
    app::App,
    theme::Theme,
    tracker::whole_wpm,
    tui::{
        components::digits::{self, Size},
        helpers::{put, width},
        layout::centered_rect,
        motion::ease_out,
        screen::Frame,
    },
};
use ratatui::{layout::Rect, style::Style};

/// ResultsVariant::Minimal
pub fn render(frame: &mut Frame, app: &App, theme: &Theme, area: Rect, reveal: f64) {
    let summary = app.tracker.summary();
    let reveal = ease_out(reveal);
    let details = format!(
        "{:.0}% acc   {} raw   {:.0}s",
        (summary.accuracy * 100.0).floor(),
        whole_wpm(summary.raw_wpm),
        summary.elapsed_time.as_secs_f64()
    );
    let faded = theme.faded(1.0 - reveal);
    let mut lines = vec![(details, Style::new().fg(faded.sub()))];
    if let Some(race) = describe_race(app, summary.wpm) {
        lines.push((race, Style::new().fg(faded.sub())));
    }
    // Center the lines that are actually shown.
    let wpm = whole_wpm(summary.wpm);
    let size = if area.height >= 9 && digits::width(wpm, Size::Large) <= area.width {
        Size::Large
    } else {
        Size::Small
    };
    let height = size.height() + 1 + lines.len() as u16;
    let screen = frame.area();
    let centered = |width| centered_rect(width, height, screen).clamp(area);
    // A count-up would change the shape and optical center of the number on every frame.
    let number = centered(digits::width(wpm, size));
    digits::render(frame, number.x, number.y, wpm, size, faded.main());
    // A record may arrive after the first frame. If there's no spare row below,
    // give up the gap above the details from the start so the details stay put.
    let first = number.bottom() - lines.len() as u16 - u16::from(number.bottom() == area.bottom());
    if let Some(record) = describe_record(&faded, app.record) {
        lines.push(record);
    }
    for ((line, style), y) in lines.iter().zip(first..) {
        let row = centered(width(line));
        put(frame, row.x, y, row.right(), line, *style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Record,
        config::Config,
        race::{Goal, History, Opponent, Race},
        tui::{layout::create_results_layout, screen::Screen},
    };

    #[test]
    fn minimal_centers_only_the_lines_shown_and_keeps_the_footer_clear() {
        let mut app = App::new(&Config::default());
        let theme = Theme::fallback();
        for extra in 0..=2 {
            if extra == 1 {
                app.record = Some(Record {
                    wpm: 0,
                    previous: Some(94),
                });
            } else if extra == 2 {
                let rival = Opponent::Rival.contenders(&History::default());
                let goal = Goal::new(app.tracker.mode, app.tracker.length());
                app.race = Some(Race::new(&rival, true, goal, 1.0, &mut rand::rng()));
            }
            for (width, height) in [(35, 8), (35, 14), (66, 17), (80, 24), (81, 25), (96, 31)] {
                let mut screen = Screen::new(width, height);
                let area = create_results_layout(screen.area()).results;
                screen.draw(|frame| render(frame, &app, &theme, area, 1.0));
                let mut rows = Vec::new();
                for y in 0..height {
                    let mut ink = (0..width).filter(|&x| screen.buffer()[(x, y)].symbol() != " ");
                    if let Some(x) = ink.next() {
                        let right = width - 1 - ink.next_back().unwrap_or(x);
                        assert!(x.abs_diff(right) <= 1, "{width}×{height} row {y}");
                        rows.push(y);
                    }
                }
                let digits = if area.height >= 9 { 5 } else { 3 };
                assert_eq!(rows.len(), digits + 1 + extra);
                let last = rows[rows.len() - 1];
                assert!(rows[0] >= area.y && last < area.bottom());
                assert!(rows[0].abs_diff(height - 1 - last) <= 1);
                let with_record = screen.buffer().clone();
                let record = app.record.take();
                screen.draw(|frame| render(frame, &app, &theme, area, 1.0));
                for pos in area.positions().filter(|pos| pos.y != last) {
                    assert_eq!(screen.buffer()[pos], with_record[pos], "{width}×{height}");
                }
                app.record = record;
            }
        }
    }
}
