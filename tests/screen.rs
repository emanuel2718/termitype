//! Checks what arrives at the terminal. The updates while typing are tiny, so the question is
//! whether they add up to the same picture as drawing everything from scratch.

use rand::{Rng, SeedableRng, rngs::StdRng};
use ratatui::{layout::Position, style::Color};
use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use termitype::{
    app::{App, Record},
    cli::Cli,
    config::{Config, Mode, Setting},
    menu::MenuContext,
    notifications::{self, NotificationSeverity},
    theme,
    tui::{renderer::Renderer, screen::Screen},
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
                    use ratatui::style::Modifier;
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

/// The theme and the notifications are global, so tests that look at them have to take turns
fn use_theme() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    theme::cancel_theme_preview();
    theme::set_as_current_theme("tokyonight").unwrap();
    notifications::clear_notifications();
    guard
}

/// Uses the theme of a desktop, the only kind that leaves the background to the terminal
fn use_see_through_theme() {
    use std::{env, fs};
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join(".config/omarchy/current/theme");
    fs::create_dir_all(&dir).unwrap();
    let colors = [
        ("bg", "101010"),
        ("fg", "c0c0c0"),
        ("muted", "808080"),
        ("accent", "7aa2f7"),
        ("blue", "3d59a1"),
        ("magenta", "bb9af7"),
        ("cyan", "7dcfff"),
        ("green", "9ece6a"),
        ("red", "f7768e"),
        ("yellow", "e0af68"),
        ("cursor", "ffffff"),
        ("selection", "333333"),
    ]
    .map(|(name, color)| format!("{name} = \"#{color}\"\n"));
    fs::write(dir.join("colors.toml"), colors.concat()).unwrap();

    let old_home = env::var_os("HOME");
    // whoever takes turns with us is waiting, and nobody else asks where home is
    unsafe { env::set_var("HOME", home.path()) };
    let result = theme::set_as_current_theme("omarchy");
    match old_home {
        Some(old_home) => unsafe { env::set_var("HOME", old_home) },
        None => unsafe { env::remove_var("HOME") },
    }
    result.unwrap();
    assert_eq!(theme::current_theme().bg(), Color::Reset);
}

/// Lets notifications come and go, and themes with them
#[derive(Default)]
struct Interruptions {
    /// When the last notification has to be gone, so that it never expires while we look at it
    until: Option<Instant>,
}

impl Interruptions {
    fn maybe_interrupt(&mut self, rng: &mut StdRng) {
        let is_over = self.until.is_some_and(|until| until < Instant::now());
        match rng.random_range(0..12) {
            0..=1 => {
                let message = [
                    "ok",
                    "tokyonight",
                    "日本語 ñandú",
                    "a longer one that needs more than a single line to say what it has to say",
                    "so much that not all of it fits: supercalifragilisticexpialidocious, \
                     supercalifragilisticexpialidocious, supercalifragilisticexpialidocious, \
                     supercalifragilisticexpialidocious and extraordinarily extraordinary",
                ][rng.random_range(0..5)];
                let severity = [
                    NotificationSeverity::Info,
                    NotificationSeverity::Warning,
                    NotificationSeverity::Error,
                ][rng.random_range(0..3)];
                notifications::notify(severity, message);
                self.until = Some(Instant::now() + Duration::from_secs(1));
                // what ctrl+t does
                if rng.random_bool(0.3) {
                    let themes = ["nord", "Catppuccin Latte", "tokyonight"];
                    theme::set_as_current_theme(themes[rng.random_range(0..3)]).unwrap();
                }
            }
            2 => notifications::clear_notifications(),
            _ if is_over => notifications::clear_notifications(),
            _ => {}
        }
    }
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
        let lines = rng.random_range(1..=10);
        terminal.app.config.change_visible_lines_count(lines);
        if session % 5 == 0 {
            use_see_through_theme();
        }
        let mut interruptions = Interruptions::default();
        terminal.render();
        terminal.assert_is_up_to_date(&format!("session {session}, start"));

        for step in 0..150 {
            interruptions.maybe_interrupt(&mut rng);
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
        let opponent = [Opponent::Colony, Opponent::Best, Opponent::Rival][session % 3];
        let goal = Goal::Letters(terminal.app.tracker.length());
        let contenders = opponent.contenders(&history);
        let race = Race::new(&contenders, opponent.has_track(), goal, &mut rng);
        terminal.app.config.change_opponent(opponent);
        terminal.app.race = Some(race);
        if session % 5 == 0 {
            use_see_through_theme();
        }
        let mut interruptions = Interruptions::default();
        terminal.render();
        terminal.assert_is_up_to_date(&format!("session {session}, start"));

        let mut elapsed = Duration::ZERO;
        for step in 0..150 {
            interruptions.maybe_interrupt(&mut rng);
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

/// A letter is only sent early if the last frame left nothing but the text to update
#[test]
fn notifications_do_not_slow_down_typing() {
    use termitype::{config::Setting, notify_info};
    let _theme = use_theme();
    let mut terminal = Terminal::new(Some("hello big world"), Mode::with_time(30), (80, 24));
    terminal.render();
    terminal.type_str("h");
    terminal.render();

    notify_info!("tokyonight");
    assert!(terminal.press('e'), "it is not there yet");
    let shown = terminal.emulator.screen().contents();
    assert!(shown.contains("tokyonight"));
    for letter in "llo ".chars() {
        assert!(terminal.press(letter));
        assert_eq!(terminal.update, b"", "{letter}");
    }

    notify_info!("nord");
    terminal.press('b');
    let shown = terminal.emulator.screen().contents();
    assert!(shown.contains("nord") && !shown.contains("tokyonight"));
    notifications::clear_notifications();
    assert!(terminal.press('i'));
    let shown = terminal.emulator.screen().contents();
    assert!(!shown.contains("nord"));

    // nobody sees this one
    let config = &mut terminal.app.config;
    config.toggle(&Setting::ShowNotifications).unwrap();
    notify_info!("tokyonight");
    assert!(terminal.press('g'));
    assert_eq!(terminal.update, b"");
    terminal.assert_is_up_to_date("hidden notification");
}

/// Then it takes a complete frame, or else the letters would end up on top of it
#[test]
fn notifications_can_cover_the_text() {
    let _theme = use_theme();
    let text = "word ".repeat(40);
    let mut terminal = Terminal::new(Some(text.trim_end()), Mode::with_words(40), (45, 15));
    terminal.app.config.change_visible_lines_count(10);
    terminal.render();
    terminal.type_str("word");
    terminal.render();
    termitype::notify_info!("this is so long that it takes four lines ".repeat(4));
    terminal.render();
    terminal.assert_is_up_to_date("covered");
    for letter in text.chars().skip(4).take(100) {
        assert!(!terminal.press(letter));
        terminal.assert_is_up_to_date("typing below it");
    }
}

/// Until the new theme is there everything has the same shade, whatever was typed in between
#[test]
fn letters_match_the_rest_while_the_theme_changes() {
    let _theme = use_theme();
    let mut terminal = Terminal::animated("hello world", (80, 24));
    terminal.render();
    terminal.type_str("hel");
    terminal.render();
    terminal.finish_animations();

    theme::set_as_current_theme("Catppuccin Latte").unwrap();
    termitype::notify_info!("Catppuccin Latte");
    let mut now = Instant::now();
    terminal.render_at(now);
    for letter in "lo".chars() {
        terminal
            .renderer
            .prepare_echo(&mut terminal.screen, &terminal.app);
        let mut echo = Vec::new();
        assert!(terminal.screen.echo(&[letter as u8], &mut echo).unwrap());
        terminal.emulator.process(&echo);
        terminal.app.type_char(letter);
        terminal.render_at(now);
        assert_eq!(terminal.update, b"", "{letter}");
        now += Duration::from_millis(60);
        terminal.render_at(now);
        assert_ne!(terminal.update, b"", "the next frame is due");
    }
    terminal.finish_animations();
    terminal.assert_is_up_to_date("new theme");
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
    // the start of a test clears the notifications, also those of others
    let _theme = use_theme();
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
    for size in [(100, 30), (80, 24), (50, 16), (35, 8)] {
        let mut terminal = Terminal::animated("hello world", size);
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

/// Only some of the results count up, but that has to go on when they are what is shown next
#[test]
fn only_results_that_move_take_frames() {
    use termitype::variants::ResultsVariant::{Graph, Minimal, Neofetch};
    let _theme = use_theme();
    let mut terminal = Terminal::animated("hello", (80, 24));
    terminal.app.config.change_results_variant(Neofetch);
    terminal.render();
    terminal.type_str("hello");
    assert!(terminal.app.tracker.check_completion());
    let start = Instant::now();
    terminal.render_at(start);
    assert_eq!(terminal.renderer.time_to_next_frame(start), None);
    terminal.assert_is_up_to_date("neofetch");

    for (variant, is_moving) in [(Graph, true), (Neofetch, false), (Minimal, true)] {
        terminal.app.config.change_results_variant(variant);
        terminal.render_at(start + Duration::from_millis(500));
        let next = terminal.renderer.time_to_next_frame(start);
        assert_eq!(next.is_some(), is_moving, "{variant:?}");
    }
    terminal.finish_animations();
    terminal.assert_is_up_to_date("minimal");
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
fn the_speed_stays_where_it_is() {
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
        columns.push(after + speed);
    }
    columns.dedup();
    assert_eq!(columns.len(), 1, "{columns:?}");
}

/// Only the picture changes if there is another one, and only the view if that changes
#[test]
fn nothing_jumps_on_the_results() {
    use termitype::variants::ResultsVariant::{Graph, Minimal, Neofetch};
    let _theme = use_theme();
    for size in [(80, 24), (94, 30), (150, 50)] {
        let labels = [
            "termitype",
            "OS:",
            "Duration:",
            "↑↓ art",
            "tab next",
            "esc menu",
        ];
        let mut places = termitype::ascii::list_ascii().into_iter().map(|art| {
            let terminal = show_results("hello world", size, |app| {
                app.config.change_results_variant(Neofetch);
                app.config.change_ascii_art(art.clone());
            });
            labels.map(|label| find(&terminal, label).unwrap_or_else(|| panic!("{art}: {label}")))
        });
        let first = places.next().unwrap();
        assert!(places.all(|place| place == first), "{size:?}");

        for variant in [Graph, Minimal, Neofetch] {
            let terminal = show_results("hello world", size, |app| {
                app.config.change_results_variant(variant);
            });
            for (label, place) in labels.iter().zip(first).skip(4) {
                assert_eq!(find(&terminal, label), Some(place), "{variant:?} {size:?}");
            }
        }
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

/// The footer is the same line before and after a test, and nothing but the text is there during it
#[test]
fn the_footer_is_gone_while_typing() {
    let _theme = use_theme();
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    for size in [(80, 24), (118, 30), (60, 20)] {
        let mut terminal = Terminal::new(Some("hello"), Mode::with_words(1), size);
        let labels = ["esc menu", "tab ", version.as_str()];
        terminal.render();
        let before = labels.map(|label| find(&terminal, label));
        assert!(before.iter().all(Option::is_some), "{size:?}");
        terminal.type_str("hell");
        terminal.render();
        assert_eq!(labels.map(|label| find(&terminal, label)), [None; 3]);
        terminal.type_str("o");
        assert!(terminal.app.tracker.check_completion());
        terminal.render();
        assert_eq!(labels.map(|label| find(&terminal, label)), before);
    }
}
