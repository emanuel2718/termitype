use crate::{
    app::App,
    theme::Theme,
    tui::{
        components::{footer, title},
        layout::ResultsLayout,
        screen::Frame,
    },
    variants::ResultsVariant,
};

mod banner;
pub mod graph;
pub mod minimal;
pub mod neofetch;

pub use graph::describe_test;

/// Renders the results as they are `reveal` of the way through their animation
pub fn render(
    frame: &mut Frame,
    app: &App,
    theme: &Theme,
    layout: ResultsLayout,
    reveal: f64,
    glint: f64,
) {
    title::render(frame, app, theme, layout.title, glint);
    let area = layout.results;
    if let Some(text) = &app.badges.result.preview {
        banner::preview(frame, text, theme, area);
    } else {
        match app.config.current_results_variant() {
            ResultsVariant::Banner => banner::render(frame, app, theme, area, glint),
            ResultsVariant::Minimal => minimal::render(frame, app, theme, area, reveal),
            ResultsVariant::Graph => graph::render(frame, app, theme, area, reveal),
            ResultsVariant::Neofetch => neofetch::render(frame, app, theme, area),
        }
    }
    footer::render(frame, app, theme, layout.hints);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Record,
        config::{Config, Mode, Setting},
        constants::APP_NAME,
        system,
        tui::{helpers::width, layout::create_results_layout, motion::ease_out, screen::Screen},
    };
    use std::time::{Duration, Instant};

    fn result() -> App {
        let mut config = Config::default();
        config.change_ascii_art("Apple".into());
        if config.is_enabled(Setting::ShowHostname) {
            config.toggle(&Setting::ShowHostname).unwrap();
        }
        let mut app = App::new(&config);
        // 300 keystrokes in 30 seconds, with the exact end time of a timed test.
        let text = "type ".repeat(59) + "words";
        app.tracker.reset(text.clone(), Mode::Time(30));
        for c in text.chars() {
            app.tracker.type_char(c).unwrap();
        }
        app.tracker.start_time = Some(Instant::now() - Duration::from_secs(30));
        app.tracker.complete();
        assert_eq!(app.tracker.wpm(), 120.0);
        app
    }

    #[test]
    fn minimal_fades_the_final_number_in_place() {
        let app = result();
        let theme = crate::theme::theme_manager()
            .get_theme("Serika Dark")
            .unwrap();
        for (cols, rows) in [(35, 8), (80, 24), (81, 25)] {
            let mut screen = Screen::new(cols, rows);
            let area = create_results_layout(screen.area()).results;
            screen.draw(|frame| minimal::render(frame, &app, &theme, area, 1.0));
            let finished = screen.buffer().clone();
            for reveal in [0.0, 0.08, 0.47, 0.58, 0.86] {
                screen.draw(|frame| minimal::render(frame, &app, &theme, area, reveal));
                let expected = theme.faded(1.0 - ease_out(reveal)).main();
                for pos in area.positions() {
                    let cell = &screen.buffer()[pos];
                    assert_eq!(cell.symbol(), finished[pos].symbol(), "{reveal} at {pos}");
                    if finished[pos].fg == theme.main() && cell.symbol() != " " {
                        assert_eq!(cell.fg, expected);
                    }
                }
            }
        }
    }

    #[test]
    fn graph_keeps_the_record_when_switching_between_number_layouts() {
        let mut app = result();
        let theme = Theme::fallback();
        app.record = Some(Record {
            wpm: 120,
            previous: Some(113),
        });
        for cols in [35, 61, 68, 69, 80] {
            for rows in 8..=24 {
                let mut screen = Screen::new(cols, rows);
                let area = create_results_layout(screen.area()).results;
                screen.draw(|frame| graph::render(frame, &app, &theme, area, 1.0));
                let find = |text: &str| {
                    (area.y..area.bottom())
                        .map(|y| {
                            (0..cols)
                                .map(|x| screen.buffer()[(x, y)].symbol())
                                .collect::<String>()
                        })
                        .find(|line| line.contains(text))
                        .unwrap_or_else(|| panic!("missing {text} at {cols}×{rows}"))
                };
                let record = find("▲ 7 new best");
                if find("acc").contains("wpm") {
                    let left = cols - width(record.trim_start());
                    let right = cols - width(record.trim_end());
                    assert!(left.abs_diff(right) <= 1, "{cols}×{rows} {record}");
                }
            }
        }
    }

    #[test]
    fn neofetch_adds_the_record_without_moving_the_text_or_art() {
        let mut app = result();
        let theme = Theme::fallback();
        for (cols, rows) in [(35, 8), (46, 9), (47, 9), (46, 28), (80, 24), (97, 33)] {
            let mut screen = Screen::new(cols, rows);
            let area = create_results_layout(screen.area()).results;
            app.record = None;
            screen.draw(|frame| neofetch::render(frame, &app, &theme, area));
            let before = screen.buffer().clone();
            let wpm = |screen: &Screen| {
                (area.y..area.bottom())
                    .find_map(|y| {
                        let line: String = (0..cols)
                            .map(|x| screen.buffer()[(x, y)].symbol())
                            .collect();
                        let (art, rest) = line.split_once("WPM: 120")?;
                        Some((width(art), y, rest.trim().to_string()))
                    })
                    .unwrap()
            };
            let (left, row, _) = wpm(&screen);
            // A longer username can displace the picture even without the annotation.
            if cols == 46 && rows == 9 && width(&system::facts().user) + 1 + width(APP_NAME) <= 22 {
                assert!(left >= cols / 2);
            }
            for (previous, label) in [(Some(72), "▲ 48"), (Some(140), "best 140"), (None, "first")]
            {
                app.record = Some(Record { wpm: 120, previous });
                screen.draw(|frame| neofetch::render(frame, &app, &theme, area));
                let (x, y, note) = wpm(&screen);
                assert_eq!((x, y), (left, row), "{cols}×{rows}");
                assert!(note.starts_with(label), "{cols}×{rows} {note}");
                if cols == 80 && previous == Some(72) {
                    assert_eq!(note, "▲ 48 new best");
                }
                for y in area.y..area.bottom() {
                    for x in 0..left {
                        assert_eq!(screen.buffer()[(x, y)], before[(x, y)], "{cols}×{rows}");
                    }
                }
            }
        }
    }
}
