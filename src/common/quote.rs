//! The format of the quotes, which `build.rs` checks and the app reads.
//!
//! A quote is a line with the text and a line with `--` and where it is from. Between two of them there
//! is an empty line.

/// Shorter ones would not count, as nobody can beat the speed of a test with a few words
pub const MIN_WORDS: usize = 10;
pub const MAX_CHARS: usize = 640;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quote<'a> {
    pub text: &'a str,
    /// The work and who wrote it
    pub source: &'a str,
}

/// Skips what is no quote. See `check` for that
pub fn parse(content: &str) -> impl Iterator<Item = Quote<'_>> {
    content.split("\n\n").filter_map(|part| {
        let (text, source) = part.trim_matches('\n').split_once("\n-- ")?;
        Some(Quote { text, source })
    })
}

pub fn check(content: &str) -> Result<(), String> {
    let parts = content.split("\n\n").count();
    if parse(content).count() != parts {
        return Err("a quote is a line of text and a line with -- and its source".to_string());
    }
    for Quote { text, source } in parse(content) {
        let words: Vec<&str> = text.split(' ').collect();
        let problem = if text.contains('\n') || source.contains('\n') {
            "has more than two lines"
        } else if source.trim().is_empty() {
            "has no source"
        } else if words.iter().any(|word| word.is_empty()) {
            "has more spaces than it should"
        } else if words.len() < MIN_WORDS || text.chars().count() > MAX_CHARS {
            "is too short or too long"
        } else {
            continue;
        };
        return Err(format!("\"{text}\" {problem}"));
    }
    Ok(())
}
