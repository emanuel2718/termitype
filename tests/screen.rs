//! Checks what arrives at the terminal. The updates while typing are tiny, so the question is
//! whether they add up to the same picture as drawing everything from scratch.

use rand::{Rng, SeedableRng, rngs::StdRng};
use ratatui::{
    buffer::Buffer,
    layout::Position,
    style::{Color, Modifier, Style},
};
use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use termitype::{
    app::{App, Record},
    cli::Cli,
    config::{Config, Mode},
    menu::MenuContext,
    theme,
    tui::{
        renderer::Renderer,
        screen::{Screen, can_erase},
    },
    variants::CursorVariant,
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

    fn animated(words: &str, size: (u16, u16)) -> Self {
        let count = words.split_whitespace().count();
        Self {
            renderer: Renderer::new(true),
            ..Self::new(Some(words), Mode::with_words(count), size)
        }
    }

    fn render(&mut self) {
        self.render_at(Instant::now());
    }

    fn render_at(&mut self, now: Instant) {
        self.renderer
            .render_at(&mut self.screen, &mut self.app, now);
        self.update.clear();
        self.screen.flush(&mut self.update).unwrap();
        self.emulator.process(&self.update);
    }

    fn type_str(&mut self, text: &str) {
        for chr in text.chars() {
            self.app.type_char(chr);
        }
    }

    /// Does what the app does when a key arrives: sends the letter first, and deals with it then.
    /// Returns true if it was sent early
    fn press(&mut self, letter: char) -> bool {
        self.renderer.prepare_echo(&mut self.screen, &self.app);
        let mut echo = Vec::new();
        let typed = letter.to_string();
        let is_sent = self.screen.echo(typed.as_bytes(), &mut echo).unwrap();
        self.emulator.process(&echo);
        self.app.type_char(letter);
        self.render();
        is_sent
    }

    /// Lets time go by until nothing moves any more. Returns the number of frames that took.
    fn finish_animations(&mut self) -> usize {
        let mut now = Instant::now();
        for frame in 0.. {
            let Some(wait) = self.renderer.time_to_next_frame(now) else {
                return frame;
            };
            now += wait;
            self.render_at(now);
            assert!(frame < 1000, "this never ends");
        }
        unreachable!()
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
                    assert_eq!(shown.fgcolor(), to_vt100(cell.fg), "{place} {symbol}");
                    let is_bold = cell.modifier.contains(Modifier::BOLD);
                    assert_eq!(shown.bold(), is_bold, "{place} {symbol}");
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
        if session % 4 >= 2 {
            terminal.screen.erase_blanks();
        }
        terminal.render();
        terminal.assert_is_up_to_date(&format!("session {session}, start"));

        for step in 0..150 {
            for _ in 0..rng.random_range(1..4) {
                let tracker = &mut terminal.app.tracker;
                let expected = tracker.tokens.get(tracker.current_pos).map(|t| t.target);
                match rng.random_range(0..20) {
                    0..=6 => terminal.app.type_char(expected.unwrap_or('x')),
                    7..=12 => {
                        // it always prepares for the next key after a frame
                        terminal.render();
                        terminal.press(expected.unwrap_or('x'));
                    }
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

/// The others in a race move at times of their own, over the text and on their lanes
#[test]
fn races_add_up_to_a_full_redraw() {
    use termitype::race::{Goal, History, Opponent, Race, Run};
    let _theme = use_theme();
    let words = [
        "a",
        "to",
        "word",
        "ñandú",
        "日本語",
        "it's",
        "extraordinarily",
    ];
    let history = History {
        best: Some(Run {
            wpm: 90,
            replay: None,
        }),
        last: None,
        usual_wpm: Some(80),
    };
    let mut rng = StdRng::seed_from_u64(7);
    for session in 0..60 {
        let word_count = if session % 2 == 0 { 60 } else { 8 };
        let text: Vec<&str> = (0..word_count)
            .map(|_| words[rng.random_range(0..7)])
            .collect();
        let size = (rng.random_range(35..120), rng.random_range(8..40));
        let mut terminal = Terminal::new(Some(&text.join(" ")), Mode::with_words(word_count), size);
        if session % 4 >= 2 {
            terminal.screen.erase_blanks();
        }
        let opponent = [Opponent::Colony, Opponent::Best, Opponent::Rival][session % 3];
        let goal = Goal::Letters(terminal.app.tracker.length());
        let contenders = opponent.contenders(&history);
        let race = Race::new(&contenders, opponent.has_track(), goal, &mut rng);
        terminal.app.config.change_opponent(opponent);
        terminal.app.race = Some(race);
        terminal.render();
        terminal.assert_is_up_to_date(&format!("session {session}, start"));

        let mut elapsed = Duration::ZERO;
        for step in 0..150 {
            let tracker = &mut terminal.app.tracker;
            let expected = tracker.tokens.get(tracker.current_pos).map(|t| t.target);
            match rng.random_range(0..12) {
                0..=6 => terminal.app.type_char(expected.unwrap_or('x')),
                7 => terminal.app.type_char('x'),
                8 => terminal.app.type_char(' '),
                9 => drop(tracker.backspace()),
                _ => {}
            }
            if terminal.app.tracker.should_complete() {
                break;
            }
            if rng.random_bool(0.6) {
                elapsed += Duration::from_millis(rng.random_range(0..400));
                let position = terminal.app.tracker.position();
                let race = terminal.app.race.as_mut().unwrap();
                race.advance(elapsed, position);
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

/// The next letter is on its way before the app knows about it, and then there is nothing left to do
#[test]
fn correct_letters_are_sent_before_anything_else() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(Some("hello world"), Mode::with_time(30), (80, 24));
    terminal.render();
    assert!(terminal.press('h'), "the first one starts the test");
    terminal.assert_is_up_to_date("first letter");
    for letter in "ello wor".chars() {
        assert!(terminal.press(letter));
        assert_eq!(terminal.update, b"", "{letter}");
        terminal.assert_is_up_to_date(&letter.to_string());
    }
    assert!(!terminal.press('x'), "a typo looks different");
    terminal.assert_is_up_to_date("typo");
}

#[test]
fn nothing_is_echoed_behind_the_menu() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(Some("hello world"), Mode::with_time(30), (80, 24));
    terminal.render();
    let context = MenuContext::Root;
    terminal
        .app
        .menu
        .open(context, &terminal.app.config)
        .unwrap();
    terminal.render();
    let (renderer, screen) = (&terminal.renderer, &mut terminal.screen);
    renderer.prepare_echo(screen, &terminal.app);
    assert!(!screen.echo(b"h", &mut Vec::new()).unwrap());
}

/// The caret that we draw is on top of everything else, and never in the way of a letter
#[test]
fn the_caret_glides_behind_the_letters() {
    let _theme = use_theme();
    let mut terminal = Terminal::animated("hello world", (80, 24));
    terminal.render();
    assert!(!terminal.emulator.screen().hide_cursor());
    terminal.screen.use_caret((10, 20));
    terminal.render();
    assert!(
        terminal.emulator.screen().hide_cursor(),
        "there is only one"
    );

    let mut now = Instant::now();
    let mut move_caret = |terminal: &mut Terminal, wait: Duration| {
        now += wait;
        let mut bytes = Vec::new();
        terminal.screen.move_caret(now);
        terminal.screen.flush(&mut bytes).unwrap();
        terminal.emulator.process(&bytes);
        let wait = terminal.screen.time_to_next_move(now);
        (String::from_utf8(bytes).unwrap(), wait)
    };
    let (bytes, wait) = move_caret(&mut terminal, Duration::ZERO);
    assert!(bytes.contains("a=t") && bytes.contains("a=p"), "{bytes:?}");
    assert_eq!(wait, None, "it does not have to get there first");

    for letter in "hel".chars() {
        assert!(terminal.press(letter));
        // a key can arrive at any time, also when it is still on its way
        let mut wait = Some(Duration::ZERO);
        for _ in 0..if letter == 'h' { 2 } else { 100 } {
            if let Some(time) = wait {
                let (bytes, next) = move_caret(&mut terminal, time);
                assert!(!bytes.contains("a=t"), "the image is known already");
                wait = next;
            }
        }
        assert_eq!(wait.is_some(), letter == 'h');
    }

    // a blinking one is up to the terminal
    terminal
        .app
        .config
        .change_cursor_variant(CursorVariant::BlinkingBeam);
    terminal.renderer = Renderer::default();
    terminal.render();
    let (bytes, _) = move_caret(&mut terminal, Duration::ZERO);
    assert!(bytes.contains("a=d"), "{bytes:?}");
    terminal.assert_is_up_to_date("without the caret");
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
    // 74 columns of text on a screen with 80
    let word = "a".repeat(36) + " ";
    let line = word.repeat(2);
    let mut terminal = Terminal::new(Some(&line.repeat(2)), Mode::with_words(4), (80, 24));
    terminal.render();
    terminal.type_str(line.trim_end());
    terminal.render();
    let position = terminal.app.tracker.current_pos;
    terminal.type_str("xx");
    terminal.render();
    assert_eq!(terminal.app.tracker.current_pos, position);

    // there is space for them in any other word
    terminal.type_str(&format!(" {}xx", word.trim_end()));
    assert_eq!(terminal.app.tracker.current_pos, position + 39);
}

#[test]
fn large_updates_are_synchronized() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(None, Mode::with_words(10), (80, 24));
    terminal.render();
    assert!(terminal.update.starts_with(b"\x1b[?2026h"));
    assert!(terminal.update.ends_with(b"\x1b[?2026l"));
}

/// The font of a terminal can leave a gap above block characters. The background never does
#[test]
fn blocks_have_no_gaps_above_them() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(Some("a"), Mode::with_words(1), (80, 24));
    terminal.screen.close_gaps();
    let mut replaced = String::new();
    // the box around the settings is on the first screen, and there are large digits on the second
    for typed in ["", "a"] {
        terminal.type_str(typed);
        terminal.app.tracker.check_completion();
        terminal.render();
        let actual = terminal.emulator.screen();
        for (idx, cell) in terminal.screen.buffer().content.iter().enumerate() {
            let shown = actual.cell(idx as u16 / 80, idx as u16 % 80).unwrap();
            let colors = (shown.fgcolor(), shown.bgcolor());
            let (fg, bg) = (to_vt100(cell.fg), to_vt100(cell.bg));
            match cell.symbol() {
                "█" | "▟" | "▙" | "▜" | "▛" => {
                    assert_eq!((shown.contents().trim(), colors.1), ("", fg));
                }
                "▀" => assert_eq!((shown.contents(), colors), ("▄", (bg, fg))),
                "▄" => assert_eq!((shown.contents(), colors), ("▄", (fg, bg))),
                _ => continue,
            }
            replaced.push_str(cell.symbol());
        }
    }
    for block in ['█', '▟', '▜', '▀', '▄'] {
        assert!(replaced.contains(block), "no {block}");
    }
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

/// Whatever moved, in the end it has to look as if nothing ever did
#[test]
fn animations_end_where_they_should() {
    let _theme = use_theme();
    let sizes = [(100, 30), (80, 24), (50, 16), (35, 8)];
    for (size, can_erase) in sizes.into_iter().flat_map(|s| [(s, false), (s, true)]) {
        let mut terminal = Terminal::animated("hello world", size);
        if can_erase {
            terminal.screen.erase_blanks();
        }
        terminal.render();
        assert_eq!(
            terminal.finish_animations(),
            0,
            "the first frame is complete"
        );
        terminal.assert_is_up_to_date("start");

        terminal.type_str("hel");
        terminal.render();
        assert!(terminal.finish_animations() > 1);
        terminal.assert_is_up_to_date("typing");

        theme::set_as_preview_theme("Catppuccin Latte").unwrap();
        terminal.render();
        assert!(terminal.finish_animations() > 1);
        terminal.assert_is_up_to_date("other theme");
        theme::cancel_theme_preview();
        terminal.render();
        terminal.finish_animations();

        terminal.type_str("lo world");
        assert!(terminal.app.tracker.check_completion());
        terminal.render();
        terminal.app.record = Some(Record {
            wpm: 90,
            previous: Some(80),
        });
        terminal.render();
        assert!(terminal.finish_animations() > 1);
        terminal.assert_is_up_to_date("results");

        terminal.app.restart().unwrap();
        terminal.render();
        assert!(terminal.finish_animations() > 1);
        terminal.assert_is_up_to_date("new test");
    }
}

/// Keys do not wait for the animation, and the animation does not get in their way
#[test]
fn typing_during_an_animation() {
    let _theme = use_theme();
    let mut terminal = Terminal::animated("hello world", (80, 24));
    terminal.render();
    terminal.type_str("h");
    let start = Instant::now();
    terminal.render_at(start);
    assert!(terminal.renderer.time_to_next_frame(start).is_some());
    for letter in ["e", "l", "l"] {
        terminal.type_str(letter);
        terminal.render_at(start);
        assert_eq!(terminal.update, letter.as_bytes());
    }
    terminal.finish_animations();
    terminal.assert_is_up_to_date("after the animation");
}

/// An app that nobody uses must not do anything, no matter what is on the screen
#[test]
fn nothing_moves_without_a_reason() {
    let _theme = use_theme();
    let mut terminal = Terminal::animated("hello world", (80, 24));
    terminal.render();
    for text in ["h", "ello worl", "d"] {
        terminal.type_str(text);
        terminal.app.tracker.check_completion();
        terminal.render();
        terminal.finish_animations();
        assert_eq!(terminal.renderer.time_to_next_frame(Instant::now()), None);
        terminal.render();
        assert_eq!(terminal.update, b"");
    }
}

/// Fills a part of each row with something that is likely to be next to a run of blanks, or in it
fn scribble(buffer: &mut Buffer, rng: &mut StdRng) {
    let backgrounds = [Color::Reset, Color::Rgb(1, 2, 3), Color::Rgb(40, 50, 60)];
    let area = buffer.area;
    buffer.set_style(area, Style::new().bg(backgrounds[rng.random_range(0..3)]));
    for y in 0..area.height {
        for _ in 0..rng.random_range(0..5) {
            let x = rng.random_range(0..area.width);
            let symbol = ["a", "█", "▀", "日", "語言", "é", "x ", " ", " "][rng.random_range(0..9)];
            let count = [1, 2, 15, 16, 17, 200][rng.random_range(0..6)];
            let modifier = [
                Modifier::empty(),
                Modifier::empty(),
                Modifier::BOLD,
                Modifier::UNDERLINED,
                Modifier::REVERSED,
                Modifier::CROSSED_OUT | Modifier::ITALIC,
            ][rng.random_range(0..6)];
            let style = Style::new()
                .fg(Color::Rgb(200, rng.random_range(0..3), 0))
                .bg(backgrounds[rng.random_range(0..3)])
                .remove_modifier(Modifier::all())
                .add_modifier(modifier);
            buffer.set_string(x, y, symbol.repeat(count), style);
        }
    }
}

/// What can be seen in a cell. The color of nothing can not
fn look(cell: &vt100::Cell) -> impl PartialEq + std::fmt::Debug + use<> {
    let symbol = cell.contents().trim_end().to_string();
    let is_blank = symbol.is_empty() && !cell.underline() && !cell.inverse();
    let ink = (!is_blank).then(|| (cell.fgcolor(), cell.bold(), cell.italic()));
    let lines = (cell.underline(), cell.inverse());
    let is_wide = (cell.is_wide(), cell.is_wide_continuation());
    (symbol, cell.bgcolor(), lines, ink, is_wide)
}

/// Clearing cells is only a shorter way to write spaces, whatever was there before
#[test]
fn erased_cells_look_like_spaces() {
    let mut rng = StdRng::seed_from_u64(9);
    let (mut bytes, mut bytes_of_spaces) = (0, 0);
    for session in 0..150 {
        let mut size = (rng.random_range(1..90), rng.random_range(1..12));
        let mut screens = [false, true].map(|can_erase| {
            let mut screen = Screen::new(size.0, size.1);
            if can_erase {
                screen.erase_blanks();
            }
            if session % 3 == 0 {
                screen.close_gaps();
            }
            (screen, vt100::Parser::new(size.1, size.0, 0))
        });
        for step in 0..12 {
            if rng.random_range(0..6) == 0 {
                size = (rng.random_range(1..90), rng.random_range(1..12));
                for (screen, emulator) in &mut screens {
                    screen.resize(size.0, size.1);
                    emulator.screen_mut().set_size(size.1, size.0);
                }
            }
            let seed = rng.random();
            let is_new = rng.random_bool(0.7);
            let cursor = (rng.random_range(0..size.0), rng.random_range(0..size.1));
            let has_cursor = rng.random();
            let sent = screens.each_mut().map(|(screen, emulator)| {
                let before = screen.buffer().clone();
                screen.draw(|frame| {
                    let mut rng = StdRng::seed_from_u64(seed);
                    if is_new {
                        scribble(frame.buffer_mut(), &mut rng);
                    } else {
                        // the same with other backgrounds, as with a new theme
                        *frame.buffer_mut() = before;
                        for cell in &mut frame.buffer_mut().content {
                            if cell.bg != Color::Reset {
                                cell.bg = Color::Rgb(7, 8, 9);
                            }
                        }
                    }
                    if has_cursor {
                        frame.set_cursor_position(cursor);
                    }
                });
                let mut update = Vec::new();
                screen.flush(&mut update).unwrap();
                emulator.process(&update);
                update.len()
            });
            bytes_of_spaces += sent[0];
            bytes += sent[1];

            let [spaces, erased] = &screens;
            let (expected, actual) = (spaces.1.screen(), erased.1.screen());
            for y in 0..size.1 {
                for x in 0..size.0 {
                    let [expected, actual] =
                        [expected, actual].map(|s| look(s.cell(y, x).unwrap()));
                    let place = format!("session {session}, step {step}, {size:?}: {x}, {y}");
                    assert_eq!(actual, expected, "{place}");
                    let cell = &erased.0.buffer()[(x, y)];
                    let shown = erased.1.screen().cell(y, x).unwrap();
                    // the second half of a wide character looks like the first one
                    if cell.symbol() == " " && !shown.is_wide_continuation() {
                        assert_eq!(shown.bgcolor(), to_vt100(cell.bg), "{place}");
                    }
                }
            }
            assert_eq!(actual.hide_cursor(), expected.hide_cursor());
            if has_cursor {
                assert_eq!(actual.cursor_position(), expected.cursor_position());
            }
        }
    }
    assert!(bytes < bytes_of_spaces, "{bytes} of {bytes_of_spaces}");
}

/// Everything that is not known to be fine gets spaces
#[test]
fn only_some_terminals_can_erase() {
    for term in [
        "alacritty",
        "xterm-ghostty",
        "ghostty",
        "foot-extra",
        "st-256color",
    ] {
        assert!(can_erase(term), "{term}");
    }
    let others = [
        "",
        "dumb",
        "xterm",
        "xterm-256color",
        "xterm-kitty",
        "screen",
        "screen-256color",
        "screen.xterm-256color",
        "tmux-256color",
        "stterm",
    ];
    for term in others {
        assert!(!can_erase(term), "{term}");
    }
}

/// Every screen has to cope with every size
#[test]
fn everything_fits_on_every_screen() {
    use termitype::{
        actions::{Action, handle_action},
        menu::MenuContext,
        modal::ModalContext,
        stats::Stats,
        variants::ResultsVariant,
    };
    let _theme = use_theme();
    let screens: [&[Action]; 11] = [
        &[],
        &[Action::MenuOpen(MenuContext::Root)],
        &[Action::MenuOpen(MenuContext::Themes)],
        &[Action::MenuOpen(MenuContext::Cursor)],
        &[Action::MenuOpen(MenuContext::Ascii)],
        &[Action::MenuOpen(MenuContext::About)],
        &[Action::MenuOpen(MenuContext::Race)],
        &[],
        &[
            Action::CommandPaletteOpen,
            Action::MenuUpdateSearch("a search that is longer than the box is wide".repeat(2)),
        ],
        &[Action::ModalOpen(ModalContext::CustomTime)],
        &[Action::ModalOpen(ModalContext::ExitConfirmation)],
    ];
    let variants = [
        ResultsVariant::Graph,
        ResultsVariant::Neofetch,
        ResultsVariant::Minimal,
    ];
    for width in [1, 34, 35, 36, 45, 59, 60, 64, 79, 80, 100, 101, 250] {
        for height in [1, 7, 8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 30, 70] {
            for (idx, actions) in screens.into_iter().enumerate() {
                let words = "hello world";
                let mut terminal = Terminal::new(Some(words), Mode::with_words(2), (width, height));
                for action in actions {
                    handle_action(&mut terminal.app, action.clone()).unwrap();
                }
                terminal.app.stats = (idx + 1 == screens.len()).then(Stats::default);
                terminal.render();
            }
            for variant in variants {
                let mut terminal =
                    Terminal::new(Some("hello"), Mode::with_words(1), (width, height));
                terminal.app.config.change_results_variant(variant);
                terminal.type_str("hello");
                assert!(terminal.app.tracker.check_completion());
                terminal.render();
            }
        }
    }
}
