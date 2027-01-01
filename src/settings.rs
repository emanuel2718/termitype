//! The settings in `config.toml`, which belongs to the user.
//!
//! Whoever wants to can edit it, and the menu does nothing else: it changes the values in there and
//! leaves everything around them as it is. So there is only one place to look at. What is wrong in it
//! never keeps the app from starting, and is never overwritten by accident either.

use crate::{
    ascii, assets, badges,
    builders::lexicon_builder::LexiconBuilder,
    common::filesystem::config_dir,
    config::{ConfigState, find_theme},
    constants::{
        MAX_CUSTOM_LINE_COUNT, MAX_CUSTOM_TIME, MAX_CUSTOM_WORD_COUNT, MIN_CUSTOM_LINE_COUNT,
        MIN_CUSTOM_TIME, MIN_CUSTOM_WORD_COUNT,
    },
    desktop,
    keymap::UserKeys,
    persistence::write_atomically,
    variants::{CursorVariant, ResultsVariant},
};
use std::{
    fs, io,
    ops::RangeInclusive,
    path::{Path, PathBuf},
};
use toml_edit::{DocumentMut, Item, Value};

pub const CONFIG_FILE: &str = "config.toml";
/// Where the old one goes when the settings are reset
const BACKUP_FILE: &str = "config.toml.bak";

const INTRODUCTION: &str = "\
# The settings of termitype. What you change in the menu is saved here too, and your comments stay.
# Options on the command line only count for one session.
# https://github.com/emanuel2718/termitype/blob/main/docs/config.md
";

const KEYS_EXAMPLE: &str = "
# Your own keys. The menu has a list of all keys, and the link above their names in here
# [keys]
# random_theme = \"f2\"
#
# [keys.results]
# copy = [\"c\", \"y\"]
";

/// One setting: how it is called, what a new file says about it, and how it gets in and out
struct Entry {
    key: &'static str,
    comment: &'static str,
    read: fn(&mut ConfigState, &Value) -> Result<(), String>,
    write: fn(&ConfigState) -> Value,
}

macro_rules! switch {
    ($key:literal, $comment:literal, $field:ident) => {
        Entry {
            key: $key,
            comment: $comment,
            read: |state, value| set(&mut state.$field, boolean(value)),
            write: |state| state.$field.into(),
        }
    };
    // for what is stored the other way around
    ($key:literal, $comment:literal, not $field:ident) => {
        Entry {
            key: $key,
            comment: $comment,
            read: |state, value| set(&mut state.$field, boolean(value).map(|on| !on)),
            write: |state| (!state.$field).into(),
        }
    };
}

/// In the order of a new file
const ENTRIES: &[Entry] = &[
    Entry {
        key: "mode",
        comment: "\n# The test: \"time\", \"words\" or \"quote\", and how long each of them is",
        read: |state, value| set(&mut state.kind, text(value).and_then(str::parse)),
        write: |state| state.kind.name().into(),
    },
    Entry {
        key: "time",
        comment: "",
        read: |state, value| {
            set(
                &mut state.time,
                number(value, MIN_CUSTOM_TIME..=MAX_CUSTOM_TIME),
            )
        },
        write: |state| integer(state.time),
    },
    Entry {
        key: "words",
        comment: "",
        read: |state, value| {
            state.words = number(value, MIN_CUSTOM_WORD_COUNT..=MAX_CUSTOM_WORD_COUNT)?;
            Ok(())
        },
        write: |state| integer(state.words),
    },
    Entry {
        key: "quote",
        comment: "# \"any\", \"short\", \"medium\" or \"long\"",
        read: |state, value| set(&mut state.quote, text(value).and_then(str::parse)),
        write: |state| state.quote.name().into(),
    },
    Entry {
        key: "language",
        comment: "",
        read: |state, value| {
            let name = text(value)?;
            if !LexiconBuilder::has_language(name) {
                return Err(format!("there is no '{name}'"));
            }
            state.language = Some(name.to_string());
            Ok(())
        },
        write: |state| state.language.as_deref().unwrap_or_default().into(),
    },
    switch!("punctuation", "", punctuation),
    switch!("numbers", "", numbers),
    switch!("symbols", "", symbols),
    Entry {
        key: "race",
        comment: "# \"nobody\", \"best\", \"last\", \"rival\", \"colony\", or a bot such as \"worker\"",
        read: |state, value| set(&mut state.race, text(value).and_then(str::parse)),
        write: |state| state.race.name().into(),
    },
    Entry {
        key: "theme",
        comment: "\n# The looks",
        read: read_theme,
        write: |state| state.theme.as_deref().unwrap_or_default().into(),
    },
    Entry {
        key: "cursor",
        comment: "",
        read: |state, value| {
            state.cursor_variant = variant(value, CursorVariant::all(), CursorVariant::value)?;
            Ok(())
        },
        write: |state| state.cursor_variant.value().into(),
    },
    Entry {
        key: "lines",
        comment: "",
        read: |state, value| {
            let count = number(value, MIN_CUSTOM_LINE_COUNT..=MAX_CUSTOM_LINE_COUNT)?;
            state.lines = count as u8;
            Ok(())
        },
        write: |state| integer(state.lines.into()),
    },
    Entry {
        key: "results",
        comment: "# \"graph\", \"neofetch\", \"minimal\" or \"banner\"",
        read: |state, value| {
            state.results_variant = variant(value, ResultsVariant::all(), ResultsVariant::value)?;
            Ok(())
        },
        write: |state| state.results_variant.value().into(),
    },
    Entry {
        key: "ascii",
        comment: "",
        read: |state, value| {
            let name = text(value)?;
            // looking for those of the user takes longer, and most of the time it is a bundled one
            state.ascii = Some(if assets::get_ascii(name).is_some() {
                name.to_string()
            } else {
                ascii::find_ascii(name).ok_or_else(|| format!("there is no '{name}'"))?
            });
            Ok(())
        },
        write: |state| state.ascii.as_deref().unwrap_or_default().into(),
    },
    Entry {
        key: "banner_name",
        comment: "# Optional name for your results banner. Blank displays typist.",
        read: |state, value| {
            set(
                &mut state.banner_name,
                text(value).and_then(badges::banner_name),
            )
        },
        write: |state| state.banner_name.as_str().into(),
    },
    Entry {
        key: "badge_pins",
        comment: "# Up to three earned badges in order, e.g. \"bolt,1k,iris\"",
        read: |state, value| set(&mut state.badge_pins, text(value).and_then(str::parse)),
        write: |state| state.badge_pins.value().into(),
    },
    Entry {
        key: "badge_goal",
        comment: "# A badge to follow until earned, or \"none\"",
        read: |state, value| set(&mut state.badge_goal, text(value).and_then(badges::goal)),
        write: |state| state.badge_goal.map_or("none", badges::Badge::id).into(),
    },
    switch!("show_badges", "# Pinned badges in Neofetch", not hide_badges),
    switch!("live_wpm", "", not hide_live_wpm),
    switch!("notifications", "", not hide_notifications),
    switch!("animations", "", not hide_animations),
    switch!("hostname", "", not hide_hostname),
    switch!("save_results", "\n# What stays on this computer", not no_save),
    switch!("save_replays", "", not no_replays),
];

/// What the file says. Whatever is missing or wrong is as it would be without a file
#[derive(Debug, Default)]
pub struct Settings {
    pub state: ConfigState,
    pub keys: UserKeys,
    /// What is wrong, one line for each
    pub problems: Vec<String>,
}

/// Where the settings are. Without a path nothing is ever saved, which is what tests want
#[derive(Debug, Default, Clone)]
pub struct SettingsFile {
    path: Option<PathBuf>,
}

impl SettingsFile {
    pub fn new() -> Self {
        Self::at(config_dir().ok().map(|dir| dir.join(CONFIG_FILE)))
    }

    pub const fn at(path: Option<PathBuf>) -> Self {
        Self { path }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The path as people write it, for example `~/.config/termitype/config.toml`
    pub fn shown_path(&self) -> Option<String> {
        let path = self.path()?;
        let home = std::env::var_os("HOME").filter(|home| !home.is_empty());
        let below_home = home.and_then(|home| path.strip_prefix(home).ok());
        Some(match below_home {
            Some(rest) => format!("~/{}", rest.display()),
            None => path.display().to_string(),
        })
    }

    /// None if there is no such file yet
    pub fn read(&self) -> Option<Settings> {
        let path = self.path.as_ref()?;
        match fs::read_to_string(path) {
            Ok(text) => Some(parse(&text).unwrap_or_else(|problem| Settings {
                problems: vec![format!(
                    "{problem}. Using defaults. Changes to settings won't be saved"
                )],
                ..Settings::default()
            })),
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => Some(Settings {
                problems: vec![format!("could not be read: {err}")],
                ..Settings::default()
            }),
        }
    }

    pub fn create(&self, state: &ConfigState) -> io::Result<()> {
        match &self.path {
            Some(path) => write_atomically(path, new_file(state).as_bytes()),
            None => Ok(()),
        }
    }

    /// Changes these settings and nothing else. The file is read again for that, as somebody may have
    /// changed something else in the meantime: the user, or another copy of the app.
    pub fn save(&self, state: &ConfigState, keys: &[&str]) -> io::Result<()> {
        let Some(path) = self.path.as_ref().filter(|_| !keys.is_empty()) else {
            return Ok(());
        };
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => new_file(&ConfigState::default()),
            Err(err) => return Err(err),
        };
        let mut document = text
            .parse::<DocumentMut>()
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, describe(&err, &text)))?;
        for entry in ENTRIES.iter().filter(|entry| keys.contains(&entry.key)) {
            replace(&mut document, entry.key, (entry.write)(state));
        }
        let changed = document.to_string();
        if changed == text {
            return Ok(());
        }
        write_atomically(path, changed.as_bytes())
    }

    /// Makes space for a new one. Somebody may have put a lot of work into it, so it is not deleted.
    /// Returns where it is now, or None if there was none
    pub fn retire(&self) -> io::Result<Option<PathBuf>> {
        let Some(path) = &self.path else {
            return Ok(None);
        };
        let backup = path.with_file_name(BACKUP_FILE);
        match fs::rename(path, &backup) {
            Ok(()) => Ok(Some(backup)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }
}

/// An error means that this is no TOML at all
fn parse(text: &str) -> Result<Settings, String> {
    let document: DocumentMut = text.parse().map_err(|err| describe(&err, text))?;
    let mut settings = Settings::default();
    for (key, item) in document.iter() {
        if key == "keys" {
            read_keys(&mut settings, item);
            continue;
        }
        let Some(entry) = ENTRIES.iter().find(|entry| entry.key == key) else {
            settings
                .problems
                .push(format!("there is no setting '{key}'"));
            continue;
        };
        let result = match item.as_value() {
            Some(value) => (entry.read)(&mut settings.state, value),
            None => Err("this is not a section".to_string()),
        };
        if let Err(problem) = result {
            settings.problems.push(format!("{key}: {problem}"));
        }
    }
    Ok(settings)
}

/// `[keys]` has some keys, and sections with more of them
fn read_keys(settings: &mut Settings, item: &Item) {
    let Some(table) = item.as_table_like() else {
        settings
            .problems
            .push("keys: this has to be a section".to_string());
        return;
    };
    for (name, item) in table.iter() {
        match item.as_table_like() {
            Some(section) if UserKeys::is_section(name) => {
                for (binding, item) in section.iter() {
                    read_binding(settings, name, binding, item);
                }
            }
            Some(_) => {
                let problem = format!("keys: there is no section '{name}'");
                settings.problems.push(problem);
            }
            None => read_binding(settings, "", name, item),
        }
    }
}

fn read_binding(settings: &mut Settings, section: &str, name: &str, item: &Item) {
    let keys: Option<Vec<&str>> = match item.as_value() {
        Some(Value::String(key)) => Some(vec![key.value()]),
        Some(Value::Array(keys)) => keys.iter().map(Value::as_str).collect(),
        _ => None,
    };
    let problems = match keys {
        Some(keys) => settings.keys.set(section, name, &keys),
        None => vec![format!("{name}: this has to be a key in quotes, or a list")],
    };
    let dot = if section.is_empty() { "" } else { "." };
    let problems = problems.into_iter();
    settings
        .problems
        .extend(problems.map(|problem| format!("keys{dot}{section}: {problem}")));
}

fn describe(err: &toml_edit::TomlError, text: &str) -> String {
    let message = err.message().lines().next().unwrap_or_default();
    match err.span() {
        Some(span) => {
            let before = &text.as_bytes()[..span.start.min(text.len())];
            let line = before.iter().filter(|byte| **byte == b'\n').count() + 1;
            format!("line {line}: {message}")
        }
        None => message.to_string(),
    }
}

/// Keeps the comment behind the value
fn replace(document: &mut DocumentMut, key: &str, mut new: Value) {
    match document.get_mut(key).and_then(Item::as_value_mut) {
        Some(value) => {
            *new.decor_mut() = value.decor().clone();
            *value = new;
        }
        None => document[key] = Item::Value(new),
    }
}

/// All settings with a few words about them
fn new_file(state: &ConfigState) -> String {
    let mut text = INTRODUCTION.to_string();
    for entry in ENTRIES {
        if !entry.comment.is_empty() {
            text.push_str(entry.comment);
            text.push('\n');
        }
        text.push_str(&format!("{} = {}\n", entry.key, (entry.write)(state)));
    }
    text.push_str(KEYS_EXAMPLE);
    text
}

fn read_theme(state: &mut ConfigState, value: &Value) -> Result<(), String> {
    let name = text(value)?;
    // the same file may be in use on a computer where there is a desktop to follow
    if name == desktop::THEME_NAME && !desktop::has_theme() {
        return Ok(());
    }
    let theme = find_theme(name).ok_or_else(|| format!("there is no '{name}'"))?;
    state.theme = Some(theme);
    Ok(())
}

fn set<T>(setting: &mut T, value: Result<T, String>) -> Result<(), String> {
    *setting = value?;
    Ok(())
}

fn text(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .ok_or_else(|| format!("this has to be a text in quotes, not {}", shown(value)))
}

fn boolean(value: &Value) -> Result<bool, String> {
    value
        .as_bool()
        .ok_or_else(|| format!("this has to be true or false, not {}", shown(value)))
}

fn number(value: &Value, range: RangeInclusive<usize>) -> Result<usize, String> {
    value
        .as_integer()
        .and_then(|number| usize::try_from(number).ok())
        .filter(|number| range.contains(number))
        .ok_or_else(|| {
            let (start, end) = range.into_inner();
            let value = shown(value);
            format!("this has to be a number from {start} to {end}, not {value}")
        })
}

fn variant<T: Copy>(value: &Value, all: &[T], name: fn(&T) -> &'static str) -> Result<T, String> {
    let wanted = text(value)?.to_lowercase();
    let found = all.iter().find(|variant| name(variant) == wanted);
    found.copied().ok_or_else(|| {
        let names: Vec<&str> = all.iter().map(name).collect();
        format!("there is no '{wanted}', try one of: {}", names.join(", "))
    })
}

fn integer(number: usize) -> Value {
    (number as i64).into()
}

/// Without the comment behind it
fn shown(value: &Value) -> String {
    let mut value = value.clone();
    value.decor_mut().clear();
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::ModeKind, quotes::QuoteLength, race::Opponent};
    use tempfile::TempDir;

    fn file(dir: &TempDir, text: &str) -> SettingsFile {
        let path = dir.path().join(CONFIG_FILE);
        fs::write(&path, text).unwrap();
        SettingsFile::at(Some(path))
    }

    fn content(file: &SettingsFile) -> String {
        fs::read_to_string(file.path().unwrap()).unwrap()
    }

    #[test]
    fn test_a_new_file_says_what_it_was_made_of() {
        let state = ConfigState {
            kind: ModeKind::Words,
            time: 45,
            words: 25,
            quote: QuoteLength::Long,
            language: Some("spanish".to_string()),
            punctuation: true,
            race: Opponent::Best,
            theme: Some("Dracula".to_string()),
            cursor_variant: CursorVariant::BlinkingUnderline,
            lines: 5,
            results_variant: ResultsVariant::Neofetch,
            ascii: Some("Rust".to_string()),
            hide_live_wpm: true,
            hide_hostname: false,
            no_replays: true,
            ..ConfigState::default()
        };
        let settings = parse(&new_file(&state)).unwrap();
        assert_eq!(settings.problems, [""; 0]);
        assert_eq!(settings.state, state);
    }

    #[test]
    fn badge_settings_survive_a_round_trip_and_report_each_bad_value() {
        let dir = TempDir::new().unwrap();
        let file = file(&dir, "language = \"french\"\n");
        let mut state = file.read().unwrap().state;
        state.badge_goal = Some(badges::Badge::Endurance);
        state.banner_name = "雪 27".into();
        state.badge_pins = "bolt,1K,zero".parse().unwrap();
        state.results_variant = ResultsVariant::Banner;
        state.ascii = Some("Featured".into());
        state.hide_badges = true;
        file.save(
            &state,
            &[
                "badge_goal",
                "badge_pins",
                "banner_name",
                "results",
                "ascii",
                "show_badges",
            ],
        )
        .unwrap();
        let saved = file.read().unwrap();
        assert!(saved.problems.is_empty());
        assert_eq!(saved.state, state);
        let invalid = parse(
            "banner_name = 'x@y'\nbadge_goal = 'nonee'\nbadge_pins = '1k,1k'\nresults = 'banner'",
        )
        .unwrap();
        assert_eq!(invalid.problems.len(), 3);
        assert_eq!(invalid.state.results_variant, ResultsVariant::Banner);
        assert_eq!(invalid.state.badge_pins.value(), "none");
    }

    #[test]
    fn test_saving_leaves_the_rest_alone() {
        let dir = TempDir::new().unwrap();
        let before = "# mine\nlines = 5 # enough\n\n  time   =  60\ntheme = \"Dracula\"\n";
        let file = file(&dir, before);
        let state = ConfigState {
            lines: 2,
            symbols: true,
            time: 15,
            ..ConfigState::default()
        };
        file.save(&state, &["lines", "symbols"]).unwrap();
        assert_eq!(
            content(&file),
            "# mine\nlines = 2 # enough\n\n  time   =  60\ntheme = \"Dracula\"\nsymbols = true\n"
        );
    }

    #[test]
    fn test_two_copies_of_the_app_do_not_undo_each_other() {
        let dir = TempDir::new().unwrap();
        let file = file(&dir, "");
        let one = ConfigState {
            language: Some("spanish".to_string()),
            ..ConfigState::default()
        };
        let other = ConfigState {
            time: 60,
            ..ConfigState::default()
        };
        file.save(&one, &["language"]).unwrap();
        file.save(&other, &["time"]).unwrap();
        let state = file.read().unwrap().state;
        assert_eq!(state.language.as_deref(), Some("spanish"));
        assert_eq!(state.time, 60);
    }

    #[test]
    fn test_one_wrong_value_does_not_take_the_others_with_it() {
        let settings = parse(
            "time = 60\nlines = 99 # why\ncursor = \"laser\"\nnumbers = 1\nthme = \"x\"\nwords = \"a\"
             theme = \"no such theme\"\nresults = \"Minimal\"\n[race]\n",
        )
        .unwrap();
        let expected = ConfigState {
            time: 60,
            results_variant: ResultsVariant::Minimal,
            ..ConfigState::default()
        };
        assert_eq!(settings.state, expected);
        assert_eq!(settings.problems.len(), 7, "{:?}", settings.problems);
        assert_eq!(
            settings.problems[0],
            "lines: this has to be a number from 1 to 10, not 99"
        );
    }

    #[test]
    fn test_your_own_keys() {
        let text = "[keys]\nrandom_theme = 'f2'\nstats = 5\n[keys.results]\ncopy = ['y', 'ctrl+i']
            [keys.menu]\nclose = []\n[keys.moon]\n";
        let settings = parse(text).unwrap();
        let mut expected = UserKeys::default();
        expected.set("", "random_theme", &["f2"]);
        expected.set("results", "copy", &["y"]);
        expected.set("menu", "close", &[]);
        assert_eq!(settings.keys, expected);
        assert_eq!(
            settings.problems,
            [
                "keys: stats: this has to be a key in quotes, or a list",
                "keys.results: copy: a terminal can not tell ctrl+i from tab",
                "keys: there is no section 'moon'",
            ]
        );

        // the example in a new file is one that works
        let example: String = KEYS_EXAMPLE
            .lines()
            .skip(2)
            .map(|line| line.trim_start_matches('#').to_string() + "\n")
            .collect();
        let settings = parse(&example).unwrap();
        assert!(settings.problems.is_empty());
        assert_ne!(settings.keys, UserKeys::default());
    }

    #[test]
    fn test_global_shortcuts_and_their_sections_can_share_a_file() {
        use crate::{actions::Action, input::InputContext, keymap::KeyMap};

        let settings = parse(
            "[keys]\ntoggle_stats = 'f3'\ntoggle_leaderboard = 'f4'\n\
             [keys.stats]\nnext_page = 'n'\n\
             [keys.leaderboard]\nclose = 'x'\n",
        )
        .unwrap();
        assert!(settings.problems.is_empty(), "{:?}", settings.problems);
        let map = KeyMap::new(&settings.keys);
        for (key, context, action) in [
            ("f3", InputContext::Idle, Action::StatsToggle),
            ("f4", InputContext::Stats, Action::LeaderboardToggle),
            ("n", InputContext::Stats, Action::StatsPage(true)),
            ("x", InputContext::Leaderboard, Action::LeaderboardClose),
        ] {
            assert_eq!(map.get(key.parse().unwrap(), context), Some(&action));
        }
    }

    #[test]
    fn test_older_global_shortcuts_use_the_same_bindings() {
        let old = parse("[keys]\nstats = 'f3'\nleaderboard = ['f4']").unwrap();
        let new = parse("[keys]\ntoggle_stats = 'f3'\ntoggle_leaderboard = ['f4']").unwrap();
        assert!(old.problems.is_empty() && new.problems.is_empty());
        assert_eq!(old.keys, new.keys);

        let both = parse("[keys]\nstats = 'f3'\ntoggle_stats = 'f4'").unwrap();
        assert_eq!(
            both.problems,
            ["keys: toggle_stats is set twice, keeping the first binding"]
        );
        assert_eq!(both.keys, parse("[keys]\nstats = 'f3'").unwrap().keys);
    }

    /// A setting that is new in the file does not end up in the section for keys
    #[test]
    fn test_settings_go_before_the_keys() {
        let dir = TempDir::new().unwrap();
        let file = file(&dir, "time = 60\n\n# mine\n[keys]\nstats = \"f3\"\n");
        file.save(&ConfigState::default(), &["lines"]).unwrap();
        let expected = "time = 60\nlines = 3\n\n# mine\n[keys]\nstats = \"f3\"\n";
        assert_eq!(content(&file), expected);
    }

    #[test]
    fn test_a_broken_file_is_not_overwritten() {
        let dir = TempDir::new().unwrap();
        let broken = "time = 60\nlines = = 2\n";
        let file = file(&dir, broken);
        let settings = file.read().unwrap();
        assert_eq!(settings.state, ConfigState::default());
        assert!(settings.problems[0].starts_with("line 2: "));
        assert!(settings.problems[0].contains("Changes to settings won't be saved"));
        let error = file.save(&settings.state, &["lines"]).unwrap_err();
        assert!(error.to_string().starts_with("line 2: "));
        assert_eq!(content(&file), broken);
    }

    /// Those who keep their settings in another folder have a link here
    #[cfg(unix)]
    #[test]
    fn test_links_stay_links() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = TempDir::new().unwrap();
        let real = dir.path().join("dotfiles.toml");
        fs::write(&real, "lines = 3\n").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o644)).unwrap();
        let link = dir.path().join(CONFIG_FILE);
        symlink("dotfiles.toml", &link).unwrap();
        let file = SettingsFile::at(Some(link.clone()));
        let state = ConfigState {
            lines: 1,
            ..ConfigState::default()
        };
        file.save(&state, &["lines"]).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "lines = 1\n");
        let mode = fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);
    }

    #[test]
    fn test_a_reset_keeps_the_old_file() {
        let dir = TempDir::new().unwrap();
        let file = file(&dir, "lines = 4\n");
        let backup = file.retire().unwrap().unwrap();
        assert_eq!(fs::read_to_string(backup).unwrap(), "lines = 4\n");
        assert!(file.read().is_none());
        assert_eq!(file.retire().unwrap(), None);
    }
}
