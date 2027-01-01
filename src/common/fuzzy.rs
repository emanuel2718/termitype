//! Finds things by only some of their letters, and tells how well they match.
//!
//! The way of scoring is the one that fzf made popular: every letter counts, more so at the start of
//! a word or next to the letter before it, and gaps cost something. Out of all ways to find the
//! letters in a text, the best one counts. If nothing really matches, then letters may be wrong,
//! missing or swapped as well.
//!
//! Words of a search can have any order, and there is more to say about them than their letters:
//!
//! | Word    | Finds what                         |
//! | ------- | ---------------------------------- |
//! | `drk`   | has these letters in this order    |
//! | `'dark` | has exactly this in it             |
//! | `^dark` | starts with it                     |
//! | `dark$` | ends with it                       |
//! | `!dark` | does not have it, `!^` and `!..$` work too |

const MATCH: i32 = 16;
const GAP_START: i32 = 3;
const GAP_EXTENSION: i32 = 1;
/// For a letter right after the one before it, wherever that is
const CONSECUTIVE: i32 = GAP_START + GAP_EXTENSION;
/// The start of a word counts as much as a gap of about eight letters costs
const WORD_START: u8 = 10;
const AFTER_SYMBOL: u8 = 8;
/// The capital letter in `gitHub`, or the number in `base16`
const PART_START: u8 = 7;
/// The first letter is the one that people think about the most
const FIRST_LETTER: i32 = 2;
/// For each wrong letter. A word with one of them is better than its letters all over the place
const TYPO: i32 = 28;
/// For words that only have something to do with the group
const GROUP_NAME: i32 = 12;

const NONE: i32 = -1_000_000;

/// The score of a word that is right at the start of a word
const fn perfect(length: usize) -> i32 {
    let first = MATCH + FIRST_LETTER * WORD_START as i32;
    first + (length as i32 - 1) * (MATCH + WORD_START as i32)
}

/// Capital letters are the same as others, and names are written with spaces or with something else
fn fold(chr: char) -> char {
    match chr {
        '_' | '-' => ' ',
        'A'..='Z' => chr.to_ascii_lowercase(),
        _ if chr.is_ascii() => chr,
        _ => chr.to_lowercase().next().unwrap_or(chr),
    }
}

/// A bit for each letter in it, so that most of what does not match is gone right away
fn letters(chars: &[char]) -> u64 {
    chars.iter().fold(0, |letters, chr| letters | letter(*chr))
}

/// The usual ones have a bit of their own, all others share the rest
const fn letter(chr: char) -> u64 {
    let chr = chr as u32;
    let bit = match chr {
        0x61..=0x7a => chr - 0x61,
        0x30..=0x39 => 26 + chr - 0x30,
        _ => 36 + chr % 28,
    };
    1 << bit
}

/// Something to find. It has as many characters as the text that it is made of
#[derive(Debug, Clone, Default)]
pub struct Text {
    chars: Vec<char>,
    /// What it is worth to match here
    bonus: Vec<u8>,
    letters: u64,
    /// Where the last part starts
    name_start: usize,
}

impl Text {
    /// The parts have a space between them
    pub fn new(group: &str, name: &str) -> Self {
        let separator = if group.is_empty() { "" } else { " " };
        let mut chars = Vec::with_capacity(group.len() + separator.len() + name.len());
        let mut bonus = Vec::with_capacity(chars.capacity());
        let mut before = ' ';
        let mut name_start = 0;
        for part in [group, separator, name] {
            name_start = chars.len();
            for chr in part.chars() {
                bonus.push(bonus_after(before, chr));
                chars.push(fold(chr));
                before = chr;
            }
        }
        Self {
            letters: letters(&chars),
            chars,
            bonus,
            name_start,
        }
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub const fn name_start(&self) -> usize {
        self.name_start
    }
}

fn bonus_after(before: char, chr: char) -> u8 {
    if !chr.is_alphanumeric() {
        0
    } else if fold(before).is_whitespace() {
        WORD_START
    } else if !before.is_alphanumeric() {
        AFTER_SYMBOL
    } else if (before.is_lowercase() && chr.is_uppercase())
        || (!before.is_numeric() && chr.is_numeric())
    {
        PART_START
    } else {
        0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Fuzzy,
    Exact { at_start: bool, at_end: bool },
}

#[derive(Debug, Clone, PartialEq)]
struct Term {
    chars: Vec<char>,
    letters: u64,
    kind: Kind,
    is_unwanted: bool,
}

impl Term {
    /// None if there is nothing to look for yet, as in `!`
    fn new(word: &str) -> Option<Self> {
        let (word, is_unwanted) = match word.strip_prefix('!') {
            Some(rest) => (rest, true),
            None => (word, false),
        };
        let (word, is_exact) = match word.strip_prefix('\'') {
            Some(rest) => (rest, true),
            None => (word, is_unwanted),
        };
        let (word, at_start) = match word.strip_prefix('^') {
            Some(rest) => (rest, true),
            None => (word, false),
        };
        let (word, at_end) = match word.strip_suffix('$') {
            Some(rest) => (rest, true),
            None => (word, false),
        };
        let word: String = word.chars().map(fold).collect();
        let chars: Vec<char> = word.trim().chars().collect();
        let kind = if is_exact || at_start || at_end {
            Kind::Exact { at_start, at_end }
        } else {
            Kind::Fuzzy
        };
        (!chars.is_empty()).then(|| Self {
            letters: letters(&chars),
            chars,
            kind,
            is_unwanted,
        })
    }

    /// How many letters may be wrong. In short words there is nothing left to recognize then
    fn max_typos(&self) -> usize {
        match (self.kind, self.chars.len()) {
            (Kind::Fuzzy, 4..=7) => 1,
            (Kind::Fuzzy, 8..) => 2,
            _ => 0,
        }
    }
}

/// What somebody searches for
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    terms: Vec<Term>,
}

impl Query {
    pub fn new(text: &str) -> Self {
        Self {
            terms: text.split_whitespace().filter_map(Term::new).collect(),
        }
    }

    /// Whether it finds everything
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rating {
    /// Higher is better
    pub score: i32,
    /// Whether it looks like this is what was meant. If nothing does, then it is time to look for typos
    pub is_convincing: bool,
    /// Whether the group alone matches just as well, which says nothing about the name
    pub is_in_group: bool,
    /// Whether at least some of it is about the name
    pub is_in_name: bool,
}

/// The best place of a word in a text. If there are equally good ones in the group and in the name,
/// then it is the one in the name
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    score: i32,
    at: usize,
    is_in_group: bool,
    is_in_name: bool,
}

impl Place {
    fn choose(best: Option<Self>, score: i32, at: usize, is_in_name: bool) -> Option<Self> {
        match best {
            Some(best) if best.score > score => Some(best),
            Some(best) if best.score == score && (best.is_in_name || !is_in_name) => Some(best),
            _ => Some(Self {
                score,
                at,
                is_in_group: !is_in_name
                    || best.is_some_and(|best| best.score == score && best.is_in_group),
                is_in_name,
            }),
        }
    }

    const fn rating(self, is_convincing: bool) -> Rating {
        Rating {
            score: self.score,
            is_convincing,
            is_in_group: self.is_in_group,
            is_in_name: self.is_in_name,
        }
    }
}

/// Has the space to work in, so that nothing has to be allocated for each text
#[derive(Debug, Clone, Default)]
pub struct Matcher {
    /// The best score that ends at each character
    scores: Vec<i32>,
    next_scores: Vec<i32>,
    /// What the run of letters that ends there is worth
    runs: Vec<i32>,
    next_runs: Vec<i32>,
    /// Where the letter before is, for each letter and character
    origins: Vec<usize>,
    /// Edit distances, for the last rows
    distances: [Vec<usize>; 3],
}

impl Matcher {
    /// How well a text matches, or its part from `start` on. None if it does not. The other names
    /// are words that somebody may use for it, or for the group that it is in.
    pub fn rate(
        &mut self,
        query: &Query,
        text: &Text,
        start: usize,
        other_names: &Text,
        group_names: Option<&Text>,
        allows_typos: bool,
    ) -> Option<Rating> {
        let mut total = Rating {
            score: 0,
            is_convincing: true,
            is_in_group: true,
            is_in_name: false,
        };
        for term in &query.terms {
            if term.is_unwanted {
                if find_exact(term, text, start).is_some() {
                    return None;
                }
                continue;
            }
            let own = self.rate_term(term, text, start, allows_typos, None);
            let perfect = perfect(term.chars.len());
            let mut best = own;
            for (names, cost, is_in_group) in [
                (Some(other_names), 0, false),
                (group_names, GROUP_NAME, true),
            ] {
                let score = perfect - cost;
                // no need to look if it can not get better
                if best.is_none_or(|best| best.score < score)
                    && names.is_some_and(|names| has_word(names, term))
                {
                    best = Some(Rating {
                        score,
                        is_convincing: true,
                        is_in_group,
                        is_in_name: !is_in_group,
                    });
                }
            }
            let best = best?;
            total.score += best.score;
            total.is_convincing &= best.is_convincing;
            total.is_in_group &= best.is_in_group;
            total.is_in_name |= best.is_in_name;
        }
        Some(total)
    }

    /// The characters of the text that match, in order
    pub fn highlight(
        &mut self,
        query: &Query,
        text: &Text,
        start: usize,
        allows_typos: bool,
        positions: &mut Vec<usize>,
    ) {
        positions.clear();
        for term in query.terms.iter().filter(|term| !term.is_unwanted) {
            self.rate_term(term, text, start, allows_typos, Some(positions));
        }
        positions.sort_unstable();
        positions.dedup();
    }

    fn rate_term(
        &mut self,
        term: &Term,
        text: &Text,
        start: usize,
        allows_typos: bool,
        mut positions: Option<&mut Vec<usize>>,
    ) -> Option<Rating> {
        let length = term.chars.len();
        let perfect = perfect(length);
        if term.kind != Kind::Fuzzy {
            let place = find_exact(term, text, start)?;
            if let Some(positions) = positions {
                positions.extend(place.at..place.at + length);
            }
            return Some(place.rating(true));
        }

        let mark = positions.as_ref().map_or(0, |positions| positions.len());
        let found = self.find_letters(term, text, start, positions.as_deref_mut());
        let found = found.and_then(|place| {
            let score = place.score;
            // gaps that are worse than a typo are most likely not meant
            let is_convincing =
                score + TYPO > perfect || contains(&text.chars[start..], &term.chars);
            // letters from all over the place are more likely an accident
            (is_convincing || score * 2 >= perfect).then_some(place.rating(is_convincing))
        });
        if found.is_none()
            && let Some(positions) = positions.as_deref_mut()
        {
            positions.truncate(mark);
        }
        if !allows_typos || found.is_some_and(|found| found.is_convincing) {
            return found;
        }
        let Some((place, to)) = self.find_similar(term, text, start) else {
            return found;
        };
        if found.is_some_and(|found| found.score >= place.score) {
            return found;
        }
        if let Some(positions) = positions {
            positions.truncate(mark);
            positions.extend(place.at..to);
        }
        Some(place.rating(true))
    }

    /// The best way to find the letters in this order
    fn find_letters(
        &mut self,
        term: &Term,
        text: &Text,
        start: usize,
        positions: Option<&mut Vec<usize>>,
    ) -> Option<Place> {
        if term.chars.len() > text.chars.len() - start || term.letters & !text.letters != 0 {
            return None;
        }
        // most texts end here
        let mut rest = text.chars[start..].iter();
        let is_there = |chr: &char| rest.any(|other| other == chr);
        if !term.chars.iter().all(is_there) {
            return None;
        }
        let first = text.chars[start..]
            .iter()
            .position(|chr| *chr == term.chars[0])?;
        let start = start + first;
        let (chars, bonus) = (&text.chars[start..], &text.bonus[start..]);
        let width = chars.len();

        for row in [&mut self.scores, &mut self.next_scores] {
            row.clear();
            row.resize(width, NONE);
        }
        for row in [&mut self.runs, &mut self.next_runs] {
            row.clear();
            row.resize(width, 0);
        }
        if positions.is_some() {
            self.origins.clear();
            self.origins.resize(width * term.chars.len(), 0);
        }
        for (row, letter) in term.chars.iter().enumerate() {
            // the best score with a gap after it, and where that gap starts
            let (mut apart, mut apart_from) = (NONE, 0);
            for (at, chr) in chars.iter().enumerate() {
                if at >= 2 {
                    apart -= GAP_EXTENSION;
                    let score = self.scores[at - 2] - GAP_START;
                    if score > apart {
                        (apart, apart_from) = (score, at - 2);
                    }
                }
                if chr != letter {
                    self.next_scores[at] = NONE;
                    continue;
                }
                let here = i32::from(bonus[at]);
                let (score, run, origin) = if row == 0 {
                    (MATCH + FIRST_LETTER * here, here, 0)
                } else {
                    let mut best = (apart + MATCH + here, here, apart_from);
                    if at > 0 {
                        let before = self.runs[at - 1];
                        let run = if here >= i32::from(AFTER_SYMBOL) {
                            before.max(here)
                        } else {
                            before
                        };
                        let together = self.scores[at - 1] + MATCH + here.max(run).max(CONSECUTIVE);
                        if together >= best.0 {
                            best = (together, run, at - 1);
                        }
                    }
                    best
                };
                self.next_scores[at] = score;
                self.next_runs[at] = run;
                if positions.is_some() {
                    self.origins[row * width + at] = origin;
                }
            }
            std::mem::swap(&mut self.scores, &mut self.next_scores);
            std::mem::swap(&mut self.runs, &mut self.next_runs);
        }
        let mut best = None;
        for (at, score) in self.scores.iter().enumerate() {
            if *score > NONE / 2 {
                best = Place::choose(best, *score, start + at, start + at >= text.name_start);
            }
        }
        let best = best?;
        if let Some(positions) = positions {
            let mut at = best.at - start;
            for row in (0..term.chars.len()).rev() {
                positions.push(start + at);
                at = self.origins[row * width + at];
            }
        }
        Some(best)
    }

    /// Looks for a word that starts nearly like this. Also returns where it ends
    fn find_similar(&mut self, term: &Term, text: &Text, start: usize) -> Option<(Place, usize)> {
        let limit = term.max_typos();
        if limit == 0 || term.chars.len() > text.chars.len() - start + limit {
            return None;
        }
        let mut missing = term
            .chars
            .iter()
            .filter(|chr| letter(**chr) & text.letters == 0);
        if missing.nth(limit).is_some() {
            return None;
        }
        let mut best: Option<(Place, usize)> = None;
        for from in start..text.chars.len() {
            if text.bonus[from] < AFTER_SYMBOL {
                continue;
            }
            let end = text.chars.len().min(from + term.chars.len() + limit);
            if end - from + limit < term.chars.len() {
                break;
            }
            let (typos, length) = self.distance(&term.chars, &text.chars[from..end]);
            if typos > limit {
                continue;
            }
            let score = perfect(term.chars.len()) - TYPO * typos as i32;
            let (before, to) = (best.map(|(place, _)| place), from + length);
            let place = Place::choose(before, score, from, to > text.name_start);
            if place != before {
                best = place.map(|place| (place, to));
            }
        }
        best
    }

    /// How many letters are wrong, missing, too many or swapped, compared to the start of a text. Also
    /// returns how much of the text that is
    fn distance(&mut self, term: &[char], text: &[char]) -> (usize, usize) {
        let [before_last, last, row] = &mut self.distances;
        last.clear();
        last.extend(0..=text.len());
        before_last.clone_from(last);
        for (idx, letter) in term.iter().enumerate() {
            row.clear();
            row.push(idx + 1);
            for (at, chr) in text.iter().enumerate() {
                let mut cost = (last[at] + usize::from(letter != chr))
                    .min(last[at + 1] + 1)
                    .min(row[at] + 1);
                let is_swapped =
                    idx > 0 && at > 0 && *letter == text[at - 1] && term[idx - 1] == *chr;
                if is_swapped {
                    cost = cost.min(before_last[at - 1] + 1);
                }
                row.push(cost);
            }
            std::mem::swap(before_last, last);
            std::mem::swap(last, row);
        }
        // as long as possible, so that all of the word is highlighted
        let ends = last.iter().enumerate().rev();
        let best = ends.min_by_key(|(_, typos)| **typos);
        best.map_or((usize::MAX, 0), |(length, typos)| (*typos, length))
    }
}

fn contains(text: &[char], word: &[char]) -> bool {
    text.windows(word.len()).any(|window| window == word)
}

/// The best place where the text has all of the word
fn find_exact(term: &Term, text: &Text, start: usize) -> Option<Place> {
    if term.letters & !text.letters != 0 {
        return None;
    }
    let length = term.chars.len();
    let (must_start, must_end) = match term.kind {
        Kind::Exact { at_start, at_end } => (at_start, at_end),
        Kind::Fuzzy => (false, false),
    };
    let mut best = None;
    for (idx, window) in text.chars[start..].windows(length).enumerate() {
        let at = start + idx;
        let is_start = at == start || at == text.name_start;
        let is_end = at + length == text.chars.len();
        if window != term.chars || (must_start && !is_start) || (must_end && !is_end) {
            continue;
        }
        let score = score_run(&text.bonus[at..at + length]);
        best = Place::choose(best, score, at, at + length > text.name_start);
    }
    best
}

fn score_run(bonus: &[u8]) -> i32 {
    let mut run = i32::from(bonus[0]);
    let first = MATCH + FIRST_LETTER * run;
    bonus[1..].iter().fold(first, |score, bonus| {
        let here = i32::from(*bonus);
        if here >= i32::from(AFTER_SYMBOL) {
            run = run.max(here);
        }
        score + MATCH + here.max(run).max(CONSECUTIVE)
    })
}

/// Nobody sees the other names, so only the start of a word counts, or it would look as if anything
/// matches
fn has_word(names: &Text, term: &Term) -> bool {
    let is_possible = term.kind == Kind::Fuzzy && term.letters & !names.letters == 0;
    is_possible
        && names
            .chars
            .windows(term.chars.len())
            .zip(&names.bonus)
            .any(|(window, bonus)| *bonus >= WORD_START && window == term.chars)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{Rng, SeedableRng, rngs::StdRng};

    fn rate(query: &str, name: &str) -> Option<i32> {
        let text = Text::new("", name);
        let rating =
            Matcher::default().rate(&Query::new(query), &text, 0, &Text::default(), None, false);
        rating.map(|rating| rating.score)
    }

    fn highlight(query: &str, group: &str, name: &str) -> String {
        let text = Text::new(group, name);
        let mut positions = Vec::new();
        Matcher::default().highlight(&Query::new(query), &text, 0, true, &mut positions);
        let mark = |(idx, chr): (usize, &char)| match positions.contains(&idx) {
            true => chr.to_ascii_uppercase(),
            false => *chr,
        };
        text.chars.iter().enumerate().map(mark).collect()
    }

    /// The first one has to be better
    fn is_better(query: &str, better: &str, worse: &str) {
        let (better_score, worse_score) = (rate(query, better), rate(query, worse));
        assert!(
            better_score > worse_score,
            "{query}: {better} {better_score:?}, {worse} {worse_score:?}"
        );
    }

    #[test]
    fn test_what_matches() {
        for (query, name) in [
            ("dracula", "Dracula"),
            ("DRC", "dracula"),
            ("gdh", "Gruvbox Dark Hard"),
            ("gruvbox-dark", "gruvbox_dark"),
            ("dark gruv", "Gruvbox Dark"),
            ("c++", "code_c++"),
            ("ÉTÉ", "été"),
            ("", "anything"),
            ("! ' ^ $", "anything"),
        ] {
            assert!(rate(query, name).is_some(), "{query} in {name}");
        }
        for (query, name) in [
            ("dracula", "dracul"),
            ("ab", "ba"),
            ("dark light", "Gruvbox Dark"),
            ("a", ""),
            // the letters are there, but nobody would think of that
            ("nks", "monokai pro lights"),
        ] {
            assert_eq!(rate(query, name), None, "{query} in {name}");
        }
    }

    #[test]
    fn test_what_is_better() {
        // the start of a word
        is_better("mo", "monokai", "tomorrow");
        is_better("dark", "one dark", "undark");
        is_better("gh", "GitHub", "enough");
        is_better("sb", "sea-shells-blue", "asbestos");
        // letters that are together
        is_better("dark", "dark", "da rk");
        is_better("foob", "foobar", "foo-bar");
        // small gaps
        is_better("ml", "m l", "monokai pro light");
        // the best place in the text, and not the first one
        assert_eq!(highlight("abc", "", "a xx b x c abc"), "a xx b x c ABC");
        assert_eq!(highlight("sol", "", "is solarized"), "is SOLarized");
    }

    #[test]
    fn test_operators() {
        assert!(rate("'drk", "dark").is_none() && rate("'ark", "dark").is_some());
        assert!(rate("^ark", "dark").is_none() && rate("^da", "dark").is_some());
        assert!(rate("dar$", "dark").is_none() && rate("ark$", "dark").is_some());
        assert!(rate("^dark$", "darker").is_none() && rate("^dark$", "dark").is_some());
        assert!(rate("!dark", "one dark").is_none() && rate("!dark", "light").is_some());
        assert!(rate("!^dark", "one dark").is_some() && rate("!dark$", "one dark").is_none());
        // the name has a start of its own
        let text = Text::new("theme", "dark");
        let rate = |query: &str| {
            Matcher::default().rate(&Query::new(query), &text, 0, &Text::default(), None, false)
        };
        assert!(rate("^dark").is_some() && rate("^theme").is_some() && rate("^ark").is_none());
    }

    #[test]
    fn test_typos() {
        let mut matcher = Matcher::default();
        let mut rate = |query: &str, name: &str| {
            matcher.rate(
                &Query::new(query),
                &Text::new("", name),
                0,
                &Text::default(),
                None,
                true,
            )
        };
        for (query, name) in [
            ("darcula", "Dracula"),
            ("monokay", "Monokai Pro"),
            ("tehme", "theme"),
            ("langauge", "language"),
            ("gruvvbox", "Gruvbox Dark"),
            ("fracula", "Dracula"),
            ("catpuccin mocah", "catppuccin mocha"),
        ] {
            let rating = rate(query, name).unwrap_or_else(|| panic!("{query} in {name}"));
            assert!(rating.is_convincing, "{query} in {name}");
        }
        for (query, name) in [
            ("abc", "abd"),
            ("dark", "park lane".split_at(5).1),
            ("klingon", "english"),
            ("'darcula", "dracula"),
        ] {
            assert_eq!(rate(query, name), None, "{query} in {name}");
        }
        assert_eq!(
            highlight("darcula", "theme", "dracula pro"),
            "theme DRACULA pro"
        );
    }

    #[test]
    fn test_other_names() {
        let (text, other) = (Text::new("", "theme"), Text::new("", "color scheme"));
        let rate = |query: &str| {
            Matcher::default().rate(&Query::new(query), &text, 0, &other, None, false)
        };
        assert!(rate("color").is_some() && rate("sche").is_some());
        assert!(rate("olor").is_none() && rate("clr").is_none() && rate("'color").is_none());
        // it says less about something in the group
        let query = Query::new("color");
        let rating =
            Matcher::default().rate(&query, &text, 0, &Text::default(), Some(&other), false);
        assert!(rating.unwrap().score < rate("color").unwrap().score);
    }

    #[test]
    fn test_only_a_part_of_the_text() {
        let text = Text::new("theme", "them all");
        let query = Query::new("theme");
        let mut matcher = Matcher::default();
        assert!(
            matcher
                .rate(&query, &text, 0, &Text::default(), None, false)
                .is_some()
        );
        assert!(
            matcher
                .rate(
                    &query,
                    &text,
                    text.name_start(),
                    &Text::default(),
                    None,
                    false
                )
                .is_none()
        );
    }

    #[test]
    fn test_group_or_name() {
        let rate = |query: &str, name: &str| {
            let (text, names) = (Text::new("theme", name), Text::new("", "color"));
            let query = Query::new(query);
            let rating =
                Matcher::default().rate(&query, &text, 0, &Text::default(), Some(&names), true);
            rating.map(|rating| (rating.is_in_group, rating.is_in_name))
        };
        for query in ["the", "theme", "tehme", "'the", "color", "color the"] {
            assert_eq!(rate(query, "dracula"), Some((true, false)), "{query}");
        }
        for query in ["drac", "dracual", "'drac", "the drac", "color drac", "thdr"] {
            assert_eq!(rate(query, "dracula"), Some((false, true)), "{query}");
        }
        for query in ["the", "'the"] {
            assert_eq!(rate(query, "the hulk"), Some((true, true)), "{query}");
        }
        assert_eq!(highlight("the", "theme", "the hulk"), "theme THE hulk");
    }

    /// Tries all ways to find the letters
    fn best_by_hand(text: &Text, term: &[char], from: usize, last: Option<(usize, i32)>) -> i32 {
        let Some((letter, rest)) = term.split_first() else {
            return 0;
        };
        let mut best = NONE;
        for at in from..text.len() {
            if text.chars[at] != *letter {
                continue;
            }
            let here = i32::from(text.bonus[at]);
            let (score, run) = match last {
                None => (MATCH + FIRST_LETTER * here, here),
                Some((last, run)) if last + 1 == at => {
                    let run = if here >= i32::from(AFTER_SYMBOL) {
                        run.max(here)
                    } else {
                        run
                    };
                    (MATCH + here.max(run).max(CONSECUTIVE), run)
                }
                Some((last, _)) => {
                    let gap = (at - last - 2) as i32;
                    (MATCH + here - GAP_START - gap * GAP_EXTENSION, here)
                }
            };
            best = best.max(score + best_by_hand(text, rest, at + 1, Some((at, run))));
        }
        best
    }

    #[test]
    fn test_random_texts() {
        let mut rng = StdRng::seed_from_u64(7);
        let mut matcher = Matcher::default();
        let mut found = 0;
        for _ in 0..3000 {
            let mut random = |max: usize, letters: &[u8]| -> String {
                let length = rng.random_range(1..=max);
                let pick = |_| char::from(letters[rng.random_range(0..letters.len())]);
                (0..length).map(pick).collect()
            };
            let (name, word) = (random(12, b"abAB 1-"), random(4, b"ab1"));
            let text = Text::new("", &name);
            let term = Term::new(&word).unwrap();
            let mut positions = Vec::new();
            let score = matcher.find_letters(&term, &text, 0, Some(&mut positions));
            let expected = best_by_hand(&text, &term.chars, 0, None);
            // which letters a run started with is not known until later, so a better way may get
            // lost. It is rare, and never much
            match score {
                Some(Place { score, .. }) => {
                    found += 1;
                    assert!(
                        (expected - 6..=expected).contains(&score),
                        "{word} in {name}"
                    );
                    positions.reverse();
                    let letters: Vec<char> = positions.iter().map(|at| text.chars[*at]).collect();
                    assert_eq!(letters, term.chars, "{word} in {name}");
                    assert!(positions.is_sorted());
                }
                None => assert!(expected < 0, "{word} in {name}"),
            }
        }
        assert!(found > 500);
    }
}
