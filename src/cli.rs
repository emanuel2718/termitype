use crate::builders::lexicon_builder::LexiconBuilder;
use crate::constants::{
    MAX_CUSTOM_LINE_COUNT, MAX_CUSTOM_TIME, MAX_CUSTOM_WORD_COUNT, MIN_CUSTOM_LINE_COUNT,
    MIN_CUSTOM_TIME, MIN_CUSTOM_WORD_COUNT,
};
use crate::quotes::QuoteLength;
use crate::race::Opponent;
use clap::Parser;

/// The CLI arguments
#[derive(Parser, Debug, Default, Clone)]
#[command(name = "termitype", about = "Terminal-based typing game.", version)]
#[command(group(
    clap::ArgGroup::new("mode")
        .args(&["time", "words", "quote"])
        .required(false)
        .multiple(false)
))]
pub struct Cli {
    /// Test duration in seconds. Enforces Time mode.
    #[arg(short = 't', long = "time", group = "mode", value_name = "SECONDS")]
    pub time: Option<u64>,

    /// Custom words for the test. Enforces Word mode.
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

    /// Include symbols in the test word pool
    #[arg(short = 's', long = "symbols", visible_alias = "use-symbols")]
    pub use_symbols: bool,

    /// Include punctuation in the test word pool
    #[arg(short = 'p', long = "punctuation", visible_alias = "use-punctuation")]
    pub use_punctuation: bool,

    /// Language dictionary the test will use
    #[arg(short = 'l', long, value_name = "LANG")]
    pub language: Option<String>,

    /// The theme of the application
    #[arg(long = "theme")]
    pub theme: Option<String>,

    /// The ASCII art used in the `Neofetch` results. `Speed` depends on how fast you are
    #[arg(long = "ascii")]
    pub ascii: Option<String>,

    /// Cursor style variant: beam, block, underline, blinking-beam, blinking-block, blinking-underline
    #[arg(long = "cursor", value_name = "STYLE")]
    pub cursor: Option<String>,

    /// There is only one style by now. Still accepted, so that nobody has to change their alias
    #[arg(long = "picker", value_name = "STYLE", hide = true)]
    pub picker: Option<String>,

    /// Results style variant: minimal, neofetch, graph
    #[arg(long = "results", value_name = "STYLE")]
    pub results: Option<String>,

    /// Who to race against this time: nobody, best, last, rival, nymph, worker, soldier, alate, queen, colony
    #[arg(long = "race", value_name = "OPPONENT")]
    pub race: Option<Opponent>,

    /// Number of visible text lines
    #[arg(long = "lines", value_name = "COUNT")]
    pub visible_lines: Option<u8>,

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

    /// Hide notifications
    #[arg(long = "hide-notifications")]
    pub hide_notifications: bool,

    /// Hide hostname on Neofetch results variant
    #[arg(long = "hide-hostname")]
    pub hide_hostname: bool,

    /// Do not save tests results this time
    #[arg(long = "no-save")]
    pub no_save: bool,

    /// Save results without a replay this time. In the menu it can be turned off for good
    #[arg(long = "no-replays")]
    pub no_replays: bool,

    /// Show every change at once instead of animating it this time
    #[arg(long = "no-animations")]
    pub no_animations: bool,

    /// Deletes all replays, but keeps the results
    #[arg(long = "delete-replays")]
    pub delete_replays: bool,

    /// Resets everything back to default state
    #[arg(long = "reset")]
    pub reset: bool,
}

impl Cli {
    pub fn validate(&self) -> Result<(), String> {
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

        if let Some(lang) = &self.language
            && !LexiconBuilder::has_language(lang)
        {
            return Err(format!(
                "Language '{lang}' not found. Available languages: {}",
                LexiconBuilder::available_languages().join(", ")
            ));
        }

        if let Some(words) = &self.words
            && !(MIN_CUSTOM_WORD_COUNT..=MAX_CUSTOM_WORD_COUNT)
                .contains(&words.split_whitespace().count())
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
    // TODO: add here the check to print to console (i.e languages, themes, etc.)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn test_reset_flag() {
        let cli = Cli {
            reset: true,
            ..Default::default()
        };
        assert!(cli.reset);
    }
}
