//! Checks what arrives at the terminal. The updates while typing are tiny, so the question is
//! whether they add up to the same picture as drawing everything from scratch.

use rand::{Rng, SeedableRng, rngs::StdRng};
use ratatui::{layout::Position, style::Color};
use std::sync::{Mutex, MutexGuard, PoisonError};
use termitype::{
    app::App,
    cli::Cli,
    config::{Config, Mode},
    theme,
    tui::{renderer::Renderer, screen::Screen},
};

struct Terminal {
    app: App,
    renderer: Renderer,
    screen: Screen,
    emulator: vt100::Parser,
    /// Bytes of the last update
    update: Vec<u8>,
}

impl Terminal {
    fn new(words: Option<&str>, mode: Mode, (width, height): (u16, u16)) -> Self {
        let mut config = Config::default();
        config.change_mode(mode).unwrap();
        config.cli = Cli {
            words: words.map(String::from),
            ..Cli::default()
        };
        Self {
            app: App::new(&config),
            renderer: Renderer::default(),
            screen: Screen::new(width, height),
            emulator: vt100::Parser::new(height, width, 0),
            update: Vec::new(),
        }
    }

    fn render(&mut self) {
        self.renderer.render(&mut self.screen, &mut self.app);
        self.update.clear();
        self.screen.flush(&mut self.update).unwrap();
        self.emulator.process(&self.update);
    }

    fn type_str(&mut self, text: &str) {
        for chr in text.chars() {
            self.app.type_char(chr);
        }
    }

    /// Compares what the emulator shows to a frame that is drawn from scratch
    fn assert_is_up_to_date(&mut self, context: &str) {
        let area = self.screen.area();
        let mut expected = Screen::new(area.width, area.height);
        Renderer::default().render(&mut expected, &mut self.app);

        let differences = expected.buffer().diff(self.screen.buffer());
        assert!(differences.is_empty(), "{context}: {differences:?}");

        let actual = self.emulator.screen();
        for y in 0..area.height {
            for x in 0..area.width {
                let cell = &expected.buffer()[(x, y)];
                let shown = actual.cell(y, x).unwrap();
                if shown.is_wide_continuation() {
                    continue;
                }
                let place = format!("{context}: column {x}, row {y}");
                let symbol = match shown.contents() {
                    "" => " ",
                    symbol => symbol,
                };
                assert_eq!(symbol, cell.symbol(), "{place}");
                assert_eq!(shown.bgcolor(), to_vt100(cell.bg), "{place}");
                if symbol != " " {
                    use ratatui::style::Modifier;
                    assert_eq!(shown.fgcolor(), to_vt100(cell.fg), "{place} {symbol}");
                    let is_dim = cell.modifier.contains(Modifier::DIM);
                    assert_eq!(shown.dim(), is_dim, "{place} {symbol}");
                    let is_underlined = cell.modifier.contains(Modifier::UNDERLINED);
                    assert_eq!(shown.underline(), is_underlined, "{place} {symbol}");
                }
            }
        }
        let cursor = (!actual.hide_cursor()).then(|| {
            let (row, column) = actual.cursor_position();
            Position::new(column, row)
        });
        assert_eq!(cursor, expected.cursor(), "{context}: cursor");
    }
}

fn to_vt100(color: Color) -> vt100::Color {
    match color {
        Color::Rgb(r, g, b) => vt100::Color::Rgb(r, g, b),
        Color::Reset => vt100::Color::Default,
        color => panic!("themes only have RGB colors, not {color}"),
    }
}

/// The theme is global, so tests that look at colors have to take turns
fn use_theme() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    theme::cancel_theme_preview();
    theme::set_as_current_theme("tokyonight").unwrap();
    guard
}

#[test]
fn updates_add_up_to_a_full_redraw() {
    let _theme = use_theme();
    let words = [
        "a",
        "to",
        "word",
        "ñandú",
        "日本語",
        "it's",
        "supercalifragilisticexpialidocious",
    ];
    let mut rng = StdRng::seed_from_u64(42);
    for session in 0..60 {
        // short texts gain and lose lines, long ones scroll
        let word_count = if session % 2 == 0 { 60 } else { 8 };
        let text: Vec<&str> = (0..word_count)
            .map(|_| words[rng.random_range(0..7)])
            .collect();
        let size = (rng.random_range(35..120), rng.random_range(8..40));
        let mut terminal = Terminal::new(Some(&text.join(" ")), Mode::with_words(word_count), size);
        terminal.render();
        terminal.assert_is_up_to_date(&format!("session {session}, start"));

        for step in 0..150 {
            for _ in 0..rng.random_range(1..4) {
                let tracker = &mut terminal.app.tracker;
                let expected = tracker.tokens.get(tracker.current_pos).map(|t| t.target);
                match rng.random_range(0..20) {
                    0..=12 => terminal.app.type_char(expected.unwrap_or('x')),
                    13..=14 => terminal.app.type_char('x'),
                    15 => terminal.app.type_char('語'),
                    16 => terminal.app.type_char(' '),
                    17..=18 => drop(tracker.backspace()),
                    _ => drop(tracker.backspace_word()),
                }
            }
            if terminal.app.tracker.should_complete() {
                break;
            }
            terminal.render();
            terminal.assert_is_up_to_date(&format!("session {session} {size:?}, step {step}"));
        }
    }
}

/// An extra letter in the first word pushes the last one to a line of its own, and back again
#[test]
fn no_line_is_left_behind() {
    let _theme = use_theme();
    let mut did_line_count_change = false;
    for height in 14..20 {
        for length in 20..60 {
            let text = format!("a {} bb", "c".repeat(length));
            let mut terminal = Terminal::new(Some(&text), Mode::with_words(3), (60, height));
            terminal.render();
            terminal.type_str("a");
            terminal.render();
            let before = terminal.emulator.screen().contents();
            terminal.type_str("x");
            terminal.render();
            let row_of = |screen: &str| screen.lines().position(|line| line.contains("bb"));
            did_line_count_change |=
                row_of(&before) != row_of(&terminal.emulator.screen().contents());
            terminal.app.tracker.backspace().unwrap();
            terminal.render();
            terminal.assert_is_up_to_date(&format!("height {height}, length {length}"));
            assert_eq!(terminal.emulator.screen().contents(), before);
        }
    }
    assert!(did_line_count_change);
}

#[test]
fn updates_survive_pauses_and_resizes() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(None, Mode::with_words(100), (100, 30));
    terminal.render();
    terminal.type_str("abc");
    terminal.render();

    terminal.app.tracker.toggle_pause();
    terminal.render();
    terminal.assert_is_up_to_date("paused");
    terminal.app.tracker.toggle_pause();
    terminal.type_str("d");
    terminal.render();
    terminal.assert_is_up_to_date("resumed");

    terminal.screen.resize(60, 20);
    terminal.emulator.screen_mut().set_size(20, 60);
    terminal.render();
    terminal.assert_is_up_to_date("resized");
    terminal.type_str("e");
    terminal.render();
    terminal.assert_is_up_to_date("typed after resizing");

    theme::set_as_preview_theme("nord").unwrap();
    terminal.type_str("f");
    terminal.render();
    terminal.assert_is_up_to_date("other theme");
    theme::cancel_theme_preview();
}

#[test]
fn a_correct_letter_is_a_single_byte() {
    let _theme = use_theme();
    // with a number of words there is a counter that changes with each space
    let mut terminal = Terminal::new(Some("hello world"), Mode::with_time(30), (80, 24));
    terminal.render();
    terminal.type_str("he");
    terminal.render();
    for letter in "llo wor".chars() {
        terminal.type_str(&letter.to_string());
        terminal.render();
        assert_eq!(terminal.update, letter.to_string().as_bytes());
    }
}

#[test]
fn nothing_is_sent_if_nothing_changed() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(Some("hello world"), Mode::with_words(2), (80, 24));
    for _ in 0..2 {
        terminal.render();
        terminal.render();
        assert_eq!(terminal.update, b"");
        terminal.type_str("h");
    }
}

/// The words must not move under the fingers of whoever is typing them
#[test]
fn extra_letters_do_not_push_the_word_to_the_next_line() {
    let _theme = use_theme();
    // 64 columns of text on a screen with 80
    let line = "aaaaaaa ".repeat(8);
    let mut terminal = Terminal::new(Some(&line.repeat(2)), Mode::with_words(16), (80, 24));
    terminal.render();
    terminal.type_str(line.trim_end());
    terminal.render();
    let position = terminal.app.tracker.current_pos;
    terminal.type_str("xx");
    terminal.render();
    assert_eq!(terminal.app.tracker.current_pos, position);

    // there is space for them in any other word
    terminal.type_str(" aaaaaaaxx");
    assert_eq!(terminal.app.tracker.current_pos, position + 10);
}

#[test]
fn large_updates_are_synchronized() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(None, Mode::with_words(10), (80, 24));
    terminal.render();
    assert!(terminal.update.starts_with(b"\x1b[?2026h"));
    assert!(terminal.update.ends_with(b"\x1b[?2026l"));
}

#[test]
fn a_timed_test_never_runs_out_of_words() {
    let mut terminal = Terminal::new(None, Mode::with_time(1), (80, 24));
    let first_words = terminal.app.tracker.words.len();
    for _ in 0..first_words * 3 {
        // as fast as the computer can, so this takes much less than a second
        while let Some(token) = terminal
            .app
            .tracker
            .tokens
            .get(terminal.app.tracker.current_pos)
        {
            let letter = token.target;
            terminal.app.type_char(letter);
            if letter == ' ' {
                break;
            }
        }
    }
    let tracker = &terminal.app.tracker;
    assert!(tracker.words.len() > first_words * 2);
    assert!(tracker.completed_words() > first_words || tracker.should_complete());
}
