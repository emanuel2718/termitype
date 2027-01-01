use crate::{
    cli::{Cli, Listing},
    config::Config,
    db::{delete_replays, reset_database},
    keymap::KeyMap,
    persistence::reset_persistence,
    settings::{CONFIG_FILE, SettingsFile},
};
use clap::{CommandFactory, FromArgMatches};
use crossterm::{
    cursor::{SetCursorStyle, Show},
    execute,
    style::{Print, ResetColor},
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use std::{
    io::{self, IsTerminal, Write},
    path::Path,
};

pub mod actions;
pub mod app;
pub mod ascii;
pub mod assets;
pub mod badges;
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
pub mod palette;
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
    let args = parse_args();
    args.validate().map_err(|e| anyhow::anyhow!(e))?;
    if let Some(listing) = args.list {
        let keys = match listing {
            Listing::Keys => SettingsFile::new().read(),
            _ => None,
        };
        let keys = KeyMap::new(&keys.unwrap_or_default().keys);
        // One write for a short listing, including when stdout is line-buffered.
        let mut output = io::BufWriter::new(io::stdout().lock());
        for line in listing.lines(&keys) {
            // whoever reads it may have seen enough, `head` for example
            if writeln!(output, "{line}").is_err() {
                break;
            }
        }
        let _ = output.flush();
        return Ok(());
    }
    logger::init()?;

    if args.reset {
        if !args.yes && !confirm_reset()? {
            println!("Nothing was deleted.");
            return Ok(());
        }
        let count = reset_database()?;
        reset_persistence()?;
        let backup = SettingsFile::new().retire()?;
        println!("[ OK ] {}", describe_reset(count, backup.as_deref()));
        return Ok(());
    }
    if args.delete_replays {
        let count = delete_replays()?;
        println!("[ OK ] Deleted {count} replays. Your results are still there.");
        return Ok(());
    }

    let (config, keys, problems) = Config::new(args)?;
    if config.cli.challenge.is_some() && !config.can_save_results() {
        anyhow::bail!("A badge challenge needs saving. Use --save to enable it for this session.");
    }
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
    let result = result.map(|farewell| {
        if let Some(text) = farewell {
            eprintln!("{text}");
        }
    });
    if let Some(signal) = terminal::stopped_by() {
        if let Err(err) = &result {
            eprintln!("termitype: {err}");
        }
        // what a shell reports for a process that was ended by a signal
        std::process::exit(128 + signal);
    }
    result
}

fn parse_args() -> Cli {
    // Starting a test with the saved settings needs no argument parser.
    let args = std::env::args_os();
    if args.len() <= 1 {
        return Cli::default();
    }
    let mut command = Cli::command();
    if let Some(path) = SettingsFile::new().shown_path() {
        command = command.after_help(format!("Your settings and keys are in {path}"));
    }
    Cli::from_arg_matches(&command.get_matches_from(args)).unwrap_or_else(|err| err.exit())
}

/// Nobody gets the results back, so this is not for those who only wanted other settings
fn confirm_reset() -> anyhow::Result<bool> {
    if !io::stdin().is_terminal() {
        anyhow::bail!(
            "`--reset` deletes all of your results and badges. Add `--yes` if that is fine"
        );
    }
    print!("This deletes all of your results, badges, replays and settings. Go on? [y/N] ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(["y", "yes"].contains(&answer.trim().to_lowercase().as_str()))
}

fn describe_reset(results: usize, backup: Option<&Path>) -> String {
    let results = match results {
        1 => "1 result".to_string(),
        count => format!("{count} results"),
    };
    let mut text = format!("Deleted {results}, all badges, replays and the settings.");
    if let Some(path) = backup {
        text.push_str(&format!(" The old settings are in {}", path.display()));
    }
    text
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
