//! Passages from books. All of them are in the public domain, see `docs/quotes.md`.

use crate::{
    assets,
    common::quote::{self, Quote},
    constants::DEFAULT_LANGUAGE,
};
use rand::{Rng, seq::IteratorRandom};
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// Results can only be compared if this is the same, so the numbers are stored and must not change
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum QuoteLength {
    #[default]
    Any = 0,
    Short = 1,
    Medium = 2,
    Long = 3,
}

impl QuoteLength {
    pub const ALL: [Self; 4] = [Self::Any, Self::Short, Self::Medium, Self::Long];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Short => "short",
            Self::Medium => "medium",
            Self::Long => "long",
        }
    }

    /// The counterpart to `as usize`
    pub fn from_value(value: usize) -> Self {
        Self::ALL.get(value).copied().unwrap_or_default()
    }

    /// The same limits as in Monkeytype, where there is one more for what is longer than 600
    fn includes(self, text: &str) -> bool {
        self.includes_chars(text.chars().count())
    }

    pub(crate) fn includes_chars(self, chars: usize) -> bool {
        match self {
            Self::Any => true,
            Self::Short => chars <= 100,
            Self::Medium => (101..=300).contains(&chars),
            Self::Long => chars > 300,
        }
    }

    /// About how many words of five letters there are in one. The exact number is not stored with the
    /// result
    pub const fn typical_words(self) -> usize {
        match self {
            Self::Any => 40,
            Self::Short => 16,
            Self::Medium => 38,
            Self::Long => 80,
        }
    }
}

impl FromStr for QuoteLength {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let name = name.to_lowercase();
        Self::ALL
            .into_iter()
            .find(|length| length.name() == name)
            .ok_or_else(|| {
                let names = Self::ALL.map(Self::name).join(", ");
                format!("there is no '{name}', try one of: {names}")
            })
    }
}

/// The language of the quotes for somebody who types in this one. That is the same if we have any in
/// it. Word lists of the same language have different sizes, such as `english_5k`.
pub fn language_for(language: &str) -> &str {
    let base = language.split('_').next().unwrap_or(language);
    [language, base]
        .into_iter()
        .find(|name| assets::get_quotes(name).is_some())
        .unwrap_or(DEFAULT_LANGUAGE)
}

/// A random one, but not the one before again
pub fn pick(
    language: &str,
    length: QuoteLength,
    previous: Option<&str>,
    rng: &mut impl Rng,
) -> Option<Quote<'static>> {
    let quotes = quote::parse(assets::get_quotes(language_for(language))?);
    let fitting = quotes.filter(|quote| length.includes(quote.text));
    let is_new = |quote: &Quote| previous != Some(quote.text);
    fitting.filter(is_new).choose(rng)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_there_are_quotes_of_every_length() {
        let mut rng = rand::rng();
        for language in assets::list_quotes() {
            let content = assets::get_quotes(&language).unwrap();
            quote::check(content).unwrap();
            let quotes: Vec<Quote> = quote::parse(content).collect();
            let texts: HashSet<&str> = quotes.iter().map(|quote| quote.text).collect();
            assert_eq!(
                texts.len(),
                quotes.len(),
                "one of {language} is there twice"
            );
            for length in QuoteLength::ALL {
                let mut previous = None;
                for _ in 0..20 {
                    let quote = pick(&language, length, previous, &mut rng).unwrap();
                    assert!(length.includes(quote.text), "{language} {length:?}");
                    assert_ne!(previous, Some(quote.text));
                    previous = Some(quote.text);
                }
            }
        }
    }

    /// Marks that look nice in a book are on no keyboard
    #[test]
    fn test_quotes_can_be_typed() {
        for language in assets::list_quotes() {
            for Quote { text, .. } in quote::parse(assets::get_quotes(&language).unwrap()) {
                let is_typeable = |chr: char| {
                    chr.is_ascii_graphic()
                        || chr == ' '
                        || (chr.is_alphabetic() && !matches!(chr, 'œ' | 'Œ' | 'æ' | 'Æ'))
                        || matches!(chr, '¿' | '¡')
                };
                let odd: String = text.chars().filter(|chr| !is_typeable(*chr)).collect();
                assert_eq!(odd, "", "{text}");
            }
        }
    }

    #[test]
    fn test_language_of_quotes() {
        assert_eq!(language_for("english_5k"), "english");
        assert_eq!(language_for("spanish"), "spanish");
        assert_eq!(language_for("code_rust"), "english");
    }

    #[test]
    fn test_lengths_can_be_stored() {
        for length in QuoteLength::ALL {
            assert_eq!(QuoteLength::from_value(length as usize), length);
            assert_eq!(length.name().parse(), Ok(length));
        }
        assert!("huge".parse::<QuoteLength>().is_err());
    }
}
