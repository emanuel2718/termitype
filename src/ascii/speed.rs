//! A pixel is half a terminal cell. One foreground and one background color suffice
//! even when the two halves of a cell have different colors.
use super::{launch, lettering};
use crate::{
    common::color::{contrast, mix},
    config::Mode,
    constants::{MIN_SECONDS_TO_COUNT, MIN_WORDS_TO_COUNT},
    theme::Theme,
    tracker::{Tracker, WpmSnapshots},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Launch,
    Slipstream,
    Tiers,
}

impl Style {
    pub const ALL: [Self; 3] = [Self::Launch, Self::Slipstream, Self::Tiers];

    pub fn name(self) -> &'static str {
        match self {
            Self::Launch => "Launch",
            Self::Slipstream => "Slipstream",
            Self::Tiers => "Tiers",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub bg: Color,
    pub fg: Color,
    pub main: Color,
    pub dim: Color,
    pub warm: Color,
    pub red: Color,
    pub cool: Color,
    pub blue: Color,
    pub ink: Color,
    pub white: Color,
    pub light: bool,
}

impl Palette {
    fn new(theme: &Theme) -> Self {
        let (bg, fg) = (theme.bg(), theme.fg());
        let light = contrast(bg, Color::Rgb(0, 0, 0)) > contrast(fg, Color::Rgb(0, 0, 0));
        let main = theme.main();
        let red = theme.error();
        let cool = theme.year(0.0);
        Self {
            bg,
            fg,
            main,
            dim: theme.sub(),
            red,
            warm: mix(theme.warning(), red, 0.43),
            cool: if contrast(main, cool) < 1.1 {
                theme.info()
            } else {
                cool
            },
            blue: theme.info(),
            ink: mix(if light { fg } else { bg }, Color::Rgb(0, 0, 0), 0.52),
            white: mix(if light { bg } else { fg }, Color::Rgb(255, 255, 245), 0.84),
            light,
        }
    }
}

const BINS: usize = 32;
/// Variation around this run's own pace, independent of its absolute speed.
/// The samples are the raw speed of each second, not the running average.
pub(crate) struct Rhythm([f64; BINS]);

impl Rhythm {
    pub fn new(samples: &WpmSnapshots) -> Self {
        let mut values = [0.0; BINS];
        let mean = samples.mean();
        if samples.len() >= 2 && mean > 0.0 {
            for (i, v) in values.iter_mut().enumerate() {
                let start = i * samples.len() / BINS;
                let end = ((i + 1) * samples.len() / BINS).max(start + 1);
                let total = samples.iter().skip(start).take(end - start).sum::<f64>();
                *v = (total / (end - start) as f64 / mean - 1.0).clamp(-0.4, 0.4);
            }
        }
        // A single missed beat should give the contour a dip, not a vertical cut.
        let smoothed = std::array::from_fn(|i| {
            let prev = values[i.saturating_sub(1)];
            let next = values[(i + 1).min(BINS - 1)];
            (prev + 2.0 * values[i] + next) / 4.0
        });
        Self(smoothed)
    }

    pub fn at(&self, t: f64) -> f64 {
        let x = t.clamp(0., 1.) * (BINS - 1) as f64;
        let i = x as usize;
        let a = self.0[i];
        a + (self.0[(i + 1).min(BINS - 1)] - a) * x.fract()
    }
}

pub(crate) struct Canvas {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) colors: Palette,
    pixels: Vec<Color>,
    label: Option<String>,
}

impl Canvas {
    pub(super) fn new(width: u16, rows: u16, theme: &Theme) -> Self {
        let colors = Palette::new(theme);
        Self {
            width: width.into(),
            height: i32::from(rows) * 2,
            colors,
            pixels: vec![colors.bg; usize::from(width) * usize::from(rows) * 2],
            label: None,
        }
    }

    pub(super) fn dot(&mut self, x: i32, y: i32, color: Color) {
        if (0..self.width).contains(&x) && (0..self.height).contains(&y) {
            self.pixels[(y * self.width + x) as usize] = color;
        }
    }

    pub(super) fn line(&mut self, x: i32, y: i32, length: i32, color: Color) {
        for x in x.max(0)..(x + length).min(self.width) {
            self.dot(x, y, color);
        }
    }

    pub(super) fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        for y in y.max(0)..(y + height).min(self.height) {
            self.line(x, y, width, color);
        }
    }

    pub(super) fn caption(&mut self, text: &str) {
        if text.len() <= self.width as usize {
            self.height += 4;
            self.pixels
                .resize((self.width * self.height) as usize, self.colors.bg);
            self.label = Some(text.to_owned());
        }
    }

    pub(super) fn size(&self) -> (u16, u16) {
        (self.width as u16, self.height as u16 / 2)
    }

    pub(crate) fn paint(&self, buffer: &mut Buffer, area: Rect, has_colors: bool) {
        let (cols, rows) = self.size();
        debug_assert_eq!((cols, rows), (area.width, area.height));
        let w = usize::from(cols);
        let bg = self.colors.bg;
        // With NO_COLOR, reserve negative space for the glass so the prompt is still legible.
        let ink = |color| {
            if has_colors {
                color
            } else if color == bg || color == self.colors.ink {
                bg
            } else {
                self.colors.fg
            }
        };
        for row in 0..rows {
            for col in 0..cols {
                let i = 2 * usize::from(row) * w + usize::from(col);
                let (top, bottom) = (ink(self.pixels[i]), ink(self.pixels[i + w]));
                let cell = &mut buffer[(area.x + col, area.y + row)];
                match (top, bottom) {
                    (a, b) if a == bg && b == bg => continue,
                    (a, b) if a == b => cell.set_char('█').set_fg(a),
                    (a, b) if a == bg => cell.set_char('▄').set_fg(b),
                    (a, b) if b == bg => cell.set_char('▀').set_fg(a),
                    (a, b) => cell.set_char('▀').set_fg(a).set_bg(b),
                };
            }
        }
        if let Some(text) = &self.label {
            let x = area.x + (cols - text.len() as u16) / 2;
            buffer.set_string(x, area.y + rows - 1, text, self.colors.fg);
        }
    }
}

pub(crate) enum Run {
    Launch(u32, Rhythm),
    Slipstream(u32, Rhythm),
    Tiers(lettering::Grade),
    TooShort(&'static str),
}

impl Run {
    pub(super) fn new(style: Style, wpm: u32, tracker: &Tracker, sample: bool) -> Self {
        if style == Style::Tiers {
            // Use the same minimum length as personal bests. In particular,
            // typing one letter immediately mustn't earn the highest rank.
            let seconds = match tracker.mode {
                Mode::Time(n) if n < MIN_SECONDS_TO_COUNT && !sample => {
                    return Self::TooShort("min 15 seconds");
                }
                Mode::Words(n) if n < MIN_WORDS_TO_COUNT && !sample => {
                    return Self::TooShort("min 10 words");
                }
                Mode::Time(n) => n as f64,
                _ if sample => 30.0,
                _ => tracker.elapsed_time().as_secs_f64(),
            };
            return Self::Tiers(lettering::grade(wpm, seconds));
        }
        let rhythm = if sample {
            let mut demo = WpmSnapshots::new();
            for n in [72., 90., 108., 84., 60., 84., 96., 108., 78.] {
                demo.push(n);
            }
            Rhythm::new(&demo)
        } else {
            Rhythm::new(tracker.raw_speeds())
        };
        if style == Style::Launch {
            Self::Launch(wpm, rhythm)
        } else {
            Self::Slipstream(wpm, rhythm)
        }
    }

    pub(super) fn compact_tier(&self) -> Option<String> {
        match self {
            Self::Tiers(grade) => Some(grade.compact()),
            Self::TooShort(note) => Some(format!("- · {note}")),
            _ => None,
        }
    }

    pub(super) fn draw(&self, width: u16, height: u16, theme: &Theme) -> Option<Canvas> {
        let rows = height.min(22).min(width / 2);
        let width = width.min(46).min(rows * 2 + 8);
        if width < 18 || rows < 6 {
            return None;
        }
        let mut canvas = Canvas::new(width, rows, theme);
        match self {
            Self::Launch(wpm, rhythm) => launch::draw(&mut canvas, *wpm, rhythm),
            Self::Slipstream(wpm, rhythm) => lettering::slipstream(&mut canvas, *wpm, rhythm),
            Self::Tiers(grade) => {
                canvas.label = Some(grade.label());
                lettering::badge(&mut canvas, *grade);
            }
            Self::TooShort(note) => {
                canvas.label = Some(note.to_string());
                let (w, h) = (canvas.width, canvas.height - 4);
                canvas.rect(w / 3, h / 2 - 1, w / 3, 2, canvas.colors.dim);
            }
        }
        Some(canvas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn one_word_and_micro_tests_do_not_award_s() {
        for (mode, note) in [
            (Mode::Time(14), "min 15 seconds"),
            (Mode::Words(9), "min 10 words"),
        ] {
            let tracker = Tracker::new("one".into(), mode);
            assert!(
                matches!(Run::new(Style::Tiers,319,&tracker,false),Run::TooShort(text) if text == note)
            );
        }
        let mut tracker = Tracker::new("one ".repeat(10), Mode::Words(10));
        let started = Instant::now() - Duration::from_secs(60);
        tracker.start_time = Some(started);
        tracker.end_time = Some(started + Duration::from_secs(60));
        let art = Run::new(Style::Tiers, 150, &tracker, false);
        assert_eq!(art.compact_tier().as_deref(), Some("A · S at 200 wpm"));
    }

    #[test]
    fn pace_shapes_the_art_and_empty_histories_are_flat() {
        let mut samples = WpmSnapshots::default();
        assert_eq!(Rhythm::new(&samples).at(0.5), 0.0);
        samples.push(0.);
        samples.push(0.);
        assert_eq!(Rhythm::new(&samples).at(1.), 0.);
        samples.push(160.);
        let rhythm = Rhythm::new(&samples);
        assert_eq!((rhythm.at(0.), rhythm.at(1.)), (-0.4, 0.4));
        let theme = crate::theme::theme_manager()
            .get_theme("Serika Dark")
            .unwrap();
        let run = |rhythm| Run::Launch(81, rhythm).draw(40, 16, &theme).unwrap().pixels;
        assert_ne!(run(rhythm), run(Rhythm([0.; BINS])));
    }

    #[test]
    fn speed_art_fits_its_cells_even_without_color() {
        let tracker = Tracker::new("one".into(), Mode::Time(30));
        let theme = crate::theme::theme_manager()
            .get_theme("Termitype Light")
            .unwrap();
        for style in Style::ALL {
            for score in [0, 24, 35, 55, 81, 120, 165, 215, 250, 319, 1000] {
                let run = Run::new(style, score, &tracker, false);
                assert!(run.draw(17, 10, &theme).is_none());
                assert!(run.draw(36, 5, &theme).is_none());
                for (width, height) in [(18, 6), (20, 9), (24, 12), (28, 14), (40, 16), (46, 22)] {
                    let frame = Rect::new(0, 0, width + 2, height + 2);
                    let area = Rect::new(1, 1, width, height);
                    let canvas = run.draw(width, height, &theme).unwrap();
                    assert_eq!(canvas.size(), (width, height));
                    for color in [false, true] {
                        let mut buffer = Buffer::empty(frame);
                        canvas.paint(&mut buffer, area, color);
                        assert!(area.positions().any(|pos| buffer[pos].symbol() != " "));
                        assert!(
                            frame
                                .positions()
                                .filter(|pos| !area.contains(*pos))
                                .all(|pos| buffer[pos].symbol() == " ")
                        );
                    }
                }
            }
        }
    }
}
