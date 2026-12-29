use crate::{
    ascii,
    builders::lexicon_builder::LexiconBuilder,
    cli::Cli,
    constants::{
        DEFAULT_ASCII_ART, DEFAULT_LANGUAGE, DEFAULT_LINE_COUNT, DEFAULT_THEME,
        DEFAULT_TIME_MODE_DURATION_IN_SECS, DEFAULT_WORD_MODE_COUNT,
    },
    desktop,
    error::AppError,
    persistence::Persistence,
    race::Opponent,
    theme::Theme,
    variants::{CursorVariant, PickerVariant, ResultsVariant},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{fmt, time::Duration};

/// General settings that are toggleable
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Symbols,
    Numbers,
    Punctuation,
    LiveWPM,
    ShowNotifications,
    ShowHostname,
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
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum ModeKind {
    Time,
    Words,
}

/// Represents a typing test mode, either time-based or word-count based.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    Time(usize),
    Words(usize),
}

impl ModeKind {
    pub fn to_display(&self) -> String {
        match self {
            ModeKind::Time => "Time".to_string(),
            ModeKind::Words => "Words".to_string(),
        }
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
        }
    }

    /// Returns the kind of the test.
    pub fn kind(&self) -> ModeKind {
        if let Mode::Time(_) = self {
            ModeKind::Time
        } else {
            ModeKind::Words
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
        }
    }
}

impl Default for Mode {
    fn default() -> Self {
        Self::with_time(DEFAULT_TIME_MODE_DURATION_IN_SECS)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigState {
    #[serde(default)]
    pub mode: Mode,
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

/// The theme with this name. The names of themes come from many places and look like it, so
/// `rose-pine-dawn` finds `Rose Pine Dawn` too.
fn find_theme(name: &str) -> Option<String> {
    let simplify = |name: &str| -> String {
        name.chars()
            .filter(|chr| chr.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let themes = crate::theme::available_themes();
    let is_similar = |theme: &&String| simplify(theme) == simplify(name);
    themes
        .iter()
        .find(|theme| *theme == name)
        .or_else(|| themes.iter().find(is_similar))
        .cloned()
}

impl Default for ConfigState {
    fn default() -> Self {
        Self {
            debug: false,
            mode: Mode::default(),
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
            no_save: false,
            no_replays: false,
            knows_replays: false,
            hide_animations: false,
            race: Opponent::default(),
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Config {
    pub cli: Cli,
    state: ConfigState,
    persistence: Persistence,
    /// As long as there are words from the command line. It is not what the next session starts with
    own_words_mode: Option<Mode>,
}

impl Config {
    pub fn new(cli: Cli) -> Result<Self> {
        let persistence = Persistence::new()?;
        let mut config = Self {
            cli: cli.clone(),
            own_words_mode: None,
            state: Self::load_state(&persistence)?,
            persistence,
        };
        if config.state.theme.is_none() {
            config.state.theme = Some(default_theme().to_string());
        }
        config.apply_cli_args(cli);
        // the state file may be from a version with other languages
        if !LexiconBuilder::has_language(config.state.language.as_deref().unwrap_or_default()) {
            config.state.language = Some(DEFAULT_LANGUAGE.to_string());
        }
        config.persist()?;
        Ok(config)
    }

    fn load_state(p: &Persistence) -> Result<ConfigState> {
        if let Some(j) = p.get("config") {
            Ok(serde_json::from_str(j)?)
        } else {
            Ok(ConfigState::default())
        }
    }

    pub fn persist(&mut self) -> Result<()> {
        let json = serde_json::to_string(&self.state)?;
        let _ = self.persistence.set("config", &json);
        self.persistence.flush()?;
        Ok(())
    }

    pub(crate) fn apply_cli_args(&mut self, cli: Cli) {
        if let Some(time) = cli.time {
            self.state.mode = Mode::with_time(time as usize);
            // TODO: maybe is not a good idea to internally unwrap the option. It could be confusing for the user
            // if let Ok(mode) = Mode::with_time(time as usize) {
            //     self.state.mode = mode;
            // }
        }

        // NOTE: this is wrong. Currently `with_words` assumes we pass the number of words but
        // really what we want to pass is the words that the test itself is going to use.
        if let Some(count) = cli.words_count {
            self.state.mode = Mode::with_words(count)
        }

        self.own_words_mode = cli
            .words
            .as_ref()
            .map(|words| Mode::with_words(words.split_whitespace().count()));

        if let Some(theme_str) = &cli.theme {
            if let Some(name) = find_theme(theme_str) {
                self.state.theme = Some(name)
            } else if !self.state.hide_notifications && !cli.hide_notifications {
                crate::notify_warning!(format!(
                    "theme '{}' not found, keeping '{}'",
                    theme_str,
                    self.current_theme()
                        .unwrap_or_else(|| DEFAULT_THEME.to_string())
                ));
            }
        }

        if let Some(ascii_str) = &cli.ascii
            && ascii_str.parse::<ascii::Ascii>().is_ok()
        {
            self.state.ascii = Some(ascii_str.clone())
        }

        if let Some(cursor_str) = &cli.cursor
            && let Ok(variant) = cursor_str.parse::<CursorVariant>()
        {
            self.state.cursor_variant = variant;
        }

        if let Some(picker_str) = &cli.picker
            && let Ok(variant) = picker_str.parse::<PickerVariant>()
        {
            self.state.picker_variant = variant;
        }

        if let Some(results_str) = &cli.results
            && let Ok(variant) = results_str.parse::<ResultsVariant>()
        {
            self.state.results_variant = variant;
        }

        if cli.use_symbols {
            self.state.symbols = true;
        }

        if cli.use_numbers {
            self.state.numbers = true;
        }

        if cli.use_punctuation {
            self.state.punctuation = true;
        }

        if cli.hide_live_wpm {
            self.state.hide_live_wpm = true;
        }

        if cli.hide_notifications {
            self.state.hide_notifications = true;
        }

        if cli.hide_hostname {
            self.state.hide_hostname = true;
        }

        if let Some(lines) = cli.visible_lines {
            self.state.lines = lines;
        }

        if let Some(lang) = &cli.language {
            self.state.language = Some(lang.clone());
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
        self.own_words_mode.unwrap_or(self.state.mode)
    }

    /// Whether the text of the test is from `--words`
    pub const fn has_own_words(&self) -> bool {
        self.cli.words.is_some()
    }

    pub fn current_language(&self) -> String {
        if self.has_own_words() {
            CUSTOM_LANGUAGE.to_string()
        } else {
            self.state
                .language
                .clone()
                .unwrap_or_else(|| DEFAULT_LANGUAGE.to_string())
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

    pub const fn change_opponent(&mut self, opponent: Opponent) {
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
        self.state.theme = Some(theme.id().to_string())
    }

    pub fn change_language(&mut self, lang: String) {
        self.state.language = Some(lang);
    }

    pub fn change_ascii_art(&mut self, ascii_art: String) {
        self.state.ascii = Some(ascii_art);
    }

    pub fn change_mode(&mut self, mode: Mode) -> Result<()> {
        self.cli.clear_custom_words_flag();
        self.own_words_mode = None;
        self.state.mode = mode;
        Ok(())
    }

    pub fn change_cursor_variant(&mut self, variant: CursorVariant) {
        self.state.cursor_variant = variant;
    }

    pub fn change_picker_variant(&mut self, variant: PickerVariant) {
        self.state.picker_variant = variant;
    }

    pub fn change_results_variant(&mut self, variant: ResultsVariant) {
        self.state.results_variant = variant;
    }

    pub fn change_visible_lines_count(&mut self, count: u8) {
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

    /// Returns true the first time
    pub const fn introduce_replays(&mut self) -> bool {
        !std::mem::replace(&mut self.state.knows_replays, true)
    }

    pub fn is_enabled(&self, setting: Setting) -> bool {
        match setting {
            Setting::Symbols => self.state.symbols,
            Setting::Numbers => self.state.numbers,
            Setting::Punctuation => self.state.punctuation,
            Setting::LiveWPM => !self.state.hide_live_wpm,
            Setting::ShowNotifications => !self.state.hide_notifications,
            Setting::ShowHostname => !self.state.hide_hostname,
            Setting::SaveResults => self.can_save_results(),
            Setting::SaveReplays => self.can_save_replays(),
            Setting::Animations => !self.should_hide_animations(),
        }
    }

    #[rustfmt::skip]
    pub fn toggle(&mut self, setting: &Setting) -> Result<(), AppError> {
        match setting {
            Setting::Symbols => self.state.symbols = !self.state.symbols,
            Setting::Numbers => self.state.numbers = !self.state.numbers,
            Setting::Punctuation => self.state.punctuation = !self.state.punctuation,
            Setting::LiveWPM => self.state.hide_live_wpm = !self.state.hide_live_wpm,
            Setting::ShowNotifications => self.state.hide_notifications = !self.state.hide_notifications,
            Setting::ShowHostname => self.state.hide_hostname = !self.state.hide_hostname,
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
        let state = serde_json::to_string(&config.state).unwrap();
        let state = state.replacen('{', r#"{"opponent":"Best","#, 1);
        let state: ConfigState = serde_json::from_str(&state).unwrap();
        assert_eq!(state.race, Opponent::Nobody);

        // the option is for a single session, unless something else is chosen in the menu
        config.cli.race = Some(Opponent::Last);
        assert_eq!(config.current_opponent(), Opponent::Last);
        assert_eq!(config.state.race, Opponent::Nobody);
        config.change_opponent(Opponent::Best);
        assert_eq!(config.current_opponent(), Opponent::Best);
        assert_eq!(config.state.race, Opponent::Best);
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
        assert_eq!(config.state.mode, Mode::default());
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
