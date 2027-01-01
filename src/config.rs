use crate::{
    ascii,
    badges::{Badge, Pins},
    builders::lexicon_builder::LexiconBuilder,
    cli::Cli,
    common::script::typing_text,
    constants::{
        DEFAULT_ASCII_ART, DEFAULT_LANGUAGE, DEFAULT_LINE_COUNT, DEFAULT_THEME,
        DEFAULT_TIME_MODE_DURATION_IN_SECS, DEFAULT_WORD_MODE_COUNT, MAX_CUSTOM_LINE_COUNT,
    },
    desktop,
    error::AppError,
    keymap::UserKeys,
    log_warn,
    persistence::Persistence,
    quotes::{self, QuoteLength},
    race::Opponent,
    settings::{Settings, SettingsFile},
    theme::Theme,
    variants::{CursorVariant, PickerVariant, ResultsVariant},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt, path::PathBuf, str::FromStr, time::Duration};

/// General settings that are toggleable
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Symbols,
    Numbers,
    Punctuation,
    LiveWPM,
    ShowNotifications,
    ShowHostname,
    ShowBadges,
    SaveResults,
    SaveReplays,
    Animations,
}

impl Setting {
    /// Returns true if toggling this setting should trigger a test restart
    pub fn should_trigger_restart(&self) -> bool {
        matches!(
            self,
            Setting::Symbols | Setting::Numbers | Setting::Punctuation
        )
    }

    /// How it is called in the settings file
    const fn key(&self) -> &'static str {
        match self {
            Setting::Symbols => "symbols",
            Setting::Numbers => "numbers",
            Setting::Punctuation => "punctuation",
            Setting::LiveWPM => "live_wpm",
            Setting::ShowNotifications => "notifications",
            Setting::ShowHostname => "hostname",
            Setting::ShowBadges => "show_badges",
            Setting::SaveResults => "save_results",
            Setting::SaveReplays => "save_replays",
            Setting::Animations => "animations",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum ModeKind {
    #[default]
    Time,
    Words,
    Quote,
}

/// Represents a typing test mode, either time-based or word-count based.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    Time(usize),
    Words(usize),
    /// A passage from a book
    Quote(QuoteLength),
}

impl ModeKind {
    // Reading a history compares these names for every result. Only a new
    // result needs to own its copy.
    const fn display_name(self) -> &'static str {
        match self {
            Self::Time => "Time",
            Self::Words => "Words",
            Self::Quote => "Quote",
        }
    }

    pub fn to_display(&self) -> String {
        self.display_name().to_owned()
    }

    /// The counterpart to `to_display`, which is what the database has
    pub fn from_display(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|kind| kind.display_name() == name)
            .unwrap_or(Self::Words)
    }

    /// Such as `time 30` or `quote short`
    pub fn describe(self, value: usize) -> String {
        let name = self.name();
        match self {
            Self::Quote => format!("{name} {}", QuoteLength::from_value(value).name()),
            _ => format!("{name} {value}"),
        }
    }

    pub const ALL: [Self; 3] = [Self::Time, Self::Words, Self::Quote];

    pub const fn name(self) -> &'static str {
        match self {
            ModeKind::Time => "time",
            ModeKind::Words => "words",
            ModeKind::Quote => "quote",
        }
    }
}

impl FromStr for ModeKind {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let name = name.to_lowercase();
        Self::ALL
            .into_iter()
            .find(|kind| kind.name() == name)
            .ok_or_else(|| {
                let names = Self::ALL.map(Self::name).join(", ");
                format!("there is no '{name}', try one of: {names}")
            })
    }
}

// TODO: maybe `duration` and `count()` are not needed anymore?
//      maybe with `is_time_mode()` and `value()` is enough?

impl Mode {
    /// TODO: deprecate duration and count for just `value`
    /// Returns the duration of the test in seconds if is a time-limited test.
    pub fn duration(&self) -> Option<Duration> {
        if let Mode::Time(t) = self {
            Some(Duration::from_secs(*t as u64))
        } else {
            None
        }
    }

    /// Returns the number of words in the test word pool if is a word based test.
    pub fn count(&self) -> Option<usize> {
        if let Mode::Words(w) = self {
            Some(*w)
        } else {
            None
        }
    }

    /// Returns the value of the mode: seconds for time mode, word count for words mode.
    pub fn value(&self) -> usize {
        match self {
            Mode::Time(secs) => *secs,
            Mode::Words(count) => *count,
            Mode::Quote(length) => *length as usize,
        }
    }

    /// The value as people see it
    pub fn value_name(&self) -> String {
        match self {
            Mode::Quote(length) => length.name().to_string(),
            mode => mode.value().to_string(),
        }
    }

    fn usual_ones(self) -> Vec<Self> {
        match self {
            Mode::Time(_) => [15, 30, 60, 120].map(Mode::Time).into(),
            Mode::Words(_) => [10, 25, 50, 100].map(Mode::Words).into(),
            Mode::Quote(_) => QuoteLength::ALL.map(Mode::Quote).into(),
        }
    }

    /// Whether this is one of those in the menu
    pub fn is_usual(self) -> bool {
        self.usual_ones().contains(&self)
    }

    /// The usual lengths and the current one, in increasing order.
    pub fn choices(self) -> Vec<Self> {
        let mut choices = self.usual_ones();
        if let Err(index) = choices.binary_search_by_key(&self.value(), Mode::value) {
            choices.insert(index, self);
        }
        choices
    }

    /// Returns the kind of the test.
    pub const fn kind(&self) -> ModeKind {
        match self {
            Mode::Time(_) => ModeKind::Time,
            Mode::Words(_) => ModeKind::Words,
            Mode::Quote(_) => ModeKind::Quote,
        }
    }

    /// Returns true if this is a time-based mode.
    pub fn is_time_mode(&self) -> bool {
        matches!(self, Mode::Time(_))
    }

    /// Returns true if this is a word-count based mode.
    pub fn is_words_mode(&self) -> bool {
        matches!(self, Mode::Words(_))
    }

    /// Creates a new time-based Mode with the specified duration in seconds.
    ///
    /// This is a convenience method for creating a time-limited typing test.
    /// If secs is 0, it uses the default duration.
    ///
    /// # Arguments
    /// * `secs` - The duration of the test in seconds
    ///
    /// # Returns
    /// The new Mode
    ///
    /// # Examples
    /// ```
    /// use termitype::config::Mode;
    /// let mode = Mode::with_time(60); // 1-minute test
    /// ```
    pub fn with_time(secs: usize) -> Self {
        Mode::Time(secs)
    }

    /// Creates a new word-count based Mode with the specified number of words.
    ///
    /// This is a convenience method for creating a word-count limited typing test.
    /// If count is 0, it uses the default word count.
    ///
    /// # Arguments
    /// * `count` - The number of words to type
    ///
    /// # Returns
    /// The new Mode
    ///
    /// # Examples
    /// ```
    /// use termitype::config::Mode;
    /// let mode = Mode::with_words(50); // 50-word test
    /// ```
    pub fn with_words(count: usize) -> Self {
        Mode::Words(count)
    }

    /// Creats a new time-based Mode with the default time of `30 seconds`
    ///
    /// ```
    /// use termitype::constants::DEFAULT_TIME_MODE_DURATION_IN_SECS;
    /// assert_eq!(DEFAULT_TIME_MODE_DURATION_IN_SECS, 30);
    ///
    /// use termitype::config::Mode;
    /// let mode = Mode::with_default_time();
    /// ```
    pub fn with_default_time() -> Self {
        Mode::Time(DEFAULT_TIME_MODE_DURATION_IN_SECS)
    }

    /// Creats a new words-based Mode with the default word count of `50 words`
    ///
    /// ```
    /// use termitype::constants::DEFAULT_WORD_MODE_COUNT;
    /// assert_eq!(DEFAULT_WORD_MODE_COUNT, 50);
    ///
    /// use termitype::config::Mode;
    /// let mode = Mode::with_default_words();
    /// ```
    pub fn with_default_words() -> Self {
        Mode::Words(DEFAULT_WORD_MODE_COUNT)
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Mode::Time(t) => write!(f, "Time: {t} seconds"),
            Mode::Words(w) => write!(f, "Words: {w}"),
            Mode::Quote(length) => write!(f, "Quote: {}", length.name()),
        }
    }
}

impl Default for Mode {
    fn default() -> Self {
        Self::with_time(DEFAULT_TIME_MODE_DURATION_IN_SECS)
    }
}

/// All settings as they are right now. How they are stored is up to `settings`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigState {
    #[serde(default)]
    pub kind: ModeKind,
    /// Seconds, also while it is not a timed test, so that going back to one brings them back
    #[serde(default = "default_time")]
    pub time: usize,
    /// The number of words, in the same way
    #[serde(default = "default_word_count")]
    pub words: usize,
    #[serde(default)]
    pub quote: QuoteLength,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub ascii: Option<String>,
    #[serde(default)]
    pub numbers: bool,
    #[serde(default)]
    pub symbols: bool,
    #[serde(default)]
    pub punctuation: bool,
    #[serde(default)]
    pub debug: bool,
    #[serde(default)]
    pub cursor_variant: CursorVariant,
    #[serde(default)]
    pub picker_variant: PickerVariant,
    #[serde(default)]
    pub results_variant: ResultsVariant,
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default = "default_line_count")]
    pub lines: u8,
    #[serde(default)]
    pub hide_live_wpm: bool,
    #[serde(default)]
    pub hide_notifications: bool,
    #[serde(default)]
    pub hide_hostname: bool,
    #[serde(default)]
    pub hide_badges: bool,
    #[serde(default)]
    pub badge_pins: Pins,
    #[serde(default)]
    pub badge_goal: Option<Badge>,
    #[serde(default)]
    pub banner_name: String,
    #[serde(default)]
    pub no_save: bool,
    #[serde(default)]
    pub no_replays: bool,
    /// Whether termitype has told that there are replays, and how to turn them off
    #[serde(default)]
    pub knows_replays: bool,
    #[serde(default)]
    pub hide_animations: bool,
    /// Not called `opponent`, because that is what an earlier version wrote without being asked to
    #[serde(default)]
    pub race: Opponent,
}

/// The language of `--words`
pub const CUSTOM_LANGUAGE: &str = "Custom";

const fn default_time() -> usize {
    DEFAULT_TIME_MODE_DURATION_IN_SECS
}

const fn default_word_count() -> usize {
    DEFAULT_WORD_MODE_COUNT
}

const fn default_line_count() -> u8 {
    DEFAULT_LINE_COUNT
}

/// The one of the desktop, so that termitype fits in right from the start
fn default_theme() -> &'static str {
    if desktop::has_theme() {
        desktop::THEME_NAME
    } else {
        DEFAULT_THEME
    }
}

/// What `--theme` takes besides names
pub const RANDOM_THEME: &str = "random";

/// The theme with this name. The names of themes come from many places and look like it, so
/// `rose-pine-dawn` finds `Rose Pine Dawn` too.
pub fn find_theme(name: &str) -> Option<String> {
    if crate::assets::get_theme(name).is_some()
        || (name == desktop::THEME_NAME && desktop::has_theme())
    {
        return Some(name.to_owned());
    }
    fn simplify(name: &str) -> impl Iterator<Item = char> {
        name.chars()
            .filter(|chr| chr.is_alphanumeric())
            .flat_map(char::to_lowercase)
    }
    let wanted: Vec<_> = simplify(name).collect();
    crate::theme::theme_names()
        .find(|theme| simplify(theme).eq(wanted.iter().copied()))
        .map(str::to_owned)
}

impl Default for ConfigState {
    fn default() -> Self {
        Self {
            debug: false,
            kind: ModeKind::default(),
            time: DEFAULT_TIME_MODE_DURATION_IN_SECS,
            words: DEFAULT_WORD_MODE_COUNT,
            quote: QuoteLength::default(),
            numbers: false,
            symbols: false,
            punctuation: false,
            lines: DEFAULT_LINE_COUNT,
            language: Some(DEFAULT_LANGUAGE.to_string()),
            theme: Some(default_theme().to_string()),
            ascii: Some(ascii::get_default_art_by_os().to_string()),
            cursor_variant: CursorVariant::default(),
            picker_variant: PickerVariant::default(),
            results_variant: ResultsVariant::default(),
            hide_live_wpm: false,
            hide_notifications: false,
            hide_hostname: true,
            hide_badges: false,
            badge_pins: Pins::default(),
            badge_goal: None,
            banner_name: String::new(),
            no_save: false,
            no_replays: false,
            knows_replays: false,
            hide_animations: false,
            race: Opponent::default(),
        }
    }
}

/// Up to 0.0.11 the settings were one line of JSON next to other things that the app remembers.
/// Something in there that this version does not know must not take the rest with it.
fn import(json: &str) -> ConfigState {
    let Ok(serde_json::Value::Object(old)) = serde_json::from_str(json) else {
        return ConfigState::default();
    };
    let mut state = ConfigState::default();
    for (key, value) in old {
        if key == "mode" {
            match serde_json::from_value(value) {
                Ok(mode) => state.set_mode(mode),
                Err(err) => log_warn!("The old mode is lost: {err}"),
            }
            continue;
        }
        let Ok(serde_json::Value::Object(mut fields)) = serde_json::to_value(&state) else {
            continue;
        };
        fields.insert(key.clone(), value);
        match serde_json::from_value(fields.into()) {
            Ok(changed) => state = changed,
            Err(err) => log_warn!("The old setting {key} is lost: {err}"),
        }
    }
    if state.theme.is_none() {
        state.theme = Some(default_theme().to_string());
    }
    // a later version may have had other languages
    if !LexiconBuilder::has_language(state.language.as_deref().unwrap_or_default()) {
        state.language = Some(DEFAULT_LANGUAGE.to_string());
    }
    state.lines = state.lines.clamp(1, MAX_CUSTOM_LINE_COUNT as u8);
    state
}

impl ConfigState {
    const fn mode(&self) -> Mode {
        self.mode_of(self.kind)
    }

    const fn mode_of(&self, kind: ModeKind) -> Mode {
        match kind {
            ModeKind::Time => Mode::Time(self.time),
            ModeKind::Words => Mode::Words(self.words),
            ModeKind::Quote => Mode::Quote(self.quote),
        }
    }

    const fn set_mode(&mut self, mode: Mode) {
        self.kind = mode.kind();
        match mode {
            Mode::Time(secs) => self.time = secs,
            Mode::Words(count) => self.words = count,
            Mode::Quote(length) => self.quote = length,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Config {
    pub cli: Cli,
    state: ConfigState,
    file: SettingsFile,
    /// What was changed since the start, by its name in the file. Options on the command line are not
    /// part of it, as they are only for this session
    changed: BTreeSet<&'static str>,
    /// What the app remembers by itself
    persistence: Persistence,
    /// As long as there are words from the command line. It is not what the next session starts with
    own_words_mode: Option<Mode>,
    /// Overlay for one fresh test. Never writes the challenge's test settings to disk.
    pub(crate) challenge: Option<Badge>,
}

/// In the file of `persistence`: where the settings used to be, and what is still there
const OLD_SETTINGS: &str = "config";
const KNOWS_REPLAYS: &str = "knows_replays";
const COMMANDS: &str = "commands";

impl Config {
    /// Also returns the keys of the user, and what is wrong with the settings file. That is no reason
    /// not to start
    pub fn new(cli: Cli) -> Result<(Self, UserKeys, Vec<String>)> {
        let mut persistence = Persistence::new()?;
        let file = SettingsFile::new();
        let settings = file.read().unwrap_or_else(|| {
            let state = persistence.get(OLD_SETTINGS).map(import);
            let state = state.unwrap_or_default();
            let mut problems = Vec::new();
            match file.create(&state) {
                Ok(()) => {
                    if state.knows_replays {
                        let _ = persistence.set(KNOWS_REPLAYS, "true");
                    }
                    persistence.delete(OLD_SETTINGS);
                }
                Err(err) => problems.push(format!("could not be written: {err}")),
            }
            Settings {
                state,
                problems,
                ..Settings::default()
            }
        });
        if let Err(err) = persistence.flush() {
            log_warn!("Could not save the state: {err}");
        }
        let mut config = Self {
            cli: cli.clone(),
            own_words_mode: None,
            challenge: None,
            state: settings.state,
            file,
            changed: BTreeSet::new(),
            persistence,
        };
        config.state.knows_replays |= config.persistence.get(KNOWS_REPLAYS) == Some("true");
        config.apply_cli_args(cli);
        Ok((config, settings.keys, settings.problems))
    }

    /// Saves what was changed, and nothing else
    pub fn save(&mut self) -> std::io::Result<()> {
        // it would be nice to have, but it is not worth a message
        if let Err(err) = self.persistence.flush() {
            log_warn!("Could not save the state: {err}");
        }
        let keys: Vec<&str> = self.changed.iter().copied().collect();
        self.file.save(&self.state, &keys)?;
        self.changed.clear();
        Ok(())
    }

    pub const fn settings_file(&self) -> &SettingsFile {
        &self.file
    }

    pub(crate) fn apply_cli_args(&mut self, cli: Cli) {
        if let Some(time) = cli.time {
            self.state.set_mode(Mode::with_time(time as usize));
        }

        if let Some(count) = cli.words_count {
            self.state.set_mode(Mode::with_words(count));
        }

        if let Some(length) = cli.quote {
            self.state.set_mode(Mode::Quote(length));
        }

        if let Some(words) = &cli.words {
            self.use_own_words(words.clone());
        }

        // these were checked already, see `Cli::validate`
        if let Some(name) = &cli.theme {
            self.state.theme = if name == RANDOM_THEME {
                crate::theme::random_theme_name()
            } else {
                find_theme(name)
            }
            .or(self.state.theme.take());
        }
        if let Some(name) = &cli.ascii
            && let Some(art) = ascii::find_ascii(name)
        {
            self.state.ascii = Some(art);
            self.state.results_variant = ResultsVariant::Neofetch;
        }
        if let Some(name) = &cli.language {
            let language = LexiconBuilder::find_language(name).map(str::to_string);
            self.state.language = language.or(self.state.language.take());
        }
        if let Some(Ok(variant)) = cli.cursor.as_ref().map(|name| name.parse()) {
            self.state.cursor_variant = variant;
        }
        if let Some(Ok(variant)) = cli.picker.as_ref().map(|name| name.parse()) {
            self.state.picker_variant = variant;
        }
        if let Some(Ok(variant)) = cli.results.as_ref().map(|name| name.parse()) {
            self.state.results_variant = variant;
        }
        if let Some(lines) = cli.visible_lines {
            self.state.lines = lines;
        }

        if let Some(pins) = cli.badge_pins {
            self.state.badge_pins = pins;
        }
        if let Some(name) = cli.banner_name {
            self.state.banner_name = name;
        }
        if let Some(Ok(goal)) = cli.badge_goal.as_deref().map(crate::badges::goal) {
            self.state.badge_goal = goal;
        }

        // neither of the two means that it stays as it is in the file
        let state = &mut self.state;
        for (value, is_true, is_false) in [
            (&mut state.symbols, cli.use_symbols, cli.no_symbols),
            (&mut state.numbers, cli.use_numbers, cli.no_numbers),
            (
                &mut state.punctuation,
                cli.use_punctuation,
                cli.no_punctuation,
            ),
            (
                &mut state.hide_live_wpm,
                cli.hide_live_wpm,
                cli.show_live_wpm,
            ),
            (
                &mut state.hide_notifications,
                cli.hide_notifications,
                cli.show_notifications,
            ),
            (
                &mut state.hide_hostname,
                cli.hide_hostname,
                cli.show_hostname,
            ),
            (&mut state.hide_badges, cli.hide_badges, cli.show_badges),
            (&mut state.hide_animations, false, cli.animations),
            (&mut state.no_save, false, cli.save),
            (&mut state.no_replays, false, cli.replays),
        ] {
            *value = (*value || is_true) && !is_false;
        }

        #[cfg(debug_assertions)]
        if cli.debug {
            self.state.debug = true;
        }
    }

    #[cfg(debug_assertions)]
    pub fn is_debug(&self) -> bool {
        self.state.debug
    }

    pub fn current_mode(&self) -> Mode {
        if let Some(badge) = self.challenge {
            return badge.mode();
        }
        self.own_words_mode.unwrap_or(self.state.mode())
    }

    /// Whether the text of the test is from the user
    pub const fn has_own_words(&self) -> bool {
        self.challenge.is_none() && self.cli.words.is_some()
    }

    pub fn own_words(&self) -> Option<&str> {
        self.cli
            .words
            .as_deref()
            .filter(|_| self.challenge.is_none())
    }

    /// They are the text of all tests until another kind of test is chosen, and never saved
    pub fn use_own_words(&mut self, words: String) {
        let words = match typing_text(&words) {
            std::borrow::Cow::Borrowed(_) => words,
            std::borrow::Cow::Owned(normalized) => normalized,
        };
        self.own_words_mode = Some(Mode::with_words(words.split_whitespace().count()));
        self.cli.words = Some(words);
    }

    /// Goes back to the settings of a new user. Returns where the ones from before are now
    pub fn reset(&mut self) -> Result<Option<PathBuf>> {
        self.persistence.clear();
        self.persistence.flush()?;
        let backup = self.file.retire()?;
        self.changed.clear();
        self.state = ConfigState::default();
        Ok(backup)
    }

    pub fn pins(&self) -> &Pins {
        &self.state.badge_pins
    }

    pub fn set_pins(&mut self, pins: Pins) {
        self.state.badge_pins = pins;
        self.changed.insert("badge_pins");
    }

    pub fn badge_goal(&self) -> Option<Badge> {
        self.state.badge_goal
    }

    pub fn follow_badge(&mut self, goal: Option<Badge>) {
        self.state.badge_goal = goal;
        self.changed.insert("badge_goal");
    }

    /// A session-only --badge-goal must not clear a different goal on disk.
    pub(crate) fn finish_badge_goal(&mut self) {
        self.state.badge_goal = None;
        if self.cli.badge_goal.is_none() {
            self.changed.insert("badge_goal");
        }
    }

    pub fn banner_name(&self) -> &str {
        if self.state.banner_name.is_empty() {
            "typist"
        } else {
            &self.state.banner_name
        }
    }

    pub(crate) fn chosen_banner_name(&self) -> &str {
        &self.state.banner_name
    }

    pub fn set_banner_name(&mut self, name: String) {
        self.state.banner_name = name;
        self.changed.insert("banner_name");
    }

    pub fn current_language(&self) -> String {
        self.language_name().to_owned()
    }

    /// Matching a live goal runs on every key. Borrow the active list name.
    pub(crate) fn language_name(&self) -> &str {
        let selected = self.state.language.as_deref().unwrap_or(DEFAULT_LANGUAGE);
        match self.challenge {
            Some(Badge::Prompt) => "prompt",
            Some(Badge::Quill) => quotes::language_for(selected),
            Some(_) => DEFAULT_LANGUAGE,
            None if self.has_own_words() => CUSTOM_LANGUAGE,
            None => selected,
        }
    }

    pub fn current_theme(&self) -> Option<String> {
        self.state.theme.clone()
    }

    pub fn current_cursor_variant(&self) -> CursorVariant {
        self.state.cursor_variant
    }

    pub fn current_picker_variant(&self) -> PickerVariant {
        self.state.picker_variant
    }

    pub fn current_results_variant(&self) -> ResultsVariant {
        self.state.results_variant
    }

    /// The one from the command line is only for this session
    pub const fn current_opponent(&self) -> Opponent {
        match self.cli.race {
            Some(opponent) => opponent,
            None => self.state.race,
        }
    }

    pub fn change_opponent(&mut self, opponent: Opponent) {
        self.changed.insert("race");
        self.cli.race = None;
        self.state.race = opponent;
    }

    pub fn current_line_count(&self) -> u8 {
        self.state.lines
    }

    pub fn current_ascii_art(&self) -> String {
        self.state
            .ascii
            .clone()
            .unwrap_or_else(|| DEFAULT_ASCII_ART.to_string())
    }

    pub fn change_theme(&mut self, theme: &Theme) {
        self.changed.insert("theme");
        self.state.theme = Some(theme.id().to_string())
    }

    pub fn change_language(&mut self, lang: String) {
        self.changed.insert("language");
        self.state.language = Some(lang);
    }

    pub fn change_ascii_art(&mut self, ascii_art: String) {
        self.changed.insert("ascii");
        self.state.ascii = Some(ascii_art);
    }

    pub fn change_mode(&mut self, mode: Mode) -> Result<()> {
        self.cli.clear_custom_words_flag();
        self.own_words_mode = None;
        self.changed.extend(["mode", mode.kind().name()]);
        self.state.set_mode(mode);
        Ok(())
    }

    pub fn change_cursor_variant(&mut self, variant: CursorVariant) {
        self.changed.insert("cursor");
        self.state.cursor_variant = variant;
    }

    pub fn change_picker_variant(&mut self, variant: PickerVariant) {
        self.state.picker_variant = variant;
    }

    pub fn change_results_variant(&mut self, variant: ResultsVariant) {
        self.changed.insert("results");
        self.state.results_variant = variant;
    }

    pub fn change_visible_lines_count(&mut self, count: u8) {
        self.changed.insert("lines");
        self.state.lines = count;
    }

    pub fn should_hide_live_wpm(&self) -> bool {
        self.state.hide_live_wpm
    }

    pub fn should_hide_notifications(&self) -> bool {
        self.state.hide_notifications
    }

    pub fn should_hide_hostname(&self) -> bool {
        self.state.hide_hostname
    }

    /// The option is only for this session
    pub const fn should_hide_animations(&self) -> bool {
        self.cli.no_animations || self.state.hide_animations
    }

    /// The option is only for this session, or else all later results would be lost too
    pub const fn can_save_results(&self) -> bool {
        !(self.cli.no_save || self.state.no_save)
    }

    /// Whether results come with a replay. The option is only for this session
    pub const fn can_save_replays(&self) -> bool {
        !(self.cli.no_replays || self.state.no_replays)
    }

    /// What was chosen in the command palette, for `palette::History`
    pub fn command_history(&self) -> &str {
        self.persistence.get_or(COMMANDS, "")
    }

    /// It is written to disk when the app closes
    pub fn change_command_history(&mut self, history: String) {
        let _ = self.persistence.set(COMMANDS, &history);
    }

    /// Returns true the first time
    pub fn introduce_replays(&mut self) -> bool {
        let is_new = !std::mem::replace(&mut self.state.knows_replays, true);
        if is_new {
            let saved = self
                .persistence
                .set(KNOWS_REPLAYS, "true")
                .and_then(|()| self.persistence.flush());
            if let Err(err) = saved {
                log_warn!("Could not save the state: {err}");
            }
        }
        is_new
    }

    /// The next or the previous kind of test, as long as it was the last time
    pub fn other_mode(&self, is_next: bool) -> Mode {
        let count = ModeKind::ALL.len();
        let current = self.current_mode().kind();
        let idx = ModeKind::ALL.iter().position(|kind| *kind == current);
        let step = if is_next { 1 } else { count - 1 };
        let kind = ModeKind::ALL[(idx.unwrap_or_default() + step) % count];
        self.state.mode_of(kind)
    }

    /// Whether the text of the next test has these in it. Quotes and your own words stay as they are
    pub fn adds(&self, setting: Setting) -> bool {
        self.makes_up_text() && self.is_enabled(setting)
    }

    /// Whether the ordinary text modifiers can change the exercise.
    pub fn makes_up_text(&self) -> bool {
        !self.has_own_words()
            && self.current_mode().kind() != ModeKind::Quote
            && self.challenge != Some(Badge::Prompt)
    }

    /// The language of the next test. That is not always the one that was chosen: there may be no
    /// quotes in it
    pub fn test_language(&self) -> String {
        if self.challenge.is_none()
            && !self.has_own_words()
            && self.current_mode().kind() == ModeKind::Quote
        {
            return quotes::language_for(self.language_name()).to_owned();
        }
        self.current_language()
    }

    pub fn is_enabled(&self, setting: Setting) -> bool {
        match setting {
            Setting::Numbers | Setting::Symbols if self.challenge.is_some() => false,
            Setting::Punctuation if self.challenge.is_some() => {
                self.challenge.is_some_and(Badge::punctuation)
            }
            Setting::Symbols => self.state.symbols,
            Setting::Numbers => self.state.numbers,
            Setting::Punctuation => self.state.punctuation,
            Setting::LiveWPM => !self.state.hide_live_wpm,
            Setting::ShowNotifications => !self.state.hide_notifications,
            Setting::ShowHostname => !self.state.hide_hostname,
            Setting::ShowBadges => !self.state.hide_badges,
            Setting::SaveResults => self.can_save_results(),
            Setting::SaveReplays => self.can_save_replays(),
            Setting::Animations => !self.should_hide_animations(),
        }
    }

    #[rustfmt::skip]
    pub fn toggle(&mut self, setting: &Setting) -> Result<(), AppError> {
        self.changed.insert(setting.key());
        match setting {
            Setting::Symbols => self.state.symbols = !self.is_enabled(Setting::Symbols),
            Setting::Numbers => self.state.numbers = !self.is_enabled(Setting::Numbers),
            Setting::Punctuation => self.state.punctuation = !self.is_enabled(Setting::Punctuation),
            Setting::LiveWPM => self.state.hide_live_wpm = !self.state.hide_live_wpm,
            Setting::ShowNotifications => self.state.hide_notifications = !self.state.hide_notifications,
            Setting::ShowHostname => self.state.hide_hostname = !self.state.hide_hostname,
            Setting::ShowBadges => self.state.hide_badges = !self.state.hide_badges,
            Setting::SaveResults => {
                self.state.no_save = self.can_save_results();
                self.cli.no_save = false;
            }
            Setting::SaveReplays => {
                self.state.no_replays = self.can_save_replays();
                self.cli.no_replays = false;
            }
            Setting::Animations => {
                self.state.hide_animations = !self.should_hide_animations();
                self.cli.no_animations = false;
            }
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_defaults() {
        let config = Config::default();
        assert!(config.current_mode().is_time_mode());
        assert!(!config.current_mode().is_words_mode());
        assert_eq!(
            config.current_mode().value(),
            DEFAULT_TIME_MODE_DURATION_IN_SECS
        );
        assert_eq!(config.current_line_count(), DEFAULT_LINE_COUNT);
        assert_eq!(config.current_language(), DEFAULT_LANGUAGE.to_string());
        assert!(!config.is_enabled(Setting::Symbols));
        assert!(!config.is_enabled(Setting::Numbers));
        assert!(!config.is_enabled(Setting::Punctuation));

        let default_time_mode = Mode::with_default_time();
        assert_eq!(
            default_time_mode.duration(),
            Some(Duration::from_secs(
                DEFAULT_TIME_MODE_DURATION_IN_SECS as u64
            ))
        );

        let default_words_mode = Mode::with_default_words();
        assert_eq!(default_words_mode.count(), Some(DEFAULT_WORD_MODE_COUNT))
    }

    #[test]
    fn test_nobody_races_without_being_asked() {
        let mut config = Config::default();
        assert_eq!(config.current_opponent(), Opponent::Nobody);
        // an earlier version chose the opponent itself
        assert_eq!(import(r#"{"opponent":"Best"}"#).race, Opponent::Nobody);

        // the option is for a single session, unless something else is chosen in the menu
        config.cli.race = Some(Opponent::Last);
        assert_eq!(config.current_opponent(), Opponent::Last);
        assert_eq!(config.state.race, Opponent::Nobody);
        config.change_opponent(Opponent::Best);
        assert_eq!(config.current_opponent(), Opponent::Best);
        assert_eq!(config.state.race, Opponent::Best);
    }

    /// This is what 0.0.11 leaves behind, apart from the two that no version knows
    const OLD_STATE: &str = r#"{"mode":{"Words":25},"language":"spanish","ascii":"Rust",
        "numbers":true,"symbols":false,"punctuation":true,"debug":false,"cursor_variant":"Block",
        "picker_variant":"Quake","results_variant":"Radar","theme":"Dracula","lines":4,"new":[1],
        "hide_live_wpm":true,"hide_notifications":false,"hide_hostname":false,"no_save":true}"#;

    #[test]
    fn test_old_settings_are_imported() {
        let expected = ConfigState {
            kind: ModeKind::Words,
            words: 25,
            language: Some("spanish".to_string()),
            ascii: Some("Rust".to_string()),
            numbers: true,
            punctuation: true,
            cursor_variant: CursorVariant::Block,
            picker_variant: PickerVariant::Quake,
            theme: Some("Dracula".to_string()),
            lines: 4,
            hide_live_wpm: true,
            hide_hostname: false,
            no_save: true,
            ..ConfigState::default()
        };
        assert_eq!(import(OLD_STATE), expected);
        assert_eq!(import(&OLD_STATE[..40]), ConfigState::default());
        let state = import(r#"{"language":"klingon","mode":{"Zen":1},"lines":0}"#);
        assert_eq!(state.lines, 1);
        assert_eq!(state.language.as_deref(), Some(DEFAULT_LANGUAGE));
    }

    /// Only the menu changes the file. An option is for one session
    #[test]
    fn test_options_are_not_saved() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        let content = || std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, "").unwrap();
        let cli = Cli {
            time: Some(60),
            language: Some("spanish".to_string()),
            use_numbers: true,
            ..Default::default()
        };
        let mut config = Config {
            cli: cli.clone(),
            file: SettingsFile::at(Some(path.clone())),
            ..Default::default()
        };
        config.apply_cli_args(cli);
        assert_eq!(config.current_mode(), Mode::Time(60));
        config.save().unwrap();
        assert_eq!(content(), "");

        // but what is chosen in the menu counts, even if it is what the option said
        config.change_language("spanish".to_string());
        config.toggle(&Setting::Numbers).unwrap();
        config.save().unwrap();
        assert_eq!(content(), "language = \"spanish\"\nnumbers = false\n");
    }

    #[test]
    fn selecting_art_on_the_command_line_opens_neofetch_unless_overridden() {
        let mut config = Config::default();
        for (input, expected) in [
            ("speed", "Launch"),
            ("SLIPSTREAM", "Slipstream"),
            ("tier", "Tiers"),
        ] {
            config.apply_cli_args(Cli {
                ascii: Some(input.into()),
                ..Default::default()
            });
            assert_eq!(config.current_ascii_art(), expected);
            assert_eq!(config.current_results_variant(), ResultsVariant::Neofetch);
        }
        config.apply_cli_args(Cli {
            ascii: Some("Launch".into()),
            results: Some("graph".into()),
            ..Default::default()
        });
        assert_eq!(config.current_results_variant(), ResultsVariant::Graph);
    }

    #[test]
    fn test_theme_names_are_forgiving() {
        for name in ["Catppuccin Latte", "catppuccin-latte", "CatppuccinLatte"] {
            assert_eq!(find_theme(name).as_deref(), Some("Catppuccin Latte"));
        }
        assert_eq!(find_theme("tokyonight").as_deref(), Some("tokyonight"));
        assert_eq!(find_theme("no such theme"), None);
    }

    #[test]
    fn test_mode_constructor() {
        let time_mode = Mode::with_time(65);
        assert_eq!(time_mode.duration(), Some(Duration::from_secs(65)));
        assert_eq!(time_mode.value(), 65);
        assert_eq!(time_mode.count(), None);

        let word_mode = Mode::with_words(15);
        assert_eq!(word_mode.count(), Some(15));
        assert_eq!(word_mode.value(), 15);
        assert_eq!(word_mode.duration(), None);
    }

    #[test]
    fn test_toggles() {
        let mut config = Config::default();

        assert!(!config.is_enabled(Setting::Symbols));
        config.toggle(&Setting::Symbols).unwrap();
        assert!(config.is_enabled(Setting::Symbols));

        assert!(!config.is_enabled(Setting::Punctuation));
        config.toggle(&Setting::Punctuation).unwrap();
        assert!(config.is_enabled(Setting::Punctuation));

        assert!(!config.state.no_save);
        assert!(config.can_save_results());
        config.toggle(&Setting::SaveResults).unwrap();
        assert!(!config.can_save_results());

        assert!(!config.state.hide_live_wpm);
        assert!(!config.should_hide_live_wpm());
        config.toggle(&Setting::LiveWPM).unwrap();
        assert!(config.should_hide_live_wpm());

        assert!(!config.state.hide_notifications);
        assert!(!config.should_hide_notifications());
        config.toggle(&Setting::ShowNotifications).unwrap();
        assert!(config.should_hide_notifications())
    }

    #[test]
    fn completing_a_cli_badge_goal_does_not_forget_the_saved_goal() {
        let mut config = Config::default();
        config.state.badge_goal = Some(Badge::Iris);
        config.cli.badge_goal = Some("bolt".into());
        config.apply_cli_args(config.cli.clone());
        assert_eq!(config.badge_goal(), Some(Badge::Bolt));
        config.finish_badge_goal();
        assert_eq!(config.badge_goal(), None);
        assert!(!config.changed.contains("badge_goal"));
        config.follow_badge(Some(Badge::Shift));
        config.finish_badge_goal();
        assert!(config.changed.contains("badge_goal"));
    }

    #[test]
    fn test_options_for_a_single_session() {
        let cli = Cli {
            no_save: true,
            no_replays: true,
            no_animations: true,
            ..Default::default()
        };
        let mut config = Config {
            cli: cli.clone(),
            ..Default::default()
        };
        config.apply_cli_args(cli);
        assert!(!config.can_save_results() && config.should_hide_animations());
        assert!(!config.can_save_replays() && !config.state.no_replays);
        assert!(!config.state.no_save && !config.state.hide_animations);

        // what is chosen in the menu counts from then on
        for is_enabled in [true, false, true] {
            for setting in [
                Setting::SaveResults,
                Setting::SaveReplays,
                Setting::Animations,
            ] {
                config.toggle(&setting).unwrap();
                assert_eq!(config.is_enabled(setting), is_enabled);
            }
            assert_eq!(config.state.no_save, !is_enabled);
            assert_eq!(config.state.no_replays, !is_enabled);
            assert_eq!(config.state.hide_animations, !is_enabled);
        }
    }

    #[test]
    fn test_change_mode() {
        let mut config = Config::default();

        config.change_mode(Mode::with_time(150)).unwrap();
        assert_eq!(
            config.current_mode().duration(),
            Some(Duration::from_secs(150))
        );
        assert!(config.current_mode().is_time_mode());
        assert_eq!(config.current_mode().value(), 150);

        config.change_mode(Mode::with_words(79)).unwrap();
        assert_eq!(config.current_mode().count(), Some(79));
        assert!(config.current_mode().is_words_mode());
        assert_eq!(config.current_mode().value(), 79);
    }

    #[test]
    fn stored_modes_round_trip_and_unknown_names_still_mean_words() {
        for mode in ModeKind::ALL {
            assert_eq!(ModeKind::from_display(&mode.to_display()), mode);
        }
        assert_eq!(ModeKind::from_display("time"), ModeKind::Words);
        assert_eq!(ModeKind::from_display(""), ModeKind::Words);
    }

    #[test]
    fn test_mode_type() {
        let mut config = Config::default();

        config.change_mode(Mode::with_default_time()).unwrap();

        assert_eq!(config.current_mode().kind(), ModeKind::Time);
        assert_eq!(config.current_mode().kind().to_display(), "Time");
    }

    #[test]
    fn test_change_variants() {
        let mut config = Config::default();
        assert_eq!(config.current_cursor_variant(), CursorVariant::default());
        assert_eq!(config.current_picker_variant(), PickerVariant::default());
        assert_eq!(config.current_results_variant(), ResultsVariant::default());

        config.change_cursor_variant(CursorVariant::Underline);
        config.change_picker_variant(PickerVariant::Telescope);
        config.change_results_variant(ResultsVariant::Neofetch);

        assert_eq!(config.current_cursor_variant(), CursorVariant::Underline);
        assert_eq!(config.current_picker_variant(), PickerVariant::Telescope);
        assert_eq!(config.current_results_variant(), ResultsVariant::Neofetch);
    }

    #[test]
    fn test_current_language_with_custom_words() {
        let custom_word = "pog".to_string();
        let mut cli = Cli::default();
        let mut config = Config::default();
        cli.words = Some(custom_word.clone());
        config.cli = cli;

        assert_eq!(config.cli.words, Some(custom_word));
        assert_eq!(config.current_language(), "Custom");
    }

    #[test]
    fn test_custom_words_should_set_word_mode_with_count() {
        let custom_word = "about too soon".to_string();
        let cli = Cli {
            words: Some(custom_word),
            ..Default::default()
        };
        let mut config = Config {
            cli: cli.clone(),
            ..Default::default()
        };

        config.apply_cli_args(cli);

        assert_eq!(config.current_mode(), Mode::Words(3));
        // the next session is about something else
        assert_eq!(config.state.mode(), Mode::default());
    }

    #[test]
    fn test_changing_mode_should_clear_custom_words_flag() {
        let custom_word = "random word".to_string();
        let cli = Cli {
            words: Some(custom_word),
            ..Default::default()
        };
        let mut config = Config {
            cli: cli.clone(),
            ..Default::default()
        };

        config.apply_cli_args(cli);

        assert_eq!(config.cli.words, Some("random word".to_string()));

        config.change_mode(Mode::with_default_time()).unwrap();

        assert_eq!(config.cli.words, None);
    }

    #[test]
    fn test_setting_should_trigger_restart() {
        assert!(Setting::Symbols.should_trigger_restart());
        assert!(Setting::Numbers.should_trigger_restart());
        assert!(Setting::Punctuation.should_trigger_restart());
        assert!(!Setting::LiveWPM.should_trigger_restart());
        assert!(!Setting::ShowNotifications.should_trigger_restart());
        assert!(!Setting::ShowHostname.should_trigger_restart());
        assert!(!Setting::SaveResults.should_trigger_restart());
        assert!(!Setting::SaveReplays.should_trigger_restart());
        assert!(!Setting::Animations.should_trigger_restart());
    }
}
