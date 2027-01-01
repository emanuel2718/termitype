//! The bundled themes, word lists and ASCII arts. See `build.rs` for how they get here.

use crate::common::colorscheme::COLOR_COUNT;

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
    find(LANGUAGES, name)
}

pub fn list_languages() -> Vec<String> {
    names(LANGUAGES)
}

pub fn get_ascii(name: &str) -> Option<&'static str> {
    find(ASCII_ARTS, name)
}

pub fn list_ascii() -> Vec<String> {
    names(ASCII_ARTS)
}

/// Returns the quotes in a language, for `quote::parse`
pub fn get_quotes(language: &str) -> Option<&'static str> {
    find(QUOTES, language)
}

pub fn list_quotes() -> Vec<String> {
    names(QUOTES)
}

fn find(table: &'static [(&str, &str)], name: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(entry, _)| *entry == name)
        .map(|(_, content)| *content)
}

fn names(table: &[(&str, &str)]) -> Vec<String> {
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
