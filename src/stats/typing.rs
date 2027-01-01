//! What replays tell about the way you type. A result only knows how fast it was, but a replay knows
//! where the time went.

use super::Mean;
use crate::{
    common::script::{strokes, strokes_per_char},
    mistakes::Kind,
    replay::Recording,
};
use std::{collections::HashMap, time::Duration};

/// How often something has to happen until it says anything
const MIN_KEYS: u32 = 10;
const MIN_PAIRS: u32 = 6;
const MIN_WORDS: u32 = 3;
/// Anything that went wrong only once is a coincidence
const MIN_MISSES: u32 = 2;
/// Words that cost less than this are not worth a look
const MIN_LOST_MILLIS: f64 = 500.0;

/// Somebody who waits for longer than this is doing something else
const LONGEST_WAIT: Duration = Duration::from_secs(2);
/// Nobody presses two keys faster than that. Input methods for Chinese or Japanese type whole words at
/// once, and that says nothing about their characters
const SHORTEST_WAIT: Duration = Duration::from_millis(2);
/// The rows of a keyboard, and how far to the right each of them starts. Others than QWERTY look alike
/// to termitype, as it only sees letters
pub const KEYBOARD: [(&str, f64); 3] =
    [("qwertyuiop", 0.0), ("asdfghjkl", 0.25), ("zxcvbnm", 0.75)];
/// The fingers from left to right with their keys. The thumbs only have the space
pub const FINGERS: [(&str, &str); 8] = [
    ("pinky", "qaz"),
    ("ring", "wsx"),
    ("middle", "edc"),
    ("index", "rfvtgb"),
    ("index", "yhnujm"),
    ("middle", "ik"),
    ("ring", "ol"),
    ("pinky", "p"),
];
/// The letters in words that are compared to each other
const WORD_LENGTHS: [(&str, usize); 4] = [
    ("2 to 3", 3),
    ("4 to 5", 5),
    ("6 to 7", 7),
    ("8 or more", usize::MAX),
];

/// A letter of the text, for all times that it came up. Capital letters are the same key as small ones
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Key {
    pub tries: u32,
    pub misses: u32,
    /// Milliseconds since the letter before it, if both of them were right
    wait: Mean,
}

impl Key {
    /// The share of tries that went wrong. None if there were not enough of them to tell
    pub fn miss_rate(&self) -> Option<f64> {
        (self.tries >= MIN_KEYS).then(|| f64::from(self.misses) / f64::from(self.tries))
    }

    pub fn wait(&self) -> Option<f64> {
        self.wait.get(MIN_KEYS)
    }

    fn merge(&mut self, other: &Self) {
        self.tries += other.tries;
        self.misses += other.misses;
        self.wait.merge(other.wait);
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Word {
    tries: u32,
    /// The times that anything went wrong
    misses: u32,
    /// Milliseconds for a letter if nothing did
    wait: Mean,
    letters: Vec<Letter>,
}

/// One in a word, which is not the same as that letter anywhere else
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Letter {
    misses: u32,
    wait: Mean,
}

/// What went wrong with a letter
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slip {
    NextKey,
    Swapped,
    Skipped,
    Doubled,
    Other,
}

impl Slip {
    pub const ALL: [Self; 5] = [
        Self::NextKey,
        Self::Swapped,
        Self::Skipped,
        Self::Doubled,
        Self::Other,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::NextKey => "key next to it",
            Self::Swapped => "letters swapped",
            Self::Skipped => "letter skipped",
            Self::Doubled => "letter doubled",
            Self::Other => "something else",
        }
    }

    /// The letter after the mistake is only known if that went wrong too
    fn new(text: &[char], position: usize, typed: char, typed_next: Option<char>) -> Self {
        let letter = |position: usize| text.get(position).copied().map(small);
        let expected = letter(position);
        let before = position.checked_sub(1).and_then(letter);
        let typed = small(typed);
        if letter(position + 1) == Some(typed) && typed != ' ' {
            if expected.is_some() && typed_next.map(small) == expected {
                Self::Swapped
            } else {
                Self::Skipped
            }
        } else if before == Some(typed) && typed != ' ' {
            Self::Doubled
        } else if expected.is_some_and(|expected| are_neighbors(expected, typed)) {
            Self::NextKey
        } else {
            Self::Other
        }
    }
}

/// How much faster you would be if this key was as good as your average one
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyCost {
    pub letter: char,
    /// In words per minute
    pub gain: f64,
    pub miss_rate: f64,
    pub miss_rate_before: Option<f64>,
    /// Milliseconds
    pub wait: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WordCost {
    pub name: String,
    pub tries: u32,
    pub miss_rate: f64,
    pub wpm: Option<f64>,
    /// All the time that it took longer than other words
    pub seconds: f64,
    /// For each letter, whether it is what holds you up
    pub is_slow: Vec<bool>,
}

/// Words with about as many letters
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WordLength {
    pub name: &'static str,
    /// Of all words
    pub share: f64,
    /// Of their letters
    pub accuracy: f64,
    pub wpm: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Typing {
    /// The number of tests that this is about. Nobody knows the letters of your own texts, so they are
    /// not in here
    pub tests: usize,
    /// The most common keys and pairs have a fixed place. Everything else,
    /// including combinations of scripts, goes in the maps.
    latin: Option<Box<Latin>>,
    keys: HashMap<char, Key>,
    /// How often the second one was typed instead of the first one
    mixups: HashMap<(char, char), u32>,
    /// Milliseconds between two letters
    pairs: HashMap<(char, char), Mean>,
    words: HashMap<String, Word>,
    slips: [u32; Slip::ALL.len()],
    /// The letters that there were to type, including spaces
    letters: usize,
    /// The same in keys
    strokes: usize,
    /// How long all of it took, and how much of that went into mistakes: making them, deleting them,
    /// and typing the same letters again
    time: Duration,
    time_for_mistakes: Duration,
    mistakes: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Latin {
    keys: [Key; 26],
    pairs: [[Mean; 26]; 26],
}

fn latin_index(letter: char) -> Option<usize> {
    letter
        .is_ascii_lowercase()
        .then(|| usize::from(letter as u8 - b'a'))
}

/// What happened when a letter came up for the first time in a test
#[derive(Debug, Clone, Copy, Default)]
struct Attempt {
    is_done: bool,
    is_missed: bool,
    /// Milliseconds since the letter before it
    wait: Option<f64>,
}

/// Temporary storage shared by the replays of one report.
#[derive(Debug, Clone, Default)]
pub(super) struct Scratch {
    text: Vec<char>,
    attempts: Vec<Attempt>,
    name: String,
}

impl Typing {
    pub fn add(&mut self, recording: &Recording) {
        self.add_with(recording, &mut Scratch::default());
    }

    pub(super) fn add_with(&mut self, recording: &Recording, scratch: &mut Scratch) {
        let Scratch {
            text,
            attempts,
            name,
        } = scratch;
        text.clear();
        text.extend(recording.text.as_deref().unwrap_or_default().chars());
        attempts.clear();
        attempts.resize(text.len(), Attempt::default());
        let mut furthest = 0;
        // when the letter before was typed, if that was right
        let mut last_right = None;
        let mut last = Duration::ZERO;

        recording.for_each_step(|step, from, mistake, is_disturbed| {
            let wait = step.at.saturating_sub(last);
            self.time += wait;
            if step.position <= furthest || mistake.is_some() {
                self.time_for_mistakes += wait;
            }
            self.mistakes += u32::from(mistake.is_some());
            last = step.at;
            furthest = furthest.max(step.position);

            let is_right = step.position == from + 1 && mistake.is_none();
            let last_right = std::mem::replace(&mut last_right, is_right.then_some(step.at));
            let (Some(expected), Some(attempt)) = (text.get(from), attempts.get_mut(from)) else {
                return;
            };
            if step.position != from + 1 {
                return;
            }
            if *expected != ' ' {
                self.add_key(*expected, mistake);
            }
            if !attempt.is_done {
                *attempt = Attempt {
                    is_done: true,
                    is_missed: mistake.is_some(),
                    wait: (is_right && !is_disturbed)
                        .then_some(last_right)
                        .flatten()
                        .map(|last| step.at.saturating_sub(last))
                        .filter(|wait| (SHORTEST_WAIT..=LONGEST_WAIT).contains(wait))
                        .map(|wait| wait.as_secs_f64() * 1000.0),
                };
            }
        });

        if !text.is_empty() {
            self.tests += 1;
            self.letters += furthest;
            let typed = text.iter().take(furthest);
            self.strokes += typed.map(|letter| strokes(*letter)).sum::<usize>();
            self.add_slips(text, recording);
            self.add_waits(text, attempts);
            self.add_words(text, attempts, name);
        }
    }

    fn add_key(&mut self, expected: char, mistake: Option<Kind>) {
        let expected = small(expected);
        let typed = match mistake {
            None => expected,
            // the wrong place, not the wrong key
            Some(Kind::Typed(' ') | Kind::Hidden | Kind::DeletedExtra) => return,
            Some(Kind::Typed(typed)) => small(typed),
        };
        let key = self.key_mut(expected);
        key.tries += 1;
        if typed != expected {
            key.misses += 1;
            *self.mixups.entry((expected, typed)).or_default() += 1;
        }
    }

    /// Between letters of the same word only, as nobody knows how long it took to read the next one.
    /// Shift takes time too, and that has nothing to do with the key
    fn add_waits(&mut self, text: &[char], attempts: &[Attempt]) {
        for (pair, attempt) in text.windows(2).zip(&attempts[1..]) {
            if let (&[before, letter], Some(wait)) = (pair, attempt.wait)
                && before != ' '
                && letter != ' '
                && small(letter) == letter
            {
                let before = small(before);
                self.key_mut(letter).wait.add(wait);
                if let (Some(a), Some(b)) = (latin_index(before), latin_index(letter)) {
                    self.latin.get_or_insert_default().pairs[a][b].add(wait);
                } else {
                    self.pairs.entry((before, letter)).or_default().add(wait);
                }
            }
        }
    }

    fn add_slips(&mut self, text: &[char], recording: &Recording) {
        let mut mistakes = recording.mistakes.iter().peekable();
        while let Some(mistake) = mistakes.next() {
            let Kind::Typed(typed) = mistake.kind else {
                continue;
            };
            let next = mistakes.peek().and_then(|next| match next.kind {
                Kind::Typed(typed) if next.position == mistake.position + 1 => Some(typed),
                _ => None,
            });
            let slip = Slip::new(text, mistake.position, typed, next);
            self.slips[slip as usize] += 1;
            if slip == Slip::Swapped {
                // both of them are the same one
                mistakes.next();
            }
        }
    }

    fn add_words(&mut self, text: &[char], attempts: &[Attempt], name: &mut String) {
        let is_space = |letter: &char| *letter == ' ';
        let mut start = 0;
        for word in text.split(is_space) {
            let attempts = &attempts[start..start + word.len()];
            start += word.len() + 1;
            // without the punctuation around it
            let is_part = |letter: &char| letter.is_alphanumeric();
            let Some(first) = word.iter().position(is_part) else {
                continue;
            };
            let last = word.iter().rposition(is_part).unwrap_or(first);
            let (word, attempts) = (&word[first..=last], &attempts[first..=last]);
            // the last one may not be there up to its end
            let is_done = start <= text.len() && attempts.iter().all(|attempt| attempt.is_done);
            if word.len() < 2 || !is_done {
                continue;
            }
            name.clear();
            name.extend(word.iter().copied().map(small));
            let word = match self.words.get_mut(name.as_str()) {
                Some(word) => word,
                None => self.words.entry(std::mem::take(name)).or_default(),
            };
            word.tries += 1;
            word.misses += u32::from(attempts.iter().any(|attempt| attempt.is_missed));
            word.letters.resize(attempts.len(), Letter::default());
            // the first one depends on the word before it
            for (idx, (letter, attempt)) in word.letters.iter_mut().zip(attempts).enumerate() {
                letter.misses += u32::from(attempt.is_missed);
                if let Some(wait) = attempt.wait.filter(|_| idx > 0) {
                    letter.wait.add(wait);
                }
            }
            let waits = &attempts[1..];
            if waits.len() > 1
                && let Some(sum) = waits
                    .iter()
                    .map(|attempt| attempt.wait)
                    .sum::<Option<f64>>()
            {
                word.wait.add(sum / waits.len() as f64);
            }
        }
    }

    pub fn key(&self, letter: char) -> Key {
        if let (Some(i), Some(latin)) = (latin_index(letter), &self.latin) {
            return latin.keys[i];
        }
        self.keys.get(&letter).copied().unwrap_or_default()
    }

    fn key_mut(&mut self, letter: char) -> &mut Key {
        match latin_index(letter) {
            Some(i) => &mut self.latin.get_or_insert_default().keys[i],
            None => self.keys.entry(letter).or_default(),
        }
    }

    fn keys(&self) -> impl Iterator<Item = (char, &Key)> {
        let latin = self
            .latin
            .iter()
            .flat_map(|table| ('a'..='z').zip(&table.keys));
        latin.chain(self.keys.iter().map(|(&letter, key)| (letter, key)))
    }

    /// What was typed instead of a letter, and the share of its mistakes. Not if it happened only once
    pub fn typed_instead_of(&self, letter: char) -> Vec<(char, f64)> {
        let misses = f64::from(self.key(letter).misses);
        let mixups = self
            .mixups
            .iter()
            .filter(|((expected, _), count)| *expected == letter && **count >= MIN_MISSES);
        ranking(
            mixups.map(|((_, typed), count)| (*typed, f64::from(*count) / misses)),
            true,
        )
    }

    /// Two letters after each other, and the milliseconds between them
    pub fn slowest_pairs(&self) -> Vec<((char, char), f64)> {
        let latin = self.latin.iter().flat_map(|table| {
            ('a'..='z').zip(&table.pairs).flat_map(|(first, row)| {
                ('a'..='z')
                    .zip(row)
                    .map(move |(second, wait)| ((first, second), wait))
            })
        });
        let pairs = latin.chain(self.pairs.iter().map(|(&pair, wait)| (pair, wait)));
        ranking(
            pairs.filter_map(|(pair, wait)| Some((pair, wait.get(MIN_PAIRS)?))),
            true,
        )
    }

    /// The letters that slow a key down if they come before it
    pub fn hardest_after(&self, letter: char) -> Vec<char> {
        let usual = self.key(letter).wait().unwrap_or(f64::INFINITY);
        self.slowest_pairs()
            .into_iter()
            .filter(|((_, second), wait)| *second == letter && *wait > usual)
            .map(|((first, _), _)| first)
            .collect()
    }

    /// The speed of words without a mistake
    pub fn fastest_words(&self) -> Vec<(String, f64)> {
        let words = self.words.iter().filter_map(|(name, word)| {
            let wait = word.wait.get(MIN_WORDS)?;
            Some((name.clone(), wpm_with(wait, name)))
        });
        ranking(words, true)
    }

    pub fn by_word_length(&self) -> Vec<WordLength> {
        let count: u32 = self.words.values().map(|word| word.tries).sum();
        let mut shortest = 0;
        let lengths = WORD_LENGTHS.map(|(name, longest)| {
            let lengths = shortest..=longest;
            shortest = longest.saturating_add(1);
            let (mut tries, mut letters, mut misses) = (0, 0, 0);
            let mut wait = Mean::default();
            for (name, word) in &self.words {
                if lengths.contains(&word.letters.len()) {
                    tries += word.tries;
                    letters += word.tries * word.letters.len() as u32;
                    misses += word.letters.iter().map(|letter| letter.misses).sum::<u32>();
                    wait.merge(word.wait.scaled(1.0 / strokes_per_char(name)));
                }
            }
            WordLength {
                name,
                share: f64::from(tries) / f64::from(count.max(1)),
                accuracy: 1.0 - f64::from(misses) / f64::from(letters.max(1)),
                wpm: wait.get(MIN_WORDS).map(wpm_of),
            }
        });
        lengths
            .into_iter()
            .filter(|part| part.share > 0.0)
            .collect()
    }

    /// The share of each kind of mistake, starting with the most common one
    pub fn slips(&self) -> Vec<(Slip, f64)> {
        let count: u32 = self.slips.iter().sum();
        if count < MIN_KEYS {
            return Vec::new();
        }
        let mut slips: Vec<(Slip, f64)> = Slip::ALL
            .into_iter()
            .map(|slip| {
                (
                    slip,
                    f64::from(self.slips[slip as usize]) / f64::from(count),
                )
            })
            .collect();
        slips.sort_by(|a, b| b.1.total_cmp(&a.1));
        slips
    }

    /// Everything about a few letters together
    pub fn all_of(&self, letters: &str) -> Key {
        letters.chars().fold(Key::default(), |mut all, letter| {
            all.merge(&self.key(letter));
            all
        })
    }

    /// Whether this is about the letters of the keyboard, and not about another alphabet
    pub fn has_keyboard(&self) -> bool {
        let known: u32 = KEYBOARD.iter().map(|(row, _)| self.all_of(row).tries).sum();
        let all: u32 = self.keys().map(|(_, key)| key.tries).sum();
        known * 2 > all
    }

    /// The average of all keys
    pub fn usual_key(&self) -> Key {
        self.keys().fold(Key::default(), |mut all, (_, key)| {
            all.merge(key);
            all
        })
    }

    /// Milliseconds that a mistake takes, besides typing the letter once
    fn cost_of_mistake(&self, usual_wait: f64) -> f64 {
        let time = self.time_for_mistakes.as_secs_f64() * 1000.0;
        (time / f64::from(self.mistakes.max(1)) - usual_wait).max(0.0)
    }

    /// The milliseconds that a key takes longer than the average one, for all times that it came up.
    /// None if there were not enough of them to tell
    fn lost_with(&self, letter: char, usual: &Key) -> Option<f64> {
        let key = self.key(letter);
        let miss_rate = key.miss_rate()?;
        let usual_wait = usual.wait.get(1).unwrap_or_default();
        let slower = key.wait().map_or(0.0, |wait| (wait - usual_wait).max(0.0));
        let more_misses = (miss_rate - usual.miss_rate().unwrap_or_default()).max(0.0);
        let lost = slower + more_misses * self.cost_of_mistake(usual_wait);
        Some(lost * f64::from(key.tries))
    }

    /// The speed without that
    fn gain(&self, lost: f64) -> f64 {
        let wait = self.time.as_secs_f64() * 1000.0 / self.letters.max(1) as f64;
        // nobody types in no time at all
        let better = (wait - lost / self.letters.max(1) as f64).max(wait / 2.0);
        let strokes = self.strokes as f64 / self.letters.max(1) as f64;
        (wpm_of(better) - wpm_of(wait)) * strokes
    }

    /// How much faster you would be if all of these were like your average key
    pub fn gain_with(&self, letters: impl Iterator<Item = char>) -> f64 {
        let usual = self.usual_key();
        self.gain(letters.filter_map(|key| self.lost_with(key, &usual)).sum())
    }

    /// All keys that there is enough to tell about, starting with the one that costs the most
    pub fn costly_keys(&self) -> Vec<KeyCost> {
        let usual = self.usual_key();
        let mut keys: Vec<KeyCost> = self
            .keys()
            .filter_map(|(letter, key)| {
                Some(KeyCost {
                    letter,
                    gain: self.gain(self.lost_with(letter, &usual)?),
                    miss_rate: key.miss_rate()?,
                    miss_rate_before: None,
                    wait: key.wait(),
                })
            })
            .collect();
        keys.sort_by(|a, b| {
            let order = b.gain.total_cmp(&a.gain);
            order
                .then(b.miss_rate.total_cmp(&a.miss_rate))
                .then(a.letter.cmp(&b.letter))
        });
        keys
    }

    pub(super) fn word_count(&self) -> usize {
        self.words.len()
    }

    /// The words that take longer than others, starting with the one that costs the most
    pub fn costly_words(&self) -> Vec<WordCost> {
        let usual_wait = self.usual_key().wait.get(1).unwrap_or_default();
        let cost_of_mistake = self.cost_of_mistake(usual_wait);
        let words = self
            .words
            .iter()
            .filter(|(_, word)| word.tries >= MIN_WORDS);
        let mut words: Vec<WordCost> = words
            .filter_map(|(name, word)| {
                let tries = f64::from(word.tries);
                let wait = word.wait.get(MIN_WORDS);
                let slower = wait.map_or(0.0, |wait| (wait - usual_wait).max(0.0));
                let millis = slower * (word.letters.len() - 1) as f64 * tries
                    + f64::from(word.misses) * cost_of_mistake;
                if millis < MIN_LOST_MILLIS {
                    return None;
                }
                let costs: Vec<f64> = word
                    .letters
                    .iter()
                    .map(|letter| {
                        let slower = letter
                            .wait
                            .get(MIN_WORDS)
                            .map_or(0.0, |wait| (wait - usual_wait).max(0.0));
                        slower + f64::from(letter.misses) / tries * cost_of_mistake
                    })
                    .collect();
                // the worst one, and others that are nearly as bad
                let worst = costs.iter().copied().fold(usual_wait / 4.0, f64::max);
                Some(WordCost {
                    name: name.clone(),
                    tries: word.tries,
                    miss_rate: f64::from(word.misses) / tries,
                    wpm: wait.map(|wait| wpm_with(wait, name)),
                    seconds: millis / 1000.0,
                    is_slow: costs.iter().map(|cost| *cost > worst * 0.6).collect(),
                })
            })
            .collect();
        words.sort_by(|a, b| {
            let order = b.seconds.total_cmp(&a.seconds);
            order.then_with(|| a.name.cmp(&b.name))
        });
        words
    }
}

/// Which hand and finger it takes
pub fn finger_of(letter: char) -> Option<(&'static str, &'static str)> {
    let idx = FINGERS.iter().position(|(_, keys)| keys.contains(letter))?;
    let hand = if idx < FINGERS.len() / 2 {
        "left"
    } else {
        "right"
    };
    Some((hand, FINGERS[idx].0))
}

fn are_neighbors(a: char, b: char) -> bool {
    let place = |letter: char| {
        (0..).zip(KEYBOARD).find_map(|(row, (keys, start))| {
            let column = keys.find(letter)?;
            Some((start + column as f64, f64::from(row)))
        })
    };
    let (Some(a), Some(b)) = (place(a), place(b)) else {
        return false;
    };
    a != b && (a.0 - b.0).hypot(a.1 - b.1) < 1.3
}

/// The words per minute if every letter takes this many milliseconds
pub fn wpm_of(wait: f64) -> f64 {
    60_000.0 / 5.0 / wait.max(1.0)
}

/// The same for a text whose characters may take more than one key
pub fn wpm_with(wait: f64, word: &str) -> f64 {
    wpm_of(wait) * strokes_per_char(word)
}

fn small(letter: char) -> char {
    letter.to_lowercase().next().unwrap_or(letter)
}

fn ranking<T: Ord>(items: impl Iterator<Item = (T, f64)>, is_highest_first: bool) -> Vec<(T, f64)> {
    let mut items: Vec<(T, f64)> = items.collect();
    items.sort_by(|a, b| {
        let order = a.1.total_cmp(&b.1);
        let order = if is_highest_first {
            order.reverse()
        } else {
            order
        };
        // always the same one first if it is a draw
        order.then_with(|| a.0.cmp(&b.0))
    });
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Mode, mistakes::Mistakes, replay::Replay, tracker::Tracker};

    fn typing(tests: &[(&str, &str)]) -> Typing {
        let mut typing = Typing::default();
        for (text, typed) in tests {
            let mode = Mode::with_words(text.split(' ').count());
            let mut tracker = Tracker::new(text.to_string(), mode);
            for chr in typed.chars() {
                match chr {
                    '<' => tracker.backspace().unwrap(),
                    _ => tracker.type_char(chr).unwrap(),
                }
                // two keys never arrive in the same millisecond
                std::thread::sleep(Duration::from_millis(2));
            }
            typing.add(&tracker.recording(false));
        }
        typing
    }

    /// A recording where each letter takes as long as it says, and nothing goes wrong
    fn recording(text: &str, wait: impl Fn(usize, char) -> u64) -> Recording {
        let mut replay = Replay::default();
        let mut at = 0;
        for (idx, letter) in text.chars().enumerate() {
            at += wait(idx, letter);
            replay.record(Duration::from_millis(at), idx + 1);
        }
        Recording {
            replay,
            mistakes: Mistakes::default(),
            text: Some(text.to_string()),
        }
    }

    #[test]
    fn test_keys() {
        let count = |tests: &[(&str, &str)], letter| {
            let key = typing(tests).key(letter);
            (key.tries, key.misses)
        };
        assert_eq!(count(&[("gag", "gag")], 'g'), (2, 0));
        assert_eq!(count(&[("gag", "gag")], 'x'), (0, 0));
        // trying again is another try
        assert_eq!(count(&[("gag", "h<gah")], 'g'), (3, 2));
        assert_eq!(count(&[("gag", "gah"), ("go", "go")], 'g'), (3, 1));
        // the right key without shift
        assert_eq!(count(&[("Go", "go")], 'g'), (1, 0));
        // extra letters are not about any of them, even if they get deleted
        assert_eq!(count(&[("ab ab", "abbb<< ab")], 'b'), (2, 0));
        // neither are letters that were skipped
        assert_eq!(count(&[("ago ag", "a ag")], 'g'), (1, 0));
        // or a text for another window
        assert_eq!(count(&[("aaaaaaaa", "hunter2")], 'a'), (0, 0));
    }

    #[test]
    fn keys_and_pairs_include_both_sides_of_a_change_of_script() {
        let mut typing = Typing::default();
        let mixed = recording("Aéz漢zaab", |_, _| 100);
        for _ in 0..MIN_PAIRS {
            typing.add(&mixed);
        }
        assert_eq!(typing.usual_key().tries, 8 * MIN_PAIRS);
        assert_eq!(typing.key('a').tries, 3 * MIN_PAIRS);
        assert_eq!(typing.key('é').tries, MIN_PAIRS);
        assert_eq!(typing.key('漢').tries, MIN_PAIRS);
        let pairs = typing.slowest_pairs();
        assert_eq!(pairs.len(), 7);
        for pair in [
            ('a', 'é'),
            ('é', 'z'),
            ('z', '漢'),
            ('漢', 'z'),
            ('z', 'a'),
            ('a', 'a'),
            ('a', 'b'),
        ] {
            assert!(pairs.contains(&(pair, 100.0)));
        }
    }

    #[test]
    fn test_what_costs_the_most() {
        // 'b' takes longer, 'z' takes even longer but hardly ever comes up, and all others are the same
        let text = "abcd acde ".repeat(40) + &"zaca ".repeat(10);
        let mut typing = Typing::default();
        typing.add(&recording(&text, |_, letter| match letter {
            'b' => 200,
            _ => 100,
        }));
        let keys = typing.costly_keys();
        assert_eq!(keys[0].letter, 'b');
        assert_eq!(keys[0].wait, Some(200.0));
        assert_eq!(keys[1].gain, 0.0);
        // 40 letters of 450 that take 100 milliseconds longer than usual, which is a bit more than 100
        let gain = typing.gain_with(['b'].into_iter());
        assert!((7.0..10.0).contains(&gain), "{gain}");
        assert_eq!(gain, keys[0].gain);
        assert!(typing.has_keyboard());

        let mut typing = Typing::default();
        typing.add(&recording(&"жук ".repeat(20), |_, _| 100));
        assert!(!typing.has_keyboard());
        assert_eq!(Typing::default().costly_keys(), []);
        assert_eq!(Typing::default().gain_with("ab".chars()), 0.0);
    }

    #[test]
    fn test_what_is_missed_most() {
        // 'g' is wrong in 2 of 20, 'e' in 3 of 40, and 'x' in all 2, which is too few to tell
        let text = "gee".repeat(20) + "xx";
        let mut typed: Vec<char> = text.chars().collect();
        for (idx, chr) in [
            (0, 'h'),
            (6, 'h'),
            (13, 'r'),
            (19, 'r'),
            (25, 'w'),
            (60, 'c'),
            (61, 'c'),
        ] {
            typed[idx] = chr;
        }
        let typed: String = typed.into_iter().collect();
        let typing = typing(&[(text.as_str(), typed.as_str())]);
        assert_eq!(typing.key('g').miss_rate(), Some(0.1));
        assert_eq!(typing.key('x').miss_rate(), None);
        assert_eq!(typing.typed_instead_of('g'), [('h', 1.0)]);
        // 'w' was there only once
        assert_eq!(typing.typed_instead_of('e'), [('r', 2.0 / 3.0)]);
        assert_eq!(typing.typed_instead_of('a'), []);
        let both = typing.all_of("gx");
        assert_eq!((both.tries, both.misses), (22, 4));
    }

    #[test]
    fn test_what_is_slow() {
        let mut typing = Typing::default();
        // the space and the first letter of a word do not count, no matter how long they take
        let text = "that then ".repeat(12);
        typing.add(&recording(&text, |idx, letter| match letter {
            ' ' => 900,
            't' if idx % 5 == 0 => 700,
            'h' => 100,
            'a' => 200,
            _ => 150,
        }));
        assert_eq!(typing.key('a').wait(), Some(200.0));
        assert_eq!(typing.key('h').wait(), Some(100.0));
        assert_eq!(typing.slowest_pairs()[0], (('h', 'a'), 200.0));
        assert_eq!(typing.hardest_after('a'), []);
        // three letters in 450 milliseconds, and in 400
        let words = typing.fastest_words().into_iter();
        let words: Vec<_> = words.map(|(name, wpm)| (name, wpm.round())).collect();
        assert_eq!(words[0], ("then".to_string(), 90.0));
        assert_eq!(words[1], ("that".to_string(), 80.0));

        // the usual letter takes 141.7 milliseconds
        let words = typing.costly_words();
        assert_eq!(words.len(), 0, "{words:?}");
    }

    #[test]
    fn test_letters_that_hold_you_up() {
        let text = "example, number the and the and the and the and ".repeat(30);
        let mut typing = Typing::default();
        typing.add(&recording(&text, |_, letter| match letter {
            'x' => 300,
            'b' => 220,
            _ => 100,
        }));
        let words = typing.costly_words();
        let [example, number] = &words[..] else {
            panic!("{words:?}");
        };
        // the comma does not belong to it
        assert_eq!((example.name.as_str(), example.tries), ("example", 30));
        let marked = |word: &WordCost| -> String {
            let letters = word.name.chars().zip(&word.is_slow);
            letters
                .filter_map(|(chr, slow)| slow.then_some(chr))
                .collect()
        };
        assert_eq!((marked(example), marked(number)), ("x".into(), "b".into()));
        assert!(example.seconds > number.seconds);

        let lengths = typing.by_word_length();
        let names: Vec<_> = lengths.iter().map(|part| (part.name, part.share)).collect();
        assert_eq!(names, [("2 to 3", 0.8), ("6 to 7", 0.2)]);
        assert_eq!(lengths[0].wpm, Some(120.0));
    }

    #[test]
    fn test_missed_words() {
        let typing = typing(&[(
            "that then that then that then",
            "thst then thsy<<at thrn that then",
        )]);
        // 'a' and 't' are wrong once each in twelve letters
        let lengths = typing.by_word_length();
        let letters = 5.0 * 4.0;
        assert_eq!(lengths[0].name, "4 to 5");
        // the last word has no end, and only the first try counts
        assert!((lengths[0].accuracy - (1.0 - 4.0 / letters)).abs() < 0.06);
        assert!(typing.time_for_mistakes > Duration::ZERO);
        assert_eq!(typing.mistakes, 4);
    }

    #[test]
    fn test_kinds_of_mistakes() {
        let slip = |text: &str, position: usize, typed, next| {
            let text: Vec<char> = text.chars().collect();
            Slip::new(&text, position, typed, next)
        };
        assert_eq!(slip("the", 0, 'r', None), Slip::NextKey);
        assert_eq!(slip("The", 0, 'R', None), Slip::NextKey);
        assert_eq!(slip("the", 1, 'e', Some('h')), Slip::Swapped);
        assert_eq!(slip("the", 1, 'e', None), Slip::Skipped);
        assert_eq!(slip("the", 1, 't', None), Slip::Doubled);
        assert_eq!(slip("the", 1, 'x', None), Slip::Other);
        // an extra letter at the end of a word, and a space that comes too early
        assert_eq!(slip("the end", 3, 'e', None), Slip::Skipped);
        assert_eq!(slip("the end", 3, 'x', None), Slip::Other);
        assert_eq!(slip("the end", 2, ' ', None), Slip::Other);
        assert_eq!(slip("the", 2, 'x', None), Slip::Other);

        // two wrong keys, but a single mistake
        let count = |text: &str, typed: &str| typing(&[(text, typed)]).slips;
        assert_eq!(count("the end", "teh end"), [0, 1, 0, 0, 0]);
        assert_eq!(count("the end", "thw<e enf"), [2, 0, 0, 0, 0]);
        // too few to say anything
        assert_eq!(typing(&[("the", "tge")]).slips(), []);
    }

    #[test]
    fn test_neighbors() {
        let neighbors = |key: char| -> String {
            let keys = KEYBOARD.iter().flat_map(|(row, _)| row.chars());
            keys.filter(|other| are_neighbors(key, *other)).collect()
        };
        assert_eq!(neighbors('g'), "tyfhvb");
        assert_eq!(neighbors('q'), "wa");
        assert_eq!(finger_of('g'), Some(("left", "index")));
        assert_eq!(finger_of('p'), Some(("right", "pinky")));
        assert_eq!(finger_of(','), None);
    }
}
