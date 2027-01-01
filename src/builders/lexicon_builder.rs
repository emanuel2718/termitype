//! Makes up the text of a test. Which words are picked and how punctuation and numbers are mixed in
//! follows `words-generator.ts` of Monkeytype.

use std::{collections::HashMap, sync::OnceLock};

use rand::{Rng, rngs::ThreadRng, seq::IndexedRandom};

use crate::{
    assets,
    common::{quote::Quote, script::narrow},
    config::{Config, Mode, Setting},
    constants::{DEFAULT_LANGUAGE, WPS_TARGET},
    error::AppError,
    log_debug, quotes,
};

const MIN_POSSIBLE_WORD_COUNT: usize = 100;
/// How often to look for a better word before settling for the one we have
const MAX_REROLLS: usize = 100;

const SYMBOLS: &[char] = &[
    '@', '#', '$', '%', '&', '*', '(', ')', '+', '-', '/', '=', '?', '<', '>', '`', '{', '|', '}',
    '~', '^', '_',
];
/// Input methods for Chinese type two characters for each of the last two, as in `……`
const CHINESE_SYMBOLS: &[char] = SYMBOLS.split_at(SYMBOLS.len() - 2).0;
const SYMBOL_PROBABILITY: f64 = 0.20;
const NUMBER_PROBABILITY: f64 = 0.10;
const MAX_NUMBER_LENGTH: usize = 4;

const CODE_BRACKETS: &[(char, char)] = &[('(', ')'), ('{', '}'), ('[', ']'), ('<', '>')];
const CODE_SPECIALS: &[&str] = &["{", "}", "[", "]", "(", ")", ";", "=", "+", "%", "/"];
const C_SPECIALS: &[&str] = &[
    "{", "}", "[", "]", "(", ")", ";", "=", "+", "%", "/", "/*", "*/", "//", "!=", "==", "<=",
    ">=", "||", "&&", "<<", ">>", "%=", "&=", "*=", "++", "+=", "--", "-=", "/=", "^=", "|=",
];

const CONTRACTIONS: &[(&str, &[&str])] = &[
    ("are", &["aren't"]),
    ("can", &["can't"]),
    ("could", &["couldn't"]),
    ("did", &["didn't"]),
    ("does", &["doesn't"]),
    ("do", &["don't"]),
    ("had", &["hadn't"]),
    ("has", &["hasn't"]),
    ("have", &["haven't"]),
    ("is", &["isn't"]),
    ("it", &["it's", "it'll"]),
    ("i", &["i'm", "i'll", "i've", "i'd"]),
    ("you", &["you'll", "you're", "you've", "you'd"]),
    ("that", &["that's", "that'll", "that'd"]),
    ("must", &["mustn't", "must've"]),
    ("there", &["there's", "there'll", "there'd"]),
    ("he", &["he's", "he'll", "he'd"]),
    ("she", &["she's", "she'll", "she'd"]),
    ("we", &["we're", "we'll", "we'd"]),
    ("they", &["they're", "they'll", "they'd"]),
    ("should", &["shouldn't", "should've"]),
    ("was", &["wasn't"]),
    ("were", &["weren't"]),
    ("will", &["won't"]),
    ("would", &["wouldn't", "would've"]),
    ("going", &["goin'"]),
];

/// How the marks of a language look
struct Marks {
    stop: char,
    question: char,
    exclamation: char,
    comma: char,
    colon: char,
    semicolon: char,
    brackets: (char, char),
    has_double_quotes: bool,
    has_single_quotes: bool,
    /// There is a space before the ones with two parts
    is_french: bool,
}

const USUAL_MARKS: Marks = Marks {
    stop: '.',
    question: '?',
    exclamation: '!',
    comma: ',',
    colon: ':',
    semicolon: ';',
    brackets: ('(', ')'),
    has_double_quotes: true,
    has_single_quotes: true,
    is_french: false,
};

const CHINESE_MARKS: Marks = Marks {
    stop: '。',
    question: '？',
    exclamation: '！',
    comma: '，',
    colon: '：',
    semicolon: '；',
    brackets: ('（', '）'),
    ..USUAL_MARKS
};

impl Marks {
    fn of(lang: &str) -> Self {
        match family(lang) {
            "chinese" => CHINESE_MARKS,
            "japanese" => Self {
                comma: '、',
                colon: ':',
                semicolon: ';',
                ..CHINESE_MARKS
            },
            "french" => Self {
                is_french: true,
                ..USUAL_MARKS
            },
            "russian" => Self {
                has_double_quotes: false,
                has_single_quotes: false,
                ..USUAL_MARKS
            },
            "ukrainian" => Self {
                has_single_quotes: false,
                ..USUAL_MARKS
            },
            _ => USUAL_MARKS,
        }
    }

    /// In French the mark is a word of its own, and as in Monkeytype it takes the place of this one
    fn add(&self, word: &str, mark: char) -> String {
        if self.is_french {
            mark.to_string()
        } else {
            format!("{word}{mark}")
        }
    }
}

#[derive(Debug)]
pub struct Lexicon {
    pub words: String,
    /// Where the text is from, if it is a quote
    pub source: Option<&'static str>,
    builder: LexiconBuilder,
}

impl Lexicon {
    /// Creates a new Lexicon with words generated from the config.
    pub fn new(config: &Config) -> Result<Self, AppError> {
        let mut builder = LexiconBuilder::new();
        let words = builder.generate_test(config)?;
        let source = builder.quote.map(|quote| quote.source);
        Ok(Self {
            words,
            source,
            builder,
        })
    }

    /// Regenerates the lexicon composition.
    pub fn regenerate(&mut self, config: &Config) -> Result<(), AppError> {
        self.words = self.builder.generate_test(config)?;
        self.source = self.builder.quote.map(|quote| quote.source);
        Ok(())
    }

    /// What decides when the test is over. A quote is a number of words like any other
    pub fn mode(&self, config: &Config) -> Mode {
        match config.current_mode() {
            Mode::Quote(_) => Mode::with_words(self.words.split(' ').count()),
            mode => mode,
        }
    }

    /// Generates words that continue the current test
    pub fn more(&mut self, config: &Config) -> Result<String, AppError> {
        self.builder.generate(config, MIN_POSSIBLE_WORD_COUNT, None)
    }
}

#[derive(Debug, Default)]
pub struct LexiconBuilder {
    languages: HashMap<String, Vec<&'static str>>,
    rng: ThreadRng,
    /// The last two words of the text, the most recent one last
    previous: [String; 2],
    /// The one that this test is about
    quote: Option<Quote<'static>>,
    /// Closing mark for the spanish sentence we are in
    spanish_mark: Option<char>,
}

impl LexiconBuilder {
    /// Creates a new LexiconBuilder instance.
    pub fn new() -> Self {
        let mut builder = Self::default();
        let _ = builder.load_language(DEFAULT_LANGUAGE);
        builder
    }

    /// Generates the lexicon used in the typing test.
    pub fn generate_test(&mut self, config: &Config) -> Result<String, AppError> {
        let previous_quote = self.quote.take();
        if config.challenge == Some(crate::badges::Badge::Prompt) {
            return Ok(super::prompt::generate(&mut self.rng));
        }
        if let Some(custom_words) = config.own_words() {
            // every word takes one space to get to the next one, however the text was formatted
            let words: Vec<&str> = custom_words.split_whitespace().collect();
            return Ok(words.join(" "));
        }

        // if we are on time mode, we must ensure we generate enough words even for mythicalrocket
        let mode = config.current_mode();
        if let Mode::Quote(length) = mode {
            let previous = previous_quote.map(|quote| quote.text);
            let language = config.current_language();
            self.quote = quotes::pick(&language, length, previous, &mut self.rng);
            let quote = self.quote.ok_or(AppError::InvalidLanguage(language))?;
            return Ok(quote.text.to_string());
        }
        let (count, limit) = if mode.is_time_mode() {
            let count = (mode.value() * WPS_TARGET).max(MIN_POSSIBLE_WORD_COUNT);
            (count, None)
        } else {
            (mode.value(), Some(mode.value()))
        };
        log_debug!("The word count: {count}");

        self.previous = Default::default();
        self.spanish_mark = None;
        self.generate(config, count, limit)
    }

    /// Generates `count` words. If `limit` is given the text ends there, and so does its last
    /// sentence.
    fn generate(
        &mut self,
        config: &Config,
        count: usize,
        limit: Option<usize>,
    ) -> Result<String, AppError> {
        let lang = config.current_language();
        self.ensure_language_loaded(&lang)?;

        let uses_symbols = config.is_enabled(Setting::Symbols);
        let symbols = if family(&lang) == "chinese" {
            CHINESE_SYMBOLS
        } else {
            SYMBOLS
        };
        let uses_numbers = config.is_enabled(Setting::Numbers);
        let uses_punctuation = config.is_enabled(Setting::Punctuation);
        let keeps_case = uses_punctuation || is_code(&lang) || lang.starts_with("german");

        let mut text = String::with_capacity(count * 8);
        let mut phrase = "".split(' ');
        for idx in 0..count {
            // some entries consist of more than one word
            let picked = phrase.next().filter(|word| !word.is_empty());
            let picked = match picked {
                Some(word) => word,
                None => {
                    phrase = self
                        .pick_word(&lang, uses_punctuation, uses_numbers)
                        .split(' ');
                    phrase.next().unwrap_or_default()
                }
            };

            let mut word = if keeps_case {
                picked.to_string()
            } else {
                picked.to_lowercase()
            };
            if uses_punctuation {
                word = self.punctuate(word, &lang, idx, limit);
            }
            if uses_symbols && self.rng.random_bool(SYMBOL_PROBABILITY) {
                word.extend(symbols.choose(&mut self.rng));
            }
            if uses_numbers && self.rng.random_bool(NUMBER_PROBABILITY) {
                word = self.random_number();
            }

            if idx > 0 {
                text.push(' ');
            }
            text.push_str(&word);
            self.previous.swap(0, 1);
            self.previous[1] = word;
        }
        Ok(text)
    }

    /// Picks a random word that is neither of the last two and fits the settings
    fn pick_word(&mut self, lang: &str, punctuation: bool, numbers: bool) -> &'static str {
        let is_code = is_code(lang);
        let previous = self
            .previous
            .each_ref()
            .map(|word| word.replace(is_mark, "").to_lowercase());

        let mut word = "";
        for _ in 0..MAX_REROLLS {
            let Some(candidate) = self.languages[lang].choose(&mut self.rng) else {
                break;
            };
            word = *candidate;
            let first = word.split(' ').next().unwrap_or_default().to_lowercase();
            let is_repeated = previous.contains(&first);
            let is_unwanted_punctuation = !punctuation
                && (word == "I" || (!is_code && word.contains(is_punctuation_character)));
            let is_unwanted_number = !numbers && word.contains(|c: char| c.is_ascii_digit());
            if !(is_repeated || is_unwanted_punctuation || is_unwanted_number) {
                break;
            }
        }
        word
    }

    fn random_number(&mut self) -> String {
        let length = self.rng.random_range(1..=MAX_NUMBER_LENGTH);
        let lowest = 10_u32.pow(length as u32 - 1);
        self.rng.random_range(lowest..lowest * 10).to_string()
    }

    /// Port of `punctuateWord`. The odds are not what they look like, because each of them only
    /// comes into play when all before it did not.
    fn punctuate(&mut self, word: String, lang: &str, idx: usize, limit: Option<usize>) -> String {
        let is_code = is_code(lang);
        let is_spanish = lang.starts_with("spanish");
        let marks = Marks::of(lang);
        let previous = &self.previous[1];
        let last = previous.chars().last().unwrap_or(' ');
        let after_pause = [marks.comma, marks.stop].contains(&last);
        let after_colon = after_pause || [marks.semicolon, marks.colon].contains(&last);
        let after_semicolon = after_pause || last == marks.semicolon;
        let after_dash = previous == "-";
        let is_last = limit == Some(idx + 1);
        let is_second_to_last = limit == Some(idx + 2);

        if !is_code && (previous.is_empty() || ends_sentence(last)) {
            let word = capitalize(&word, lang);
            if is_spanish {
                let roll: f64 = self.rng.random();
                if roll > 0.9 {
                    self.spanish_mark = Some('?');
                    return format!("¿{word}");
                } else if roll > 0.8 {
                    self.spanish_mark = Some('!');
                    return format!("¡{word}");
                }
            }
            return word;
        }

        if (self.rng.random_bool(0.1) && !after_pause && !is_second_to_last) || is_last {
            if is_spanish {
                // Monkeytype has no full stops in spanish, which must be an oversight
                let mark = self.spanish_mark.take().unwrap_or('.');
                return format!("{word}{mark}");
            }
            match self.rng.random() {
                ..=0.8 => format!("{word}{}", marks.stop),
                ..0.9 => marks.add(&word, marks.question),
                _ => marks.add(&word, marks.exclamation),
            }
        } else if self.rng.random_bool(0.01) && !after_pause && marks.has_double_quotes {
            format!("\"{word}\"")
        } else if self.rng.random_bool(0.011) && !after_pause && marks.has_single_quotes {
            format!("'{word}'")
        } else if self.rng.random_bool(0.012) && !after_pause {
            let brackets = if is_code {
                CODE_BRACKETS
            } else {
                &[marks.brackets]
            };
            let (open, close) = brackets
                .choose(&mut self.rng)
                .copied()
                .unwrap_or(('(', ')'));
            format!("{open}{word}{close}")
        } else if self.rng.random_bool(0.013) && !after_colon {
            marks.add(&word, marks.colon)
        } else if self.rng.random_bool(0.014) && !after_pause && !after_dash {
            "-".to_string()
        } else if self.rng.random_bool(0.015) && !after_semicolon {
            marks.add(&word, marks.semicolon)
        } else if self.rng.random_bool(0.2) && last != marks.comma {
            format!("{word}{}", marks.comma)
        } else if self.rng.random_bool(0.25) && is_code {
            let specials = if lang.starts_with("code_c") {
                C_SPECIALS
            } else {
                CODE_SPECIALS
            };
            let special = specials.choose(&mut self.rng).copied();
            special.unwrap_or_default().to_string()
        } else if self.rng.random_bool(0.5) && lang.starts_with("english") {
            self.contract(word)
        } else {
            word
        }
    }

    /// Turns "do" into "don't" and so on
    fn contract(&mut self, word: String) -> String {
        let contraction = CONTRACTIONS
            .iter()
            .find(|(full, _)| word.eq_ignore_ascii_case(full))
            .and_then(|(_, contractions)| contractions.choose(&mut self.rng));
        match contraction {
            Some(contraction) if word.starts_with(char::is_uppercase) => {
                capitalize(contraction, DEFAULT_LANGUAGE)
            }
            Some(contraction) => (*contraction).to_string(),
            None => word,
        }
    }

    /// Ensures the language is loaded, load it if it isn't loaded already
    fn ensure_language_loaded(&mut self, lang: &str) -> Result<(), AppError> {
        if !self.languages.contains_key(lang) {
            self.load_language(lang)?;
        }
        Ok(())
    }

    /// Loads the given language.
    fn load_language(&mut self, lang: &str) -> Result<(), AppError> {
        let words = assets::get_language(lang)
            .ok_or_else(|| AppError::InvalidLanguage(lang.to_string()))?;
        self.languages
            .insert(lang.to_string(), words.lines().collect());
        Ok(())
    }

    /// Returns the list of available languages.
    /// The name as it is in the list, no matter how it is written
    pub fn find_language(name: &str) -> Option<&'static str> {
        let name = name.trim().to_lowercase().replace([' ', '-'], "_");
        let mut languages = Self::available_languages().iter();
        languages
            .find(|language| language.to_lowercase() == name)
            .map(String::as_str)
    }

    pub fn available_languages() -> &'static [String] {
        static LANGUAGES: OnceLock<Vec<String>> = OnceLock::new();
        LANGUAGES.get_or_init(assets::list_languages)
    }

    /// Checks if the given language is available.
    pub fn has_language(language: &str) -> bool {
        assets::get_language(language).is_some()
    }
}

fn is_code(lang: &str) -> bool {
    lang.starts_with("code")
}

/// The language without its variant
fn family(lang: &str) -> &str {
    lang.split('_').next().unwrap_or(lang)
}

const fn ends_sentence(c: char) -> bool {
    matches!(narrow(c), '.' | '?' | '!')
}

/// The marks that may be around a word
const fn is_mark(c: char) -> bool {
    matches!(narrow(c), '.' | '?' | '!' | '"' | ':' | '-' | ',' | '、')
}

const fn is_punctuation_character(c: char) -> bool {
    matches!(
        c,
        '-' | '='
            | '_'
            | '+'
            | '['
            | ']'
            | '{'
            | '}'
            | ';'
            | '\''
            | '\\'
            | ':'
            | '"'
            | '|'
            | ','
            | '.'
            | '/'
            | '<'
            | '>'
            | '?'
    )
}

fn capitalize(word: &str, lang: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        // it keeps its dot, as there is another letter without
        Some('i') if family(lang) == "turkish" => format!("İ{}", chars.as_str()),
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{Config, Mode},
        constants::MAX_CUSTOM_TIME,
    };
    use std::collections::HashSet;

    fn create_builder() -> LexiconBuilder {
        LexiconBuilder::new()
    }

    #[test]
    fn test_default_builder_state() {
        let builder = create_builder();
        assert!(!builder.languages.is_empty());
        assert!(builder.languages.contains_key(DEFAULT_LANGUAGE));
    }

    #[test]
    fn test_language_loading() {
        let mut builder = create_builder();
        assert!(builder.languages.contains_key(DEFAULT_LANGUAGE));
        builder
            .load_language("spanish")
            .expect("Failed to load spanish");
        assert!(builder.languages.contains_key("spanish"));
    }

    #[test]
    fn test_invalid_language() {
        let mut builder = create_builder();
        let result = builder.load_language("invalid");
        assert!(result.is_err());
    }

    #[test]
    fn test_no_back_to_back_duplicates() {
        let mut builder = create_builder();
        let mut config = Config::default();
        config
            .change_mode(crate::config::Mode::with_words(50))
            .unwrap();

        let test = builder.generate_test(&config).unwrap();
        let words: Vec<&str> = test.split_whitespace().collect();

        for i in 1..words.len() {
            assert_ne!(
                words[i],
                words[i - 1],
                "Found consecutive duplicate words: {} at index {}",
                words[i],
                i
            );
        }
    }

    #[test]
    fn test_word_count() {
        let mut builder = create_builder();
        let mut config = Config::default();
        let count = 10;
        config
            .change_mode(crate::config::Mode::with_words(count))
            .unwrap();

        let test = builder.generate_test(&config).unwrap();
        assert_eq!(test.split_whitespace().count(), count);
    }

    #[test]
    fn test_time_mode() {
        let mut builder = create_builder();
        let mut config = Config::default();
        let seconds_arr: [usize; 5] = [1, 10, 60, 120, MAX_CUSTOM_TIME];
        // do we have enough words for all the possible time mode ranges, even for fast typers?
        for seconds in seconds_arr {
            config.change_mode(Mode::with_time(seconds)).unwrap();
            let test = builder.generate_test(&config).unwrap();
            assert!(test.split_whitespace().count() >= WPS_TARGET * seconds);
        }
    }

    #[test]
    fn test_ensure_enough_words_low_time_modes() {
        let mut builder = create_builder();
        let mut config = Config::default();
        let seconds = 2;
        // Without enforcing `MIN_POSSIBLE_WORD_COUNT`, the test would generate only 2 * WPS_TARGET = 12 words.
        // Typing over 350 WPM in 2 seconds to finish is unrealistic, and having just 12 words show up looks rather odd.
        // To avoid this, we ensure at least `MIN_POSSIBLE_WORD_COUNT` words for better aesthetics and the cost is minimal
        config.change_mode(Mode::with_time(seconds)).unwrap();
        let test = builder.generate_test(&config).unwrap();
        assert!(test.split_whitespace().count() >= MIN_POSSIBLE_WORD_COUNT);
    }

    #[test]
    fn test_restart_generates_new_words_word_mode() {
        let mut builder = create_builder();
        let mut config = Config::default();
        let word_count = 20;
        config.change_mode(Mode::with_words(word_count)).unwrap();

        let first_test = builder.generate_test(&config).unwrap();
        let first_words: Vec<&str> = first_test.split_whitespace().collect();

        let second_test = builder.generate_test(&config).unwrap();
        let second_words: Vec<&str> = second_test.split_whitespace().collect();

        assert_eq!(first_words.len(), word_count);
        assert_eq!(second_words.len(), word_count);

        let first_set: HashSet<&str> = first_words.iter().cloned().collect();
        let second_set: HashSet<&str> = second_words.iter().cloned().collect();

        // they must not be the same set of words
        assert_ne!(
            first_set, second_set,
            "Restart should generate a new set of words, not just shuffle the existing ones. \
             First set: {first_set:?}, Second set: {second_set:?}"
        );

        assert_ne!(first_test, second_test);
    }

    fn generate(lang: &str, settings: &[Setting], count: usize) -> Vec<String> {
        let mut config = Config::default();
        config.change_mode(Mode::with_words(count)).unwrap();
        config.change_language(lang.to_string());
        for setting in settings {
            config.toggle(setting).unwrap();
        }
        let text = create_builder().generate_test(&config).unwrap();
        let words: Vec<String> = text.split(' ').map(String::from).collect();
        assert_eq!(words.len(), count, "{lang}");
        assert!(words.iter().all(|word| !word.is_empty()), "{lang}");
        words
    }

    #[test]
    fn test_plain_words_without_settings() {
        for lang in LexiconBuilder::available_languages() {
            let words = generate(lang, &[], 2000);
            for word in &words {
                assert!(
                    !word.contains(|c: char| c.is_ascii_digit()),
                    "{lang}: {word}"
                );
                if !is_code(lang) {
                    // nouns are always in upper case in german
                    let is_plain = lang == "german" || *word == word.to_lowercase();
                    assert!(is_plain, "{lang}: {word}");
                    assert!(!word.contains(is_punctuation_character), "{lang}: {word}");
                }
            }
        }
    }

    #[test]
    fn test_no_word_repeats_within_three() {
        let words = generate("english", &[], 2000);
        for three in words.windows(3) {
            assert!(three[0] != three[1] && three[0] != three[2], "{three:?}");
        }
    }

    #[test]
    fn test_numbers_replace_words() {
        let words = generate("english", &[Setting::Numbers], 5000);
        let numbers: Vec<_> = words
            .iter()
            .filter(|word| word.contains(|c: char| c.is_ascii_digit()))
            .collect();
        for number in &numbers {
            assert!(number.len() <= 4 && !number.starts_with('0'), "{number}");
            assert!(number.chars().all(|c| c.is_ascii_digit()), "{number}");
        }
        // one out of ten
        assert!((400..600).contains(&numbers.len()), "{}", numbers.len());
    }

    #[test]
    fn test_punctuation_makes_sentences() {
        let words = generate("english", &[Setting::Punctuation], 5000);
        assert!(words[0].starts_with(char::is_uppercase));
        assert!(words[words.len() - 1].ends_with(ends_sentence));
        for pair in words.windows(2) {
            if pair[0].ends_with(ends_sentence) {
                assert!(pair[1].starts_with(char::is_uppercase), "{pair:?}");
            }
        }
        for expected in ["-", ",", ".", "?", "!", ";", ":", "\"", "'", "(", "n't"] {
            assert!(
                words.iter().any(|word| word.contains(expected)),
                "{expected}"
            );
        }
    }

    #[test]
    fn test_spanish_marks_come_in_pairs() {
        let words = generate("spanish", &[Setting::Punctuation], 5000);
        let mut open = None;
        for word in &words {
            match word.chars().next() {
                Some('¿') => open = Some('?'),
                Some('¡') => open = Some('!'),
                _ => {}
            }
            if let Some(mark) = word.chars().last().filter(|c| ends_sentence(*c)) {
                assert_eq!(mark, open.take().unwrap_or('.'), "{word}");
            }
        }
    }

    #[test]
    fn test_marks_are_those_of_the_language() {
        let text = |lang| generate(lang, &[Setting::Punctuation], 8000).join(" ");
        for (lang, has, has_not) in [
            ("chinese_simplified", "。？！，：；（）\"'-", ".?!,:;()、"),
            ("japanese_hiragana", "。？！、:;（）\"'-", ".?!,：；()，"),
            ("korean", ".?!,:;()\"'-", "。？！，"),
            ("russian", ".?!,:;()-", "\"'"),
            ("ukrainian", ".?!,:;()\"-", "'"),
            ("turkish", "İ", ""),
        ] {
            let text = text(lang);
            assert!(has.chars().all(|chr| text.contains(chr)), "{lang}");
            assert!(!text.contains(|chr| has_not.contains(chr)), "{lang}");
        }
        let french = text("french");
        for word in french.split(' ') {
            let is_mark = |chr| "?!:;".contains(chr);
            assert!(word.len() == 1 || !word.contains(is_mark), "{word}");
        }
    }

    #[test]
    fn test_symbols_can_be_typed_with_an_input_method() {
        let text = |lang| generate(lang, &[Setting::Symbols], 8000).join(" ");
        let chinese = text("chinese_simplified");
        assert!(!chinese.contains(['^', '_']));
        assert!(CHINESE_SYMBOLS.iter().all(|chr| chinese.contains(*chr)));
        let english = text("english");
        assert!(SYMBOLS.iter().all(|chr| english.contains(*chr)));
    }

    #[test]
    fn test_custom_words_are_normalized() {
        let mut config = Config::default();
        config.cli.words = Some("  some   custom\nwords ".to_string());
        let text = create_builder().generate_test(&config).unwrap();
        assert_eq!(text, "some custom words");
    }

    #[test]
    fn test_more_words_continue_the_text() {
        let mut config = Config::default();
        config.toggle(&Setting::Punctuation).unwrap();
        let mut lexicon = Lexicon::new(&config).unwrap();
        for _ in 0..50 {
            let ended = lexicon.builder.previous[1].ends_with(ends_sentence);
            let more = lexicon.more(&config).unwrap();
            assert_eq!(more.split(' ').count(), MIN_POSSIBLE_WORD_COUNT);
            if ended {
                assert!(more.starts_with(char::is_uppercase), "{more}");
            }
        }
    }
}
