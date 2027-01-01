use crate::{
    actions::{self, Action},
    badges::{Attempt, Awards, Badge, BadgeState, Collection, Miss},
    builders::lexicon_builder::Lexicon,
    common::script::strokes_per_char,
    config::{Config, Mode},
    constants::{MIN_SECONDS_TO_COUNT, MIN_WORDS_TO_COUNT, db_file},
    db::{BUSY_TIMEOUT, Db, LeaderboardResult, PATIENT_TIMEOUT, Streak, TestSettings},
    describe_reset, desktop,
    error::{AppError, AppResult},
    handler::AppHandler,
    input::{Input, InputContext},
    keymap::{Key, keymap},
    leaderboard::Leaderboard,
    log_debug, log_error,
    menu::{Menu, MenuAction},
    modal::Modal,
    notifications, notify_error, notify_info,
    palette::Palette,
    race::{Goal, History, Opponent, Race},
    replay::Recording,
    settings::CONFIG_FILE,
    stats::Stats,
    terminal::{Event, Events, first_of, is_terminal_app, stopped_by},
    theme,
    tracker::Tracker,
    tui::{
        caret, colors,
        components::{race_track::TrackView, typing_area::TypingView},
        layout,
        renderer::Renderer,
        screen::Screen,
    },
    variants::CursorVariant,
};
use anyhow::Result;
use crossterm::{event::KeyEvent, execute, terminal};
use rand::seq::SliceRandom;
use std::collections::VecDeque;
use std::io::{Write, stdout};
use std::time::{Duration, Instant};

/// Once there are fewer words than this left in a timed test, more are added
const MIN_WORDS_AHEAD: usize = 50;

/// Keys that are pressed this long after the end of a test, or this soon after another one of them,
/// were meant for the test
const DEBOUNCE: Duration = Duration::from_millis(500);
const DEBOUNCE_PAUSE: Duration = Duration::from_millis(350);

/// How long to wait before trying again to save a result
const SAVE_RETRY: Duration = Duration::from_secs(1);

/// Each missed word shows up this often when practicing
const PRACTICE_REPETITIONS: usize = 4;
const MAX_PRACTICE_WORDS: usize = 50;

/// Runs the app until the user quits.
///
/// There is no frame rate. The app sleeps until a key is pressed or until something on screen is
/// due to change by itself, so a key press never waits for a tick, and an idle app does nothing.
///
/// Returns what there is to say once it is gone.
pub fn run(output: &mut impl Write, config: &Config) -> Result<Option<String>> {
    theme::init_from_config(config)?;

    let mut input = Input::new();
    let mut app = App::new(config);
    if let Some(badge) = config.cli.challenge {
        app.start_challenge(badge)?;
    } else if config.cli.badges {
        app.handler.open_badges(&mut app)?;
    } else if config.cli.stats {
        app.handler.handle_stats_toggle(&mut app)?;
    } else if config.cli.leaderboard {
        app.handler.handle_leaderboard_toggle(&mut app)?;
    }
    // it asks the settings before anything moves, as they may change at any time
    let mut renderer = Renderer::new(true);
    let mut desktop = desktop::Watch::new();
    // the size has to be known after we start to listen for changes, or else we could miss one
    let mut events = Events::new()?;
    let (width, height) = terminal::size()?;
    let mut screen = Screen::for_terminal(width, height);
    if is_terminal_app() {
        screen.adapt_to_terminal_app();
    }

    let mut knows_about_caret = false;
    if !app.config.should_hide_animations() {
        ask_for_caret(output)?;
        knows_about_caret = true;
    }
    renderer.render(&mut screen, &mut app);
    screen.flush(output)?;

    log_debug!("The config: {config:?}");

    while !app.should_quit {
        if stopped_by().is_some() {
            app.quit()?;
        }
        let mut needs_redraw = false;
        // A resize and keystrokes can arrive together. Check what is visible before
        // echoing a letter or letting a key act on the test or an open dialog.
        if events.did_resize() {
            let (width, height) = terminal::size()?;
            if (width, height) != (screen.area().width, screen.area().height) {
                screen.resize(width, height);
                app.on_size_warning(layout::is_too_smol(screen.area()));
            }
            // the size of the font may have changed too
            if screen.has_caret() {
                screen.use_caret(cell_size().unwrap_or_default());
            }
            // this is what a new theme of the desktop looks like as well, see `desktop::Watch`
            desktop.acknowledge();
            theme::reload_desktop_theme();
            needs_redraw = true;
        }
        screen.echo(events.pending(), output)?;
        let too_small = layout::is_too_smol(screen.area());
        while !app.should_quit
            && let Some(event) = events.take()
        {
            if too_small && !allowed_during_size_warning(&app, event) {
                continue;
            }
            needs_redraw |= match event {
                Event::Key(key) => handle_key_event(&mut input, &mut app, key)?,
                Event::Pasted(chr) => handle_paste(&mut app, events.pasted(chr))?,
                Event::CanShowImages(false) => false,
                Event::Color(code, color) => {
                    colors::answer(code, color);
                    false
                }
                Event::CanShowImages(true) => {
                    screen.use_caret(cell_size().unwrap_or_default());
                    true
                }
            };
        }

        needs_redraw |= app.tracker.try_metrics_update();
        if app.tracker.check_completion() {
            app.collect_result();
            needs_redraw = true;
        }
        needs_redraw |= app.advance_race();
        needs_redraw |= app.prepare_race(false);
        needs_redraw |= app.did_notifications_change();
        if !app.should_quit
            && let (Some(stats), Some(db)) = (&mut app.stats, &app.db)
        {
            needs_redraw |= stats.advance(db, Duration::from_millis(2));
        }
        needs_redraw |= renderer.is_frame_due(Instant::now());
        if !knows_about_caret && !app.config.should_hide_animations() {
            ask_for_caret(output)?;
            knows_about_caret = true;
        }

        if needs_redraw {
            renderer.render(&mut screen, &mut app);
        }
        screen.move_caret(Instant::now());
        renderer.flush(&mut screen, output)?;

        // the results are on screen already, and keys are ignored for a moment after a test
        if app.should_quit {
            break;
        }
        if app.save_pending_results() | app.prepare_race(true) {
            renderer.render(&mut screen, &mut app);
            renderer.flush(&mut screen, output)?;
        }

        let now = Instant::now();
        renderer.prepare_echo(&mut screen, &app);
        events.wait(first_of([
            app.time_to_next_change(),
            renderer.time_to_next_frame(now),
            screen.time_to_next_move(now),
        ]))?;
    }
    app.finish_saving(&mut events, &mut screen, output)?;
    Ok(app.farewell)
}

/// Asks whether the terminal can show a caret that glides. The answer comes along with the keys, and
/// nobody has to wait for it
fn ask_for_caret(output: &mut impl Write) -> Result<()> {
    if cell_size().is_some() && caret::is_worth_asking() {
        output.write_all(caret::QUESTION.as_bytes())?;
        output.flush()?;
    }
    Ok(())
}

/// The size of a cell in pixels, if the terminal tells
fn cell_size() -> Option<(u16, u16)> {
    let size = terminal::window_size().ok()?;
    let width = size.width.checked_div(size.columns)?;
    let height = size.height.checked_div(size.rows)?;
    (width > 0 && height > 0).then_some((width, height))
}

/// Keep quit shortcuts and terminal replies working while the UI is hidden.
fn allowed_during_size_warning(app: &App, event: Event) -> bool {
    match event {
        Event::Key(key) => is_quit_key(app, key),
        Event::Pasted(_) => false,
        Event::Color(..) | Event::CanShowImages(_) => true,
    }
}

fn is_quit_key(app: &App, key: KeyEvent) -> bool {
    keymap().get(Key::from(&key), app.resolve_input_context()) == Some(&Action::Quit)
}

/// Returns true if the key may have changed something that is visible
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

/// Pasting is fine where something is entered or searched for. Anywhere else it does nothing, and in a
/// test least of all
fn handle_paste(app: &mut App, chars: impl Iterator<Item = char>) -> Result<bool, AppError> {
    let context = app.resolve_input_context();
    if !matches!(
        context,
        InputContext::Modal | InputContext::Palette | InputContext::Menu { searching: true }
    ) {
        return Ok(false);
    }
    // Pasted line breaks and tabs separate words, even in a search.
    let mut text = chars
        .map(|chr| if chr.is_whitespace() { ' ' } else { chr })
        .filter(|chr| !chr.is_control())
        .peekable();
    if text.peek().is_none() || app.handle_debounce() {
        return Ok(false);
    }
    match context {
        InputContext::Palette => app
            .handler
            .handle_palette(app, |palette| palette.type_chars(text))?,
        InputContext::Menu { searching: true } => {
            app.handler.handle_menu_update_search(app, text.collect())?
        }
        InputContext::Modal => {
            for chr in text {
                app.handler.handle_modal_input(app, chr)?;
            }
        }
        _ => unreachable!(),
    }
    Ok(true)
}

#[derive(Debug)]
struct PendingResult {
    result: LeaderboardResult,
    /// None if replays are turned off
    recording: Option<Recording>,
    settings: TestSettings,
    attempt: Option<Attempt>,
    test_id: u64,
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
    pub palette: Option<Palette>,
    pub modal: Option<Modal>,
    pub leaderboard: Option<Leaderboard>,
    /// The stats are open if there are any
    pub stats: Option<Stats>,
    pub badges: BadgeState,
    pub handler: AppHandler,
    pub lexicon: Lexicon,
    pub tracker: Tracker,
    pub typing_view: TypingView,
    pub track_view: TrackView,
    should_quit: bool,
    /// Something about the end, when there is no other place left for it
    farewell: Option<String>,
    /// Preserve the eligibility of custom text while a challenge is active.
    prior_text_seen: bool,
    /// The current test is not the first one with this text
    is_repeated: bool,
    /// How the last result compares to the ones before it. None if it does not count
    pub record: Option<Record>,
    /// The words are those that had mistakes the last time
    is_practice: bool,
    pub race: Option<Race>,
    pub streak: Streak,
    /// Earlier results with these settings. None if they have to be looked up
    history: Option<(TestSettings, History)>,
    needs_race: bool,
    /// Changes with every new test
    test_id: u64,
    /// Results that are not saved yet. More than one only if another program blocks the database
    pending_results: VecDeque<PendingResult>,
    /// Permanent failures are reported again after leaving the alternate screen.
    failed_results: usize,
    /// When to try again. None if nobody tried yet
    retry_at: Option<Instant>,
    last_ignored_key: Option<Instant>,
    /// Number of notifications on screen
    shown_notifications: usize,
    /// What the cursor of the terminal looks like at the moment
    terminal_cursor: CursorVariant,
}

impl App {
    pub fn new(config: &Config) -> Self {
        let lexicon = Lexicon::new(config).unwrap();
        #[allow(unused_mut)]
        let mut tracker = Tracker::new(lexicon.words.clone(), lexicon.mode(config));

        #[cfg(debug_assertions)]
        if config.cli.show_results {
            Self::force_show_results_screen(&mut tracker);
        }

        Self {
            db: None,
            config: config.clone(),
            menu: Menu::new(),
            palette: None,
            modal: None,
            leaderboard: None,
            stats: None,
            badges: BadgeState::default(),
            handler: AppHandler,
            tracker,
            lexicon,
            typing_view: TypingView::default(),
            track_view: TrackView::default(),
            should_quit: false,
            farewell: None,
            is_repeated: false,
            prior_text_seen: false,
            record: None,
            is_practice: false,
            race: None,
            streak: Streak::default(),
            history: None,
            needs_race: true,
            test_id: 0,
            pending_results: VecDeque::new(),
            failed_results: 0,
            retry_at: None,
            last_ignored_key: None,
            shown_notifications: notifications::count(),
            terminal_cursor: config.current_cursor_variant(),
        }
    }

    pub fn quit(&mut self) -> Result<(), AppError> {
        if let Err(err) = self.config.save() {
            log_error!("Could not save the settings: {err}");
            self.farewell = Some(format!(
                "Your settings were not saved to {CONFIG_FILE}: {err}"
            ));
        }
        self.should_quit = true;
        Ok(())
    }

    pub fn delete_replays(&mut self) {
        let Some(db) = self.open_db() else {
            return;
        };
        match db.delete_replays() {
            Ok(mut count) => {
                // A busy database can leave finished runs waiting for a retry.
                // Keep their scores, but never restore a replay after deletion.
                for pending in &mut self.pending_results {
                    if pending.recording.take().is_some() {
                        count += 1;
                    }
                }
                notify_info!(format!("deleted {count} replays"));
            }
            Err(err) => {
                log_error!("DB: Could not delete the replays: {err}");
                notify_error!("could not delete the replays");
            }
        }
        // those that are gone are no opponents any more
        self.history = None;
    }

    /// Deletes everything and quits, as a new user starts from the beginning
    pub fn reset_everything(&mut self) {
        let Some(db) = self.open_db() else {
            return;
        };
        let results = db.reset().map_err(anyhow::Error::from);
        match results.and_then(|count| self.config.reset().map(|backup| (count, backup))) {
            Ok((count, backup)) => {
                self.pending_results.clear();
                self.failed_results = 0;
                self.farewell = Some(describe_reset(count, backup.as_deref()));
                self.should_quit = true;
            }
            Err(err) => {
                log_error!("Could not reset everything: {err}");
                notify_error!("could not reset everything");
            }
        }
    }

    /// Opens the database with the results. Most sessions end before it is needed, so nobody has
    /// to wait for it on startup.
    pub fn open_db(&mut self) -> Option<&mut Db> {
        if let Err(err) = self.try_open_db(BUSY_TIMEOUT) {
            log_error!("DB: Failed to initialize local database with: {err}");
            notify_error!("could not open the database");
            return None;
        }
        self.db.as_mut()
    }

    fn try_open_db(&mut self, timeout: Duration) -> AppResult<&mut Db> {
        // Explicit requests like opening Stats can wait for a short lock. Saves
        // have their own retry schedule, even when they reuse that connection.
        match &mut self.db {
            Some(db) => {
                db.set_busy_timeout(timeout)?;
                Ok(db)
            }
            slot @ None => Ok(slot.insert(Db::with_timeout(db_file(), timeout)?)),
        }
    }

    /// How long nothing changes on screen without a key press. None if nothing ever will
    fn time_to_next_change(&self) -> Option<Duration> {
        // Poll for keys between slices of replay analysis. Closing Stats drops the work.
        if self.db.is_some() && self.stats.as_ref().is_some_and(Stats::is_loading) {
            return Some(Duration::ZERO);
        }
        let next_expiry = if self.config.should_hide_notifications() {
            None
        } else {
            notifications::next_expiry()
        };
        let until_expiry = next_expiry.map(|at| at.saturating_duration_since(Instant::now()));
        let until_move = self
            .race_time()
            .and_then(|(race, elapsed)| race.time_to_next_move(elapsed));
        let until_retry = self
            .retry_at
            .filter(|_| !self.tracker.is_typing())
            .map(|at| at.saturating_duration_since(Instant::now()));
        let until_second = self.tracker.time_to_next_second();
        [until_second, until_expiry, until_move, until_retry]
            .into_iter()
            .flatten()
            .min()
    }

    /// The race and for how long it is going on. None if it is not, or if it is paused
    fn race_time(&self) -> Option<(&Race, Duration)> {
        let race = self.race.as_ref().filter(|_| self.tracker.is_typing())?;
        Some((race, self.tracker.elapsed_time()))
    }

    /// Returns true if anybody in the race moved
    fn advance_race(&mut self) -> bool {
        let Some((race, elapsed)) = self.race_time() else {
            return false;
        };
        // if everybody else is done there is still you, on the way to the end
        let is_too_early = |wait: Duration| !wait.is_zero();
        if race.time_to_next_move(elapsed).is_some_and(is_too_early) {
            return false;
        }
        let position = self.tracker.position();
        self.race
            .as_mut()
            .is_some_and(|race| race.advance(elapsed, position))
    }

    /// Gets everybody to the starting line of the next race. Returns true if there is something new
    /// to show.
    ///
    /// Earlier results may have to be looked up for that. That only happens if `may_look_up` is
    /// set, which is after everything that is known already is on the screen.
    fn prepare_race(&mut self, may_look_up: bool) -> bool {
        if !self.needs_race {
            return false;
        }
        let settings = TestSettings::new(&self.config);
        let is_known = matches!(&self.history, Some((known, _)) if *known == settings);
        if !is_known {
            if !may_look_up {
                return false;
            }
            let history = self.look_up_history(&settings);
            self.history = Some((settings, history));
            // it is not needed again before the end of the test, and until then it is in the way
            if self.leaderboard.is_none() && self.stats.is_none() {
                self.db = None;
            }
        }
        self.needs_race = false;
        if self.tracker.is_complete() || self.is_practice {
            return true;
        }
        let opponent = self.config.current_opponent();
        let contenders = match &self.history {
            Some((_, history)) => opponent.contenders(history),
            None => Vec::new(),
        };
        let goal = Goal::new(self.tracker.mode, self.tracker.length());
        self.race = (!contenders.is_empty()).then(|| {
            let strokes = strokes_per_char(&self.tracker.text);
            let has_track = opponent.has_track();
            Race::new(&contenders, has_track, goal, strokes, &mut rand::rng())
        });
        true
    }

    /// Whether the race is against an earlier run and there is none with these settings
    pub fn has_nobody_to_race(&self) -> bool {
        let opponent = self.config.current_opponent();
        self.race.is_none()
            && !self.needs_race
            && !self.is_practice
            && matches!(opponent, Opponent::Best | Opponent::Last)
    }

    fn look_up_history(&mut self, settings: &TestSettings) -> History {
        // there is no reason to create a database just to find out that it is empty
        if self.db.is_none() && !Db::exists(db_file()) {
            return History::default();
        }
        let known_streak = self.streak;
        let db = if self.pending_results.is_empty() {
            self.open_db()
        } else {
            // A pending save already told us the database is busy. Restarting a
            // test should not immediately block again to look up a ghost.
            self.try_open_db(Duration::ZERO).ok()
        };
        let Some(db) = db else {
            return History::default();
        };
        let streak = db.streak(known_streak);
        let history = db.history(settings);
        match db.badges() {
            Ok(book) => self.update_badges(book),
            Err(err) => log_error!("DB: Could not read badges: {err}"),
        }
        for err in [streak.as_ref().err(), history.as_ref().err()]
            .into_iter()
            .flatten()
        {
            log_error!("DB: Failed to look up earlier results: {err}");
        }
        self.streak = streak.unwrap_or_default();
        history.unwrap_or_default()
    }

    /// Whether the earlier results are known already, even if there are none
    pub const fn knows_history(&self) -> bool {
        self.history.is_some()
    }

    /// The highest speed so far with the current settings
    pub fn best_wpm(&self) -> Option<u16> {
        let (_, history) = self.history.as_ref()?;
        Some(history.best.as_ref()?.wpm)
    }

    pub const fn is_practice(&self) -> bool {
        self.is_practice
    }

    pub(crate) fn is_saving_result(&self) -> bool {
        self.pending_results
            .iter()
            .any(|pending| pending.test_id == self.test_id)
    }

    /// The words of the test that had mistakes
    pub fn missed_words(&self) -> impl Iterator<Item = String> {
        let words = self.tracker.words.iter().filter(|word| word.was_missed);
        words.map(|word| word.target.to_string())
    }

    /// Starts a test with nothing but the words that had mistakes in this one
    pub fn practice_missed_words(&mut self) -> Result<(), AppError> {
        let mut words: Vec<String> = self.missed_words().collect();
        words.sort();
        words.dedup();
        if words.is_empty() {
            notify_info!("no missed words");
            return Ok(());
        }
        let mut rng = rand::rng();
        let mut order: Vec<&str> = words.iter().map(String::as_str).collect();
        let mut text = Vec::new();
        for _ in 0..PRACTICE_REPETITIONS {
            order.shuffle(&mut rng);
            text.extend_from_slice(&order);
        }
        text.truncate(MAX_PRACTICE_WORDS);
        self.lexicon.words = text.join(" ");
        self.is_practice = true;
        self.is_repeated = true;
        self.start_over();
        Ok(())
    }

    /// The one that is selected in the menu, or else the one in use
    pub fn shown_cursor_variant(&self) -> CursorVariant {
        match self.previewed() {
            Some(Action::SetCursorVariant(variant)) => *variant,
            _ => self.config.current_cursor_variant(),
        }
    }

    /// A hidden test waits for the next keystroke, just like closing a menu.
    /// Restoring the window must not unpause a test still behind a dialog.
    fn on_size_warning(&mut self, visible: bool) {
        if visible {
            self.tracker.pause();
        } else if !self.is_anything_open() {
            self.tracker.unpause();
        }
    }

    /// Whether there is something on top of the test
    pub fn is_anything_open(&self) -> bool {
        self.modal.is_some()
            || self.leaderboard.is_some()
            || self.stats.is_some()
            || self.menu.is_open()
            || self.palette.is_some()
    }

    /// What is selected in the menu or in the command palette, if there is a way to show how that looks
    fn previewed(&self) -> Option<&Action> {
        if let Some(palette) = &self.palette {
            return palette.previewed();
        }
        match self.menu.current_item() {
            Some(item) if item.has_preview => match &item.action {
                MenuAction::Action(action) => Some(action),
                _ => None,
            },
            _ => None,
        }
    }

    fn did_notifications_change(&mut self) -> bool {
        let count = notifications::count();
        let did_change = count != self.shown_notifications;
        self.shown_notifications = count;
        did_change && !self.config.should_hide_notifications()
    }

    pub fn type_char(&mut self, chr: char) {
        if self.tracker.is_idle()
            && (self.is_practice
                || self.is_repeated
                || !self.config.can_save_results()
                || !self.config.can_save_replays())
        {
            self.tracker.stop_recording();
        }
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

    pub fn use_own_words(&mut self, words: String) -> Result<(), AppError> {
        let is_new = self.config.cli.words.as_ref() != Some(&words);
        self.config.use_own_words(words);
        self.restart()?;
        if is_new {
            // the text before this one says nothing about it
            self.is_repeated = false;
        }
        Ok(())
    }

    /// Start a fresh challenge without editing the normal test setup, even on quit.
    pub fn start_challenge(&mut self, badge: Badge) -> Result<(), AppError> {
        if !self.config.can_save_results() {
            notify_info!("enable saving to earn badges");
            return Ok(());
        }
        if self.config.challenge.is_none() {
            self.prior_text_seen =
                self.config.has_own_words() && (self.is_repeated || !self.tracker.is_idle());
        }
        self.config.challenge = Some(badge);
        self.badges.focus(badge);
        self.stats = None;
        self.is_repeated = false;
        self.is_practice = false;
        self.lexicon.regenerate(&self.config)?;
        self.start_over();
        Ok(())
    }

    /// Another session or a delayed save can finish the goal too. Explicit
    /// challenges are independent and can still be tried as often as desired.
    pub(crate) fn update_badges(&mut self, book: Collection) {
        if self
            .config
            .badge_goal()
            .is_some_and(|goal| book.earned(goal))
        {
            self.config.finish_badge_goal();
        }
        self.badges.collection = book;
    }

    /// Only announce a goal on a test that can advance it.
    pub(crate) fn active_badge(&self) -> Option<Badge> {
        if self.is_repeated
            || self.is_practice
            || !self.config.can_save_results()
            || self.config.has_own_words()
        {
            return None;
        }
        self.badge_target()
    }

    fn badge_target(&self) -> Option<Badge> {
        self.config
            .challenge
            .or(self.config.badge_goal())
            .filter(|badge| badge.matches(&self.config, self.tracker.length()))
    }

    /// Save every improvement in the case. Only a first or closer near miss
    /// earns a quiet hint outside a challenge or a followed goal.
    pub(crate) fn badge_gap(&self) -> Option<(Badge, Miss)> {
        let result = &self.badges.result;
        if !result.unlocked.is_empty()
            || !self.tracker.is_complete()
            || self.is_practice
            || self.is_saving_result()
        {
            return None;
        }
        let chosen = self.badge_target();
        if let Some(attempt) = &result.attempt {
            let badge = chosen.or_else(|| {
                if self.config.should_hide_notifications() {
                    return None;
                }
                result.improved.iter().copied().find(|&badge| {
                    !self.badges.collection.earned(badge)
                        && badge.gap(&attempt.evidence).is_close(badge)
                })
            })?;
            let gap = badge.gap(&attempt.evidence);
            if gap.earned() {
                return None;
            }
            return Some((badge, Miss::Target(gap)));
        }
        let badge = chosen?;
        let reason = if self.is_repeated {
            "repeat"
        } else if self.tracker.was_paused() {
            "paused"
        } else {
            "not saved"
        };
        Some((badge, Miss::Ineligible(reason)))
    }

    pub fn visible_pins(&self) -> Vec<Badge> {
        self.config.pins().visible(&self.badges.collection)
    }

    /// Before the first pin, this run's awards can be flipped and shared just
    /// like the permanent banner. They never change the user's pin order.
    pub(crate) fn banner_badges(&self) -> Vec<Badge> {
        let mut pins = self.visible_pins();
        if pins.is_empty() {
            pins.extend(
                self.badges
                    .result
                    .unlocked
                    .iter()
                    .copied()
                    .filter(|&badge| self.badges.collection.earned(badge)),
            );
            // The highest award comes first in the announcement. Give it
            // the featured middle slot on a full, unpinned banner.
            if pins.len() == 3 {
                pins.swap(0, 1);
            }
        }
        pins
    }

    /// The middle of a full banner takes pride of place, otherwise the first pin.
    pub fn featured_badge(&self) -> Option<Badge> {
        let pins = self.visible_pins();
        pins.get(usize::from(pins.len() == 3)).copied()
    }

    pub fn redo(&mut self) -> Result<(), AppError> {
        self.is_repeated = true;
        self.start_over();
        Ok(())
    }

    pub fn restart(&mut self) -> Result<(), AppError> {
        // A challenge has its own text. Leaving it must neither spend nor renew
        // the first attempt at somebody's custom passage.
        let has_seen_text = if self.config.challenge.take().is_some() {
            self.prior_text_seen
        } else {
            self.is_repeated || !self.tracker.is_idle()
        };
        self.is_repeated = self.config.has_own_words() && has_seen_text;
        self.is_practice = false;
        self.lexicon.regenerate(&self.config)?;
        self.start_over();
        Ok(())
    }

    fn start_over(&mut self) {
        let mode = if self.is_practice {
            Mode::with_words(self.lexicon.words.split(' ').count())
        } else {
            self.lexicon.mode(&self.config)
        };
        self.tracker.reset(self.lexicon.words.clone(), mode);
        self.record = None;
        self.badges.result = Default::default();
        self.race = None;
        self.needs_race = true;
        self.test_id += 1;
    }

    /// Where the text is from, if it is a quote
    pub fn quote_source(&self) -> Option<&'static str> {
        self.lexicon.source.filter(|_| !self.is_practice)
    }

    pub const fn test_id(&self) -> u64 {
        self.test_id
    }

    /// Decides whether the result of the completed test gets saved
    fn collect_result(&mut self) {
        if let Some(race) = &mut self.race {
            race.finish(self.tracker.elapsed_time(), self.tracker.position());
        }
        if self.is_practice {
            return;
        }
        if !self.config.can_save_results() {
            notify_info!("not saved, saving is off");
            return;
        }
        if self.is_too_short() {
            notify_info!("not saved, too short");
            return;
        }
        if self.tracker.is_afk() {
            notify_info!("not saved, nobody was typing");
            return;
        }
        if self.is_repeated {
            notify_info!("not saved, repeated test");
            return;
        }
        let summary = self.tracker.summary();
        let result = Db::result_from_summary(&self.config, &summary);
        let attempt = Attempt::capture(&self.config, &summary);
        let recording = (self.tracker.is_recording && self.config.can_save_replays())
            .then(|| self.tracker.recording(self.config.has_own_words()));
        if recording.is_some()
            && !self.config.should_hide_notifications()
            && self.config.introduce_replays()
        {
            notifications::explain(
                "saved with a replay, only on this computer. options can turn that off",
            );
        }
        self.pending_results.push_back(PendingResult {
            result,
            recording,
            attempt,
            settings: TestSettings::new(&self.config),
            test_id: self.test_id,
        });
        self.retry_at = None;
    }

    /// Returns true if there was one, because then there is something new to show about it.
    ///
    /// If another program blocks the database, then the result is kept until it is done. Somebody
    /// who is typing must not notice any of that.
    pub fn save_pending_results(&mut self) -> bool {
        let is_early = self.retry_at.is_some_and(|at| Instant::now() < at);
        let is_urgent = self.should_quit;
        if self.pending_results.is_empty() || !is_urgent && (is_early || self.tracker.is_typing()) {
            return false;
        }
        let is_first_try = self.retry_at.take().is_none();
        while let Some(pending) = self.pending_results.pop_front() {
            match self.save(&pending) {
                Ok((record, awards)) => {
                    if let Some(awards) = awards {
                        self.update_badges(awards.collection);
                        if pending.test_id == self.test_id {
                            self.badges.result.unlocked = awards.unlocked;
                            self.badges.result.improved = awards.improved;
                            self.badges.result.attempt = pending.attempt;
                        }
                    }
                    // the next race is against this one, if it was good enough
                    self.history = None;
                    if pending.test_id == self.test_id {
                        self.needs_race = true;
                        self.record = record;
                    }
                }
                Err(err) if err.is_busy() => {
                    if is_first_try && !is_urgent {
                        notify_info!("saving as soon as the database is free");
                    }
                    // Later tests must not overtake this one when the lock is released.
                    self.pending_results.push_front(pending);
                    self.retry_at = Some(Instant::now() + SAVE_RETRY);
                    break;
                }
                Err(err) => {
                    self.failed_results += 1;
                    log_error!("DB: Failed trying to save results with error: {err}");
                    notify_error!("could not save the result")
                }
            }
            if !is_urgent && !self.pending_results.is_empty() {
                // Let input through between commits after a long lock.
                self.retry_at = Some(Instant::now());
                break;
            }
        }
        true
    }

    /// One grace period for the queue, even if several tests were waiting.
    /// A second quit or a termination signal can still end the wait.
    fn finish_saving(
        &mut self,
        events: &mut Events,
        screen: &mut Screen,
        output: &mut impl Write,
    ) -> Result<()> {
        let deadline = Instant::now() + PATIENT_TIMEOUT;
        self.save_pending_results();
        if !self.pending_results.is_empty() && stopped_by().is_none() {
            Renderer::render_saving(screen);
            screen.flush(output)?;
            'wait: while !self.pending_results.is_empty() {
                while let Some(event) = events.take() {
                    if let Event::Key(key) = event
                        && is_quit_key(self, key)
                    {
                        break 'wait;
                    }
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() || stopped_by().is_some() {
                    break;
                }
                events.wait(Some(remaining.min(Duration::from_millis(100))))?;
                self.save_pending_results();
            }
        }
        let lost = self.pending_results.len() + self.failed_results;
        if lost > 0 {
            let message = if lost == 1 {
                "1 result was not saved.".to_string()
            } else {
                format!("{lost} results were not saved.")
            };
            log_error!("DB: {message}");
            if let Some(farewell) = &self.farewell {
                anyhow::bail!("{message}\n{farewell}");
            }
            anyhow::bail!("{message}");
        }
        Ok(())
    }

    fn save(&mut self, pending: &PendingResult) -> AppResult<(Option<Record>, Option<Awards>)> {
        let db = self.try_open_db(Duration::ZERO)?;
        let wpm = pending.result.wpm;
        let record = match db.best_wpm(&pending.settings) {
            Ok(previous) => Some(Record { wpm, previous }),
            Err(err) if err.is_busy() => return Err(err),
            Err(_) => None,
        };
        let awards = db.save_run(
            pending.result.clone(),
            pending.recording.as_ref(),
            pending.attempt.as_ref(),
        )?;
        Ok((record, awards))
    }

    fn is_too_short(&self) -> bool {
        const MIN_TIME_FOR_SAVING: usize = if cfg!(debug_assertions) {
            1
        } else {
            MIN_SECONDS_TO_COUNT
        };
        const MIN_WORDS_FOR_SAVING: usize = if cfg!(debug_assertions) {
            1
        } else {
            MIN_WORDS_TO_COUNT
        };
        match self.config.current_mode() {
            Mode::Time(duration) => duration < MIN_TIME_FOR_SAVING,
            Mode::Words(count) => count < MIN_WORDS_FOR_SAVING,
            // see `common::quote`
            Mode::Quote(_) => false,
        }
    }

    // TODO: do this cleanly
    pub(crate) fn try_preview(&mut self) -> Result<(), AppError> {
        let theme = match self.previewed() {
            Some(Action::SetTheme(name)) => Some(name),
            _ => None,
        };
        match theme {
            Some(name) => theme::set_as_preview_theme(name)?,
            None => theme::cancel_theme_preview(),
        }
        // in the command palette there may be something else next to a cursor
        let variant = self.shown_cursor_variant();
        if variant != self.terminal_cursor {
            let _ = execute!(stdout(), variant.to_crossterm());
            self.terminal_cursor = variant;
        }
        Ok(())
    }

    pub(crate) fn restore_cursor_style(&mut self) {
        use crossterm::execute;
        use std::io::stdout;

        let current_variant = self.config.current_cursor_variant();
        let _ = execute!(stdout(), current_variant.to_crossterm());
        self.terminal_cursor = current_variant;
    }

    // NOTE(ema): this is order dependet which can be dangerous and confusing.
    // For example, if we put the modal `if` after the menu check it will never reach the modal if
    // we opened the modal from the menu (as in this case we, currently, keep the menu open.
    fn resolve_input_context(&self) -> InputContext {
        if self.modal.is_some() {
            InputContext::Modal
        } else if self.leaderboard.as_ref().is_some_and(|l| l.is_open()) {
            InputContext::Leaderboard
        } else if self.stats.is_some() {
            InputContext::Stats
        } else if self.palette.is_some() {
            InputContext::Palette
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

    /// Whether to ignore a key, because it still was meant for the test that just ended. Nobody
    /// stops typing right when the time is up.
    fn handle_debounce(&mut self) -> bool {
        let is_recent = |at: Option<Instant>, limit| at.is_some_and(|at| at.elapsed() < limit);
        let should_ignore = self.tracker.is_complete()
            && (is_recent(self.tracker.end_time, DEBOUNCE)
                || is_recent(self.last_ignored_key, DEBOUNCE_PAUSE));
        self.last_ignored_key = should_ignore.then(Instant::now);
        should_ignore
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
    use crate::{
        config::{Config, ModeKind, Setting},
        menu::MenuContext,
        quotes::QuoteLength,
        race::Caste,
        tracker::TypingStatus,
    };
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
        press(&mut app, KeyCode::Char('s'));
        assert!(app.tracker.is_paused());

        press(&mut app, KeyCode::Esc);
        assert!(app.palette.is_none() && app.tracker.is_resuming());

        app.handler.handle_input(&mut app, ' ').unwrap();
    }

    #[test]
    fn test_toggling_leaderboard_should_pause_game() {
        let mut app = app_with_db("hello");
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
    fn test_the_stats_lead_to_the_leaderboard() {
        let mut app = app_with_db("hello");
        app.stats = Some(Stats::default());
        app.handler.handle_leaderboard_toggle(&mut app).unwrap();
        assert!(app.stats.is_none() && app.leaderboard.is_some());
        app.handler.handle_leaderboard_toggle(&mut app).unwrap();
        assert!(app.stats.is_none() && app.leaderboard.is_none());
        // and the other way around
        app.handler.handle_leaderboard_toggle(&mut app).unwrap();
        app.handler.handle_stats_toggle(&mut app).unwrap();
        assert!(app.stats.is_some() && app.leaderboard.is_none());
    }

    #[test]
    fn a_locked_history_never_leaves_an_invisible_overlay() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.db");
        let mut app = app_with_db("hello");
        app.db = Some(Db::open(&path, Duration::ZERO).unwrap());
        let writer = rusqlite::Connection::open(&path).unwrap();
        app.type_char('h');
        writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
        app.handler.handle_leaderboard_open(&mut app).unwrap();
        assert!(app.leaderboard.is_none());
        app.handler.open_badges(&mut app).unwrap();
        assert!(app.stats.is_none());
        assert!(!app.tracker.is_paused());
        writer.execute_batch("ROLLBACK").unwrap();

        app.handler.handle_stats_toggle(&mut app).unwrap();
        app.handler.open_badges(&mut app).unwrap();
        app.badges.slot = Some(1);
        writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
        app.handler.handle_leaderboard_toggle(&mut app).unwrap();
        assert_eq!(app.resolve_input_context(), InputContext::Stats);
        assert_eq!(app.stats.as_ref().unwrap().page, crate::stats::Page::Badges);
        assert_eq!(app.badges.slot, Some(1));
        assert!(app.tracker.is_paused());
        writer.execute_batch("ROLLBACK").unwrap();
        app.handler.handle_leaderboard_toggle(&mut app).unwrap();
        assert!(app.badges.slot.is_none());
        writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
        app.handler.handle_stats_toggle(&mut app).unwrap();
        assert_eq!(app.resolve_input_context(), InputContext::Leaderboard);
        assert!(app.tracker.is_paused());
        writer.execute_batch("ROLLBACK").unwrap();
        app.handler.handle_stats_toggle(&mut app).unwrap();
        assert_eq!(app.resolve_input_context(), InputContext::Stats);
        app.handler.handle_stats_close(&mut app).unwrap();
        assert!(!app.tracker.is_paused());
    }

    #[test]
    fn test_the_leaderboard_closes_the_menu() {
        let mut app = app_with_db("hello");
        app.handler
            .handle_menu_open(&mut app, MenuContext::Root)
            .unwrap();
        app.handler.handle_menu_shortcut(&mut app, 'l').unwrap();
        assert!(app.leaderboard.is_some() && !app.menu.is_open());
        app.handler.handle_leaderboard_toggle(&mut app).unwrap();
        assert!(!app.is_anything_open());
    }

    #[test]
    fn test_arrows_choose_the_test_until_it_starts() {
        let mut app = App::new(&Config::default());
        app.config.change_mode(Mode::with_time(30)).unwrap();
        app.restart().unwrap();
        for (key, expected) in [
            (KeyCode::Up, Mode::Time(60)),
            (KeyCode::Right, Mode::with_default_words()),
            (KeyCode::Down, Mode::Words(25)),
            (KeyCode::Right, Mode::Quote(QuoteLength::Any)),
            (KeyCode::Up, Mode::Quote(QuoteLength::Short)),
            (KeyCode::Up, Mode::Quote(QuoteLength::Medium)),
            (KeyCode::Up, Mode::Quote(QuoteLength::Long)),
            (KeyCode::Down, Mode::Quote(QuoteLength::Medium)),
            // Modes wrap in both directions and remember their own lengths.
            (KeyCode::Right, Mode::Time(60)),
            (KeyCode::Left, Mode::Quote(QuoteLength::Medium)),
            (KeyCode::Left, Mode::Words(25)),
            (KeyCode::Left, Mode::Time(60)),
        ] {
            press(&mut app, key);
            assert_eq!(app.config.current_mode(), expected, "{key}");
        }
        press(&mut app, KeyCode::Char('a'));
        for key in [KeyCode::Right, KeyCode::Left, KeyCode::Up, KeyCode::Down] {
            press(&mut app, key);
            assert_eq!(app.config.current_mode(), Mode::Time(60));
        }
        assert!(app.tracker.is_typing());
    }

    #[test]
    fn test_length_limits_keep_the_same_text() {
        let mut app = App::new(&Config::default());
        for (key, mode) in [
            (KeyCode::Down, Mode::Time(15)),
            (KeyCode::Up, Mode::Time(120)),
            (KeyCode::Down, Mode::Words(10)),
            (KeyCode::Up, Mode::Words(100)),
            (KeyCode::Down, Mode::Quote(QuoteLength::Any)),
            (KeyCode::Up, Mode::Quote(QuoteLength::Long)),
        ] {
            app.config.change_mode(mode).unwrap();
            app.restart().unwrap();
            let id = app.test_id();
            press(&mut app, key);
            assert_eq!(app.test_id(), id, "{mode:?}");
            assert_eq!(app.config.current_mode(), mode);
        }
    }

    #[test]
    fn test_arrows_from_custom_lengths() {
        let mut app = App::new(&Config::default());
        for (mode, shorter, longer) in [
            (Mode::Time(45), Mode::Time(30), Mode::Time(60)),
            (Mode::Words(5), Mode::Words(5), Mode::Words(10)),
            (Mode::Words(200), Mode::Words(100), Mode::Words(200)),
        ] {
            for (key, expected) in [(KeyCode::Down, shorter), (KeyCode::Up, longer)] {
                app.config.change_mode(mode).unwrap();
                app.restart().unwrap();
                press(&mut app, key);
                assert_eq!(app.config.current_mode(), expected, "{mode:?} {key}");
            }
        }
    }

    #[test]
    fn test_arrows_keep_your_own_words() {
        let mut input = Input::new();
        let mut app = app_with_db("zebra yak");
        for key in [KeyCode::Right, KeyCode::Left, KeyCode::Up, KeyCode::Down] {
            let event = KeyEvent::new(key, KeyModifiers::NONE);
            handle_key_event(&mut input, &mut app, event).unwrap();
            assert_eq!(app.lexicon.words, "zebra yak");
        }
        // it takes a choice in the menu
        app.handler.handle_set_words(&mut app, 25).unwrap();
        assert_eq!(app.tracker.words.len(), 25);
    }

    fn press(app: &mut App, code: KeyCode) {
        let event = KeyEvent::new(code, KeyModifiers::NONE);
        handle_key_event(&mut Input::new(), app, event).unwrap();
    }

    fn run_command(app: &mut App, name: &str) {
        app.handler.handle_command_palette_open(app).unwrap();
        for chr in name.chars() {
            press(app, KeyCode::Char(chr));
        }
        press(app, KeyCode::Enter);
    }

    #[test]
    fn test_enter_does_nothing_if_nothing_was_found() {
        let mut app = app_with_db("one two");
        run_command(&mut app, "klingon");
        assert!(app.palette.is_some());
        assert_eq!(app.lexicon.words, "one two");
    }

    #[test]
    fn only_a_valid_duration_can_leave_the_menu_or_palette() {
        for palette in [false, true] {
            let mut app = App::new(&Config::default());
            if palette {
                run_command(&mut app, "time custom");
            } else {
                for key in [KeyCode::Esc, KeyCode::Char('t'), KeyCode::Char('c')] {
                    press(&mut app, key);
                }
            }
            for c in "600".chars() {
                press(&mut app, KeyCode::Char(c));
            }
            press(&mut app, KeyCode::Enter);
            assert!(app.is_anything_open());
            assert_eq!(app.config.current_mode(), Mode::Time(30));
            press(&mut app, KeyCode::Backspace);
            press(&mut app, KeyCode::Enter);
            assert!(!app.is_anything_open());
            assert_eq!(app.config.current_mode(), Mode::Time(60));
        }
    }

    #[test]
    fn custom_lines_keep_the_current_test_and_results() {
        for palette in [false, true] {
            for completed in [false, true] {
                let mut app = app_with_db("one two");
                if completed {
                    finish(&mut app, "one two");
                    app.tracker.end_time = Instant::now().checked_sub(DEBOUNCE);
                } else {
                    app.type_char('o');
                }
                let id = app.test_id();
                if palette {
                    run_command(&mut app, "lines custom");
                } else {
                    for key in [KeyCode::Esc, KeyCode::Char('n'), KeyCode::Char('c')] {
                        press(&mut app, key);
                    }
                }
                press(&mut app, KeyCode::Char('8'));
                press(&mut app, KeyCode::Enter);
                assert!(!app.is_anything_open());
                assert_eq!(app.config.current_line_count(), 8);
                assert_eq!(app.test_id(), id);
                assert_eq!(app.tracker.is_complete(), completed);
                assert_eq!(
                    app.tracker.typed_text,
                    if completed { "one two" } else { "o" }
                );
            }
        }
    }

    #[test]
    fn custom_text_has_the_same_visible_words_from_cli_and_paste() {
        let source = "cafe\u{301}\t\u{200b} が\r\n한";
        let mut config = Config::default();
        config.apply_cli_args(crate::cli::Cli {
            words: Some(source.into()),
            ..Default::default()
        });
        let mut runtime = App::new(&Config::default());
        run_command(&mut runtime, "your own words");
        handle_paste(&mut runtime, source.chars()).unwrap();
        press(&mut runtime, KeyCode::Enter);
        for app in [App::new(&config), runtime] {
            assert_eq!(app.config.current_mode(), Mode::Words(3));
            assert_eq!(app.tracker.text, "café が 한");
            assert_eq!(app.lexicon.words, app.tracker.text);
        }
    }

    #[test]
    fn test_own_words_at_runtime() {
        let mut app = app_with_db("one two");
        app.config.change_mode(Mode::with_time(30)).unwrap();
        app.restart().unwrap();
        app.type_char('x');
        run_command(&mut app, "your own words");
        assert!(app.modal.is_some() && app.tracker.is_paused());
        handle_paste(&mut app, "zebra\nyak ñu".chars()).unwrap();
        press(&mut app, KeyCode::Enter);
        assert!(app.modal.is_none());
        assert_eq!(app.lexicon.words, "zebra yak ñu");
        assert!(!app.is_repeated);

        // the settings that change nothing do not throw away what is typed
        app.type_char('z');
        for setting in [Setting::Numbers, Setting::Symbols] {
            app.handler
                .handle_toggle_setting(&mut app, setting)
                .unwrap();
        }
        let spanish = "spanish".to_string();
        app.handler.handle_set_language(&mut app, spanish).unwrap();
        assert!(app.tracker.is_typing());

        // nothing entered, nothing changed
        run_command(&mut app, "custom time");
        press(&mut app, KeyCode::Enter);
        assert!(app.modal.is_none() && app.config.has_own_words());
        assert!(!app.tracker.is_paused());
    }

    #[test]
    fn test_deleting_and_resetting_need_a_yes() {
        let words = "one two three four five six seven eight nine ten";
        let mut app = app_with_db(words);
        finish(&mut app, words);
        assert!(app.save_pending_results());
        let replays = |app: &App| app.db.as_ref().unwrap().replay_count();
        let results = |app: &App| app.db.as_ref().unwrap().stats().unwrap().tests.len();
        assert_eq!((results(&app), replays(&app)), (1, 1));
        app.last_ignored_key = None;
        app.tracker.reset("a".to_string(), Mode::with_words(1));

        run_command(&mut app, "delete all replays");
        press(&mut app, KeyCode::Esc);
        assert_eq!(replays(&app), 1);
        run_command(&mut app, "delete all replays");
        press(&mut app, KeyCode::Enter);
        assert_eq!((results(&app), replays(&app)), (1, 0));

        run_command(&mut app, "reset everything");
        press(&mut app, KeyCode::Esc);
        assert!(!app.should_quit && results(&app) == 1);
        run_command(&mut app, "reset everything");
        press(&mut app, KeyCode::Enter);
        assert_eq!(results(&app), 0);
        assert!(app.should_quit && app.farewell.unwrap().starts_with("Deleted 1 result,"));
    }

    fn app_with_db(words: &str) -> App {
        let mut config = Config::default();
        let count = words.split(' ').count();
        config.change_mode(Mode::with_words(count)).unwrap();
        config.cli.words = Some(words.to_string());
        let mut app = App::new(&config);
        app.db = Some(Db::new_in_memory().unwrap());
        app
    }

    fn finish(app: &mut App, text: &str) {
        for chr in text.chars() {
            app.type_char(chr);
        }
        assert!(app.tracker.check_completion());
        app.collect_result();
    }

    #[test]
    fn test_the_best_run_is_what_comes_next() {
        let words = "one two three four five six seven eight nine ten";
        let mut app = app_with_db(words);
        app.config.change_opponent(Opponent::Best);
        assert!(
            !app.prepare_race(false),
            "it must not wait for the database"
        );
        assert!(!app.has_nobody_to_race(), "nobody knows yet");
        assert!(app.prepare_race(true));
        assert!(app.race.is_none(), "there is nobody yet");
        assert!(app.has_nobody_to_race());
        assert!(!app.prepare_race(true));

        finish(&mut app, words);
        assert!(app.save_pending_results());
        let record = app.record.expect("the first run should have been saved");
        assert_eq!(record.previous, None);
        assert!(app.prepare_race(true));
        assert_eq!(app.best_wpm(), Some(record.wpm));
        assert_eq!(app.streak.days, 1);

        app.restart().unwrap();
        // now it is known already
        assert!(app.prepare_race(false));
        assert!(!app.has_nobody_to_race());
        let race = app.race.as_ref().unwrap();
        assert_eq!(race.racers.len(), 1);
        assert!(race.racers[0].is_ghost && !race.has_track);
    }

    #[test]
    fn test_quotes_are_saved_with_their_length_and_language() {
        let mut app = app_with_db("one two");
        app.config.change_language("german".to_string());
        app.config.toggle(&Setting::Numbers).unwrap();
        app.handler
            .handle_set_quote(&mut app, QuoteLength::Short)
            .unwrap();
        assert!(app.quote_source().is_some());
        let text = app.lexicon.words.clone();
        assert!(!app.config.adds(Setting::Numbers), "it is as in the book");
        finish(&mut app, &text);
        assert!(app.save_pending_results());

        app.config.change_language("latin".to_string());
        app.restart().unwrap();
        let text = app.lexicon.words.clone();
        finish(&mut app, &text);
        assert!(app.save_pending_results());

        let stats = app.db.as_ref().unwrap().stats().unwrap();
        let tests = stats.tests.iter();
        let results: Vec<_> = tests
            .map(|test| (test.length, stats.languages[test.language].as_str()))
            .collect();
        let length = (ModeKind::Quote, QuoteLength::Short as usize);
        assert_eq!(results, [(length, "german"), (length, "english")]);
    }

    #[test]
    fn test_own_words_count_once() {
        let words = "one two three four five six seven eight nine ten";
        let mut app = app_with_db(words);
        // nobody has typed any of it yet
        app.restart().unwrap();
        finish(&mut app, words);
        assert!(app.save_pending_results());
        for _ in 0..2 {
            app.restart().unwrap();
            finish(&mut app, &words.replace("two", "twx"));
            assert!(!app.save_pending_results());
        }
        // not even if it was something else in between
        app.practice_missed_words().unwrap();
        assert!(app.is_practice());
        app.restart().unwrap();
        app.restart().unwrap();
        finish(&mut app, words);
        assert!(!app.save_pending_results());

        // other words are new ones
        app.handler.handle_set_words(&mut app, 10).unwrap();
        let text = app.lexicon.words.clone();
        finish(&mut app, &text);
        assert!(app.save_pending_results());
        app.restart().unwrap();
        let text = app.lexicon.words.clone();
        finish(&mut app, &text);
        assert!(app.save_pending_results());
    }

    #[test]
    fn test_own_words_count_once_even_if_the_first_try_was_given_up() {
        let words = "one two three four five six seven eight nine ten";
        let mut app = app_with_db(words);
        app.type_char('o');
        app.restart().unwrap();
        finish(&mut app, words);
        assert!(!app.save_pending_results());
    }

    #[test]
    fn a_size_warning_waits_for_the_next_key_and_respects_the_menu() {
        let mut app = app_with_db("one two");
        app.on_size_warning(true);
        app.on_size_warning(false);
        assert!(app.tracker.is_idle());
        app.type_char('o');
        app.on_size_warning(true);
        assert!(app.tracker.is_paused());
        app.on_size_warning(false);
        assert!(app.tracker.is_resuming());
        app.type_char('n');
        assert!(app.tracker.is_typing());
        app.handler.handle_command_palette_open(&mut app).unwrap();
        app.on_size_warning(true);
        app.on_size_warning(false);
        assert!(app.tracker.is_paused());
    }

    #[test]
    fn size_warning_blocks_typing_and_hidden_controls() {
        let mut app = app_with_db("one two");
        let key = |code| Event::Key(KeyEvent::from(code));
        let ctrl = |chr| Event::Key(KeyEvent::new(KeyCode::Char(chr), KeyModifiers::CONTROL));
        for event in [key(KeyCode::Char('o')), key(KeyCode::Esc), ctrl('p')] {
            assert!(!allowed_during_size_warning(&app, event));
        }
        assert!(allowed_during_size_warning(&app, ctrl('c')));
        assert!(allowed_during_size_warning(
            &app,
            Event::CanShowImages(true)
        ));
        assert!(allowed_during_size_warning(
            &app,
            Event::Color(10, (1, 2, 3))
        ));

        app.type_char('o');
        assert!(!allowed_during_size_warning(&app, key(KeyCode::Tab)));
        app.handler.handle_command_palette_open(&mut app).unwrap();
        assert!(!allowed_during_size_warning(&app, Event::Pasted('字')));
        assert!(!allowed_during_size_warning(&app, key(KeyCode::Enter)));
        assert!(allowed_during_size_warning(&app, ctrl('z')));
    }

    #[test]
    fn test_pasting_only_works_where_something_is_entered() {
        let mut input = Input::new();
        let mut app = app_with_db("one two");
        assert!(!handle_paste(&mut app, "one".chars()).unwrap());
        assert!(app.tracker.is_idle());
        app.type_char('o');
        assert!(!handle_paste(&mut app, "n".chars()).unwrap());
        assert_eq!(app.tracker.typed_text, "o");

        let ctrl_p = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL);
        handle_key_event(&mut input, &mut app, ctrl_p).unwrap();
        assert!(handle_paste(&mut app, "theme\ndracu\tla".chars()).unwrap());
        assert_eq!(app.palette.unwrap().query(), "theme dracu la");
    }

    #[test]
    fn pasted_search_uses_the_whole_chunk_and_never_runs_commands() {
        let mut app = app_with_db("one two");
        app.handler.handle_command_palette_open(&mut app).unwrap();
        let prefix = "猫".repeat(1024);
        assert!(handle_paste(&mut app, prefix.chars()).unwrap());
        assert!(handle_paste(&mut app, "\tother\ntext\u{7f}".chars()).unwrap());
        let palette = app.palette.as_mut().unwrap();
        assert_eq!(palette.query(), format!("{prefix} other text"));
        palette.clear();
        assert!(handle_paste(&mut app, "theme dracula".chars()).unwrap());
        let palette = app.palette.as_ref().unwrap();
        assert!(!palette.is_empty());
        assert_eq!(palette.query(), "theme dracula");
        assert!(app.tracker.is_idle());
    }

    #[test]
    fn stats_keeps_its_connection_until_the_replays_are_ready() {
        let mut app = app_with_db("one two three four five six seven eight nine ten");
        finish(&mut app, "one two three four five six seven eight nine ten");
        app.save_pending_results();
        app.handler.handle_stats_toggle(&mut app).unwrap();
        assert!(app.prepare_race(true));
        assert_eq!(app.time_to_next_change(), Some(Duration::ZERO));
        let stats = app.stats.as_mut().unwrap();
        assert!(stats.advance(app.db.as_ref().unwrap(), Duration::MAX));
        assert!(!stats.is_loading());
        assert_ne!(app.time_to_next_change(), Some(Duration::ZERO));
        app.handler.handle_stats_close(&mut app).unwrap();
        assert!(app.stats.is_none());
    }

    #[test]
    fn visiting_badges_keeps_the_loading_report_and_its_filter() {
        use crate::stats::{Page, Range};
        use KeyCode::{Char, Esc, Tab};

        let mut app = App::new(&Config::default());
        app.db = Some(Db::new_in_memory().unwrap());
        app.start_challenge(Badge::Anchor).unwrap();
        badge_run(&mut app, 900);
        assert!(app.save_pending_results());
        app.restart().unwrap();
        app.handler.handle_stats_toggle(&mut app).unwrap();
        let mut input = Input::new();
        let mut send = |app: &mut App, code| {
            handle_key_event(&mut input, app, KeyEvent::new(code, KeyModifiers::NONE)).unwrap();
        };
        for key in [Tab, Char('r'), Char('b'), Char('r'), Char('l')] {
            send(&mut app, key);
        }
        let stats = app.stats.as_mut().unwrap();
        assert_eq!(stats.page, Page::Badges);
        assert!(stats.is_loading());
        assert!(stats.advance(app.db.as_ref().unwrap(), Duration::MAX));
        for key in [Esc, Char('b'), Esc] {
            send(&mut app, key);
        }
        let stats = app.stats.as_ref().unwrap();
        assert_eq!(stats.page, Page::Keys);
        assert_eq!(stats.filter.range, Range::Quarter);
        assert_eq!(stats.filter.language, None);
        assert!(!stats.is_loading());
        assert_eq!(stats.report.typing.tests, 1);

        app.handler.handle_stats_close(&mut app).unwrap();
        app.handler.open_badges(&mut app).unwrap();
        let case = app.stats.as_ref().unwrap();
        assert_eq!(case.page, Page::Badges);
        assert!(case.tests.is_empty() && !case.is_loading());
    }

    #[test]
    fn deleting_replays_also_covers_results_waiting_to_be_saved() {
        let words = "one two three four five six seven eight nine ten";
        let mut app = app_with_db(words);
        finish(&mut app, words);
        assert!(app.pending_results[0].recording.is_some());
        app.delete_replays();
        assert!(app.save_pending_results());
        let db = app.db.as_ref().unwrap();
        assert_eq!(db.stats().unwrap().tests.len(), 1);
        assert_eq!(db.replay_count(), 0);
    }

    fn badge_run(app: &mut App, count: usize) {
        let seconds = app.tracker.mode.value() as u64;
        let text = "word ".repeat(count / 5 + 100);
        app.tracker
            .reset(text.clone(), Mode::Time(seconds as usize));
        for c in text.chars().take(count - 1) {
            app.tracker.type_char(c).unwrap();
        }
        app.tracker.start_time = Some(Instant::now() - Duration::from_millis(seconds * 1000 - 500));
        app.tracker
            .type_char(text.chars().nth(count - 1).unwrap())
            .unwrap();
        app.tracker.start_time = Some(Instant::now() - Duration::from_secs(seconds));
        assert!(app.tracker.check_completion());
        assert_eq!(app.tracker.summary().counted_strokes, count);
        app.collect_result();
    }

    #[test]
    fn badge_challenge_restores_settings_and_only_rewards_saved_runs() {
        let mut cfg = Config::default();
        cfg.use_own_words("these words must still be here".into());
        cfg.change_language("french".into());
        cfg.toggle(&Setting::Symbols).unwrap();
        cfg.toggle(&Setting::SaveReplays).unwrap();
        let mut app = App::new(&cfg);
        app.db = Some(Db::new_in_memory().unwrap());
        app.start_challenge(Badge::OneK).unwrap();
        assert!(Badge::OneK.matches(&app.config, app.tracker.length()));
        assert_ne!(app.lexicon.words, cfg.own_words().unwrap());
        badge_run(&mut app, 999);
        assert!(app.save_pending_results());
        assert!(!app.badges.collection.earned(Badge::OneK));
        assert_eq!(app.record.unwrap().wpm, 200);
        app.start_challenge(Badge::OneK).unwrap();
        badge_run(&mut app, 1000);
        assert!(app.save_pending_results());
        assert_eq!(app.badges.result.unlocked, [Badge::OneK]);
        assert_eq!(app.db.as_ref().unwrap().replay_count(), 0);
        app.restart().unwrap();
        assert_eq!(app.config.current_mode(), cfg.current_mode());
        assert!(app.config.is_enabled(Setting::Symbols));
        assert_eq!(app.lexicon.words, cfg.own_words().unwrap());
        assert!(!app.is_repeated);
        assert!(app.badges.result.unlocked.is_empty());
        app.type_char('t');
        app.start_challenge(Badge::Shift).unwrap();
        assert!(Badge::Shift.matches(&app.config, app.tracker.length()));
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.active_badge(), Some(Badge::Shift));
        app.restart().unwrap();
        assert!(app.is_repeated);
        app.start_challenge(Badge::Anchor).unwrap();
        app.redo().unwrap();
        badge_run(&mut app, 900);
        assert!(!app.save_pending_results());
        app.start_challenge(Badge::Anchor).unwrap();
        app.config.toggle(&Setting::SaveResults).unwrap();
        badge_run(&mut app, 900);
        assert!(!app.save_pending_results());
        assert!(!app.badges.collection.earned(Badge::Anchor));
    }

    #[test]
    fn the_palette_can_start_each_badge_challenge_by_id() {
        let mut app = App::new(&Config::default());
        for badge in Badge::all() {
            run_command(&mut app, &format!("challenge {}", badge.id()));
            assert_eq!(app.active_badge(), Some(badge));
            assert!(app.palette.is_none());
            press(&mut app, KeyCode::Tab);
            assert!(app.config.challenge.is_none());
        }
    }

    #[test]
    fn followed_quill_uses_the_passage_not_the_quote_length_setting() {
        let mut cfg = Config::default();
        cfg.change_mode(Mode::Quote(QuoteLength::Any)).unwrap();
        cfg.change_language("french".into());
        cfg.follow_badge(Some(Badge::Quill));
        let mut app = App::new(&cfg);
        for (n, active) in [(300, None), (301, Some(Badge::Quill))] {
            app.tracker.reset("é".repeat(n), Mode::Words(1));
            assert_eq!(app.active_badge(), active);
        }
        app.redo().unwrap();
        assert_eq!(app.active_badge(), None);
        app.start_challenge(Badge::Quill).unwrap();
        assert_eq!(app.config.current_mode(), Mode::Quote(QuoteLength::Long));
        assert_eq!(app.config.test_language(), "french");
        assert_eq!(app.active_badge(), Some(Badge::Quill));
        assert!(app.quote_source().is_some());
    }

    #[test]
    fn from_trials_to_a_fresh_prompt_and_back_to_the_original_text() {
        use KeyCode::{Char, Enter, Left, Tab, Up};
        let mut app = app_with_db("keep this text");
        app.config.change_language("french".into());
        app.config.toggle(&Setting::SaveReplays).unwrap();
        app.handler.open_badges(&mut app).unwrap();
        press(&mut app, Up);
        assert_eq!(app.badges.selected, Badge::Pulse);
        press(&mut app, Left);
        assert_eq!(app.badges.selected, Badge::Prompt);
        press(&mut app, Char('f'));
        press(&mut app, Enter);
        assert_eq!(app.config.badge_goal(), Some(Badge::Prompt));
        assert_eq!(app.active_badge(), Some(Badge::Prompt));
        let text = app.lexicon.words.clone();
        assert_eq!(text.len(), 300);
        app.redo().unwrap();
        finish(&mut app, &text);
        assert!(!app.save_pending_results());
        assert_eq!(
            app.badge_gap(),
            Some((Badge::Prompt, Miss::Ineligible("repeat")))
        );
        app.tracker.end_time = Some(Instant::now() - DEBOUNCE);
        press(&mut app, Char('t'));
        assert_ne!(app.lexicon.words, text);
        let fresh = app.lexicon.words.clone();
        finish(&mut app, &fresh);
        assert!(app.save_pending_results());
        assert_eq!(app.badges.result.unlocked, [Badge::Prompt]);
        assert_eq!(app.config.badge_goal(), None);
        assert_eq!(app.badges.collection.completed(), 0);
        assert!(app.visible_pins().is_empty());
        assert_eq!(app.banner_badges(), [Badge::Prompt]);
        app.tracker.end_time = Some(Instant::now() - DEBOUNCE);
        press(&mut app, Tab);
        assert_eq!(app.lexicon.words, "keep this text");
        assert!(!app.is_repeated);
        app.start_challenge(Badge::Quill).unwrap();
        assert_eq!(app.config.test_language(), "french");
        assert!(app.quote_source().is_some());
        app.start_challenge(Badge::Prompt).unwrap();
        assert!(app.quote_source().is_none());
        press(&mut app, Tab);
        assert_eq!(app.lexicon.words, "keep this text");
    }

    #[test]
    fn open_badges_inspects_the_near_miss_from_an_ordinary_test() {
        let mut cfg = Config::default();
        cfg.change_mode(Mode::Time(60)).unwrap();
        let mut app = App::new(&cfg);
        app.db = Some(Db::new_in_memory().unwrap());
        badge_run(&mut app, 349);
        assert!(app.save_pending_results());
        assert!(app.badges.result.unlocked.is_empty());
        assert_eq!(app.badge_gap().unwrap().0, Badge::Iris);
        app.handler.open_badges(&mut app).unwrap();
        assert_eq!(app.badges.selected, Badge::Iris);
    }

    #[test]
    fn badge_hints_only_mark_improvements_and_chosen_targets() {
        let mut cfg = Config::default();
        cfg.change_mode(Mode::Time(15)).unwrap();
        let mut app = App::new(&cfg);
        app.db = Some(Db::new_in_memory().unwrap());
        let run = |app: &mut App, count| {
            badge_run(app, count);
            assert!(app.save_pending_results());
            app.badge_gap().map(|(badge, miss)| {
                assert_eq!(badge, Badge::Bolt);
                miss.describe()
            })
        };
        for (count, expected) in [
            (145, None),
            (147, Some("3 strokes short")),
            (147, None),
            (146, None),
            (148, Some("2 strokes short")),
        ] {
            app.restart().unwrap();
            assert_eq!(run(&mut app, count).as_deref(), expected);
        }
        app.config.toggle(&Setting::ShowNotifications).unwrap();
        app.restart().unwrap();
        assert_eq!(run(&mut app, 149), None);
        app.config.follow_badge(Some(Badge::Bolt));
        app.restart().unwrap();
        assert_eq!(run(&mut app, 106).as_deref(), Some("44 strokes short"));
        app.restart().unwrap();
        assert_eq!(run(&mut app, 156), None);
        assert_eq!(app.config.badge_goal(), None);
        assert_eq!(app.banner_badges(), [Badge::Bolt]);
        assert!(app.visible_pins().is_empty());
        app.handler.share_banner(&mut app).unwrap();
        assert!(
            app.badges
                .result
                .preview
                .as_deref()
                .unwrap()
                .ends_with("Bolt  124.8 wpm · 15s en")
        );

        app.restart().unwrap();
        assert_eq!(app.active_badge(), None);
        assert!(app.banner_badges().is_empty());
        assert_eq!(run(&mut app, 106), None);
        app.start_challenge(Badge::Bolt).unwrap();
        assert_eq!(app.active_badge(), Some(Badge::Bolt));
        assert_eq!(run(&mut app, 106).as_deref(), Some("44 strokes short"));
        assert_eq!(app.badges.collection.0[&Badge::Bolt].evidence.strokes, 156);
    }

    #[test]
    fn unpinned_badges_can_be_flipped_and_shared_in_banner_order() {
        use crate::variants::ResultsVariant;
        use Badge::*;

        let mut app = App::new(&Config::default());
        app.db = Some(Db::new_in_memory().unwrap());
        app.config.change_results_variant(ResultsVariant::Banner);
        app.start_challenge(Bolt).unwrap();
        badge_run(&mut app, 375);
        assert!(app.save_pending_results());
        assert_eq!(app.badges.result.unlocked, [Eclipse, Rocket, Bolt]);
        assert_eq!(app.banner_badges(), [Rocket, Eclipse, Bolt]);
        assert!(app.visible_pins().is_empty());
        app.handler.flip_banner(&mut app).unwrap();
        assert!(app.badges.result.flipped);
        assert!(crate::share::describe_banner(&app).ends_with(
            "Rocket  300.0 wpm · 15s en\nEclipse  300.0 wpm · 15s en\nBolt  300.0 wpm · 15s en"
        ));
        app.handler.open_badges(&mut app).unwrap();
        assert_eq!(app.badges.selected, Eclipse);
        app.config.set_pins("bolt".parse().unwrap());
        assert_eq!(app.banner_badges(), [Bolt]);
        assert!(!crate::share::describe_banner(&app).contains("Eclipse"));
    }

    #[test]
    fn a_full_banner_only_changes_after_an_explicit_badge_replacement() {
        use Badge::*;
        use KeyCode::{Char, Down, Enter, Esc, Left, Right};
        let mut app = App::new(&Config::default());
        app.db = Some(Db::new_in_memory().unwrap());
        app.start_challenge(OneK).unwrap();
        badge_run(&mut app, 1000);
        assert!(app.save_pending_results());
        app.config.set_pins("1k,zero,iris".parse().unwrap());
        app.start_challenge(Bolt).unwrap();
        badge_run(&mut app, 150);
        assert!(app.save_pending_results());
        app.tracker.end_time = Some(Instant::now() - DEBOUNCE);
        assert_eq!(app.visible_pins(), [OneK, Zero, Iris]);
        assert_eq!(app.banner_badges(), [OneK, Zero, Iris]);
        press(&mut app, Char('a'));
        assert_eq!(app.badges.selected, Bolt);
        for key in [Char('p'), Char('p'), Down, Char('f'), Left] {
            press(&mut app, key);
        }
        assert_eq!(app.badges.selected, Bolt);
        assert_eq!(app.config.badge_goal(), None);
        assert_eq!(app.badges.slot, Some(2));
        press(&mut app, Esc);
        assert!(app.badges.slot.is_none());
        assert_eq!(app.visible_pins(), [OneK, Zero, Iris]);
        for key in [Char('p'), Right, Enter] {
            press(&mut app, key);
        }
        assert_eq!(app.visible_pins(), [OneK, Bolt, Iris]);
        assert_eq!(app.featured_badge(), Some(Bolt));
        assert!(app.tracker.is_complete());
        press(&mut app, Esc);
        assert!(app.stats.is_none());
    }

    #[test]
    fn badge_case_to_banner_to_a_slower_run() {
        use crate::{stats::Page, variants::ResultsVariant};
        use KeyCode::{Char, Down, Enter, Esc, Tab};
        let mut cfg = Config::default();
        cfg.change_mode(Mode::Time(60)).unwrap();
        let mut app = App::new(&cfg);
        app.db = Some(Db::new_in_memory().unwrap());
        let finish = |app: &mut App, count| {
            badge_run(app, count);
            assert!(app.save_pending_results());
            // The last keystrokes of the test no longer debounce the results.
            app.tracker.end_time = Some(Instant::now() - DEBOUNCE);
        };

        run_command(&mut app, "banner name");
        for c in "Mo".chars() {
            press(&mut app, Char(c));
        }
        press(&mut app, Enter);
        assert_eq!(app.config.banner_name(), "Mo");
        run_command(&mut app, "badges");
        assert_eq!(app.stats.as_ref().unwrap().page, Page::Badges);
        press(&mut app, Char(' '));
        assert_eq!(app.badges.selected, Badge::OneK);
        press(&mut app, Char('f'));
        press(&mut app, Enter);
        assert_eq!(app.active_badge(), Some(Badge::OneK));
        assert!(app.stats.is_none());
        finish(&mut app, 999);
        assert!(app.badge_gap().is_none());
        assert_eq!(app.banner_badges(), [Badge::Zero, Badge::Iris]);
        assert_eq!(app.config.badge_goal(), Some(Badge::OneK));
        let closest = &app.badges.collection.0[&Badge::OneK];
        assert_eq!(
            Badge::OneK.gap(&closest.evidence).describe(),
            "1 stroke short"
        );
        press(&mut app, Char('t'));
        assert!(app.tracker.is_idle());
        finish(&mut app, 1000);
        assert_eq!(app.badges.result.unlocked, [Badge::OneK]);
        assert_eq!(app.config.badge_goal(), None);
        assert!(app.visible_pins().is_empty());
        press(&mut app, Char('a'));
        press(&mut app, Char('p'));
        press(&mut app, KeyCode::Right);
        press(&mut app, Char('p'));
        press(&mut app, Char('1'));
        assert_eq!(app.visible_pins(), [Badge::Zero, Badge::OneK]);
        assert_eq!(app.config.badge_goal(), None);
        press(&mut app, KeyCode::Right);
        assert_eq!(app.badges.selected, Badge::Rocket);
        press(&mut app, KeyCode::Up);
        press(&mut app, Down);
        assert_eq!(app.badges.selected, Badge::Rocket);
        assert_eq!(app.stats.as_ref().unwrap().page, Page::Badges);
        press(&mut app, Esc);
        app.handler.handle_stats_toggle(&mut app).unwrap();
        press(&mut app, KeyCode::Right);
        press(&mut app, Char('b'));
        assert_eq!(app.stats.as_ref().unwrap().page, Page::Badges);
        press(&mut app, Esc);
        let report = app.stats.as_ref().unwrap();
        assert_eq!(report.page, Page::Keys);
        assert_eq!(report.tests.len(), 2);
        press(&mut app, Esc);
        press(&mut app, Char('b'));
        assert_eq!(app.config.current_results_variant(), ResultsVariant::Banner);
        press(&mut app, Char('f'));
        assert!(app.badges.result.flipped);
        press(&mut app, Tab);
        assert!(!app.badges.result.flipped);
        assert!(app.config.challenge.is_none());
        finish(&mut app, 640);
        assert_eq!(app.badge_gap(), None);
        assert!(app.badges.result.unlocked.is_empty());
        assert_eq!(app.badges.collection.0[&Badge::OneK].evidence.strokes, 1000);
        assert_eq!(app.record.unwrap().wpm, 128);
        assert_eq!(app.record.unwrap().previous, Some(200));

        // No personal info, unrelated records, test text or local dates.
        press(&mut app, Char('s'));
        let expected = "termitype · local records\nMo\nnow  128 wpm · 100% accuracy\nZero  199.8 wpm · 60s en\n1K  200.0 wpm · 60s en";
        assert_eq!(app.badges.result.preview.as_deref(), Some(expected));
        app.config.set_banner_name("Different".into());
        assert_eq!(app.badges.result.preview.as_deref(), Some(expected));
        press(&mut app, Esc);
        assert!(app.badges.result.preview.is_none() && !app.menu.is_open());
    }

    #[test]
    fn delayed_badge_save_after_tab_has_no_late_reveal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.db");
        let mut app = App::new(&Config::default());
        app.db = Some(Db::open(&path, Duration::ZERO).unwrap());
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        app.config.follow_badge(Some(Badge::Anchor));
        app.start_challenge(Badge::Anchor).unwrap();
        badge_run(&mut app, 900);
        assert!(app.save_pending_results());
        assert!(app.is_saving_result());
        assert!(!app.badges.collection.earned(Badge::Anchor));
        assert_eq!(app.config.badge_goal(), Some(Badge::Anchor));
        app.restart().unwrap();
        other.execute_batch("ROLLBACK").unwrap();
        app.retry_at = Some(Instant::now());
        assert!(app.save_pending_results());
        assert!(app.badges.collection.earned(Badge::Anchor));
        assert_eq!(app.config.badge_goal(), None);
        assert!(app.badges.result.unlocked.is_empty());
        assert!(app.badges.result.attempt.is_none());
        assert_eq!(app.db.as_ref().unwrap().stats().unwrap().tests.len(), 1);
    }

    #[test]
    fn queued_challenges_award_in_order_and_only_reveal_the_current_run() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.db");
        let mut app = App::new(&Config::default());
        app.db = Some(Db::open(&path, Duration::ZERO).unwrap());
        let writer = rusqlite::Connection::open(&path).unwrap();
        writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        app.start_challenge(Badge::Anchor).unwrap();
        badge_run(&mut app, 900);
        assert!(app.save_pending_results());
        app.start_challenge(Badge::OneK).unwrap();
        app.handler
            .handle_disable_setting(&mut app, Setting::SaveReplays)
            .unwrap();
        badge_run(&mut app, 1000);
        assert!(app.save_pending_results());
        assert_eq!(app.pending_results.len(), 2);
        assert!(app.badges.result.unlocked.is_empty());
        writer.execute_batch("ROLLBACK").unwrap();

        app.retry_at = Some(Instant::now());
        assert!(app.save_pending_results());
        assert!(app.badges.collection.earned(Badge::Anchor));
        assert!(!app.badges.collection.earned(Badge::OneK));
        assert!(app.badges.result.unlocked.is_empty());
        assert!(app.is_saving_result());
        assert!(app.save_pending_results());
        assert!(!app.is_saving_result());
        assert!(app.badges.result.unlocked.contains(&Badge::OneK));
        assert!(!app.badges.result.unlocked.contains(&Badge::Anchor));
        let db = app.db.as_ref().unwrap();
        assert_eq!(db.badges().unwrap(), app.badges.collection);
        assert_eq!(db.replay_count(), 1);
        assert_eq!(db.stats().unwrap().tests.len(), 2);
    }

    #[test]
    fn test_results_wait_for_a_database_in_use() {
        let words = "one two three four five six seven eight nine ten";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.db");
        let mut app = app_with_db(words);
        app.db = Some(Db::open(&path, Duration::ZERO).unwrap());
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();

        finish(&mut app, words);
        assert!(app.save_pending_results());
        assert_eq!(app.pending_results.len(), 1);
        assert!(app.is_saving_result());
        assert!(
            app.time_to_next_change()
                .is_some_and(|time| time <= SAVE_RETRY)
        );
        assert!(!app.save_pending_results(), "too early");

        // the next test goes on without any of that
        app.restart().unwrap();
        assert!(!app.is_saving_result());
        app.type_char('o');
        app.retry_at = Some(Instant::now());
        assert!(!app.save_pending_results());
        other.execute_batch("ROLLBACK").unwrap();
        app.restart().unwrap();
        assert!(app.save_pending_results());
        assert!(app.pending_results.is_empty());
        assert!(app.record.is_none(), "it belongs to the last test");
        let count = "SELECT COUNT(*) FROM results JOIN replays ON result_id = results.id";
        assert_eq!(other.query_row(count, [], |row| row.get(0)), Ok(1));
    }

    #[test]
    fn pending_results_stay_in_order_and_yield_between_commits() {
        let words = "one two three four five six seven eight nine ten";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.db");
        let mut app = app_with_db(words);
        app.db = Some(Db::open(&path, Duration::ZERO).unwrap());
        let writer = rusqlite::Connection::open(&path).unwrap();
        writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        finish(&mut app, words);
        assert!(app.save_pending_results());
        let second = format!("{words} eleven");
        app.use_own_words(second.clone()).unwrap();
        finish(&mut app, &second);
        assert!(app.save_pending_results());
        assert_eq!(app.pending_results.len(), 2);
        writer.execute_batch("ROLLBACK").unwrap();
        app.retry_at = Some(Instant::now());
        assert!(app.save_pending_results());
        assert_eq!(app.pending_results.len(), 1);
        assert!(app.is_saving_result());
        assert_eq!(app.time_to_next_change(), Some(Duration::ZERO));
        assert!(app.save_pending_results());
        assert!(!app.is_saving_result());
        let db = app.db.as_ref().unwrap();
        assert_eq!(db.replay_count(), 2);
        let stats = db.stats().unwrap();
        assert_eq!(stats.tests[0].length.1, 10);
        assert_eq!(stats.tests[1].length.1, 11);
        assert_eq!(app.failed_results, 0);
    }

    #[test]
    fn opting_out_drops_the_buffer_and_never_saves_half_a_replay() {
        let words = "one two three four five six seven eight nine ten";
        for setting in [Setting::SaveReplays, Setting::SaveResults] {
            let mut app = app_with_db(words);
            app.type_char('x');
            app.tracker.backspace().unwrap();
            assert!(!app.tracker.replay.is_empty());
            app.handler
                .handle_disable_setting(&mut app, setting.clone())
                .unwrap();
            app.type_char('z');
            app.tracker.backspace().unwrap();
            assert!(app.tracker.replay.is_empty());
            assert_eq!(app.tracker.mistakes.iter().count(), 0);
            app.handler
                .handle_enable_setting(&mut app, setting)
                .unwrap();
            finish(&mut app, words);
            assert!(app.pending_results[0].recording.is_none());
            assert!(app.save_pending_results());
            let next = format!("{words} eleven");
            app.use_own_words(next.clone()).unwrap();
            finish(&mut app, &next);
            assert!(app.pending_results[0].recording.is_some());
            assert!(app.save_pending_results());
            let db = app.db.as_ref().unwrap();
            assert_eq!(db.replay_count(), 1);
            assert_eq!(db.stats().unwrap().tests.len(), 2);
        }
    }

    /// The ghost needs the recorded run, even if nobody did when the best result was looked up
    #[test]
    fn test_choosing_a_ghost_later() {
        let words = "one two three four five six seven eight nine ten";
        let mut app = app_with_db(words);
        finish(&mut app, words);
        assert!(app.save_pending_results());
        let replay = app.tracker.replay.clone();
        assert_eq!(app.config.current_opponent(), Opponent::Nobody);
        app.restart().unwrap();
        assert!(app.prepare_race(true));
        assert!(app.race.is_none());

        for opponent in [Opponent::Best, Opponent::Last] {
            app.handler.handle_set_opponent(&mut app, opponent).unwrap();
            app.prepare_race(true);
            assert!(app.race.as_ref().unwrap().racers[0].is_ghost);
            let (_, history) = app.history.as_ref().unwrap();
            for run in [&history.best, &history.last] {
                assert_eq!(run.as_ref().unwrap().replay.as_ref(), Some(&replay));
            }
        }
    }

    #[test]
    fn test_replays_can_be_turned_off() {
        let words = "one two three four five six seven eight nine ten";
        for is_enabled in [true, false] {
            let mut app = app_with_db(words);
            app.config.change_opponent(Opponent::Best);
            if !is_enabled {
                let setting = Setting::SaveReplays;
                app.handler
                    .handle_disable_setting(&mut app, setting)
                    .unwrap();
            }
            finish(&mut app, words);
            assert!(app.save_pending_results());
            let settings = TestSettings::new(&app.config);
            let best = app.db.as_ref().unwrap().history(&settings).unwrap().best;
            assert_eq!(best.unwrap().replay.is_some(), is_enabled);
            // the ghost is still there, it only moves at a steady speed
            app.restart().unwrap();
            app.prepare_race(true);
            assert!(app.race.as_ref().unwrap().racers[0].is_ghost);
        }
    }

    /// Everybody gets to know about it, but only once
    #[test]
    fn test_replays_are_introduced() {
        let words = "one two three four five six seven eight nine ten";
        let is_introduced = |app: &mut App| {
            notifications::clear_notifications();
            app.is_repeated = false;
            finish(app, words);
            let all = notifications::get_active_notifications();
            all.iter().any(|one| one.message.contains("with a replay"))
        };
        let mut app = app_with_db(words);
        app.config.toggle(&Setting::SaveReplays).unwrap();
        assert!(!is_introduced(&mut app), "there is nothing to tell");
        app.restart().unwrap();
        app.config.toggle(&Setting::SaveReplays).unwrap();
        assert!(is_introduced(&mut app));
        app.restart().unwrap();
        assert!(!is_introduced(&mut app));
    }

    #[test]
    fn test_choosing_an_opponent() {
        let mut app = app_with_db("one two");
        let opponent = Opponent::Bot(Caste::Queen);
        app.handler.handle_set_opponent(&mut app, opponent).unwrap();
        assert!(app.prepare_race(true));
        assert_eq!(app.race.as_ref().unwrap().racers[0].name, "queen");
        // nobody moves before the test starts, and nothing has to wake up for it
        assert!(app.race_time().is_none());
        app.type_char('o');
        assert!(app.race_time().is_some());
        app.tracker.pause();
        assert!(app.race_time().is_none());

        app.handler
            .handle_set_opponent(&mut app, Opponent::Nobody)
            .unwrap();
        app.prepare_race(true);
        assert!(app.race.is_none());
    }

    #[test]
    fn test_you_go_on_after_everybody_else_is_done() {
        let mut app = app_with_db("one two");
        let opponent = Opponent::Bot(Caste::Queen);
        app.handler.handle_set_opponent(&mut app, opponent).unwrap();
        app.prepare_race(true);
        app.type_char('o');
        let race = app.race.as_mut().unwrap();
        race.advance(Duration::from_secs(60), 1);
        assert_eq!(race.racers[0].place, Some(1));

        assert!(!app.advance_race(), "nobody moved");
        for (chr, position) in "ne tw".chars().zip(2..) {
            app.type_char(chr);
            assert!(app.advance_race());
            assert_eq!(app.race.as_ref().unwrap().position, position);
        }
    }

    #[test]
    fn test_practice_missed_words() {
        let mut app = app_with_db("one two three four five six seven eight nine ten");
        app.prepare_race(true);
        finish(&mut app, "one twx three fxur five six seven eight nine ten");
        assert!(app.save_pending_results());
        let missed: Vec<String> = app.missed_words().collect();
        assert_eq!(missed, ["two", "four"]);

        app.practice_missed_words().unwrap();
        assert!(app.is_practice());
        let words: Vec<&str> = app.lexicon.words.split(' ').collect();
        assert_eq!(words.len(), 2 * PRACTICE_REPETITIONS);
        assert!(words.iter().all(|word| missed.iter().any(|m| m == word)));
        assert_eq!(app.tracker.words.len(), words.len());

        // it does not count, and the next test is a normal one again
        let text = app.lexicon.words.clone();
        finish(&mut app, &text);
        assert!(!app.save_pending_results());
        app.restart().unwrap();
        assert!(!app.is_practice());
        assert!(app.lexicon.words.ends_with("nine ten"));
    }

    /// Whoever types on after the end must not start something with one of these keys
    #[test]
    fn test_keys_after_the_end_are_ignored() {
        let mut app = app_with_db("one");
        finish(&mut app, "one");
        assert!(app.handle_debounce());
        app.tracker.end_time = Instant::now().checked_sub(DEBOUNCE);
        assert!(app.handle_debounce(), "still typing");
        app.last_ignored_key = Instant::now().checked_sub(DEBOUNCE_PAUSE);
        assert!(!app.handle_debounce());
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
