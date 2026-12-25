use crate::{
    actions::{self, Action},
    builders::lexicon_builder::Lexicon,
    config::{Config, Mode},
    constants::db_file,
    db::{Db, LeaderboardResult},
    desktop,
    error::AppError,
    handler::AppHandler,
    input::{Input, InputContext},
    leaderboard::Leaderboard,
    log_debug, log_error, log_info,
    menu::{Menu, MenuAction},
    modal::Modal,
    notifications, notify_error, notify_info, theme,
    tracker::Tracker,
    tui::{components::typing_area::TypingView, renderer::Renderer, screen::Screen},
};
use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyEvent, KeyEventKind},
    execute, terminal,
};
use std::io::{Write, stdout};
use std::time::{Duration, Instant};

/// Upper limit of events handled before the screen is updated
const MAX_EVENT_BATCH: usize = 256;

/// Events that follow each other this quickly are handled together
const BURST_INTERVAL: Duration = Duration::from_millis(5);

/// Once there are fewer words than this left in a timed test, more are added
const MIN_WORDS_AHEAD: usize = 50;

/// How long to sleep if there is nothing to wake up for
const FOREVER: Duration = Duration::from_secs(24 * 60 * 60);

/// Runs the app until the user quits.
///
/// There is no frame rate. The app sleeps until a key is pressed or until something on screen is
/// due to change by itself, so a key press never waits for a tick, and an idle app does nothing.
pub fn run(terminal: &mut impl Write, config: &Config) -> Result<()> {
    theme::init_from_config(config)?;

    let mut input = Input::new();
    let mut app = App::new(config);
    let mut renderer = Renderer::new(!config.should_hide_animations());
    let mut desktop = desktop::Watch::new();
    let (width, height) = terminal::size()?;
    let mut screen = Screen::new(width, height);

    renderer.render(&mut screen, &mut app);
    screen.flush(terminal)?;

    // Size changes are only reported once we listen for them, so look again if we missed one
    let mut has_event = event::poll(Duration::ZERO)?;
    app.pending_resize = Some(terminal::size()?);

    log_debug!("The config: {config:?}");

    let mut last_event_at = Instant::now();
    while !app.should_quit {
        let mut needs_redraw = false;
        // Looking for more events takes longer than the echo of a key. So do that only if they
        // arrive faster than anybody types, as they do when pasting or with a bad connection.
        let now = Instant::now();
        let is_burst = now.duration_since(last_event_at) < BURST_INTERVAL;
        for _ in 0..MAX_EVENT_BATCH {
            if !has_event || app.should_quit {
                break;
            }
            needs_redraw |= handle_event(&mut input, &mut app, event::read()?)?;
            last_event_at = now;
            has_event = is_burst && event::poll(Duration::ZERO)?;
        }

        needs_redraw |= app.tracker.try_metrics_update();
        if app.tracker.check_completion() {
            app.collect_result();
            needs_redraw = true;
        }
        if let Some((width, height)) = app.pending_resize.take()
            && (width, height) != (screen.area().width, screen.area().height)
        {
            screen.resize(width, height);
            needs_redraw = true;
        }
        if std::mem::take(&mut app.should_check_desktop) {
            desktop.acknowledge();
            theme::reload_desktop_theme();
            needs_redraw = true;
        }
        needs_redraw |= app.did_notifications_change();
        needs_redraw |= renderer.is_frame_due(Instant::now());

        if needs_redraw {
            renderer.render(&mut screen, &mut app);
            screen.flush(terminal)?;
        }

        // the results are on screen already, and keys are ignored for a moment after a test
        if app.save_pending_result() {
            renderer.render(&mut screen, &mut app);
            screen.flush(terminal)?;
        }

        if !has_event && !app.should_quit {
            let until_change = app.time_to_next_change();
            let until_frame = renderer.time_to_next_frame(Instant::now());
            let timeout = [until_change, until_frame].into_iter().flatten().min();
            has_event = event::poll(timeout.unwrap_or(FOREVER))?;
        }
    }
    Ok(())
}

/// Returns true if the event may have changed something that is visible
fn handle_event(input: &mut Input, app: &mut App, event: Event) -> Result<bool, AppError> {
    match event {
        // https://ratatui.rs/faq/#why-am-i-getting-duplicate-key-events-on-windows
        Event::Key(key_event) if key_event.kind == KeyEventKind::Press => {
            handle_key_event(input, app, key_event)
        }
        Event::Resize(width, height) => {
            app.pending_resize = Some((width, height));
            // this is what a new theme of the desktop looks like as well, see `desktop::Watch`
            app.should_check_desktop = true;
            Ok(false)
        }
        _ => Ok(false),
    }
}

fn handle_key_event(
    input: &mut Input,
    app: &mut App,
    key_event: KeyEvent,
) -> Result<bool, AppError> {
    // keys that arrive together must not type into a test that one of them completed
    let is_completed = app.tracker.check_completion();
    if is_completed {
        app.collect_result();
    }

    let input_ctx = app.resolve_input_context();
    let input_result = input.handle(key_event, input_ctx);
    if !input_result.skip_debounce && app.handle_debounce() {
        return Ok(is_completed);
    }
    if matches!(input_result.action, Action::NoOp) {
        return Ok(is_completed);
    }

    actions::handle_action(app, input_result.action)?;
    Ok(true)
}

/// Compares a result to the best one before it with the same settings
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    pub wpm: u16,
    /// None for the first result with these settings
    pub previous: Option<u16>,
}

impl Record {
    pub fn is_beaten(&self) -> bool {
        self.previous.is_some_and(|previous| self.wpm > previous)
    }
}

pub struct App {
    /// Opened when it is needed for the first time, see `open_db`
    pub db: Option<Db>,
    pub config: Config,
    pub menu: Menu,
    pub modal: Option<Modal>,
    pub leaderboard: Option<Leaderboard>,
    pub handler: AppHandler,
    pub lexicon: Lexicon,
    pub tracker: Tracker,
    pub typing_view: TypingView,
    should_quit: bool,
    /// The current test is not the first one with this text
    is_repeated: bool,
    /// How the last result compares to the ones before it. None if it does not count
    pub record: Option<Record>,
    /// Changes with every new test
    test_id: u64,
    pending_result: Option<LeaderboardResult>,
    pending_resize: Option<(u16, u16)>,
    should_check_desktop: bool,
    /// Number of notifications on screen
    shown_notifications: usize,
}

impl App {
    pub fn new(config: &Config) -> Self {
        let lexicon = Lexicon::new(config).unwrap();
        #[allow(unused_mut)]
        let mut tracker = Tracker::new(lexicon.words.clone(), config.current_mode());

        #[cfg(debug_assertions)]
        if config.cli.show_results {
            Self::force_show_results_screen(&mut tracker);
        }

        Self {
            db: None,
            config: config.clone(),
            menu: Menu::new(),
            modal: None,
            leaderboard: None,
            handler: AppHandler,
            tracker,
            lexicon,
            typing_view: TypingView::default(),
            should_quit: false,
            is_repeated: false,
            record: None,
            test_id: 0,
            pending_result: None,
            pending_resize: None,
            should_check_desktop: false,
            shown_notifications: notifications::count(),
        }
    }

    pub fn quit(&mut self) -> Result<(), AppError> {
        self.sync_global_changes()?;
        self.should_quit = true;
        Ok(())
    }

    /// Opens the database with the results. Most sessions end before it is needed, so nobody has
    /// to wait for it on startup.
    pub fn open_db(&mut self) -> Option<&mut Db> {
        if self.db.is_none() {
            match Db::new(db_file()) {
                Ok(db) => self.db = Some(db),
                Err(err) => {
                    log_error!("DB: Failed to initialize local database with: {err}");
                    notify_error!("Failed to initialize local database");
                }
            }
        }
        self.db.as_mut()
    }

    /// How long nothing changes on screen without a key press. None if nothing ever will
    fn time_to_next_change(&self) -> Option<Duration> {
        let next_expiry = if self.config.should_hide_notifications() {
            None
        } else {
            notifications::next_expiry()
        };
        let until_expiry = next_expiry.map(|at| at.saturating_duration_since(Instant::now()));
        [self.tracker.time_to_next_second(), until_expiry]
            .into_iter()
            .flatten()
            .min()
    }

    fn did_notifications_change(&mut self) -> bool {
        let count = notifications::count();
        let did_change = count != self.shown_notifications;
        self.shown_notifications = count;
        did_change && !self.config.should_hide_notifications()
    }

    pub fn type_char(&mut self, chr: char) {
        let is_extra_letter = self.tracker.is_at_word_end() && !chr.is_whitespace();
        if is_extra_letter && self.typing_view.would_extra_letter_wrap(&self.tracker, chr) {
            return;
        }
        // An error only means that this key does nothing here
        if self.tracker.type_char(chr).is_ok() {
            self.extend_text();
        }
    }

    /// Makes sure that the time is up before the text is
    fn extend_text(&mut self) {
        let words_ahead = self.tracker.words.len() - self.tracker.completed_words();
        if self.tracker.mode.is_time_mode() && words_ahead < MIN_WORDS_AHEAD {
            match self.lexicon.more(&self.config) {
                Ok(words) => self.tracker.extend(&words),
                Err(err) => log_error!("Failed to add words to the test: {err}"),
            }
        }
    }

    pub fn redo(&mut self) -> Result<(), AppError> {
        self.is_repeated = true;
        self.start_over();
        Ok(())
    }

    pub fn restart(&mut self) -> Result<(), AppError> {
        // NOTE: if we start a new test we want to clear the custom words flag as starting a new
        //       test is designed to generate a completely new test. If the user want to keep
        //       the custom words then a `Redo` is the option.
        // if self.config.cli.words.is_some() {
        //     self.config.cli.clear_custom_words_flag();
        // }
        self.is_repeated = false;
        self.lexicon.regenerate(&self.config)?;
        self.start_over();
        Ok(())
    }

    fn start_over(&mut self) {
        self.tracker
            .reset(self.lexicon.words.clone(), self.config.current_mode());
        self.record = None;
        self.test_id += 1;
    }

    pub const fn test_id(&self) -> u64 {
        self.test_id
    }

    /// Decides whether the result of the completed test gets saved
    fn collect_result(&mut self) {
        if !self.config.can_save_results() {
            // QUESTION: should we notify here that we are not storing the results due to the option of `no_save`?
            log_info!("DB: Not saving test result to local database due to `--no-save` flag");
            return;
        }
        if self.is_too_short() {
            notify_info!("Test invalid - too short");
            return;
        }
        if self.tracker.is_afk() {
            notify_info!("Test invalid - AFK detected");
            return;
        }
        if self.is_repeated {
            notify_info!("Not saved - repeated test");
            return;
        }
        self.pending_result = Some(Db::build_result(&self.config, &self.tracker));
    }

    /// Returns true if there was one, because then there is something new to show about it
    pub fn save_pending_result(&mut self) -> bool {
        let Some(result) = self.pending_result.take() else {
            return false;
        };
        let Some(db) = self.open_db() else {
            return true;
        };
        let wpm = result.wpm;
        let previous = db.best_wpm(&result);
        match db.write_result(result) {
            Ok(_) => {
                self.record = previous.ok().map(|previous| Record { wpm, previous });
            }
            Err(err) => {
                log_error!("DB: Failed trying to save results with error: {err}");
                notify_error!("Could not save results")
            }
        }
        true
    }

    fn is_too_short(&self) -> bool {
        const MIN_TIME_FOR_SAVING: usize = if cfg!(debug_assertions) { 1 } else { 15 };
        const MIN_WORDS_FOR_SAVING: usize = if cfg!(debug_assertions) { 1 } else { 10 };
        match self.config.current_mode() {
            Mode::Time(duration) => duration < MIN_TIME_FOR_SAVING,
            Mode::Words(count) => count < MIN_WORDS_FOR_SAVING,
        }
    }

    // TODO: do this cleanly
    pub(crate) fn try_preview(&mut self) -> Result<(), AppError> {
        let is_theme_preview = self
            .menu
            .current_item()
            .map(|item| {
                item.has_preview && matches!(item.action, MenuAction::Action(Action::SetTheme(_)))
            })
            .unwrap_or(false);

        if !is_theme_preview {
            theme::cancel_theme_preview();
        }

        if let Some(item) = self.menu.current_item()
            && item.has_preview
        {
            match &item.action {
                MenuAction::Action(Action::SetTheme(name)) => theme::set_as_preview_theme(name),
                MenuAction::Action(Action::SetCursorVariant(variant)) => {
                    let _ = execute!(stdout(), variant.to_crossterm());
                    Ok(())
                }
                _ => Ok(()),
            }?;
        }
        Ok(())
    }

    pub(crate) fn restore_cursor_style(&self) {
        use crossterm::execute;
        use std::io::stdout;

        let current_variant = self.config.current_cursor_variant();
        let _ = execute!(stdout(), current_variant.to_crossterm());
    }

    fn sync_global_changes(&mut self) -> Result<(), AppError> {
        // NOTE: sync the theme changes before quitting.
        let theme = theme::current_theme();
        log_debug!("The current theme: {theme:?}");
        self.config.change_theme(theme.as_ref());
        self.config.persist()?;
        Ok(())
    }

    // NOTE(ema): this is order dependet which can be dangerous and confusing.
    // For example, if we put the modal `if` after the menu check it will never reach the modal if
    // we opened the modal from the menu (as in this case we, currently, keep the menu open.
    fn resolve_input_context(&self) -> InputContext {
        if self.modal.is_some() {
            InputContext::Modal
        } else if self.leaderboard.as_ref().is_some_and(|l| l.is_open()) {
            InputContext::Leaderboard
        } else if self.menu.is_open() {
            InputContext::Menu {
                searching: self.menu.is_searching(),
            }
        } else if self.tracker.is_complete() {
            InputContext::Completed
        } else if self.tracker.in_progress() {
            InputContext::Typing
        } else {
            InputContext::Idle
        }
    }

    fn handle_debounce(&self) -> bool {
        if self.tracker.is_complete()
            && let Some(end_time) = self.tracker.end_time
            && end_time.elapsed() < Duration::from_millis(500)
        {
            return true;
        }
        false
    }

    #[cfg(debug_assertions)]
    fn force_show_results_screen(tracker: &mut Tracker) {
        tracker.start_typing();
        let test_chars = "hello world test";
        for c in test_chars.chars() {
            let _ = tracker.type_char(c);
        }
        tracker.complete();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, tracker::TypingStatus};
    use crossterm::event::{KeyCode, KeyModifiers};

    #[test]
    fn test_command_palette_open_pause_resume() {
        let config = Config::default();
        let mut app = App::new(&config);
        app.config.change_mode(Mode::with_words(2)).unwrap();

        app.handler.handle_input(&mut app, 'a').unwrap();
        app.handler.handle_input(&mut app, 'n').unwrap();
        app.handler.handle_input(&mut app, 'o').unwrap();
        app.handler.handle_input(&mut app, 't').unwrap();
        app.handler.handle_input(&mut app, 'h').unwrap();
        app.handler.handle_input(&mut app, 'e').unwrap();
        app.handler.handle_input(&mut app, 'r').unwrap();

        app.handler.handle_command_palette_open(&mut app).unwrap();
        app.handler.handle_command_palette_open(&mut app).unwrap();
        app.handler
            .handle_menu_update_search(&mut app, "s".to_string())
            .unwrap();
        assert!(app.tracker.is_paused());

        // if we are in the command palette we can close by hitting `Esc`,
        // and hitting `Esc` while searching a menu will trigger `Action::MenuExitSearch`
        app.handler.handle_menu_exit_search(&mut app).unwrap();
        assert!(app.tracker.is_resuming());

        app.handler.handle_input(&mut app, ' ').unwrap();
    }

    #[test]
    fn test_toggling_leaderboard_should_pause_game() {
        let config = Config::default();
        let mut app = App::new(&config);
        app.tracker.start_typing();
        app.tracker.type_char('h').unwrap();

        assert_eq!(app.tracker.status, TypingStatus::InProgress);
        app.handler.handle_leaderboard_toggle(&mut app).unwrap();

        assert_eq!(app.tracker.status, TypingStatus::Paused);
        app.handler.handle_leaderboard_toggle(&mut app).unwrap();
        assert_eq!(app.tracker.status, TypingStatus::Resuming);
        app.tracker.type_char('i').unwrap();
        assert_eq!(app.tracker.status, TypingStatus::InProgress);
    }

    #[test]
    fn test_arrows_choose_the_test_until_it_starts() {
        let mut input = Input::new();
        let mut app = App::new(&Config::default());
        app.config.change_mode(Mode::with_time(30)).unwrap();
        app.restart().unwrap();
        for (key, expected) in [
            (KeyCode::Right, Mode::with_time(60)),
            (KeyCode::Right, Mode::with_time(120)),
            (KeyCode::Right, Mode::with_time(15)),
            (KeyCode::Left, Mode::with_time(120)),
            (KeyCode::Up, Mode::with_default_words()),
            (KeyCode::Down, Mode::with_default_time()),
            // a key of the test starts it, and from then on arrows must not throw it away
            (KeyCode::Char('a'), Mode::with_default_time()),
            (KeyCode::Right, Mode::with_default_time()),
            (KeyCode::Up, Mode::with_default_time()),
        ] {
            let event = Event::Key(KeyEvent::new(key, KeyModifiers::NONE));
            handle_event(&mut input, &mut app, event).unwrap();
            assert_eq!(app.config.current_mode(), expected, "{key}");
        }
        assert!(app.tracker.is_typing());
    }

    #[test]
    fn test_record() {
        let record = |wpm, previous| Record { wpm, previous };
        assert!(record(90, Some(89)).is_beaten());
        assert!(!record(90, Some(90)).is_beaten());
        // there is nothing to beat yet
        assert!(!record(90, None).is_beaten());
    }
}
