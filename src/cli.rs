use crate::badges::{self, Badge, Pins};
use crate::builders::lexicon_builder::LexiconBuilder;
use crate::common::script::typing_text;
use crate::config::{RANDOM_THEME, find_theme};
use crate::constants::{
    MAX_CUSTOM_LINE_COUNT, MAX_CUSTOM_TIME, MAX_CUSTOM_WORD_COUNT, MIN_CUSTOM_LINE_COUNT,
    MIN_CUSTOM_TIME, MIN_CUSTOM_WORD_COUNT,
};
use crate::keymap::KeyMap;
use crate::quotes::QuoteLength;
use crate::race::Opponent;
use crate::variants::{CursorVariant, ResultsVariant};
use crate::{ascii, theme};
use clap::{Parser, ValueEnum, builder::PossibleValuesParser};

/// The CLI arguments
#[derive(Parser, Debug, Default, Clone)]
#[cfg_attr(test, derive(PartialEq))]
#[command(name = "termitype", about = "Terminal-based typing game.", version)]
#[command(group(
    clap::ArgGroup::new("mode")
        .args(&["time", "words", "quote"])
        .required(false)
        .multiple(false)
))]
#[command(group(
    clap::ArgGroup::new("operation")
        .args(["badges", "challenge", "stats", "leaderboard", "list", "delete_replays", "reset"])
        .multiple(false)
))]
pub struct Cli {
    /// Test duration in seconds. Enforces Time mode.
    #[arg(short = 't', long = "time", group = "mode", value_name = "SECONDS")]
    pub time: Option<u64>,

    /// Your own words for the test. Enforces Word mode.
    #[arg(short = 'w', long = "words", group = "mode", value_name = "WORDS")]
    pub words: Option<String>,

    /// Number (count) of words to type
    #[arg(short = 'c', long = "count", group = "mode", value_name = "COUNT")]
    pub words_count: Option<usize>,

    /// A passage from a book: any, short, medium or long
    #[arg(
        short = 'q',
        long = "quote",
        group = "mode",
        value_name = "LENGTH",
        num_args = 0..=1,
        default_missing_value = "any"
    )]
    pub quote: Option<QuoteLength>,

    /// Include numbers in the test word pool
    #[arg(short = 'n', long = "numbers", visible_alias = "use-numbers")]
    pub use_numbers: bool,

    /// No numbers, even if they are turned on in the settings
    #[arg(long = "no-numbers", overrides_with = "use_numbers")]
    pub no_numbers: bool,

    /// Include symbols in the test word pool
    #[arg(short = 's', long = "symbols", visible_alias = "use-symbols")]
    pub use_symbols: bool,

    /// No symbols, even if they are turned on in the settings
    #[arg(long = "no-symbols", overrides_with = "use_symbols")]
    pub no_symbols: bool,

    /// Include punctuation in the test word pool
    #[arg(short = 'p', long = "punctuation", visible_alias = "use-punctuation")]
    pub use_punctuation: bool,

    /// No punctuation, even if it is turned on in the settings
    #[arg(long = "no-punctuation", overrides_with = "use_punctuation")]
    pub no_punctuation: bool,

    /// Language dictionary the test will use
    #[arg(short = 'l', long, value_name = "LANG")]
    pub language: Option<String>,

    /// The theme of the application, or `random`
    #[arg(long = "theme")]
    pub theme: Option<String>,

    /// Use Neofetch art, including Launch, Slipstream, Tiers and Featured. --results takes precedence
    #[arg(long = "ascii")]
    pub ascii: Option<String>,

    /// Cursor style variant
    #[arg(
        long = "cursor",
        value_name = "STYLE",
        ignore_case = true,
        value_parser = PossibleValuesParser::new(CursorVariant::ALL.iter().map(CursorVariant::value))
    )]
    pub cursor: Option<String>,

    /// There is only one style by now. Still accepted, so that nobody has to change their alias
    #[arg(long = "picker", value_name = "STYLE", hide = true)]
    pub picker: Option<String>,

    /// Results style variant
    #[arg(
        long = "results",
        value_name = "STYLE",
        ignore_case = true,
        value_parser = PossibleValuesParser::new(ResultsVariant::ALL.iter().map(ResultsVariant::value))
    )]
    pub results: Option<String>,

    /// Who to race against this time: nobody, best, last, rival, nymph, worker, soldier, alate, queen, colony
    #[arg(long = "race", value_name = "OPPONENT")]
    pub race: Option<Opponent>,

    /// Number of visible text lines
    #[arg(long = "lines", value_name = "COUNT")]
    pub visible_lines: Option<u8>,

    /// Open the badge case
    #[arg(long)]
    pub badges: bool,

    /// Try a badge once with its required settings. See --list badges
    #[arg(long, value_name = "BADGE", conflicts_with = "no_save")]
    pub challenge: Option<Badge>,

    /// Follow a badge until earned, or none
    #[arg(long, value_name = "BADGE")]
    pub badge_goal: Option<String>,

    /// Up to three earned badges in display order, separated by commas, or none
    #[arg(long, value_name = "BADGES")]
    pub badge_pins: Option<Pins>,

    /// Display name for the banner, independent of your system username
    #[arg(long, value_name = "NAME", value_parser = badges::banner_name)]
    pub banner_name: Option<String>,

    /// Hide the line of pinned badges on Neofetch
    #[arg(long)]
    pub hide_badges: bool,

    /// Show the line of pinned badges on Neofetch
    #[arg(long, overrides_with = "hide_badges")]
    pub show_badges: bool,

    /// Start with the stats
    #[arg(long = "stats")]
    pub stats: bool,

    /// Start with the leaderboard
    #[arg(long = "leaderboard")]
    pub leaderboard: bool,

    /// Prints all names there are, or the keys, one on each line
    #[arg(long = "list", value_name = "WHAT")]
    pub list: Option<Listing>,

    /// Enables debug mode
    #[cfg(debug_assertions)]
    #[arg(short = 'd', long = "debug")]
    pub debug: bool,

    /// Start the app showing the results screen (debug only)
    #[cfg(debug_assertions)]
    #[arg(long = "show-results")]
    pub show_results: bool,

    /// Hide live WPM counter
    #[arg(long = "hide-live-wpm")]
    pub hide_live_wpm: bool,

    /// Show live WPM counter
    #[arg(long = "show-live-wpm", overrides_with = "hide_live_wpm")]
    pub show_live_wpm: bool,

    /// Hide notifications
    #[arg(long = "hide-notifications")]
    pub hide_notifications: bool,

    /// Show notifications
    #[arg(long = "show-notifications", overrides_with = "hide_notifications")]
    pub show_notifications: bool,

    /// Hide hostname on Neofetch results variant
    #[arg(long = "hide-hostname")]
    pub hide_hostname: bool,

    /// Show hostname on Neofetch results variant
    #[arg(long = "show-hostname", overrides_with = "hide_hostname")]
    pub show_hostname: bool,

    /// Do not save tests results this time
    #[arg(long = "no-save")]
    pub no_save: bool,

    /// Save results, even if that is turned off in the settings
    #[arg(long = "save", overrides_with = "no_save")]
    pub save: bool,

    /// Save results without a replay this time
    #[arg(long = "no-replays")]
    pub no_replays: bool,

    /// Save replays, even if that is turned off in the settings
    #[arg(long = "replays", overrides_with = "no_replays")]
    pub replays: bool,

    /// Show every change at once instead of animating it this time
    #[arg(long = "no-animations")]
    pub no_animations: bool,

    /// Show animations, even if they are turned off in the settings
    #[arg(long = "animations", overrides_with = "no_animations")]
    pub animations: bool,

    /// Deletes all replays, but keeps the results
    #[arg(long = "delete-replays")]
    pub delete_replays: bool,

    /// Deletes all results, badges and replays, and goes back to the usual settings. Asks first
    #[arg(long = "reset")]
    pub reset: bool,

    /// Do not ask before `--reset`
    #[arg(short = 'y', long = "yes", requires = "reset")]
    pub yes: bool,
}

/// What `--list` can show
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Listing {
    Languages,
    Themes,
    Ascii,
    Badges,
    Keys,
}

impl Listing {
    /// `keys` are only needed for those
    pub fn lines(self, keys: &KeyMap) -> Vec<String> {
        match self {
            Self::Languages => LexiconBuilder::available_languages().to_vec(),
            Self::Themes => theme::available_themes(),
            Self::Ascii => ascii::list_ascii(),
            Self::Badges => Badge::all()
                .map(|b| {
                    let source = match b {
                        Badge::Quill => "built-in quotes",
                        Badge::Prompt => "terminal exercise",
                        _ => "english",
                    };
                    format!("{:<9} {} · {source}", b.id(), b.rule())
                })
                .collect(),
            Self::Keys => {
                let mut lines = Vec::new();
                for (title, keys) in keys.sections() {
                    if !lines.is_empty() {
                        lines.push(String::new());
                    }
                    lines.push(title.to_string());
                    for (about, keys) in keys {
                        let keys = if keys.is_empty() { "none" } else { &keys };
                        lines.push(format!("  {about:<26} {keys}"));
                    }
                }
                lines
            }
        }
    }
}

impl Cli {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(name) = &self.badge_goal {
            badges::goal(name)?;
        }
        if let Some(t) = self.time
            && (t < MIN_CUSTOM_TIME as u64 || t > MAX_CUSTOM_TIME as u64)
        {
            return Err(format!(
                "Time must be between {MIN_CUSTOM_TIME} and {MAX_CUSTOM_TIME} seconds"
            ));
        }
        if let Some(c) = self.words_count
            && !(MIN_CUSTOM_WORD_COUNT..=MAX_CUSTOM_WORD_COUNT).contains(&c)
        {
            return Err(format!(
                "Word count must be between {MIN_CUSTOM_WORD_COUNT} and {MAX_CUSTOM_WORD_COUNT}"
            ));
        }

        if let Some(lines) = self.visible_lines
            && !(MIN_CUSTOM_LINE_COUNT..=MAX_CUSTOM_LINE_COUNT).contains(&usize::from(lines))
        {
            return Err(format!(
                "Line count must be between {MIN_CUSTOM_LINE_COUNT} and {MAX_CUSTOM_LINE_COUNT}"
            ));
        }

        if let Some(name) = &self.language
            && LexiconBuilder::find_language(name).is_none()
        {
            return Err(not_found("language", name, "languages"));
        }
        if let Some(name) = &self.theme
            && name != RANDOM_THEME
            && find_theme(name).is_none()
        {
            return Err(not_found("theme", name, "themes"));
        }
        if let Some(name) = &self.ascii
            && ascii::find_ascii(name).is_none()
        {
            return Err(not_found("ASCII art", name, "ascii"));
        }

        if let Some(words) = &self.words
            && !(MIN_CUSTOM_WORD_COUNT..=MAX_CUSTOM_WORD_COUNT)
                .contains(&typing_text(words).split_whitespace().count())
        {
            return Err(format!(
                "Word count must be between {MIN_CUSTOM_WORD_COUNT} and {MAX_CUSTOM_WORD_COUNT}"
            ));
        }
        Ok(())
    }

    pub fn clear_reset_flag(&mut self) {
        self.reset = false;
    }

    pub fn clear_custom_words_flag(&mut self) {
        if self.words.is_some() {
            self.words = None
        }
    }
}

fn not_found(what: &str, name: &str, list: &str) -> String {
    format!("There is no {what} '{name}'. `termitype --list {list}` shows all of them")
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn starting_without_options_uses_the_parser_defaults() {
        assert_eq!(Cli::try_parse_from(["termitype"]).unwrap(), Cli::default());
    }

    #[test]
    fn test_validate_default() {
        let cli = Cli::default();
        assert!(cli.validate().is_ok());
    }

    #[test]
    fn test_validate_valid_time() {
        // good
        let cli = Cli {
            time: Some(30),
            words_count: None,
            ..Default::default()
        };
        assert!(cli.validate().is_ok());

        // too low
        let cli = Cli {
            time: Some(0),
            words_count: None,
            ..Default::default()
        };
        assert!(cli.validate().is_err());
        assert_eq!(
            cli.validate().unwrap_err(),
            "Time must be between 1 and 300 seconds"
        );

        // too high
        let cli = Cli {
            time: Some(301),
            words_count: None,
            ..Default::default()
        };
        assert!(cli.validate().is_err());
    }

    #[test]
    fn test_validate_valid_count() {
        // good
        let cli = Cli {
            time: None,
            words_count: Some(100),
            ..Default::default()
        };
        assert!(cli.validate().is_ok());

        // too low
        let cli = Cli {
            time: None,
            words_count: Some(0),
            ..Default::default()
        };
        assert!(cli.validate().is_err());
        assert_eq!(
            cli.validate().unwrap_err(),
            "Word count must be between 1 and 5000"
        );

        // too high
        let cli = Cli {
            time: None,
            words_count: Some(5001),
            ..Default::default()
        };
        assert!(cli.validate().is_err());
    }

    #[test]
    fn custom_text_must_include_a_visible_target() {
        let mut cli = Cli {
            words: Some("\u{200b} \u{301}\u{feff}".into()),
            ..Cli::default()
        };
        assert!(cli.validate().is_err());
        cli.words = Some("e\u{301}".into());
        assert!(cli.validate().is_ok());
    }

    #[test]
    fn test_validate_words_should_respect_count_rules() {
        // good
        let normal_text = "word ".repeat(MAX_CUSTOM_WORD_COUNT);
        let empty_text = "".to_string();
        let long_text = "word ".repeat(MAX_CUSTOM_WORD_COUNT + 1);
        let cli = Cli {
            time: None,
            words: Some(normal_text),
            ..Default::default()
        };
        assert!(cli.validate().is_ok());

        // lower than min count
        let cli = Cli {
            time: None,
            words: Some(empty_text),
            ..Default::default()
        };
        assert!(cli.validate().is_err());
        assert_eq!(
            cli.validate().unwrap_err(),
            "Word count must be between 1 and 5000"
        );

        // higher than min count
        let cli = Cli {
            time: None,
            words: Some(long_text.clone()),
            ..Default::default()
        };
        assert!(cli.validate().is_err());
        assert_eq!(
            cli.validate().unwrap_err(),
            "Word count must be between 1 and 5000"
        );
    }

    #[test]
    fn test_validate_line_count() {
        for (lines, is_valid) in [(0, false), (1, true), (10, true), (11, false)] {
            let cli = Cli {
                visible_lines: Some(lines),
                ..Default::default()
            };
            assert_eq!(cli.validate().is_ok(), is_valid, "{lines} lines");
        }
    }

    #[test]
    fn test_validate_language() {
        for (lang, is_valid) in [("spanish", true), ("klingon", false)] {
            let cli = Cli {
                language: Some(lang.to_string()),
                ..Default::default()
            };
            assert_eq!(cli.validate().is_ok(), is_valid, "{lang}");
        }
    }

    #[test]
    fn test_validate_blank_words() {
        let cli = Cli {
            words: Some("  ".to_string()),
            ..Default::default()
        };
        assert!(cli.validate().is_err());
    }

    #[test]
    fn test_names_can_be_written_in_other_ways() {
        let parse = |args: &[&str]| Cli::try_parse_from(["termitype"].iter().chain(args)).unwrap();
        for (args, is_valid) in [
            (["--theme", "tokyonight"], true),
            (["--theme", "random"], true),
            (["--theme", "nope"], false),
            (["--ascii", "arch linux"], true),
            (["--ascii", "speed"], true),
            (["--ascii", "nope"], false),
            (["--language", "Chinese simplified"], true),
        ] {
            assert_eq!(parse(&args).validate().is_ok(), is_valid, "{args:?}");
        }
        for args in [["--cursor", "laser"], ["--results", "fancy"]] {
            assert!(Cli::try_parse_from(["termitype", args[0], args[1]]).is_err());
        }
        assert_eq!(
            parse(&["--cursor", "Block"]).cursor.as_deref(),
            Some("Block")
        );
    }

    /// Whoever has an option in an alias can still ask for the opposite
    #[test]
    fn test_the_last_one_of_two_opposites_counts() {
        let command = Cli::command();
        let names: Vec<&str> = command
            .get_arguments()
            .filter_map(|arg| arg.get_long())
            .collect();
        for (one, other) in [
            ("numbers", "no-numbers"),
            ("symbols", "no-symbols"),
            ("punctuation", "no-punctuation"),
            ("hide-live-wpm", "show-live-wpm"),
            ("hide-notifications", "show-notifications"),
            ("hide-hostname", "show-hostname"),
            ("hide-badges", "show-badges"),
            ("save", "no-save"),
            ("replays", "no-replays"),
            ("animations", "no-animations"),
        ] {
            assert!(names.contains(&one) && names.contains(&other));
            for (first, last) in [(one, other), (other, one)] {
                let args = [
                    "termitype".into(),
                    format!("--{first}"),
                    format!("--{last}"),
                ];
                let matches = Cli::command().get_matches_from(args);
                let is_set = |name: &str| {
                    let mut all = command.get_arguments();
                    let arg = all.find(|arg| arg.get_long() == Some(name)).unwrap();
                    matches.get_flag(arg.get_id().as_str())
                };
                assert!(is_set(last) && !is_set(first), "--{first} --{last}");
            }
        }
    }

    #[test]
    fn badge_flags_validate_goals_pins_and_launch_modes() {
        use crate::config::{Config, Setting};
        let cli = Cli::try_parse_from([
            "termitype",
            "--challenge",
            "1K",
            "--badge-pins",
            "bolt,Zero",
            "--badge-goal",
            "120x120",
            "--results",
            "banner",
            "--banner-name",
            "Mo",
            "--hide-badges",
        ])
        .unwrap();
        cli.validate().unwrap();
        assert_eq!(cli.challenge, Some(Badge::OneK));
        let mut config = Config::default();
        config.apply_cli_args(cli);
        assert_eq!(config.pins().value(), "bolt,zero");
        assert_eq!(config.badge_goal(), Some(Badge::Endurance));
        assert_eq!(config.banner_name(), "Mo");
        assert!(!config.is_enabled(Setting::ShowBadges));
        assert_eq!(config.current_results_variant(), ResultsVariant::Banner);
        for flags in [
            "--challenge bad",
            "--challenge bolt --no-save",
            "--challenge zero --stats",
            "--badges --list badges",
            "--badge-pins 1k,1k",
            "--banner-name a/b",
            "--badge-goal test",
        ] {
            let parsed =
                Cli::try_parse_from(std::iter::once("termitype").chain(flags.split_whitespace()));
            assert!(!parsed.is_ok_and(|cli| cli.validate().is_ok()), "{flags}");
        }
    }

    #[test]
    fn test_the_readme_has_all_options() {
        let Ok(readme) = std::fs::read_to_string("README.md") else {
            return; // the Nix build has no docs
        };
        for arg in Cli::command().get_arguments() {
            let Some(name) = arg.get_long() else { continue };
            if arg.is_hide_set() || ["debug", "show-results"].contains(&name) {
                continue;
            }
            assert!(readme.contains(&format!("`--{name}")), "--{name}");
        }
    }

    /// The README used to list these, so they have to work
    #[test]
    fn test_documented_aliases() {
        let args = [
            "termitype",
            "--use-numbers",
            "--use-symbols",
            "--use-punctuation",
        ];
        let cli = Cli::parse_from(args);
        assert!(cli.use_numbers && cli.use_symbols && cli.use_punctuation);
    }

    #[test]
    fn test_only_one_startup_operation_can_run() {
        let operations: &[&[&str]] = &[
            &["--stats"],
            &["--leaderboard"],
            &["--list", "keys"],
            &["--delete-replays"],
            &["--reset", "--yes"],
        ];
        for first in operations {
            let args = std::iter::once("termitype").chain(first.iter().copied());
            assert!(Cli::try_parse_from(args.clone()).is_ok());
            for second in operations {
                if first != second {
                    let both = args.clone().chain(second.iter().copied());
                    let error = Cli::try_parse_from(both).unwrap_err();
                    assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
                }
            }
        }
        assert!(Cli::try_parse_from(["termitype", "--yes"]).is_err());
    }
}
