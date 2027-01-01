//! The bundled themes, word lists and ASCII arts. See `build.rs` for how they get here.

use crate::common::colorscheme::COLOR_COUNT;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

pub fn get_theme(name: &str) -> Option<&'static [[u8; 3]; COLOR_COUNT]> {
    let idx = theme_names().position(|theme| theme == name)?;
    THEME_COLORS.get(idx)
}

pub fn list_themes() -> Vec<String> {
    theme_names().map(String::from).collect()
}

pub(crate) fn theme_names() -> impl Iterator<Item = &'static str> {
    THEME_NAMES.split('\n')
}

/// Returns the words of a language, one per line. A few of them are phrases with spaces.
pub fn get_language(name: &str) -> Option<&'static str> {
    find(&LANGUAGES, name).map(Text::get)
}

pub(crate) fn has_language(name: &str) -> bool {
    find(&LANGUAGES, name).is_some()
}

pub fn list_languages() -> Vec<String> {
    names(&LANGUAGES)
}

pub fn get_ascii(name: &str) -> Option<&'static str> {
    find(&ASCII_ARTS, name).map(Text::get)
}

pub(crate) fn has_ascii(name: &str) -> bool {
    find(&ASCII_ARTS, name).is_some()
}

pub fn list_ascii() -> Vec<String> {
    names(&ASCII_ARTS)
}

/// Returns the quotes in a language, for `quote::parse`
pub fn get_quotes(language: &str) -> Option<&'static str> {
    find(&QUOTES, language).map(Text::get)
}

pub(crate) fn has_quotes(language: &str) -> bool {
    find(&QUOTES, language).is_some()
}

pub fn list_quotes() -> Vec<String> {
    names(&QUOTES)
}

/// Word lists, quotes and pictures borrow their text for the life of the process.
/// Inflate a file once, and only if someone needs more than its name.
enum Text {
    Plain(&'static str),
    Packed {
        bytes: &'static [u8],
        size: usize,
        text: OnceLock<String>,
    },
}

impl Text {
    const fn packed(bytes: &'static [u8], size: usize) -> Self {
        Self::Packed {
            bytes,
            size,
            text: OnceLock::new(),
        }
    }

    fn get(&'static self) -> &'static str {
        match self {
            Self::Plain(text) => text,
            Self::Packed { bytes, size, text } => text.get_or_init(|| {
                // The build script supplies both the exact length and the raw DEFLATE stream.
                let mut output = vec![0; *size];
                let written = miniz_oxide::inflate::decompress_slice_iter_to_slice(
                    &mut output,
                    std::iter::once(*bytes),
                    false,
                    true,
                )
                .expect("valid bundled text");
                assert_eq!(written, *size);
                String::from_utf8(output).expect("bundled UTF-8")
            }),
        }
    }
}

fn find(table: &'static [(&str, Text)], name: &str) -> Option<&'static Text> {
    table
        .iter()
        .find(|(entry, _)| *entry == name)
        .map(|(_, content)| content)
}

fn names(table: &[(&str, Text)]) -> Vec<String> {
    table.iter().map(|(name, _)| (*name).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::{DEFAULT_ASCII_ART, DEFAULT_LANGUAGE, DEFAULT_THEME};

    #[test]
    fn test_defaults_exist() {
        assert!(get_theme(DEFAULT_THEME).is_some());
        assert!(get_language(DEFAULT_LANGUAGE).is_some());
        assert!(get_ascii(DEFAULT_ASCII_ART).is_some());
    }

    #[test]
    fn test_unknown_names() {
        assert!(get_theme("nope").is_none());
        assert!(get_language("nope").is_none());
        assert!(get_ascii("nope").is_none());
        assert!(get_quotes("nope").is_none());
    }

    #[test]
    fn bundled_text_matches_the_source_files() {
        let read = |kind: &str, name: &str, extension: &str| {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(kind)
                .join(format!("{name}.{extension}"));
            std::fs::read_to_string(path).unwrap().replace("\r\n", "\n")
        };
        for name in list_ascii() {
            let source = read("ascii", &name, "txt");
            assert_eq!(get_ascii(&name), Some(source.as_str()), "{name}");
        }
        for name in list_quotes() {
            let source = read("quotes", &name, "txt");
            assert_eq!(get_quotes(&name), Some(source.trim_end()), "{name}");
        }
        for name in list_languages() {
            let source = read("languages", &name, "json");
            let json: serde_json::Value = serde_json::from_str(&source).unwrap();
            let words = json["words"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|word| word.as_str())
                .map(str::trim)
                .filter(|word| !word.is_empty());
            assert!(get_language(&name).unwrap().lines().eq(words), "{name}");
        }
    }

    #[test]
    fn test_every_theme_is_listed_with_its_own_colors() {
        let themes = list_themes();
        assert_eq!(themes.len(), THEME_COLORS.len());
        assert!(themes.is_sorted_by_key(|name| name.to_lowercase()));
        // the first color is the background
        assert_eq!(get_theme("tokyonight").unwrap()[0], [0x1a, 0x1b, 0x26]);
    }
}
