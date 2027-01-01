//! Checks what arrives at the terminal. The updates while typing are tiny, so the question is
//! whether they add up to the same picture as drawing everything from scratch.

use rand::{Rng, SeedableRng, rngs::StdRng};
use ratatui::{buffer::Cell, layout::Position, style::Color};
use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use termitype::{
    app::{App, Record},
    cli::Cli,
    config::{Config, Mode, Setting},
    menu::MenuContext,
    quotes::QuoteLength,
    theme,
    tui::{
        renderer::Renderer,
        screen::{Screen, is_like_window},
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
    is_terminal_app: bool,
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
            screen: Screen::with_colors(width, height, true),
            emulator: vt100::Parser::new(height, width, 0),
            update: Vec::new(),
            is_terminal_app: false,
        }
    }

    fn animated(words: &str, size: (u16, u16)) -> Self {
        let count = words.split_whitespace().count();
        Self {
            renderer: Renderer::new(true),
            ..Self::new(Some(words), Mode::with_words(count), size)
        }
    }

    fn become_terminal_app(&mut self) {
        self.is_terminal_app = true;
        self.screen.adapt_to_terminal_app();
    }

    fn render(&mut self) {
        self.render_at(Instant::now());
    }

    fn render_at(&mut self, now: Instant) {
        self.renderer
            .render_at(&mut self.screen, &mut self.app, now);
        self.update.clear();
        self.screen.flush(&mut self.update).unwrap();
        self.show(&self.update.clone());
    }

    fn show(&mut self, output: &[u8]) {
        if self.is_terminal_app {
            self.emulator.process(&without_colons(output));
        } else {
            self.emulator.process(output);
        }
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
        self.show(&echo);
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
        let mut expected = Screen::with_colors(area.width, area.height, true);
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
                let (expected_symbol, fg, bg) = if self.is_terminal_app {
                    in_terminal_app(cell)
                } else {
                    (cell.symbol(), to_vt100(cell.fg), to_vt100(cell.bg))
                };
                let symbol = match shown.contents() {
                    "" => " ",
                    symbol => symbol,
                };
                assert_eq!(symbol, expected_symbol, "{place}");
                assert_eq!(shown.bgcolor(), bg, "{place}");
                if symbol != " " {
                    use ratatui::style::Modifier;
                    assert_eq!(shown.fgcolor(), fg, "{place} {symbol}");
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

/// Blocks are drawn with the background there, as they have a gap above them. And the background of
/// the theme is that of the window
fn in_terminal_app(cell: &Cell) -> (&str, vt100::Color, vt100::Color) {
    let window = theme::current_theme().bg();
    let background = |color| {
        if is_like_window(color, window) {
            vt100::Color::Default
        } else {
            to_vt100(color)
        }
    };
    let fg = to_vt100(cell.fg);
    match cell.symbol() {
        "█" | "▟" | "▙" | "▜" | "▛" => (" ", fg, background(cell.fg)),
        symbol => (symbol, fg, background(cell.bg)),
    }
}

/// Terminal.app leaves out colons, so that `58:2::203:87:97` is a single number. If that is too large
/// it becomes 0, which resets all colors.
fn without_colons(output: &[u8]) -> Vec<u8> {
    let output = str::from_utf8(output).unwrap();
    let mut parts = output.split("\x1b[");
    let mut result = parts.next().unwrap().to_string();
    for part in parts {
        result.push_str("\x1b[");
        match part.split_once('m') {
            Some((colors, rest)) if colors.contains(':') => {
                let numbers = colors.split(';').map(|number| {
                    let digits = number.replace(':', "");
                    let is_too_large = digits.parse::<u64>().unwrap() > u64::from(u32::MAX);
                    if is_too_large { "0".into() } else { digits }
                });
                result.push_str(&numbers.collect::<Vec<_>>().join(";"));
                result.push('m');
                result.push_str(rest);
            }
            _ => result.push_str(part),
        }
    }
    result.into_bytes()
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
        if session % 3 == 0 {
            terminal.become_terminal_app();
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

#[test]
fn a_joined_emoji_leaves_no_old_letters_after_scrolling() {
    let _theme = use_theme();
    let start = "中国 你好世界 漢字 日本語 한글 ca xy 👋🏻 ✨ café ";
    let text = format!("{start}abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ 1234567");
    let mut terminal = Terminal::new(Some(&text), Mode::with_words(12), (35, 8));
    // vt100 draws the skin tone in its own cells. Also model a terminal like
    // tmux where it modifies the previous emoji without touching those cells.
    let mut joined = vt100::Parser::new(8, 35, 0);
    for part in std::iter::once("").chain(start.split_inclusive(' ')) {
        terminal.type_str(part);
        terminal.render();
        let update = str::from_utf8(&terminal.update).unwrap();
        joined.process(update.replace('🏻', "").as_bytes());
    }
    terminal.assert_is_up_to_date("separate skin tone");
    let contents = joined.screen().contents();
    assert!(contents.contains("ca xy 👋   ✨ café"), "{contents}");
}

#[test]
fn visible_custom_text_is_the_entire_test() {
    let _theme = use_theme();
    let source = "cafe\u{301} \u{200b} test café";
    let mut terminal = Terminal::new(Some(source), Mode::Words(3), (80, 24));
    terminal.render();
    assert!(find(&terminal, "café test café").is_some());
    for c in "café test cafe\u{301}".chars() {
        terminal.press(c);
        terminal.assert_is_up_to_date("accented input");
    }
    assert!(terminal.app.tracker.check_completion());
    assert_eq!(terminal.app.tracker.accuracy(), 1.0);
}

#[test]
fn the_standing_includes_racers_who_do_not_fit() {
    use termitype::race::{Goal, History, Opponent, Race};
    let _theme = use_theme();
    let contenders = Opponent::Colony.contenders(&History::default());
    let mut race = Race::new(
        &contenders,
        true,
        Goal::Letters(11),
        1.0,
        &mut StdRng::seed_from_u64(1),
    );
    race.summary = (0, 4);
    let mut terminal = Terminal::new(Some("hello world"), Mode::Words(2), (80, 15));
    terminal.app.config.change_opponent(Opponent::Colony);
    terminal.screen.resize(80, 13);
    terminal.emulator.screen_mut().set_size(13, 80);
    terminal.render();
    let before = terminal.screen.cursor();
    terminal.app.race = Some(race);
    terminal.render();
    assert_eq!(terminal.screen.cursor(), before);
    assert!(find(&terminal, "you").is_some());
    terminal.type_str("h");
    for h in [12, 13, 14, 15, 24, 8] {
        terminal.screen.resize(80, h);
        terminal.emulator.screen_mut().set_size(h, 80);
        terminal.render();
        assert!(find(&terminal, "4th").is_some());
        assert_eq!(find(&terminal, "4th of 4").is_some(), h != 24, "{h}");
        terminal.assert_is_up_to_date("race after resize");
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
        let opponent = [Opponent::Colony, Opponent::Best, Opponent::Rival][session % 3];
        let goal = Goal::Letters(terminal.app.tracker.length());
        let contenders = opponent.contenders(&history);
        let race = Race::new(&contenders, opponent.has_track(), goal, 1.0, &mut rng);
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

/// The box around the settings is still there behind a menu, but it must not look like a dark one
#[test]
fn a_box_that_is_almost_gone_has_the_color_of_the_window() {
    let window = Color::Rgb(50, 52, 55);
    assert!(is_like_window(window, window));
    assert!(is_like_window(Color::Rgb(53, 55, 57), window));
    assert!(!is_like_window(Color::Rgb(65, 67, 69), window));
    assert!(!is_like_window(Color::Reset, window));
    assert!(!is_like_window(Color::Black, window));
}

/// What had the color of the window can have the color of a box in the next theme, and vice versa
#[test]
fn the_window_and_a_box_can_trade_colors() {
    let colors = [Color::Rgb(10, 20, 30), Color::Rgb(40, 50, 60)];
    let mut screen = Screen::with_colors(2, 1, true);
    screen.adapt_to_terminal_app();
    let mut emulator = vt100::Parser::new(1, 2, 0);
    for window in [0, 1, 0] {
        screen.set_terminal_colors(Color::Reset, colors[window]);
        screen.draw(|frame| {
            for (x, color) in colors.into_iter().enumerate() {
                frame.buffer_mut()[(x as u16, 0)].set_bg(color);
            }
        });
        let mut update = Vec::new();
        screen.flush(&mut update).unwrap();
        emulator.process(&update);
        for (x, color) in colors.into_iter().enumerate() {
            let expected = if x == window {
                vt100::Color::Default
            } else {
                to_vt100(color)
            };
            let shown = emulator.screen().cell(0, x as u16).unwrap().bgcolor();
            assert_eq!(shown, expected, "cell {x}, window {window}");
        }
    }
}

#[test]
fn a_typo_changes_no_other_colors() {
    let _theme = use_theme();
    let words = "no state than order great number many tell";
    let mut terminal = Terminal::new(Some(words), Mode::with_words(8), (80, 24));
    terminal.become_terminal_app();
    terminal.render();
    let typed = "no state than order great numxxx many te";
    for (at, letter) in typed.chars().enumerate() {
        terminal.press(letter);
        terminal.assert_is_up_to_date(&format!("letter {at}"));
    }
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
fn a_resize_discards_the_echo_prepared_for_the_old_cursor() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(Some("hello world"), Mode::with_time(30), (80, 24));
    terminal.render();
    let (renderer, screen) = (&terminal.renderer, &mut terminal.screen);
    renderer.prepare_echo(screen, &terminal.app);
    screen.resize(22, 5);
    let mut output = Vec::new();
    assert!(!screen.echo(b"h", &mut output).unwrap());
    assert!(output.is_empty());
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
    terminal.become_terminal_app();
    let mut replaced = String::new();
    // the large digits are on the second one
    for typed in ["", "a"] {
        terminal.type_str(typed);
        terminal.app.tracker.check_completion();
        terminal.render();
        terminal.assert_is_up_to_date(typed);
        for cell in &terminal.screen.buffer().content {
            replaced.push_str(cell.symbol());
        }
    }
    for block in ['█', '▟', '▜'] {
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
    for (idx, size) in [(100, 30), (80, 24), (50, 16), (35, 8), (100, 30), (80, 24)]
        .into_iter()
        .enumerate()
    {
        let mut terminal = Terminal::animated("hello world", size);
        if idx >= 4 {
            terminal.become_terminal_app();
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

/// Whoever holds a key in the list wants to see each of the themes
#[test]
fn themes_do_not_mix_while_a_key_is_held() {
    let _theme = use_theme();
    let mut terminal = Terminal::animated("hello world", (80, 24));
    terminal.render();
    let themes = ["Rose Pine", "Catppuccin Latte", "Dracula", "Monkeytype"];
    let mut now = Instant::now();
    for (idx, name) in themes.into_iter().enumerate() {
        theme::set_as_preview_theme(name).unwrap();
        terminal.render_at(now);
        let shown = terminal.screen.buffer()[(0, 0)].bg;
        // only the first one fades in
        assert_eq!(shown == theme::current_theme().bg(), idx > 0, "{name}");
        now += Duration::from_millis(15);
    }

    // and the next one does so again after a while
    now += Duration::from_secs(1);
    theme::set_as_preview_theme("Rose Pine").unwrap();
    terminal.render_at(now);
    assert_ne!(
        terminal.screen.buffer()[(0, 0)].bg,
        theme::current_theme().bg()
    );
    assert!(terminal.finish_animations() > 1);
    terminal.assert_is_up_to_date("the last one");
    theme::cancel_theme_preview();
}

#[test]
fn animations_can_be_turned_on_later() {
    let _theme = use_theme();
    let mut terminal = Terminal::animated("hello world", (80, 24));
    for is_animated in [false, true] {
        terminal.app.config.toggle(&Setting::Animations).unwrap();
        terminal.render();
        terminal.finish_animations();
        terminal.app.restart().unwrap();
        terminal.render();
        assert_eq!(terminal.finish_animations() > 1, is_animated);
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

/// Somebody who types a lot, gets faster, misses `g`, is slow on `x`, and gets tired
fn sample_stats() -> termitype::stats::Stats {
    use termitype::{
        config::ModeKind,
        mistakes::Mistakes,
        replay::Recording,
        stats::{Stats, Test},
    };
    const TODAY: i64 = 2_461_403;
    const TESTS: usize = 650;
    const RECORDINGS: usize = 90;
    let words = [
        "the", "people", "great", "because", "light", "begin", "always", "number", "very", "being",
        "maybe", "through", "young", "body", "large", "play", "question", "just", "next", "from",
        "school", "think", "example", "of", "and", "would",
    ];
    let mut rng = StdRng::seed_from_u64(7);
    let mut tests = Vec::new();
    let mut recordings = Vec::new();
    // a few of them after each other, but not on every day
    let (mut day, mut hour, mut place, mut left) = (0, 0, 0, 0);
    for idx in 0..TESTS {
        if left == 0 || idx + 1 == TESTS {
            let days_ago = (TESTS - 1 - idx) as i64 * 540 / TESTS as i64;
            day = TODAY - days_ago;
            hour = [9, 12, 13, 18, 20, 21, 21, 22, 22, 23][rng.random_range(0..10)];
            (place, left) = (0, rng.random_range(1..8));
        }
        let second = hour * 3600 + place * 120;
        let cold = if place == 0 { -6.0 } else { 0.0 };
        (place, left) = (place + 1, left - 1);
        let length = [
            (ModeKind::Time, 15),
            (ModeKind::Time, 30),
            (ModeKind::Time, 30),
            (ModeKind::Time, 60),
            (ModeKind::Words, 25),
            (ModeKind::Words, 50),
        ][rng.random_range(0..6)];
        let shorter = if length.1 < 30 { 6.0 } else { 0.0 };
        let evening = if hour > 20 { 4.0 } else { 0.0 };
        let wpm = 62.0
            + 26.0 * (idx as f64 / TESTS as f64).sqrt()
            + shorter
            + evening
            + cold
            + rng.random_range(-11.0..11.0);
        tests.push(Test {
            length,
            language: usize::from(idx % 9 == 0),
            wpm,
            accuracy: rng.random_range(91.0..100.0),
            consistency: rng.random_range(65.0..88.0),
            day,
            second,
        });
        if idx < TESTS - RECORDINGS {
            continue;
        }

        let text: Vec<&str> = (0..50)
            .map(|_| words[rng.random_range(0..words.len())])
            .collect();
        let text = text.join(" ");
        let mut recording = Recording::default();
        let mut mistakes = Mistakes::default();
        let mut at = 0.0;
        let mut before = ' ';
        for (position, letter) in text.chars().enumerate() {
            let usual = match (before, letter) {
                (_, ' ') | (' ', _) => 160.0,
                (_, 'x' | 'q') => 235.0,
                (_, 'b' | 'y' | 'z') => 175.0,
                ('t', 'h') | ('h', 'e') => 85.0,
                _ if "yuiophjklnm".contains(letter) => 122.0,
                _ => 134.0,
            };
            let tired = 1.0 + 0.12 * position as f64 / text.len() as f64;
            at += usual * tired * rng.random_range(0.7..1.3);
            let (rate, typed) = match letter {
                'g' => (0.09, 'h'),
                'b' => (0.06, 'v'),
                'y' => (0.05, 't'),
                'r' | 'i' => (0.03, 'e'),
                ' ' => (0.0, ' '),
                _ => (0.008, 's'),
            };
            if rng.random_bool(rate) {
                mistakes.add(Duration::from_millis(at as u64), position, typed);
                recording
                    .replay
                    .record(Duration::from_millis(at as u64), position + 1);
                at += 170.0;
                recording
                    .replay
                    .record(Duration::from_millis(at as u64), position);
                at += 150.0;
            }
            mistakes.add_right_key();
            recording
                .replay
                .record(Duration::from_millis(at as u64), position + 1);
            before = letter;
        }
        recording.mistakes = mistakes;
        recording.text = Some(text);
        recordings.push((idx, recording));
    }
    let languages = vec!["english".to_string(), "spanish".to_string()];
    Stats::new(tests, languages, recordings, TODAY)
}

/// Each page has its own keys, and what they do can be seen at the top
#[test]
fn the_stats_have_pages_and_filters() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use termitype::{
        actions::handle_action,
        input::{Input, InputContext},
    };
    let _theme = use_theme();
    for size in [(80, 24), (125, 42)] {
        let mut terminal = Terminal::new(Some("hello"), Mode::with_words(1), size);
        terminal.app.stats = Some(sample_stats());
        let mut input = Input::new();
        let mut press = |terminal: &mut Terminal, code, modifiers| {
            let event = KeyEvent::new(code, modifiers);
            let result = input.handle(event, InputContext::Stats);
            handle_action(&mut terminal.app, result.action).unwrap();
            terminal.render();
            terminal.assert_is_up_to_date("stats");
        };
        terminal.render();
        let none = KeyModifiers::NONE;
        for texts in [
            ["accuracy", "faster than a year ago", "wed"],
            ["cost you", "what to work on", "slowest pairs"],
            ["the most time", "your words", "key next to it"],
            ["Your first test is", "minutes each week", "evening"],
        ] {
            for text in texts {
                assert!(find(&terminal, text).is_some(), "{text} {size:?}");
            }
            press(&mut terminal, KeyCode::Right, none);
        }
        press(&mut terminal, KeyCode::Char('b'), none);
        for text in ["badge case", "Bolt", "Anchor", "Rocket", "Eclipse"] {
            assert!(find(&terminal, text).is_some(), "{text} {size:?}");
        }
        press(&mut terminal, KeyCode::Esc, none);
        // back at the first one
        for (key, before, after) in [
            ('r', "all time", "last 3 months"),
            ('m', "all tests", "15 sec"),
            ('l', "all tests", "english"),
        ] {
            assert!(find(&terminal, before).is_some(), "{before} {size:?}");
            press(&mut terminal, KeyCode::Char(key), none);
            assert!(find(&terminal, after).is_some(), "{after} {size:?}");
            let upper = KeyCode::Char(key.to_ascii_uppercase());
            press(&mut terminal, upper, KeyModifiers::SHIFT);
            assert!(find(&terminal, before).is_some(), "{before} {size:?}");
        }

        let stats = |terminal: &Terminal| terminal.app.stats.clone().unwrap();
        press(&mut terminal, KeyCode::Right, none);
        press(&mut terminal, KeyCode::Down, none);
        assert_eq!(stats(&terminal).picked_key, 1);
        press(&mut terminal, KeyCode::Up, none);
        assert_eq!(stats(&terminal).picked_key, 0);
        let order = stats(&terminal).order;
        press(&mut terminal, KeyCode::Char('s'), none);
        assert_ne!(stats(&terminal).order, order);
        // The case is a round trip. Report bindings can't change anything underneath it.
        press(&mut terminal, KeyCode::Char('r'), none);
        press(&mut terminal, KeyCode::Down, none);
        let before = rows(&terminal);
        press(&mut terminal, KeyCode::Char('b'), none);
        for key in ['s', 'r', 'm', 'l'] {
            press(&mut terminal, KeyCode::Char(key), none);
        }
        press(&mut terminal, KeyCode::Right, none);
        press(&mut terminal, KeyCode::Down, none);
        press(&mut terminal, KeyCode::Esc, none);
        assert_eq!(rows(&terminal), before);
        // the same key opens and closes them
        press(&mut terminal, KeyCode::Char('s'), KeyModifiers::CONTROL);
        assert!(terminal.app.stats.is_none());
    }
}

/// Switching to another kind of test must not move anything in the bar with the settings
#[test]
fn settings_of_the_test_stay_where_they_are() {
    let _theme = use_theme();
    let accent = theme::current_theme().main();
    for width in 35..140 {
        let mut places = Vec::new();
        for mode in [
            Mode::with_time(30),
            Mode::with_time(120),
            Mode::with_time(300),
            Mode::with_words(50),
            Mode::with_words(100),
            Mode::with_words(5000),
            Mode::Quote(QuoteLength::Medium),
        ] {
            let mut terminal = Terminal::new(None, mode, (width, 34));
            for setting in [Setting::Punctuation, Setting::Numbers, Setting::Symbols] {
                terminal.app.config.toggle(&setting).unwrap();
            }
            terminal.render();
            let buffer = terminal.screen.buffer();
            let row_of = |y: u16| (0..width).map(move |x| &buffer[(x, y)]);
            let text_of = |y: u16| row_of(y).map(|cell| cell.symbol()).collect::<String>();
            let row = (0..34)
                .find(|y| text_of(*y).contains("time  words"))
                .unwrap();
            let text = text_of(row);
            let find = |part: &str| text.find(part).map(|at| text[..at].chars().count());
            let lines: Vec<usize> = row_of(row)
                .enumerate()
                .filter(|(_, cell)| cell.symbol() == "│")
                .map(|(x, _)| x)
                .collect();
            let area = termitype::tui::layout::create_main_layout(terminal.screen.area(), 3, false)
                .mode_bar
                .unwrap();
            let mut start = usize::from(area.x);
            for end in lines.iter().copied().chain([usize::from(area.right())]) {
                let group: String = text.chars().skip(start).take(end - start).collect();
                let left = group.len() - group.trim_start().len();
                let right = group.len() - group.trim_end().len();
                assert!(
                    left > 0 && right > 0 && left.abs_diff(right) <= 1,
                    "{width} columns: |{group}|"
                );
                start = end + 1;
            }
            let selected: String = row_of(row)
                .skip(lines.last().unwrap() + 1)
                .filter(|cell| cell.fg == accent)
                .map(|cell| cell.symbol())
                .collect();
            assert_eq!(selected, mode.value_name(), "{width} columns: {text}");
            places.push((find("punctuation"), find("symbols"), find("time"), lines));
            if width >= 80 {
                for label in ["punct", "numbers", "symbols"] {
                    let x = find(label).unwrap_or_else(|| panic!("{width} columns: {text}"));
                    assert_eq!(
                        buffer[(x as u16, row)].fg == accent,
                        !matches!(mode, Mode::Quote(_)),
                        "{width} columns: {text}"
                    );
                }
            }
            // they are off for a quote, whatever they are set to
            if let Some(x) = find("punctuation") {
                let is_used = buffer[(x as u16, row)].fg == accent;
                assert_eq!(is_used, !matches!(mode, Mode::Quote(_)), "{mode:?}");
            }
        }
        assert!(
            places.iter().all(|it| *it == places[0]),
            "{width}: {places:?}"
        );
        assert_eq!(places[0].0.is_some(), width >= 86, "{width}");
    }
}

/// Where a quote is from is not a part of what there is to type
#[test]
fn source_of_a_quote_looks_different_from_the_text() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(None, Mode::Quote(QuoteLength::Short), (100, 34));
    terminal.render();
    let source = terminal.app.quote_source().unwrap();
    let buffer = terminal.screen.buffer();
    let text_of = |y: u16| {
        (0..100)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
    };
    let row = (0..34).find(|y| text_of(*y).contains(source)).unwrap();
    let text = text_of(row);
    assert_eq!(text.trim(), format!("from {source}"));
    let x = (text.len() - text.trim_start().len()) as u16;
    // the first letter is under the cursor
    let to_type = buffer[(x + 1, row + 2)].fg;
    assert_eq!(to_type, theme::current_theme().sub());
    assert!((x..x + 5).all(|x| buffer[(x, row)].fg != to_type));
}

#[test]
fn narrow_quote_sources_leave_the_author_whole_or_out() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(None, Mode::Quote(QuoteLength::Medium), (40, 24));
    for (source, expected) in [
        ("Emma, Jane Austen", "from Emma, Jane Austen"),
        (
            "Pride and Prejudice, Jane Austen",
            "from Pride and Prejudice",
        ),
        (
            "Alice's Adventures in Wonderland, Lewis Carroll",
            "from Alice's Adventures in Wonderla…",
        ),
    ] {
        terminal.app.lexicon.source = Some(source);
        terminal.render();
        let (_, y) = find(&terminal, "from ").unwrap();
        assert_eq!(rows(&terminal)[y].trim(), expected);
    }
}

/// The test is the best place to see what a theme looks like, so it must not fade behind the palette
#[test]
fn themes_show_themselves_behind_the_palette() {
    use termitype::actions::{Action, handle_action};
    let _theme = use_theme();
    let mut terminal = Terminal::new(Some("hello"), Mode::with_words(1), (100, 40));
    let shortcut = |terminal: &mut Terminal| {
        terminal.render();
        color_of(terminal, "ctrl+p commands")
    };
    let normal = shortcut(&mut terminal);
    handle_action(&mut terminal.app, Action::CommandPaletteOpen).unwrap();
    assert_ne!(shortcut(&mut terminal), normal);

    for chr in "theme tokyonight".chars() {
        handle_action(&mut terminal.app, Action::PaletteInput(chr)).unwrap();
    }
    assert!(theme::is_using_preview_theme());
    assert_eq!(shortcut(&mut terminal), normal);
    // something that is no theme
    handle_action(&mut terminal.app, Action::PaletteClear).unwrap();
    assert!(!theme::is_using_preview_theme());
    assert_ne!(shortcut(&mut terminal), normal);
}

#[test]
fn tiny_splits_show_the_size_needed_in_columns_then_rows() {
    let _theme = use_theme();
    for (w, h, expected) in [
        (1, 1, "!"),
        (4, 1, "35×8"),
        (10, 1, "35×8 min"),
        (80, 1, "resize to 35×8"),
        (34, 9, "resize to 35×8"),
        (62, 7, "resize to 35×8"),
    ] {
        let mut terminal = Terminal::new(None, Mode::Time(30), (w, h));
        terminal.render();
        assert!(find(&terminal, expected).is_some(), "{w}×{h}");
        assert_eq!(terminal.screen.cursor(), None);
        if h > 1 {
            assert!(find(&terminal, &format!("now {w}×{h}")).is_some());
        }
    }
}

#[test]
fn overlays_leave_whole_headers_and_no_slivers_in_narrow_margins() {
    use termitype::actions::{Action, handle_action};
    let _theme = use_theme();
    for (w, h) in [(35, 8), (61, 9), (62, 13), (80, 17), (80, 24)] {
        for action in [
            Action::CommandPaletteOpen,
            Action::MenuOpen(MenuContext::Root),
        ] {
            let mut terminal = Terminal::new(None, Mode::Time(15), (w, h));
            terminal.render();
            let before = rows(&terminal);
            let index = |label| find(&terminal, label).unwrap().1;
            let (title, footer) = (index("termitype"), index("tab next"));
            handle_action(&mut terminal.app, action).unwrap();
            terminal.render();
            let after = rows(&terminal);
            assert_eq!(before[title], after[title]);
            if h >= 9 {
                assert_eq!(before[footer], after[footer]);
            }
            if (61..=62).contains(&w) && terminal.app.menu.is_open() {
                let left = usize::from((w - 54) / 2);
                for row in &after[title + 1..footer] {
                    assert!(row.chars().take(left).all(|c| c == ' '), "{w}×{h} {row}");
                    assert!(
                        row.chars().skip(left + 54).all(|c| c == ' '),
                        "{w}×{h} {row}"
                    );
                }
            }
        }
    }
}

#[test]
fn short_splits_still_show_which_test_the_arrows_selected() {
    use termitype::actions::{Action, handle_action};
    let _theme = use_theme();
    for size in [(35, 8), (62, 9), (160, 10)] {
        let mut test = Terminal::new(None, Mode::Time(60), size);
        test.render();
        let cursor = test.screen.cursor().unwrap();
        assert!(find(&test, "time 60").is_some());
        handle_action(&mut test.app, Action::CycleNextLength).unwrap();
        test.render();
        assert!(find(&test, "time 120").is_some());
        test.app
            .config
            .change_mode(Mode::Quote(QuoteLength::Medium))
            .unwrap();
        test.app.restart().unwrap();
        test.app.lexicon.source = Some("Pride and Prejudice, Jane Austen");
        test.render();
        let row = find(&test, "from ").unwrap().1;
        assert_eq!(find(&test, "quote medium").unwrap().1, row);
        assert_eq!(test.screen.cursor(), Some(cursor));
        test.type_str("a");
        test.render();
        assert!(find(&test, "quote medium").is_none());
        test.assert_is_up_to_date("first key replaces the compact selection");
    }
}

/// Every screen has to cope with every size
#[test]
fn everything_fits_on_every_screen() {
    use termitype::{
        actions::{Action, handle_action},
        menu::{MenuContext, MenuMotion},
        modal::ModalContext,
        stats::{FilterPart, Page, Stats},
        variants::ResultsVariant,
    };
    let _theme = use_theme();
    let screens: [&[Action]; 18] = [
        &[],
        &[Action::MenuOpen(MenuContext::Root)],
        &[Action::MenuOpen(MenuContext::Themes)],
        &[Action::MenuOpen(MenuContext::Cursor)],
        &[Action::MenuOpen(MenuContext::Ascii)],
        &[Action::MenuOpen(MenuContext::About)],
        &[Action::MenuOpen(MenuContext::Race)],
        &[],
        &[Action::CommandPaletteOpen],
        &[Action::CommandPaletteOpen, Action::PaletteInput('d')],
        // a group, and a value to enter
        &[
            Action::CommandPaletteOpen,
            Action::PaletteInput('t'),
            Action::PaletteInput('i'),
            Action::PaletteInput('m'),
            Action::PaletteSelect,
        ],
        &[
            Action::CommandPaletteOpen,
            Action::PaletteInput('t'),
            Action::PaletteInput('i'),
            Action::PaletteInput('m'),
            Action::PaletteSelect,
            Action::PaletteNav(MenuMotion::End),
            Action::PaletteSelect,
            Action::PaletteInput('0'),
        ],
        &[Action::MenuOpen(MenuContext::Results)],
        &[Action::ModalOpen(ModalContext::Reset)],
        &[
            Action::ModalOpen(ModalContext::OwnWords),
            Action::ModalInput('漢'),
            Action::ModalInput('é'),
        ],
        &[Action::ModalOpen(ModalContext::CustomTime)],
        &[Action::ModalOpen(ModalContext::BannerName)],
        &[Action::ModalOpen(ModalContext::ExitConfirmation)],
    ];
    let stats = sample_stats();
    let mut filtered = stats.clone();
    filtered.change_filter(FilterPart::Language, false);
    filtered.change_filter(FilterPart::Length, false);
    filtered.change_filter(FilterPart::Range, false);
    for width in [1, 34, 35, 36, 45, 59, 60, 64, 79, 80, 100, 101, 250] {
        for height in [1, 7, 8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 30, 70] {
            for (idx, actions) in screens.into_iter().enumerate() {
                let words = "hello world";
                let mut terminal = Terminal::new(Some(words), Mode::with_words(2), (width, height));
                for action in actions {
                    handle_action(&mut terminal.app, action.clone()).unwrap();
                }
                // longer than the box is wide
                if actions == [Action::CommandPaletteOpen] {
                    for chr in "日本".repeat(20).chars() {
                        handle_action(&mut terminal.app, Action::PaletteInput(chr)).unwrap();
                    }
                }
                terminal.app.stats = (idx + 1 == screens.len()).then(Stats::default);
                terminal.render();
            }
            for stats in [Stats::default(), stats.clone(), filtered.clone()] {
                let mut terminal =
                    Terminal::new(Some("hello"), Mode::with_words(1), (width, height));
                terminal.app.stats = Some(stats);
                for _ in Page::ALL {
                    handle_action(&mut terminal.app, Action::StatsPage(true)).unwrap();
                    terminal.render();
                }
            }
            for &variant in ResultsVariant::ALL {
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

/// The rows of the screen as text
fn rows(terminal: &Terminal) -> Vec<String> {
    let screen = terminal.emulator.screen();
    let (_, width) = screen.size();
    screen.rows(0, width).collect()
}

fn find(terminal: &Terminal, text: &str) -> Option<(usize, usize)> {
    let rows = rows(terminal).into_iter().enumerate();
    rows.filter_map(|(y, row)| {
        let start = row.find(text)?;
        Some((row[..start].chars().count(), y))
    })
    .next()
}

fn show_results(words: &str, size: (u16, u16), prepare: impl Fn(&mut App)) -> Terminal {
    let count = words.split_whitespace().count();
    let mut terminal = Terminal::new(Some(words), Mode::with_words(count), size);
    prepare(&mut terminal.app);
    terminal.type_str(words);
    assert!(terminal.app.tracker.check_completion());
    terminal.render();
    terminal
}

#[test]
fn the_text_starts_at_the_same_place_in_every_test() {
    let _theme = use_theme();
    for size in [(80, 24), (100, 30), (60, 16), (120, 50)] {
        let long = "first ".repeat(100);
        for words in ["first", "first second", long.trim()] {
            let mut terminal =
                Terminal::new(Some(words), Mode::with_words(words.len() / 6 + 1), size);
            terminal.render();
            let place = find(&terminal, "first");
            let mut other = Terminal::new(Some(long.trim()), Mode::with_words(100), size);
            other.render();
            assert_eq!(place, find(&other, "first"), "{size:?}");
        }
    }
}

#[test]
fn compact_screens_keep_the_header_on_idle_and_results() {
    use termitype::variants::ResultsVariant;
    let _theme = use_theme();
    for size in [
        (35, 8),
        (36, 11),
        (62, 13),
        (36, 14),
        (36, 15),
        (36, 16),
        (50, 17),
        (80, 19),
    ] {
        let mut test = Terminal::new(None, Mode::with_time(15), size);
        test.render();
        let header = |terminal: &Terminal| {
            let name = find(terminal, "termitype").unwrap();
            assert_eq!(name.1, find(terminal, "best ").unwrap().1);
            name
        };
        let before = header(&test);
        let cursor = test.screen.cursor().unwrap();
        assert_eq!(usize::from(cursor.x), before.0);
        assert!(find(&test, "tab next").is_some());
        if size.1 >= 11 {
            let controls = find(&test, "time  words  quote").unwrap().1;
            let language = find(&test, "english").unwrap().1;
            assert!(before.1 + 1 < controls && controls + 1 < language);
            assert_eq!(usize::from(cursor.y), language + 2);
            assert_eq!(cursor.y + 1, ((size.1 - 1) / 2).max(7));
        }
        test.type_str("a");
        test.render();
        assert_eq!(test.screen.cursor().unwrap().y, cursor.y);
        assert!(find(&test, "termitype").is_none());
        for &variant in ResultsVariant::ALL {
            let results = show_results("hello", size, |app| {
                app.config.change_results_variant(variant);
            });
            assert_eq!(header(&results), before, "{variant:?} {size:?}");
        }
    }
}

#[test]
fn the_middle_typing_line_stays_at_the_center_when_resizing() {
    let _theme = use_theme();
    let words = "first ".repeat(100);
    let mut terminal = Terminal::new(Some(words.trim()), Mode::Words(100), (80, 24));
    for (width, height) in [
        (80, 24),
        (81, 25),
        (96, 30),
        (97, 31),
        (97, 33),
        (120, 60),
        (35, 90),
        (320, 17),
        (510, 140),
    ] {
        terminal.screen.resize(width, height);
        terminal.emulator.screen_mut().set_size(height, width);
        terminal.render();
        let (x, y) = find(&terminal, "first").unwrap();
        assert_eq!(y + 1, usize::from((height - 1) / 2));
        for label in ["termitype", "tab redo"] {
            assert_eq!(find(&terminal, label).unwrap().0, x);
        }
        terminal.type_str("f");
        terminal.render();
        assert_eq!(find(&terminal, "first"), Some((x, y)));
        terminal
            .app
            .tracker
            .reset(words.trim().into(), Mode::Words(100));
    }
}

#[test]
fn short_tests_reserve_only_the_lines_they_need_and_stay_put() {
    let _theme = use_theme();
    for (w, h, y) in [(80, 24, 10), (121, 41, 19)] {
        let mut terminal = Terminal::new(Some("first second"), Mode::Words(2), (w, h));
        terminal.app.config.change_visible_lines_count(10);
        terminal.render();
        let first = find(&terminal, "first").unwrap();
        assert_eq!(first.1, y);
        for input in ["f", "irst", "x", " s"] {
            terminal.type_str(input);
            terminal.render();
            assert_eq!(find(&terminal, "first"), Some(first));
            terminal.assert_is_up_to_date("short test");
        }
    }
}

#[test]
fn the_cursor_stays_visible_when_fewer_lines_fit_than_requested() {
    let _theme = use_theme();
    let words = "日本語 english ".repeat(50);
    let mut terminal = Terminal::new(Some(words.trim()), Mode::Words(100), (35, 8));
    terminal.app.config.change_visible_lines_count(10);
    for _ in 0..25 {
        terminal.type_str("日本語 english ");
        terminal.render();
        let cursor = terminal
            .screen
            .cursor()
            .expect("cursor scrolled off the screen");
        assert!(terminal.screen.area().contains(cursor));
        assert_eq!(terminal.screen.buffer()[cursor].symbol(), "日");
    }
}

#[test]
fn the_slash_and_speed_stay_where_they_are() {
    let _theme = use_theme();
    let words = "a ".repeat(120);
    let mut terminal = Terminal::new(Some(words.trim()), Mode::with_words(120), (80, 24));
    let mut columns = Vec::new();
    for _ in 0..115 {
        terminal.type_str("a ");
        terminal.render();
        let row = rows(&terminal)
            .into_iter()
            .find(|row| row.contains("/120"))
            .unwrap();
        let after = row.find("/120").unwrap() + 4;
        let speed = row[after..].find(|chr: char| chr.is_ascii_digit()).unwrap();
        columns.push((after, after + speed));
    }
    columns.dedup();
    assert_eq!(columns.len(), 1, "{columns:?}");
}

/// Only the picture changes if there is another one, and only the view if that changes
#[test]
fn nothing_jumps_on_the_results() {
    use termitype::variants::ResultsVariant::{self, Neofetch};
    let _theme = use_theme();
    for size in [(80, 24), (94, 30), (150, 50)] {
        let labels = ["termitype", "OS:", "WPM:", "↑↓ art", "tab next", "esc menu"];
        let mut places = termitype::ascii::list_ascii().into_iter().map(|art| {
            let terminal = show_results("hello world", size, |app| {
                app.config.change_results_variant(Neofetch);
                app.config.change_ascii_art(art.clone());
            });
            labels.map(|label| find(&terminal, label).unwrap_or_else(|| panic!("{art}: {label}")))
        });
        let first = places.next().unwrap();
        assert!(places.all(|place| place == first), "{size:?}");

        for &variant in ResultsVariant::ALL {
            let terminal = show_results("hello world", size, |app| {
                app.config.change_results_variant(variant);
            });
            for (label, place) in labels.iter().zip(first).skip(4) {
                assert_eq!(find(&terminal, label), Some(place), "{variant:?} {size:?}");
            }
        }
    }
}

fn with_badges(size: (u16, u16)) -> Terminal {
    use termitype::{
        badges::{Badge, Entry, Evidence, RULE_VERSION, Trial},
        variants::ResultsVariant,
    };
    let mut t = Terminal::new(None, Mode::Time(60), size);
    t.app.config.change_results_variant(ResultsVariant::Banner);
    t.app.config.set_banner_name("名字".repeat(6));
    t.app.config.set_pins("120x120,1k,eclipse".parse().unwrap());
    for badge in Badge::all() {
        let (strokes, trial) = match badge {
            Badge::Pulse => (
                302,
                Some(Trial::Pulse {
                    checkpoints: [102, 202],
                }),
            ),
            Badge::Seal => (
                261,
                Some(Trial::Seal {
                    elapsed: Duration::from_secs(30),
                    chars: 261,
                    deletions: 0,
                }),
            ),
            Badge::Quill => (
                364,
                Some(Trial::Quill {
                    elapsed: Duration::from_secs(48),
                    chars: 364,
                    unclean: 0,
                    language: "french".into(),
                }),
            ),
            Badge::Prompt => (
                300,
                Some(Trial::Prompt {
                    elapsed: Duration::from_millis(43_200),
                    unclean: 0,
                }),
            ),
            _ => (badge.strokes().unwrap() + 10, None),
        };
        let evidence = Evidence {
            strokes,
            correct: strokes,
            errors: 0,
            pace: (70..82).collect(),
            trial,
        };
        t.app.badges.collection.0.insert(
            badge,
            Entry {
                earned: true,
                version: RULE_VERSION,
                date: "2026-12-31".into(),
                evidence,
            },
        );
    }
    let text = "word ".repeat(160);
    t.app.tracker.reset(text.clone(), Mode::Time(60));
    t.type_str(&text[..640]);
    t.app.tracker.start_time = Some(Instant::now() - Duration::from_secs(60));
    t.app.tracker.complete();
    t
}

#[test]
fn a_badge_miss_keeps_its_number_when_the_streak_starts_to_fit() {
    use termitype::badges::{Attempt, Badge, Evidence};
    let _theme = use_theme();
    for w in 35..=65 {
        let mut t = Terminal::new(None, Mode::Time(15), (w, 12));
        t.app.config.follow_badge(Some(Badge::Bolt));
        t.app.streak.days = 1;
        t.app.tracker.complete();
        t.app.badges.result.attempt = Some(Attempt {
            evidence: Evidence {
                strokes: 147,
                correct: 147,
                ..Evidence::default()
            },
            targets: vec![Badge::Bolt],
        });
        t.render();
        let line = &rows(&t)[0];
        assert!(
            line.contains("Bolt −3") || line.contains("Bolt · 3 strokes short"),
            "{w}: {line}"
        );
        assert!(line.contains("best "), "{w}: {line}");
        assert_eq!(line.contains("streak"), w >= 44, "{w}: {line}");
        t.app.config.follow_badge(Some(Badge::Eclipse));
        t.app.badges.result.attempt.as_mut().unwrap().evidence = Evidence::default();
        t.render();
        let line = &rows(&t)[0];
        assert!(
            line.contains("Eclipse −375") || line.contains("Eclipse · 375 strokes short"),
            "{w}: {line}"
        );
        assert!(line.contains("best "), "{w}: {line}");
    }
}

#[test]
fn a_badge_with_two_missed_requirements_explains_both() {
    use termitype::{
        badges::{Attempt, Badge},
        stats::{Page, Stats},
    };
    let _theme = use_theme();
    for size in [
        (35, 8),
        (35, 11),
        (36, 15),
        (51, 17),
        (72, 22),
        (78, 20),
        (80, 24),
        (110, 32),
    ] {
        let mut t = with_badges(size);
        t.app.config.follow_badge(Some(Badge::Iris));
        t.app.badges.selected = Badge::Iris;
        let e = t.app.badges.collection.0.get_mut(&Badge::Iris).unwrap();
        e.earned = false;
        e.evidence.strokes = 334;
        e.evidence.correct = 334;
        e.evidence.errors = 1;
        t.app.badges.result.attempt = Some(Attempt {
            evidence: e.evidence.clone(),
            targets: vec![Badge::Iris],
        });
        t.render();
        let header = rows(&t)
            .into_iter()
            .find(|s| s.contains("termitype"))
            .unwrap();
        assert!(
            header.contains("16 strokes short · 1 error over") || header.contains("−16 +1err"),
            "{size:?}: {header}"
        );
        t.app.stats.get_or_insert_with(Stats::default).page = Page::Badges;
        t.render();
        let case = rows(&t).join("\n");
        assert!(
            case.contains("16 strokes short · 1 error over")
                || case.contains("−16 strokes · +1 error"),
            "{size:?}: {case}"
        );
    }
}

#[test]
fn trial_goals_keep_a_target_on_the_shortest_idle_screens() {
    use termitype::badges::Badge;
    let _theme = use_theme();
    for size in [(35, 8), (35, 12), (48, 18), (80, 24)] {
        let mut t = Terminal::new(None, Mode::Time(15), size);
        for (badge, target) in [
            (Badge::Pulse, "100"),
            (Badge::Seal, "100 wpm"),
            (Badge::Quill, "90 wpm"),
            (Badge::Prompt, "45s"),
        ] {
            t.app.start_challenge(badge).unwrap();
            t.render();
            let lines = rows(&t);
            let line = lines.iter().find(|s| s.contains(badge.name())).unwrap();
            assert!(line.contains(target), "{size:?}: {line}");
            assert!(!line.contains("prompt   Prompt"));
            if size.0 >= 48 && badge == Badge::Quill {
                assert!(line.contains("from "));
            }
        }
    }
}

#[test]
fn trial_progress_updates_in_place_without_appearing_on_ordinary_runs() {
    use termitype::badges::Badge;
    let _theme = use_theme();
    for size in [(35, 8), (80, 24)] {
        let mut t = Terminal::new(None, Mode::Time(30), size);
        t.render();
        t.press(t.app.tracker.tokens[0].target);
        assert!(find(&t, "split").is_none());
        t.app.config.follow_badge(Some(Badge::Pulse));
        t.app.restart().unwrap();
        t.render();
        t.press(t.app.tracker.tokens[0].target);
        assert!(find(&t, "split 1/3    1/100").is_some(), "{:?}", rows(&t));
        let start = t.app.tracker.start_time.unwrap();
        t.app.tracker.end_time = Some(start + Duration::from_secs(10));
        t.press(t.app.tracker.tokens[1].target);
        assert!(find(&t, "split 2/3    1/100").is_some(), "{:?}", rows(&t));
        t.assert_is_up_to_date("live split");
        t.app.start_challenge(Badge::Prompt).unwrap();
        t.render();
        t.press(t.app.tracker.tokens[0].target);
        let start = t.app.tracker.start_time.unwrap();
        t.app.tracker.end_time = Some(start + Duration::from_secs(46));
        t.app.tracker.try_metrics_update();
        t.render();
        assert!(find(&t, "46s / 45s").is_some());
        assert!(t.app.tracker.is_typing());
        t.assert_is_up_to_date("overtime exercise");
    }
}

#[test]
fn trial_records_and_banner_text_fit_in_a_split_pane() {
    use termitype::{
        badges::Badge,
        stats::{Page, Stats},
    };
    let _theme = use_theme();
    for size in [
        (35, 8),
        (35, 11),
        (35, 21),
        (35, 24),
        (48, 23),
        (78, 22),
        (80, 24),
    ] {
        let mut t = with_badges(size);
        t.app.stats.get_or_insert_with(Stats::default).page = Page::Badges;
        t.app.badges.selected = Badge::Pulse;
        t.render();
        let screen = rows(&t).join("\n");
        assert!(screen.contains("30s"), "{size:?}: {screen}");
        assert!(
            screen.contains("102/100/100") || screen.contains("102 · 100 · 100"),
            "{size:?}: {screen}"
        );
        t.app.badges.selected = Badge::Prompt;
        t.render();
        let screen = rows(&t).join("\n");
        assert!(
            screen.contains("45s") && screen.contains("43.20s"),
            "{size:?}: {screen}"
        );
        assert!(!screen.lines().any(|s| s.trim_end().ends_with("finis")));
        t.app.stats = None;
        for pins in ["pulse,seal,quill", "prompt,quill,pulse"] {
            t.app.config.set_pins(pins.parse().unwrap());
            t.app.badges.result.preview = None;
            t.app.badges.result.flipped = true;
            t.render();
            t.assert_is_up_to_date("trial proofs");
            let screen = rows(&t).join("\n");
            assert!(
                screen.contains("french") && screen.contains("120.8 wpm"),
                "{size:?}: {screen}"
            );
            assert!(!screen.contains('…'), "{size:?}: {screen}");
            assert!(screen.contains("102/100/100") || screen.contains("102 · 100 · 100"));
            t.app.handler.share_banner(&mut t.app).unwrap();
            t.render();
            t.assert_is_up_to_date("trial share preview");
            let preview = t.app.badges.result.preview.as_deref().unwrap();
            assert!(preview.contains("Pulse  120.8 wpm · 102/100/100"));
            assert!(preview.contains("Quill  91.0 wpm · long french"));
            if pins.starts_with("prompt") {
                assert!(preview.contains("Prompt  83.3 wpm · 43.20s"));
            } else {
                assert!(preview.contains("Seal  104.4 wpm · 50w en"));
            }
            for line in preview.lines() {
                assert!(
                    rows(&t).iter().any(|s| s.trim() == line),
                    "{size:?}: {line}"
                );
            }
        }
    }
}

#[test]
fn badge_case_and_banner_fit_without_losing_the_share_preview() {
    use termitype::{
        badges::Badge,
        stats::{Page, Stats},
    };
    let _theme = use_theme();
    for size in [
        (35, 8),
        (36, 15),
        (44, 17),
        (55, 18),
        (60, 20),
        (72, 22),
        (80, 24),
        (99, 30),
        (240, 64),
    ] {
        for theme in ["Serika Dark", "Catppuccin Latte"] {
            theme::set_as_current_theme(theme).unwrap();
            let mut t = with_badges(size);
            t.app.badges.result.unlocked = vec![Badge::Endurance];
            t.render();
            t.assert_is_up_to_date("new badge");
            for label in [
                "termitype",
                "best ",
                "120×120",
                "1K",
                "Eclipse",
                "wpm",
                "tab next",
                "a badges",
                "s share",
            ] {
                assert!(
                    find(&t, label).is_some(),
                    "{label} at {size:?}: {:?}",
                    rows(&t)
                );
            }
            let footer = find(&t, "tab next");
            t.app.handler.flip_banner(&mut t.app).unwrap();
            t.render();
            t.assert_is_up_to_date("first earned");
            assert!(find(&t, "first earned").is_some());
            assert!(find(&t, "202.0 wpm").is_some());
            assert_eq!(find(&t, "tab next"), footer);
            t.app.handler.share_banner(&mut t.app).unwrap();
            t.render();
            t.assert_is_up_to_date("share preview");
            let lines = rows(&t);
            for line in t.app.badges.result.preview.as_deref().unwrap().lines() {
                assert!(
                    lines.iter().any(|s| s.trim() == line),
                    "{size:?} {line:?} in {lines:?}"
                );
            }
            assert_eq!(find(&t, "c copy banner").unwrap().1, footer.unwrap().1);
            t.app.stats.get_or_insert_with(Stats::default).page = Page::Badges;
            for badge in Badge::all() {
                t.app.badges.selected = badge;
                t.render();
                t.assert_is_up_to_date("badge case");
                if badge == Badge::OneK {
                    let screen = rows(&t).join("\n");
                    assert_eq!(
                        screen.matches("1010 strokes").count(),
                        1,
                        "{size:?}: {screen}"
                    );
                }
                assert!(find(&t, "badge case").is_some());
                let bottom = if badge.is_trial() {
                    &Badge::TRIALS[..]
                } else {
                    &Badge::FEATS[..]
                };
                for b in Badge::SKILLS.iter().chain(bottom) {
                    assert!(
                        find(&t, b.name()).is_some(),
                        "{size:?}: {b:?} {:?}",
                        rows(&t)
                    );
                }
                assert!(find(&t, "enter try").is_some());
                assert!(find(&t, "esc back").is_some());
                assert!(find(&t, "4/4 complete").is_some());
                assert!(find(&t, "rare feats").is_some());
                assert!(find(&t, "trials").is_some());
                assert!(
                    find(
                        &t,
                        if badge.is_trial() {
                            "↑ rare feats"
                        } else {
                            "↓ trials"
                        }
                    )
                    .is_some()
                );
                if size.1 >= 10 {
                    assert!(
                        find(&t, "p pin").or_else(|| find(&t, "p unpin")).is_some(),
                        "{size:?} {:?}",
                        rows(&t)
                    );
                }
            }
        }
    }
}

#[test]
fn badge_focus_and_slot_previews_keep_the_board_and_controls_in_place() {
    use termitype::{
        actions::{Action, handle_action},
        badges::Badge,
        stats::{Page, Stats},
    };
    let _theme = use_theme();
    for size in [(35, 8), (36, 15), (50, 18), (60, 20), (80, 24), (120, 45)] {
        let mut t = with_badges(size);
        t.app.stats.get_or_insert_with(Stats::default).page = Page::Badges;
        let act = |t: &mut Terminal, action| {
            handle_action(&mut t.app, action).unwrap();
            t.render();
            t.assert_is_up_to_date("badge controls");
        };
        t.render();
        let footer = find(&t, "esc back").unwrap();
        let name = find(&t, "Bolt").unwrap();
        let slot = find(&t, "1 2 3 slot");
        act(&mut t, Action::FollowBadge);
        assert_eq!(t.app.config.badge_goal(), None);
        assert_eq!(find(&t, "Bolt"), Some(name));
        assert_eq!(find(&t, "1 2 3 slot"), slot);
        let before = rows(&t);
        act(&mut t, Action::PinBadge(None));
        act(&mut t, Action::StatsPage(true));
        assert!(find(&t, "Replace 1K").is_some(), "{size:?} {:?}", rows(&t));
        assert!(find(&t, "enter replace").is_some());
        assert_eq!(find(&t, "esc cancel").unwrap().1, footer.1);
        assert_eq!(t.app.featured_badge(), Some(Badge::OneK));
        act(&mut t, Action::StatsClose);
        assert_eq!(rows(&t), before);
        act(&mut t, Action::PinBadge(Some(1)));
        assert_eq!(t.app.featured_badge(), Some(Badge::Bolt));
        assert_eq!(find(&t, "esc back"), Some(footer));
        assert_eq!(find(&t, "1 2 3 slot"), slot);
        if size.0 >= 80 {
            assert!(find(&t, "pinned 2").is_some());
        }
    }
}

#[test]
fn the_compact_badge_case_separates_names_and_always_draws_the_selection() {
    use termitype::{
        badges::Badge,
        stats::{Page, Stats},
    };
    let _theme = use_theme();
    for (w, h) in [(35, 8), (35, 11), (36, 15), (49, 16), (50, 18), (51, 16)] {
        for colors in [false, true] {
            let mut t = with_badges((w, h));
            t.screen = Screen::with_colors(w, h, colors);
            t.app.stats.get_or_insert_with(Stats::default).page = Page::Badges;
            t.app.badges.collection.0.remove(&Badge::Rocket);
            t.app.badges.selected = Badge::Zero;
            t.render();
            let lines = rows(&t);
            let names = lines.iter().find(|line| line.contains("Rocket")).unwrap();
            let displayed: Vec<_> = names
                .trim()
                .trim_matches('│')
                .split_whitespace()
                .map(|s| s.trim_start_matches(['›', '✓']))
                .collect();
            assert_eq!(displayed, Badge::FEATS.map(Badge::name), "{w}×{h} {names}");
            if h >= 11 {
                assert!(
                    lines.iter().any(|s| s.contains(['▀', '▄', '█'])),
                    "{lines:?}"
                );
            }
        }
    }
}

#[test]
fn unearned_badges_remain_distinct_without_color() {
    use termitype::{
        badges::Badge,
        stats::{Page, Stats},
    };
    let _theme = use_theme();
    let mut t = with_badges((80, 24));
    t.screen = Screen::with_colors(80, 24, false);
    t.app.stats.get_or_insert_with(Stats::default).page = Page::Badges;
    t.app.badges.collection.0.remove(&Badge::Anchor);
    t.render();
    assert!(find(&t, "░").is_some());
    assert!(find(&t, "✓Iris").is_some());
    assert!(find(&t, "3/4").is_some());
    t.app.badges.selected = Badge::OneK;
    t.render();
    assert!(find(&t, "░").is_some());
    assert!(find(&t, "›1K").is_some());
    assert!(find(&t, "✓Bolt").is_some());
}

#[test]
fn badge_reveal_fades_once_and_neofetch_respects_hidden_pins() {
    use termitype::{badges::Badge, variants::ResultsVariant};
    let _theme = use_theme();
    let mut t = with_badges((80, 24));
    t.renderer = Renderer::new(true);
    t.render();
    t.finish_animations();
    t.app.badges.result.unlocked = vec![Badge::OneK, Badge::Zero];
    t.render();
    assert!(t.finish_animations() > 0);
    t.assert_is_up_to_date("reveal");
    assert!(find(&t, "1K and Zero earned").is_some());
    t.render();
    assert_eq!(t.finish_animations(), 0);
    t.app
        .handler
        .handle_set_ascii_art(&mut t.app, "Featured".into())
        .unwrap();
    assert_eq!(
        t.app.config.current_results_variant(),
        ResultsVariant::Neofetch
    );
    t.render();
    t.finish_animations();
    assert!(find(&t, "Badges:").is_some());
    assert_eq!(t.app.featured_badge(), Some(Badge::OneK));
    t.app.config.toggle(&Setting::ShowBadges).unwrap();
    t.render();
    assert!(find(&t, "Badges:").is_none());
    assert_eq!(t.app.featured_badge(), Some(Badge::OneK));
    t.assert_is_up_to_date("hidden pins");
}

#[test]
fn the_results_leave_two_clear_rows_above_the_shortcuts() {
    use termitype::variants::ResultsVariant::{Graph, Neofetch};
    let _theme = use_theme();
    for variant in [Graph, Neofetch] {
        let terminal = show_results("hello world", (80, 24), |app| {
            app.config.change_results_variant(variant);
        });
        let rows = rows(&terminal);
        assert!(!rows[18].trim().is_empty(), "{variant:?}");
        assert!(
            rows[19..21].iter().all(|s| s.trim().is_empty()),
            "{variant:?}"
        );
        assert!(rows[21].contains("tab next"), "{variant:?}");
    }
}

/// The colors are below the text, so they are the last thing to fit
#[test]
fn neofetch_fits_on_the_usual_terminal() {
    let _theme = use_theme();
    let terminal = show_results("hello world", (80, 24), |app| {
        let neofetch = termitype::variants::ResultsVariant::Neofetch;
        app.config.change_results_variant(neofetch);
    });
    let theme = theme::current_theme();
    let shown: Vec<vt100::Color> = (0..24)
        .flat_map(|y| (0..80).map(move |x| (y, x)))
        .filter_map(|(y, x)| terminal.emulator.screen().cell(y, x))
        .filter(|cell| cell.contents() == "█")
        .map(|cell| cell.fgcolor())
        .collect();
    for idx in 1..8 {
        assert!(shown.contains(&to_vt100(theme.palette(idx))), "color {idx}");
    }
}

fn show_art(art: &str, size: (u16, u16)) -> Terminal {
    show_results("hello world", size, |app| {
        let neofetch = termitype::variants::ResultsVariant::Neofetch;
        app.config.change_results_variant(neofetch);
        app.config.change_ascii_art(art.to_string());
    })
}

fn color_of(terminal: &Terminal, text: &str) -> vt100::Color {
    let (x, y) = find(terminal, text).unwrap_or_else(|| panic!("no {text}"));
    let cell = terminal.emulator.screen().cell(y as u16, x as u16);
    cell.unwrap().fgcolor()
}

/// The picture and the text next to it have the same colors, which are those of the theme
#[test]
fn pictures_have_the_colors_of_the_theme() {
    use termitype::common::art::{
        ArtColor::{Blue, Main, Yellow},
        Shade,
    };
    let _theme = use_theme();
    let theme = theme::current_theme();
    let color = |color| to_vt100(theme.art_color(Shade::new(color), 0.0));
    let python = show_art("Python", (100, 30));
    assert_eq!(color_of(&python, "MMMM"), color(Blue));
    assert_eq!(color_of(&python, "OS:"), color(Blue));
    // the body is dark, which would be hard to read
    let linux = show_art("Linux", (100, 30));
    assert_eq!(color_of(&linux, "OS:"), color(Yellow));
    let own = show_art("there is no such picture", (100, 30));
    assert_eq!(color_of(&own, "WPM:"), color(Main));
}

/// Every key press has to show something, or else it looks like it takes a while
#[test]
fn every_picture_is_another_one() {
    let _theme = use_theme();
    for size in [(80, 24), (110, 32)] {
        let arts = termitype::ascii::list_ascii().into_iter();
        let screens = arts.map(|art| {
            let terminal = show_art(&art, size);
            // the uptime and the memory may change at any time
            let picture = |line: String| line.chars().take(usize::from(size.0) / 2).collect();
            let lines: Vec<String> = terminal
                .emulator
                .screen()
                .rows(0, size.0)
                .map(picture)
                .collect();
            (art, lines.join("\n"))
        });
        let screens: Vec<(String, String)> = screens.collect();
        for (idx, (art, screen)) in screens.iter().enumerate() {
            let same = screens[..idx].iter().find(|(_, other)| other == screen);
            assert!(same.is_none(), "{art} and {same:?} at {size:?}");
        }
    }
}

/// What matters is there on every screen, whatever has to go for it
#[test]
fn neofetch_works_at_any_size() {
    let _theme = use_theme();
    for width in (35..160).step_by(15) {
        for height in (8..60).step_by(5) {
            let terminal = show_art("Arch Linux", (width, height));
            for label in ["WPM:", "Accuracy:", "Test:", "esc menu"] {
                assert!(find(&terminal, label).is_some(), "{label} {width}x{height}");
            }
        }
    }
}

/// There is no space for a picture next to it, or none that is small enough
#[test]
fn neofetch_is_in_the_middle_without_a_picture() {
    let _theme = use_theme();
    for (art, size) in [
        ("Arch Linux", (35, 8)),
        ("Arch Linux", (51, 15)),
        ("Arch Linux", (45, 20)),
        ("Nier Automata 2B", (66, 24)),
        ("there is no such picture", (100, 30)),
    ] {
        let terminal = show_art(art, size);
        let rows: Vec<String> = terminal.emulator.screen().rows(0, size.0).collect();
        let first = rows.iter().position(|row| row.contains('@')).unwrap();
        let last = rows
            .iter()
            .position(|row| row.contains("esc menu"))
            .unwrap();
        let rows = rows[first..last]
            .iter()
            .filter(|row| !row.trim().is_empty());
        let sides = rows.map(|row| {
            let start = row.chars().take_while(|chr| *chr == ' ').count();
            let end = row.trim_end().chars().count();
            (start, usize::from(size.0) - end)
        });
        let (left, right) = sides.fold((usize::MAX, usize::MAX), |(left, right), side| {
            (left.min(side.0), right.min(side.1))
        });
        assert!(left.abs_diff(right) <= 1, "{left} and {right} at {size:?}");
    }
}

/// The footer is the same line before and after a test, and nothing but the text is there during it
#[test]
fn the_footer_is_gone_while_typing() {
    let _theme = use_theme();
    for size in [(80, 24), (118, 30), (60, 20)] {
        let mut terminal = Terminal::new(Some("hello"), Mode::with_words(1), size);
        let labels = ["tab ", "esc menu", "ctrl+p "];
        terminal.render();
        let before = labels.map(|label| find(&terminal, label));
        assert!(before.iter().all(Option::is_some), "{size:?}");
        assert!(find(&terminal, "tab redo").is_some());
        let (mode, row) = find(&terminal, "←→ mode").unwrap();
        let (length, other_row) = find(&terminal, "↑↓ length").unwrap();
        assert!(mode < length && row == other_row, "{size:?}");
        for hint in ["←→ mode", "↑↓ length"] {
            assert_eq!(
                color_of(&terminal, hint),
                to_vt100(theme::current_theme().faint())
            );
        }
        terminal.type_str("hell");
        terminal.render();
        assert_eq!(labels.map(|label| find(&terminal, label)), [None; 3]);
        terminal.type_str("o");
        assert!(terminal.app.tracker.check_completion());
        terminal.render();
        assert_eq!(labels.map(|label| find(&terminal, label)), before);
        assert!(find(&terminal, "tab next").is_some());
    }
}

/// On a narrow screen, give the space for repeat to practice if there were mistakes.
#[test]
fn the_footer_keeps_navigation_and_prioritizes_practice() {
    use termitype::variants::ResultsVariant;
    let _theme = use_theme();
    for width in 35..=86 {
        let mut terminal = Terminal::new(None, Mode::Words(2), (width, 24));
        terminal.render();
        let palette = if width < 61 {
            "ctrl+p more"
        } else {
            "ctrl+p commands"
        };
        let anchors = ["tab next", "esc menu", palette];
        let idle = anchors.map(|label| find(&terminal, label).unwrap());
        let (x, y) = idle[0];
        let area =
            termitype::tui::layout::create_main_layout(terminal.screen.area(), 3, false).hints;
        assert_eq!(x, usize::from(area.x));
        assert_eq!(idle[2].0 + palette.len(), usize::from(area.right()));
        let hints = &rows(&terminal)[y];
        assert_eq!(hints.contains("←→ mode"), width >= 44, "{hints}");
        assert_eq!(
            hints.contains("↑↓ size"),
            (53..55).contains(&width),
            "{hints}"
        );
        assert_eq!(hints.contains("↑↓ length"), width >= 55, "{hints}");

        terminal.app.tracker.reset("one two".into(), Mode::Words(2));
        terminal.type_str("one twx ");
        assert!(terminal.app.tracker.check_completion());
        for &variant in ResultsVariant::ALL {
            terminal.app.config.change_results_variant(variant);
            terminal.render();
            let hints = &rows(&terminal)[y];
            assert_eq!(
                anchors.map(|label| find(&terminal, label).unwrap()),
                idle,
                "{hints}"
            );
            assert_eq!(hints.contains("p practice"), width >= 47, "{hints}");
            assert_eq!(
                hints.contains("r repeat"),
                (45..47).contains(&width) || width >= 57,
                "{hints}"
            );
            assert_eq!(hints.contains("←→ view"), width >= 71, "{hints}");
            let art = variant == ResultsVariant::Neofetch;
            assert_eq!(hints.contains("↑↓ art"), width >= 80 && art, "{hints}");
            assert_eq!(hints.contains("c copy"), width >= 80 && !art, "{hints}");
        }
    }
}

#[test]
fn footer_keys_stand_out_and_unavailable_practice_stays_dimmed() {
    let _theme = use_theme();
    let theme = theme::current_theme();
    let mut terminal = Terminal::new(Some("one two"), Mode::Words(2), (80, 24));
    for (typed, missed) in [("one two", false), ("one tyo ", true)] {
        terminal.app.tracker.reset("one two".into(), Mode::Words(2));
        terminal.type_str(typed);
        assert!(terminal.app.tracker.check_completion());
        terminal.render();
        let (x, y) = find(&terminal, "p practice").unwrap();
        assert_eq!(
            rows(&terminal)[y].trim(),
            "tab next  r repeat  p practice  ←→ view  c copy  esc menu  ctrl+p commands"
        );
        let cell = |x| terminal.emulator.screen().cell(y as u16, x).unwrap();
        let key = cell(x as u16);
        let label = cell(x as u16 + 2);
        assert_eq!(key.bold(), missed);
        assert!(!label.bold());
        assert_eq!(
            key.fgcolor(),
            to_vt100(if missed {
                theme.shortcut()
            } else {
                theme.faint()
            })
        );
        assert_eq!(
            label.fgcolor(),
            to_vt100(if missed { theme.sub() } else { theme.faint() })
        );
    }
}

#[test]
fn the_speed_arts_are_selectable_and_the_tier_survives_a_resize() {
    use termitype::actions::{Action, handle_action};
    use termitype::variants::ResultsVariant;
    let _theme = use_theme();
    let mut terminal = Terminal::new(None, Mode::Time(30), (80, 24));
    let app = &mut terminal.app;
    handle_action(app, Action::SetAsciiArt("Launch".into())).unwrap();
    assert_eq!(
        app.config.current_results_variant(),
        ResultsVariant::Neofetch
    );
    for art in ["Slipstream", "Tiers"] {
        handle_action(app, Action::CycleNextArt).unwrap();
        assert_eq!(app.config.current_ascii_art(), art);
    }
    handle_action(app, Action::CyclePreviousArt).unwrap();
    assert_eq!(app.config.current_ascii_art(), "Slipstream");
    for view in [ResultsVariant::Graph, ResultsVariant::Minimal] {
        app.config.change_results_variant(view);
        handle_action(app, Action::CycleNextArt).unwrap();
        assert_eq!(app.config.current_ascii_art(), "Slipstream");
    }
    handle_action(app, Action::SetAsciiArt("Tiers".into())).unwrap();
    handle_action(app, Action::MenuOpen(MenuContext::Ascii)).unwrap();
    terminal.render();
    assert!(find(&terminal, "sample 81 wpm").is_some());
    handle_action(&mut terminal.app, Action::MenuClose).unwrap();
    let text = "type ".repeat(59) + "words";
    let tracker = &mut terminal.app.tracker;
    tracker.reset(text.clone(), Mode::Time(30));
    for c in text.chars() {
        tracker.type_char(c).unwrap();
    }
    tracker.start_time = Some(Instant::now() - Duration::from_secs(30));
    tracker.complete();
    assert_eq!(tracker.wpm(), 120.);
    terminal.render();
    assert!(find(&terminal, "next A at 165 wpm").is_some());
    terminal.screen.resize(36, 15);
    terminal.emulator.screen_mut().set_size(15, 36);
    terminal.render();
    assert!(find(&terminal, "Tier: B · A at 165 wpm").is_some());
    assert!(find(&terminal, "termitype").is_some());
}

#[test]
fn generated_art_survives_a_monochrome_terminal() {
    let _theme = use_theme();
    let mut terminal = Terminal::new(None, Mode::Time(60), (80, 24));
    terminal.screen = Screen::with_colors(80, 24, false);
    terminal
        .app
        .config
        .change_results_variant(termitype::variants::ResultsVariant::Neofetch);
    terminal.app.config.change_ascii_art("Tiers".into());
    terminal.type_str("hello");
    terminal.app.tracker.start_time = Some(Instant::now() - Duration::from_secs(60));
    terminal.app.tracker.complete();
    terminal.render();
    assert!(find(&terminal, "next E at 30 wpm").is_some());
    assert!(find(&terminal, "██").is_some());
    let screen = terminal.emulator.screen();
    for y in 0..24 {
        for x in 0..80 {
            let cell = screen.cell(y, x).unwrap();
            assert_eq!(cell.fgcolor(), vt100::Color::Default);
            assert_eq!(cell.bgcolor(), vt100::Color::Default);
        }
    }
}

#[test]
fn half_wpm_at_a_grade_boundary_matches_the_saved_and_shared_score() {
    use termitype::{db::Db, share, variants::ResultsVariant};
    let _theme = use_theme();
    for (words, score, next) in [(269, 135, "next S at 185 wpm"), (369, 185, "S tier")] {
        let mut terminal = Terminal::new(None, Mode::Time(120), (80, 24));
        let app = &mut terminal.app;
        app.config.change_results_variant(ResultsVariant::Neofetch);
        app.config.change_ascii_art("Tiers".into());
        let text = "type ".repeat(words - 1) + "words";
        app.tracker.reset(text.clone(), Mode::Time(120));
        for chr in text.chars() {
            app.tracker.type_char(chr).unwrap();
        }
        app.tracker.start_time = Some(Instant::now() - Duration::from_secs(120));
        app.tracker.complete();
        assert_eq!(app.tracker.wpm(), f64::from(score) - 0.5);
        assert_eq!(Db::build_result(&app.config, &app.tracker).wpm, score);
        assert!(share::describe_result(app).contains(&format!("{score} wpm")));
        terminal.render();
        assert!(find(&terminal, &format!("WPM: {score}")).is_some());
        assert!(find(&terminal, &format!("Raw WPM: {score}")).is_some());
        assert!(find(&terminal, next).is_some());
    }
}
