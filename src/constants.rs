pub const APP_NAME: &str = env!("CARGO_PKG_NAME");
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_LINE_COUNT: u8 = 3;
pub const DEFAULT_LANGUAGE: &str = "english";
pub const DEFAULT_THEME: &str = "tokyonight";
pub const DEFAULT_ASCII_ART: &str = "Termitype";
pub const DEFAULT_RESULTS_VARIANT: &str = "graph";

pub const WPS_TARGET: usize = 6; // words per second target; approx 350 / 60

pub const MIN_CUSTOM_TIME: usize = 1;
pub const MAX_CUSTOM_TIME: usize = 300; // 5 mins
pub const DEFAULT_TIME_MODE_DURATION_IN_SECS: usize = 30; // 30 seconds

pub const MIN_CUSTOM_WORD_COUNT: usize = 1;
pub const MAX_CUSTOM_WORD_COUNT: usize = 5_000;
pub const DEFAULT_WORD_MODE_COUNT: usize = 50; // 50 words

/// Results of tests that are shorter than these do not count
pub const MIN_SECONDS_TO_COUNT: usize = 15;
pub const MIN_WORDS_TO_COUNT: usize = 10;

pub const MIN_CUSTOM_LINE_COUNT: usize = 1;
pub const MAX_CUSTOM_LINE_COUNT: usize = 10;

/// Letters that can be typed past the end of a word
pub const MAX_EXTRA_LETTERS: usize = 20;

pub const STATE_FILE: &str = "state";

/// Returns the logger file name
pub fn logger_file() -> &'static str {
    #[cfg(debug_assertions)]
    {
        ".log-dev"
    }
    #[cfg(not(debug_assertions))]
    {
        ".log"
    }
}

/// Returns the database file name
pub fn db_file() -> &'static str {
    #[cfg(debug_assertions)]
    {
        ".termitype-dev.db"
    }
    #[cfg(not(debug_assertions))]
    {
        ".termitype.db"
    }
}
