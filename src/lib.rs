use crate::{
    config::Config,
    db::{delete_replays, reset_database},
    persistence::reset_persistence,
    settings::{CONFIG_FILE, SettingsFile},
};
use clap::Parser;
use crossterm::{
    cursor::{SetCursorStyle, Show},
    execute,
    style::{Print, ResetColor},
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use std::io::{self, Write};

pub mod actions;
pub mod app;
pub mod ascii;
pub mod assets;
pub mod builders;
pub mod cli;
pub mod common;
pub mod config;
pub mod constants;
pub mod db;
pub mod desktop;
pub mod error;
pub mod handler;
pub mod input;
pub mod keymap;
pub mod leaderboard;
pub mod logger;
pub mod menu;
pub mod mistakes;
pub mod modal;
pub mod notifications;
pub mod persistence;
pub mod quotes;
pub mod race;
pub mod replay;
pub mod settings;
pub mod share;
pub mod stats;
pub mod system;
pub mod terminal;
pub mod theme;
pub mod tracker;
pub mod tui;
pub mod variants;

pub mod prelude {
    #[cfg(debug_assertions)]
    pub use crate::log_debug;
    pub use crate::{log_error, log_info, log_warn};
}

pub fn start() -> anyhow::Result<()> {
    // `--help` and `--version` end here and leave no files behind
    let args = cli::Cli::parse();
    args.validate().map_err(|e| anyhow::anyhow!(e))?;
    logger::init()?;

    if args.reset {
        reset_database()?;
        reset_persistence()?;
        SettingsFile::new().retire()?;
        println!("[ OK ] Successfully reset termitype back to default state.");
        return Ok(());
    }
    if args.delete_replays {
        let count = delete_replays()?;
        println!("[ OK ] Deleted {count} replays. Your results are still there.");
        return Ok(());
    }

    let (config, keys, problems) = Config::new(args)?;
    keymap::init(&keys);
    // it stays there after the app is gone
    for problem in &problems {
        log_warn!("{CONFIG_FILE}: {problem}");
        eprintln!("{CONFIG_FILE}: {problem}");
    }
    if let [first, rest @ ..] = problems.as_slice() {
        let more = match rest.len() {
            0 => String::new(),
            count => format!(" (and {count} more)"),
        };
        notifications::warn_at_length(format!("{CONFIG_FILE}: {first}{more}"));
    }

    let guard = TerminalGuard::new(&config)?;
    let result = app::run(&mut terminal::output()?, &config);
    drop(guard);
    let result = result.map(|unsaved| {
        if let Some(reason) = unsaved {
            eprintln!("Your settings were not saved to {CONFIG_FILE}: {reason}");
        }
    });
    if let Some(signal) = terminal::stopped_by() {
        // what a shell reports for a process that was ended by a signal
        std::process::exit(128 + signal);
    }
    result
}

/// Asks for clicks and the wheel, which then do nothing. Most terminals send arrow keys for the wheel
/// otherwise, and those change the settings. Movements of the mouse would only wake us up
#[cfg(unix)]
const CAPTURE_MOUSE: Print<&str> = Print("\x1b[?1000h\x1b[?1006h");
#[cfg(unix)]
const RELEASE_MOUSE: Print<&str> = Print("\x1b[?1006l\x1b[?1000l");
/// Asks for a mark around everything that is pasted, so that it does not look like typing
#[cfg(unix)]
const MARK_PASTES: Print<&str> = Print("\x1b[?2004h");
#[cfg(unix)]
const DO_NOT_MARK_PASTES: Print<&str> = Print("\x1b[?2004l");
// crossterm only knows keys there, and never where they come from
#[cfg(not(unix))]
const MARK_PASTES: Print<&str> = Print("");
#[cfg(not(unix))]
const DO_NOT_MARK_PASTES: Print<&str> = Print("");

#[cfg(not(unix))]
const CAPTURE_MOUSE: crossterm::event::EnableMouseCapture = crossterm::event::EnableMouseCapture;
#[cfg(not(unix))]
const RELEASE_MOUSE: crossterm::event::DisableMouseCapture = crossterm::event::DisableMouseCapture;

/// Prepares the terminal for the app and restores it at the end, no matter how that comes about
struct TerminalGuard;

impl TerminalGuard {
    fn new(config: &Config) -> io::Result<Self> {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // a panic aborts the process, so nothing gets dropped
            Self::restore();
            default_hook(info);
        }));

        enable_raw_mode()?;
        let guard = Self;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            CAPTURE_MOUSE,
            MARK_PASTES,
            config.current_cursor_variant().to_crossterm()
        )?;
        Ok(guard)
    }

    /// This is best effort. If the terminal is gone there is nobody left to tell.
    fn restore() {
        let _ = execute!(
            io::stdout(),
            ResetColor,
            Print(if tui::caret::is_in_use() {
                tui::caret::REMOVE
            } else {
                ""
            }),
            DO_NOT_MARK_PASTES,
            RELEASE_MOUSE,
            LeaveAlternateScreen,
            SetCursorStyle::DefaultUserShape,
            // undoes `Screen::set_terminal_colors`
            Print(tui::colors::restore(tui::colors::BACKGROUND)),
            Print(tui::colors::restore(tui::colors::CURSOR)),
            Show
        );
        let _ = io::stdout().flush();
        let _ = disable_raw_mode();
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        Self::restore();
    }
}
