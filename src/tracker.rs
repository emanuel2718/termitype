//! The state of a typing test and everything that is derived from what was typed.
//!
//! The rules are Monkeytype's; `docs/monkeytype-rules.md` lists them next to the tests that pin
//! them. Two properties keep a key press cheap no matter how long the test is: every operation
//! touches at most the current word, and all statistics are running counters.

use crate::{
    common::script::{is_on_key_of, is_typeable, narrow, strokes, typing_text},
    config::Mode,
    constants::MAX_EXTRA_LETTERS,
    error::AppError,
    log_debug,
    mistakes::Mistakes,
    notifications,
    replay::{Recording, Replay},
};
use std::{
    ops::Range,
    time::{Duration, Instant},
};
use unicode_normalization::UnicodeNormalization;

/// A stretch without any key press this long at the end of a test means nobody was there.
const AFK_SECONDS: usize = 5;

/// Avoids absurd speeds on tests that take a blink of an eye.
const MIN_EFFECTIVE_SECS: f64 = 0.1;

/// Represents the current state of an individual typing test.
#[derive(Debug, Default, Clone, PartialEq)]
pub enum TypingStatus {
    #[default]
    /// The typing test hasn't started. Idle state
    NotStarted,
    /// The typing test is currently in progress
    InProgress,
    /// The typing test is currently paused
    Paused,
    /// The typing test was un-paused and is awaiting input to resume typing test or bail out
    Resuming,
    /// The typing test has completed
    Completed,
}

/// A single character of the test. A `Word` is composed of one or more `Tokens`
#[derive(Debug, Clone, Copy)]
pub struct Token {
    /// The typed token(char)
    pub typed: Option<char>,
    /// The actual expected token
    pub target: char,
    /// Whether this token was typed wrong or not
    pub is_wrong: bool,
    /// Whether this token was skipped by committing the word early
    pub is_skipped: bool,
}

impl Token {
    const fn new(target: char) -> Self {
        Self {
            typed: None,
            target,
            is_wrong: false,
            is_skipped: false,
        }
    }

    const fn extra(chr: char) -> Self {
        Self {
            typed: Some(chr),
            target: chr,
            is_wrong: true,
            is_skipped: false,
        }
    }

    const fn clear(&mut self) {
        *self = Self::new(self.target);
    }

    /// A letter typed past the end of its word
    pub fn is_extra_token(&self) -> bool {
        self.is_wrong && self.typed == Some(self.target) && self.target != ' '
    }
}

/// A word of the test
#[derive(Debug, Clone)]
pub struct Word {
    /// The target word text
    pub target: String,
    /// Number of wrong or skipped tokens in the word, not counting extra letters
    pub error_count: usize,
    /// Number of letters typed past the end of the word
    pub extra_count: usize,
    /// There was a mistake in it at some point, corrected or not
    pub was_missed: bool,
    /// Whether this word has been typed completely or not
    pub completed: bool,
    /// Index of the first token of the word. Only up to date for words that were reached, as
    /// extra letters shift everything that comes after them.
    start: usize,
    /// Extra letters in all the words before this one. As up to date as `start` is.
    extras_before: usize,
}

impl Word {
    /// Everything typed so far in this word is right
    const fn is_clean(&self) -> bool {
        self.error_count == 0 && self.extra_count == 0
    }
}

#[derive(Debug, Clone)]
pub struct Tracker {
    /// The mode of the current typing test
    pub mode: Mode,
    /// Current test status
    pub status: TypingStatus,
    /// The actual target text to type against
    pub text: String,
    /// The current text typed in the current test
    pub typed_text: String,
    /// An input method can send a letter and its accent in separate events.
    composing: Option<(char, Duration)>,
    /// The current token position in the text
    pub current_pos: usize,
    /// The current word position
    pub current_word_idx: usize,
    /// Information about each of the words on the test
    pub words: Vec<Word>,
    /// Information about each of the tokens(chars) on the test
    pub tokens: Vec<Token>,
    /// The number of errors currently left in the text. Goes down when they are corrected
    pub total_errors: usize,
    /// The time the typing test started at
    pub start_time: Option<Instant>,
    /// The time the typing test ended at
    pub end_time: Option<Instant>,
    /// The time the typing test was paused at.
    paused_at: Option<Instant>,
    /// Total time the test has been paused
    total_paused_time: Duration,
    /// Metrics as of the last full second, or the end of the test
    metrics: Metrics,
    /// Key presses that were right and wrong at the time. Corrections do not undo them
    correct_keys: usize,
    incorrect_keys: usize,
    /// Presses of backspace that deleted something
    backspaces: usize,
    /// Characters in words that were committed without a mistake, committing space included
    committed_strokes: usize,
    /// Characters currently in the text, right or wrong
    typed_strokes: usize,
    /// Net speed at the end of every second
    wpm_history: WpmSnapshots,
    /// Exact net credit at 10s and 20s of a 30s test, before rounding WPM.
    checkpoints: [usize; 2],
    /// Typing speed within each second, mistakes included. Consistency is derived from it
    wpm_snapshots: WpmSnapshots,
    /// Wrong key presses within each second
    error_history: Vec<usize>,
    /// Key presses since the last snapshot
    strokes_this_second: usize,
    /// Those of them that were wrong
    errors_this_second: usize,
    /// The last word was committed
    finished: bool,
    /// Extra letters in the text. All of them are before the cursor
    extras: usize,
    /// Where the cursor was at any time of the test
    pub replay: Replay,
    /// A replay needs the whole test. Once stopped, recording resumes on reset.
    pub(crate) is_recording: bool,
    /// What was typed instead of the text
    pub mistakes: Mistakes,
    changes: Changes,
}

/// Which tokens look different than before, so that nobody has to look at all of them
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Tokens with a different state
    pub tokens: Range<usize>,
    /// First token whose place on the screen may have changed, because some were added or removed
    pub layout_from: Option<usize>,
}

impl Changes {
    fn add(&mut self, tokens: Range<usize>) {
        self.tokens = if self.tokens.is_empty() {
            tokens
        } else {
            self.tokens.start.min(tokens.start)..self.tokens.end.max(tokens.end)
        };
    }

    fn add_layout(&mut self, from: usize) {
        self.layout_from = Some(self.layout_from.map_or(from, |start| start.min(from)));
    }
}

impl Tracker {
    pub fn new(text: String, mode: Mode) -> Self {
        let mut tracker = Self {
            mode,
            status: TypingStatus::NotStarted,
            text: String::new(),
            typed_text: String::new(),
            composing: None,
            current_pos: 0,
            current_word_idx: 0,
            words: Vec::new(),
            tokens: Vec::new(),
            total_errors: 0,
            start_time: None,
            end_time: None,
            paused_at: None,
            total_paused_time: Duration::ZERO,
            metrics: Metrics::default(),
            correct_keys: 0,
            incorrect_keys: 0,
            backspaces: 0,
            committed_strokes: 0,
            typed_strokes: 0,
            wpm_history: WpmSnapshots::new(),
            checkpoints: [0; 2],
            wpm_snapshots: WpmSnapshots::new(),
            error_history: Vec::new(),
            strokes_this_second: 0,
            errors_this_second: 0,
            finished: false,
            extras: 0,
            replay: Replay::default(),
            is_recording: true,
            mistakes: Mistakes::default(),
            changes: Changes {
                layout_from: Some(0),
                ..Changes::default()
            },
        };
        tracker.append(&text);
        tracker
    }

    pub fn reset(&mut self, text: String, mode: Mode) {
        *self = Self::new(text, mode);
    }

    pub(crate) fn stop_recording(&mut self) {
        self.is_recording = false;
        self.replay = Replay::default();
        self.mistakes = Mistakes::default();
    }

    /// Adds more words to the end of a running test, so a timed test never runs out of text
    pub fn extend(&mut self, text: &str) {
        self.changes.add_layout(self.current_word_start());
        self.append(text);
    }

    /// Exactly one space goes between two words, as there is no way to type any other whitespace
    fn append(&mut self, text: &str) {
        let text = typing_text(text);
        self.text.reserve(text.len() + 1);
        self.tokens.reserve(text.len() + 1);
        for word in text.split_whitespace() {
            if !self.words.is_empty() {
                self.text.push(' ');
                self.tokens.push(Token::new(' '));
            }
            self.text.push_str(word);
            self.tokens.extend(word.chars().map(Token::new));
            self.words.push(Word {
                target: word.to_string(),
                error_count: 0,
                extra_count: 0,
                was_missed: false,
                completed: false,
                start: 0,
                extras_before: 0,
            });
        }
    }

    pub fn start_typing(&mut self) {
        if matches!(
            self.status,
            TypingStatus::NotStarted | TypingStatus::Completed
        ) {
            self.status = TypingStatus::InProgress;
            self.start_time = Some(Instant::now());
            self.metrics = Metrics::default();
            // NOTE: maybe we want a configurable option to let the user determine this behavior
            // for now, just clear them on test start
            notifications::clear_notifications();
        }
    }

    fn resume(&mut self) {
        if let Some(paused_at) = self.paused_at.take() {
            self.total_paused_time += paused_at.elapsed();
        }
        self.status = TypingStatus::InProgress;
    }

    pub fn pause(&mut self) {
        if !self.is_typing() {
            return;
        }
        self.status = TypingStatus::Paused;
        self.paused_at = Some(Instant::now())
    }

    pub fn unpause(&mut self) {
        if self.is_paused() && self.start_time.is_some() {
            self.status = TypingStatus::Resuming;
        }
    }

    pub fn toggle_pause(&mut self) {
        match self.status {
            TypingStatus::Paused => self.unpause(),
            // the clock is still stopped at the time of the original pause
            TypingStatus::Resuming => self.status = TypingStatus::Paused,
            TypingStatus::InProgress => self.pause(),
            _ => {}
        }
    }

    /// Types a single character.
    ///
    /// An error means that the key was not accepted and left no trace. It is never a reason to
    /// stop the test.
    pub fn type_char(&mut self, c: char) -> Result<(), AppError> {
        let mut c = if c.is_whitespace() { ' ' } else { c };
        if let Some((base, _)) = self.composing {
            // NFC also handles accents received in a different canonical
            // order, for example a circumflex followed by a dot below.
            let mut combined = [base, c].into_iter().nfc();
            if let (Some(letter), None) = (combined.next(), combined.next()) {
                self.composing = None;
                c = letter;
            } else if is_typeable(c) {
                self.finish_composition();
            }
        }
        if !is_typeable(c) {
            return Ok(());
        }

        // a word can not start with a space, and neither can the test. So if space is typed at the
        // start of a word do absolutely nothing. This is what monkeytype does anyways.
        if c == ' ' && self.is_at_word_start() {
            return Err(AppError::IllegalSpaceCharacter);
        }

        match self.status {
            // resume the test if paused or in refractory state after unpausing
            TypingStatus::Paused | TypingStatus::Resuming => self.resume(),
            TypingStatus::NotStarted => self.start_typing(),
            TypingStatus::Completed => return Err(AppError::TypingTestAlreadyCompleted),
            TypingStatus::InProgress => {}
        }

        // the time may have run out since anybody last looked at the clock
        if self.should_complete() {
            return Err(AppError::TypingTestAlreadyCompleted);
        }

        // whatever happened up to the last full second must not see this key
        self.roll_seconds();

        // Only wait for another event if this can be the start of the exact
        // target. A correct keystroke and ordinary ASCII input stay immediate.
        if let Some(token) = self.tokens.get(self.current_pos)
            && token.target != c
            && !token.target.is_ascii()
            && starts_letter(token.target, c)
        {
            self.composing = Some((c, self.elapsed_time()));
            return Ok(());
        }
        self.record_key(c, self.elapsed_time())
    }

    /// A following key, deletion or timeout left the accent off. Count the
    /// original letter as a single mistake, including in the replay.
    fn finish_composition(&mut self) {
        if let Some((base, at)) = self.composing.take() {
            // A partial letter always has a non-space target at the cursor.
            self.record_key(base, at)
                .expect("pending letter has a target");
        }
    }

    fn record_key(&mut self, c: char, at: Duration) -> Result<(), AppError> {
        let is_space = c == ' ';
        let expected = self.tokens.get(self.current_pos).map(|token| token.target);
        let position = self.position();
        let wrong_keys = self.incorrect_keys;
        match expected {
            _ if is_space => self.commit_word(),
            Some(target) if target != ' ' => self.type_letter(target, c),
            _ => self.type_extra_letter(c, expected.is_none())?,
        }
        if !self.is_recording {
            return Ok(());
        }
        // a space after a word with extra letters is wrong, but those are the mistake
        let is_expected_space = is_space && expected.is_none_or(|target| target == ' ');
        if self.incorrect_keys == wrong_keys {
            self.mistakes.add_right_key();
        } else if !is_expected_space {
            self.mistakes.add(at, position, c);
        }
        self.replay.record(at, self.position());
        Ok(())
    }

    /// Remembers what happened when something was deleted
    fn record_deletion(&mut self, extras_before: usize) {
        if !self.is_recording {
            return;
        }
        let at = self.elapsed_time();
        let position = self.position();
        for _ in self.extras..extras_before {
            self.mistakes.delete_extra(at, position);
        }
        self.replay.record(at, position);
    }

    /// Everything that it takes to see this test again. The text and the letters are left out if it
    /// `is_private`.
    pub fn recording(&self, is_private: bool) -> Recording {
        if is_private {
            return Recording {
                replay: self.replay.clone(),
                mistakes: self.mistakes.without_letters(),
                text: None,
            };
        }
        // a timed test has a lot more text than anybody gets to see
        let furthest = self.replay.furthest_position();
        let end = self
            .text
            .char_indices()
            .skip(furthest)
            .find(|(_, chr)| *chr == ' ')
            .map_or(self.text.len(), |(idx, _)| idx);
        Recording {
            replay: self.replay.clone(),
            mistakes: self.mistakes.clone(),
            text: Some(self.text[..end].to_string()),
        }
    }

    /// Letters of the text that are behind the cursor. Unlike `current_pos` this means the same
    /// place in the text for everybody, because it does not count extra letters.
    pub const fn position(&self) -> usize {
        self.current_pos - self.extras
    }

    /// The token at a place in the text that is given like `position`
    pub fn token_at(&self, position: usize) -> usize {
        if self.extras == 0 || position >= self.position() {
            return (position + self.extras).min(self.tokens.len());
        }
        // somebody else may be thousands of words behind, so do not walk there
        let reached = self.words.len().min(self.current_word_idx + 1);
        let next = self.words[..reached]
            .partition_point(|word| word.start - word.extras_before <= position);
        let word = &self.words[next.saturating_sub(1)];
        let token = position + word.extras_before;
        // extra letters are at the end of a word, so only the space after it comes later
        if self.tokens[token].is_extra_token() {
            token + word.extra_count
        } else {
            token
        }
    }

    /// Number of letters in the text, without extra ones
    pub const fn length(&self) -> usize {
        self.tokens.len() - self.extras
    }

    fn type_letter(&mut self, target: char, c: char) {
        let is_wrong = !is_same_char(target, c);
        let token = &mut self.tokens[self.current_pos];
        token.typed = Some(c);
        token.is_wrong = is_wrong;

        self.changes.add(self.current_pos..self.current_pos + 1);
        self.typed_text.push(c);
        self.typed_strokes += strokes(c);
        self.current_pos += 1;
        self.count_key(c, !is_wrong);

        if is_wrong {
            self.total_errors += 1;
            let word = &mut self.words[self.current_word_idx];
            word.error_count += 1;
            word.was_missed = true;
        }

        // The last word needs no space after it, but only once it is right. There must be a
        // chance to fix a typo in the very last letter.
        if self.current_pos == self.tokens.len() && self.words[self.current_word_idx].is_clean() {
            self.committed_strokes += self.strokes_since(self.current_word_start());
            self.finish_word();
            self.finished = true;
        }
    }

    /// add wrong tokens at word boundary. Monkey see, monkey do...
    fn type_extra_letter(&mut self, c: char, is_last_word: bool) -> Result<(), AppError> {
        // the space that ends a word is part of the text the limit is measured from
        let limit = MAX_EXTRA_LETTERS + usize::from(!is_last_word);
        let start = self.current_word_start();
        let word = self
            .words
            .get_mut(self.current_word_idx)
            .ok_or(AppError::InvalidCharacterPosition)?;
        if word.extra_count >= limit {
            return Err(AppError::InvalidCharacterPosition);
        }
        // Note: not part of `error_count` because they are boundary errors, not errors within the
        // word itself
        word.extra_count += 1;
        word.was_missed = true;
        self.extras += 1;
        self.tokens.insert(self.current_pos, Token::extra(c));
        self.changes.add_layout(start);
        self.typed_text.push(c);
        self.typed_strokes += strokes(c);
        self.total_errors += 1;
        self.current_pos += 1;
        self.count_key(c, false);
        Ok(())
    }

    /// Space moves on to the next word, wherever in the current one we are.
    fn commit_word(&mut self) {
        let word_end = self.tokens[self.current_pos..]
            .iter()
            .position(|token| token.target == ' ')
            .map(|offset| self.current_pos + offset);
        let is_last_word = word_end.is_none();
        let next_word = word_end.map_or(self.tokens.len(), |end| end + 1);
        let word = &mut self.words[self.current_word_idx];

        if word_end == Some(self.current_pos) || self.current_pos == self.tokens.len() {
            // all letters are there, right or wrong
            let is_clean = word.is_clean();
            let has_extras = word.extra_count > 0;
            if is_clean {
                let space = next_word - self.current_pos;
                let start = self.words[self.current_word_idx].start;
                self.committed_strokes += self.strokes_since(start) + space;
            }
            if let Some(token) = self.tokens.get_mut(self.current_pos) {
                token.typed = Some(' ');
            }
            self.typed_text.push(' ');
            self.count_key(' ', !has_extras);
        } else {
            // jump over the rest of the word
            let skipped = next_word - self.current_pos;
            word.error_count += skipped;
            word.was_missed = true;
            self.total_errors += skipped;
            for token in &mut self.tokens[self.current_pos..next_word] {
                token.typed = Some(' ');
                token.is_wrong = true;
                token.is_skipped = true;
            }
            self.typed_text.extend(std::iter::repeat_n(' ', skipped));
            self.count_key(' ', false);
        }

        // a word that is left with a mistake in it gets marked as a whole
        let changed_from = if self.words[self.current_word_idx].is_clean() {
            self.current_pos
        } else {
            self.current_word_start()
        };
        self.changes.add(changed_from..next_word);

        self.current_pos = next_word;
        self.finish_word();
        if is_last_word {
            self.finished = true;
        } else {
            self.typed_strokes += 1;
        }
    }

    fn finish_word(&mut self) {
        self.words[self.current_word_idx].completed = true;
        self.current_word_idx += 1;
        if let Some(word) = self.words.get_mut(self.current_word_idx) {
            word.start = self.current_pos;
            word.extras_before = self.extras;
        }
    }

    fn count_key(&mut self, chr: char, is_correct: bool) {
        self.strokes_this_second += strokes(chr);
        if is_correct {
            self.correct_keys += 1;
        } else {
            self.incorrect_keys += 1;
            self.errors_this_second += 1;
        }
    }

    pub fn backspace(&mut self) -> Result<(), AppError> {
        self.prepare_deletion()?;
        let extras = self.extras;
        if self.delete_char() {
            self.backspaces += 1;
            self.record_deletion(extras);
        }
        Ok(())
    }

    /// Deletes what was typed of the current word, or the previous word if there is nothing yet
    pub fn backspace_word(&mut self) -> Result<(), AppError> {
        self.prepare_deletion()?;
        let extras = self.extras;
        if self.delete_char() {
            self.backspaces += 1;
            while !self.is_at_word_start() {
                self.delete_char();
            }
            self.record_deletion(extras);
        }
        Ok(())
    }

    fn prepare_deletion(&mut self) -> Result<(), AppError> {
        // resume the test if paused or in refractory state after unpausing
        if self.is_resuming() || self.is_paused() {
            self.resume();
        }
        if !self.is_typing() || self.should_complete() {
            return Err(AppError::TypingTestNotInProgress);
        }
        self.finish_composition();
        if self.current_pos == 0 {
            return Err(AppError::IllegalBackspace);
        }
        self.roll_seconds();
        Ok(())
    }

    /// Takes back the last key press. Returns false if that is not allowed here.
    fn delete_char(&mut self) -> bool {
        if self.is_at_word_start() {
            return self.reopen_previous_word();
        }

        self.typed_strokes -= self.typed_text.pop().map_or(1, strokes);
        self.current_pos -= 1;

        let start = self.current_word_start();
        let word = &mut self.words[self.current_word_idx];
        let token = &mut self.tokens[self.current_pos];
        if token.is_extra_token() {
            word.extra_count -= 1;
            self.extras -= 1;
            self.total_errors -= 1;
            self.tokens.remove(self.current_pos);
            self.changes.add_layout(start);
        } else {
            if token.is_wrong {
                word.error_count -= 1;
                self.total_errors -= 1;
            }
            token.clear();
            self.changes.add(self.current_pos..self.current_pos + 1);
        }
        true
    }

    /// Goes back to where the previous word was committed, unless there is nothing to fix in it
    fn reopen_previous_word(&mut self) -> bool {
        let Some(idx) = self.current_word_idx.checked_sub(1) else {
            return false;
        };
        let word = &mut self.words[idx];
        if word.is_clean() {
            return false;
        }
        word.completed = false;
        self.current_word_idx = idx;
        self.typed_strokes -= 1;

        // either only the space, or everything that was skipped by it
        let skipped = self.tokens[word.start..self.current_pos]
            .iter()
            .rev()
            .take_while(|token| token.is_skipped)
            .count();
        word.error_count -= skipped;
        self.total_errors -= skipped;
        self.changes.add(word.start..self.current_pos);

        let undone = skipped.max(1);
        let reopened_at = self.current_pos - undone;
        for token in &mut self.tokens[reopened_at..self.current_pos] {
            token.clear();
        }
        self.typed_text.truncate(self.typed_text.len() - undone);
        self.current_pos = reopened_at;
        true
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.status, TypingStatus::NotStarted)
    }

    pub(crate) fn was_paused(&self) -> bool {
        self.paused_at.is_some() || !self.total_paused_time.is_zero()
    }

    pub fn is_paused(&self) -> bool {
        matches!(self.status, TypingStatus::Paused)
    }

    pub fn in_progress(&self) -> bool {
        matches!(
            self.status,
            TypingStatus::InProgress | TypingStatus::Paused | TypingStatus::Resuming
        )
    }

    pub fn is_typing(&self) -> bool {
        matches!(self.status, TypingStatus::InProgress)
    }

    pub fn is_resuming(&self) -> bool {
        matches!(self.status, TypingStatus::Resuming)
    }

    pub fn is_complete(&self) -> bool {
        matches!(self.status, TypingStatus::Completed)
    }

    pub fn check_completion(&mut self) -> bool {
        if (self.is_typing() || self.is_resuming()) && self.should_complete() {
            self.complete();
            return true;
        }
        false
    }

    /// Checks if the word at the given position was left with a mistake in it
    #[inline]
    pub fn is_word_wrong(&self, pos: usize) -> bool {
        self.words
            .get(pos)
            .is_some_and(|word| word.completed && !word.is_clean())
    }

    /// The word a token belongs to. Only valid for tokens up to the end of the current word
    pub fn word_at(&self, token_idx: usize) -> usize {
        let reached = self.words.len().min(self.current_word_idx + 1);
        // the wanted word is at most a few lines above the current one
        self.words[..reached]
            .iter()
            .rposition(|word| word.start <= token_idx)
            .unwrap_or_default()
    }

    /// Whether typing a letter now would add it to the end of the word instead of replacing one
    pub fn is_at_word_end(&self) -> bool {
        self.current_pos > 0
            && self
                .tokens
                .get(self.current_pos)
                .is_none_or(|token| token.target == ' ')
    }

    /// Index of the first token of the current word
    pub fn current_word_start(&self) -> usize {
        self.words
            .get(self.current_word_idx)
            .map_or(self.tokens.len(), |word| word.start)
    }

    /// Returns what happened since the last call
    pub fn take_changes(&mut self) -> Changes {
        std::mem::take(&mut self.changes)
    }

    fn is_at_word_start(&self) -> bool {
        self.current_pos == self.current_word_start()
    }

    /// Gets the current token
    #[cfg(test)]
    fn current_token(&self) -> Option<&Token> {
        self.tokens.get(self.current_pos)
    }

    /// Gets the current word
    #[cfg(test)]
    fn current_word(&self) -> Option<&Word> {
        self.words.get(self.current_word_idx)
    }

    pub fn should_complete(&self) -> bool {
        if self.finished {
            return true;
        }
        match self.mode {
            Mode::Time(secs) => {
                self.start_time.is_some() && self.elapsed_time() >= Duration::from_secs(secs as u64)
            }
            Mode::Words(count) => self.current_word_idx >= count,
            Mode::Quote(_) => self.current_word_idx >= self.words.len(),
        }
    }

    pub fn complete(&mut self) {
        self.finish_composition();
        let now = Instant::now();
        // we may be late to notice, but the test was over when the time was up
        self.end_time = Some(match (self.mode, self.start_time) {
            (Mode::Time(secs), Some(start)) => {
                now.min(start + Duration::from_secs(secs as u64) + self.total_paused_time)
            }
            _ => now,
        });

        self.roll_seconds();
        if !self.mode.is_time_mode() {
            self.snapshot_remainder();
        }
        if let Some(word) = self.words.get_mut(self.current_word_idx) {
            word.completed = true;
        }
        self.update_metrics();
        log_debug!("Wpm samples: {:?}", self.wpm_history);

        self.status = TypingStatus::Completed;
    }

    /// Returns an iterator over all words with their statistics
    pub fn words_iter(&self) -> impl Iterator<Item = &Word> {
        self.words.iter()
    }

    /// Returns the WPM as of the last full second
    pub fn wpm(&self) -> f64 {
        self.metrics.wpm
    }

    pub(crate) fn raw_speeds(&self) -> &WpmSnapshots {
        &self.wpm_snapshots
    }

    /// Returns the current WPS (Words Per Second)
    pub fn wps(&self) -> f64 {
        self.wpm() / 60.0
    }

    /// Returns the current accuracy (0.0 to 1.0)
    pub fn accuracy(&self) -> f64 {
        self.metrics.accuracy
    }

    pub fn consistency(&self) -> f64 {
        self.metrics.consistency
    }

    /// Returns a summary of the current typing session
    pub fn summary(&self) -> Summary {
        let (chars, unclean_words) = self.char_counts();
        Summary {
            wpm: self.metrics.wpm,
            raw_wpm: self.metrics.raw_wpm,
            wps: self.wps(),
            snapshots: self.wpm_history.clone(),
            raw_snapshots: self.wpm_snapshots.clone(),
            error_snapshots: self.error_history.clone(),
            chars,
            unclean_words,
            checkpoints: self.checkpoints,
            accuracy: self.metrics.accuracy,
            consistency: self.metrics.consistency,
            total_chars: self.text.chars().count(),
            counted_strokes: self.correct_strokes(),
            correct_chars: self.correct_keys,
            total_errors: self.incorrect_keys,
            backspaces: self.backspaces,
            elapsed_time: self.elapsed_time(),
            total_paused_time: self.total_paused_time,
            completed_words: self.completed_words(),
            total_words: self.words.len(),
            progress: self.progress(),
            is_completed: self.is_complete(),
        }
    }

    /// What became of the letters of the text. The space that leaves a wrong word is a letter too:
    /// it takes the place of the first one that is missing, or comes after the extra ones.
    fn char_counts(&self) -> (CharCounts, usize) {
        let mut counts = CharCounts {
            correct: self.correct_chars(),
            ..CharCounts::default()
        };
        for token in &self.tokens[..self.current_pos] {
            if token.is_extra_token() {
                counts.extra += 1;
            } else if token.is_skipped {
                counts.missed += 1;
            } else if token.is_wrong {
                counts.incorrect += 1;
            }
        }
        let mut unclean = 0;
        let last = self.words.len().saturating_sub(1);
        for (idx, word) in self.words[..self.completed_words()].iter().enumerate() {
            if word.is_clean() {
                continue;
            }
            unclean += 1;
            // either the space itself, or an extra letter in its place
            let is_early = word.extra_count == 0 && self.is_left_early(idx);
            if is_early {
                counts.missed -= 1;
            }
            if is_early || idx < last {
                counts.incorrect += 1;
            } else {
                counts.extra += 1;
            }
        }
        (counts, unclean)
    }

    fn correct_chars(&self) -> usize {
        let next = |idx: usize| {
            self.words
                .get(idx + 1)
                .map_or(self.tokens.len(), |next| next.start)
        };
        let words = self.words[..self.completed_words()].iter().enumerate();
        let clean = words.filter(|(_, word)| word.is_clean());
        let completed: usize = clean.map(|(idx, word)| next(idx) - word.start).sum();
        let current = self.words.get(self.current_word_idx);
        let current = current.filter(|word| word.is_clean());
        completed + current.map_or(0, |word| self.current_pos - word.start)
    }

    /// Whether a completed word was left before its last letter
    fn is_left_early(&self, idx: usize) -> bool {
        let end = self
            .words
            .get(idx + 1)
            .map_or(self.tokens.len(), |next| next.start);
        self.tokens[..end]
            .last()
            .is_some_and(|token| token.is_skipped)
    }

    pub fn completed_words(&self) -> usize {
        self.current_word_idx.min(self.words.len())
    }

    /// Returns the current test progress. Takes into consideration the test mode for the progress calculation
    pub fn progress(&self) -> f64 {
        match self.mode {
            Mode::Words(_) | Mode::Quote(_) => {
                (self.current_pos as f64 / self.tokens.len() as f64).min(1.0)
            }
            Mode::Time(_) if self.is_complete() => 1.0,
            Mode::Time(secs) => (self.elapsed_time().as_secs_f64() / secs as f64).min(1.0),
        }
    }

    /// Returns the elapsed time of the current typing test, without the time it was paused
    pub fn elapsed_time(&self) -> Duration {
        let Some(start) = self.start_time else {
            return Duration::ZERO;
        };
        // the clock stands still while paused
        let until = self
            .end_time
            .or(self.paused_at)
            .unwrap_or_else(Instant::now);
        until
            .saturating_duration_since(start)
            .saturating_sub(self.total_paused_time)
    }

    /// Time until the next full second of the test, which is when something on screen changes
    /// without a key press. None while the clock stands still.
    pub fn time_to_next_second(&self) -> Option<Duration> {
        self.is_typing().then(|| {
            let into_second = self.elapsed_time().subsec_nanos();
            Duration::from_nanos(u64::from(1_000_000_000 - into_second))
        })
    }

    /// Number of key presses that were correct
    pub const fn correct_chars_count(&self) -> usize {
        self.correct_keys
    }

    /// True if nobody touched the keyboard for the last seconds of the test
    pub fn is_afk(&self) -> bool {
        let speeds = &self.wpm_snapshots.snapshots;
        // keys that came after the last snapshot are in none of them
        self.strokes_this_second == 0
            && speeds.len() >= AFK_SECONDS
            && speeds[speeds.len() - AFK_SECONDS..]
                .iter()
                .all(|speed| *speed == 0.0)
    }

    /// Brings the once per second metrics up to date. Returns true if they changed.
    pub fn try_metrics_update(&mut self) -> bool {
        if !self.is_typing() {
            return false;
        }
        // A timer tick can fall between a base and its combining mark.
        // Give them a chance to arrive together, but settle a missing accent
        // before taking snapshots so a timeout never looks like a new key.
        if let Some((_, at)) = self.composing {
            let elapsed = self.elapsed_time();
            if elapsed.as_secs() == at.as_secs()
                || elapsed.saturating_sub(at) < Duration::from_millis(100)
            {
                return false;
            }
            self.finish_composition();
        }
        if !self.roll_seconds() {
            return false;
        }
        self.update_metrics();
        true
    }

    /// Takes a snapshot for every second that ended since the last call.
    ///
    /// This runs before each key press is applied. So no matter when it is called, the snapshots
    /// are exactly what a timer firing at the full second would have seen.
    fn roll_seconds(&mut self) -> bool {
        let seconds = match self.mode {
            Mode::Time(limit) => limit.min(self.elapsed_time().as_secs() as usize),
            Mode::Words(_) | Mode::Quote(_) => self.elapsed_time().as_secs() as usize,
        };
        let is_new_second = self.wpm_history.len() < seconds;
        while self.wpm_history.len() < seconds {
            let at = (self.wpm_history.len() + 1) as f64;
            self.push_snapshot(at, 1.0);
        }
        is_new_second
    }

    /// Accounts for the last, incomplete second of a test that is not timed
    fn snapshot_remainder(&mut self) {
        let elapsed = self.elapsed_time().as_secs_f64();
        let remainder = elapsed.fract();
        if remainder >= 0.5 {
            self.push_snapshot(elapsed, remainder);
        } else if let Some(errors) = self.error_history.last_mut() {
            *errors += self.errors_this_second;
        }
    }

    fn push_snapshot(&mut self, at_secs: f64, length_secs: f64) {
        let strokes = self.correct_strokes();
        self.wpm_history.push(to_wpm(strokes, at_secs).round());
        if self.mode == Mode::Time(30) {
            match self.wpm_history.len() {
                10 => self.checkpoints[0] = strokes,
                20 => self.checkpoints[1] = strokes,
                _ => {}
            }
        }
        self.wpm_snapshots
            .push(to_wpm(self.strokes_this_second, length_secs).round());
        self.error_history.push(self.errors_this_second);
        self.strokes_this_second = 0;
        self.errors_this_second = 0;
    }

    /// Use the same boundary as the graph. A mistake in an unfinished word
    /// can take credit away from an earlier interval.
    pub(crate) fn current_split(&self) -> (usize, i64) {
        let index = (self.wpm_history.len() / 10).min(2);
        let previous = if index == 0 {
            0
        } else {
            self.checkpoints[index - 1]
        };
        (index + 1, self.correct_strokes() as i64 - previous as i64)
    }

    pub fn update_metrics(&mut self) {
        let secs = self.elapsed_time().as_secs_f64().max(MIN_EFFECTIVE_SECS);
        let keys = self.correct_keys + self.incorrect_keys;
        self.metrics = Metrics {
            wpm: to_wpm(self.correct_strokes(), secs),
            raw_wpm: to_wpm(self.typed_strokes, secs),
            accuracy: if keys == 0 {
                0.0
            } else {
                self.correct_keys as f64 / keys as f64
            },
            consistency: self.wpm_snapshots.consistency(),
        };
    }

    /// What counts for the WPM: the characters of correct words, in keys. The word being typed counts
    /// as long as there is no mistake in it.
    fn correct_strokes(&self) -> usize {
        let partial = match self.words.get(self.current_word_idx) {
            Some(word) if word.is_clean() => self.strokes_since(word.start),
            _ => 0,
        };
        self.committed_strokes + partial
    }

    fn strokes_since(&self, start: usize) -> usize {
        let tokens = &self.tokens[start..self.current_pos];
        tokens.iter().map(|token| strokes(token.target)).sum()
    }
}

/// Results, shared text and speed art round halves up, just like personal bests.
/// WPM is nonnegative. Using `round` in the graph has crashed the compiler
/// in optimized Windows builds.
pub(crate) fn whole_wpm(value: f64) -> u32 {
    (value + 0.5) as u32
}

/// Five keys make a word
fn to_wpm(strokes: usize, secs: f64) -> f64 {
    (strokes as f64 / 5.0) / (secs / 60.0)
}

/// The same base and a strict subset of its marks. A later mark may
/// precede the first one in canonical order.
fn starts_letter(target: char, typed: char) -> bool {
    let mut expected = target.nfd();
    let mut input = typed.nfd();
    if expected.next() != input.next() {
        return false;
    }
    let mut missing = false;
    let mut next = input.next();
    for part in expected {
        if next == Some(part) {
            next = input.next();
        } else {
            missing = true;
        }
    }
    missing && next.is_none()
}

/// Some characters look the same but are not, and most keyboards only have one of them.
fn is_same_char(target: char, typed: char) -> bool {
    const LOOKALIKES: &[&[char]] = &[
        &[
            '\'', '\u{2018}', '\u{2019}', '\u{02bc}', '\u{02bb}', '\u{05f3}', '\u{1fbd}',
        ],
        &['"', '\u{201c}', '\u{201d}', '\u{201e}'],
        // the last one is on the same key in Japanese
        &['-', '\u{2010}', '\u{2011}', '\u{2013}', '\u{2014}', 'ー'],
        &[',', '\u{201a}'],
    ];
    let (target, typed) = (narrow(target), narrow(typed));
    target == typed
        || (!typed.is_ascii() && typed.nfc().eq([target]))
        || LOOKALIKES
            .iter()
            .any(|set| set.contains(&target) && set.contains(&typed))
        || is_on_key_of(typed, target)
}

#[derive(Debug, Default, Clone)]
struct Metrics {
    wpm: f64,
    raw_wpm: f64,
    accuracy: f64,
    consistency: f64,
}

/// Letters at the end of the test, after all corrections
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CharCounts {
    /// Those that count for the WPM, which are the ones of correct words, spaces included
    pub correct: usize,
    pub incorrect: usize,
    pub extra: usize,
    pub missed: usize,
}

#[derive(Debug, Default, Clone)]
pub struct Summary {
    pub wpm: f64,
    /// Speed of everything in the text, right or wrong
    pub raw_wpm: f64,
    pub wps: f64,
    /// Speed since the start of the test, at the end of every second
    pub snapshots: WpmSnapshots,
    /// Speed within each second, mistakes included
    pub raw_snapshots: WpmSnapshots,
    /// Wrong key presses within each second
    pub error_snapshots: Vec<usize>,
    pub chars: CharCounts,
    pub accuracy: f64,
    pub consistency: f64,
    pub total_chars: usize,
    pub total_words: usize,
    /// Key presses that were wrong, whether or not they were corrected later
    pub total_errors: usize,
    /// Exact numerator of net WPM, before rounding.
    pub counted_strokes: usize,
    pub checkpoints: [usize; 2],
    /// Committed words with a mistake left in them, including skipped letters.
    pub unclean_words: usize,
    /// Key presses that were right
    pub correct_chars: usize,
    pub backspaces: usize,
    pub elapsed_time: Duration,
    pub total_paused_time: Duration,
    pub completed_words: usize,
    pub progress: f64,
    pub is_completed: bool,
}

impl Summary {
    pub fn raw_wpm(&self) -> f64 {
        self.raw_wpm
    }

    pub fn keystrokes(&self) -> usize {
        self.correct_chars + self.total_errors
    }

    pub fn error_percentage(&self) -> f64 {
        if self.total_chars > 0 {
            (self.total_errors as f64 / self.total_chars as f64) * 100.0
        } else {
            0.0
        }
    }

    pub fn completion_percentage(&self) -> f64 {
        self.progress * 100.0
    }
}

/// Snapshots of WPM sample taken periodically while typing
#[derive(Debug, Clone, Default)]
pub struct WpmSnapshots {
    snapshots: Vec<f64>,
}

impl WpmSnapshots {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn push(&mut self, wpm: f64) {
        self.snapshots.push(wpm);
    }

    /// Returns an iterator over the WPM snapshots
    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = &f64> {
        self.snapshots.iter()
    }

    #[inline]
    pub fn min(&self) -> f64 {
        self.snapshots
            .iter()
            .copied()
            .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or(0.0)
    }

    #[inline]
    pub fn max(&self) -> f64 {
        self.snapshots
            .iter()
            .copied()
            .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or(0.0)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.snapshots.is_empty()
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.snapshots.len()
    }

    #[inline]
    pub fn mean(&self) -> f64 {
        if self.snapshots.is_empty() {
            0.0
        } else {
            self.snapshots.iter().sum::<f64>() / self.snapshots.len() as f64
        }
    }

    /// Calculates the standard deviation based on the snapshots
    pub fn std_dev(&self) -> f64 {
        if self.snapshots.len() < 2 {
            return 0.0;
        }

        let mean: f64 = self.snapshots.iter().sum::<f64>() / self.snapshots.len() as f64;
        let variance: f64 = self
            .snapshots
            .iter()
            .map(|wpm| (wpm - mean).powi(2))
            .sum::<f64>()
            / self.snapshots.len() as f64;

        variance.sqrt()
    }

    /// How even the speed was, from 0 to 100. Same curve as Monkeytype
    pub fn consistency(&self) -> f64 {
        let mean = self.mean();
        if mean == 0.0 {
            return 0.0;
        }
        let cov = self.std_dev() / mean;
        100.0 * (1.0 - (cov + cov.powi(3) / 3.0 + cov.powi(5) / 5.0).tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::first_of;
    use std::collections::BTreeMap;

    #[test]
    fn test_new_tracker() {
        let text = "hello termitype".to_string();
        let mode = Mode::with_time(60);
        let tracker = Tracker::new(text.clone(), mode);

        assert_eq!(tracker.text, text);
        assert_eq!(tracker.mode, mode);
        assert_eq!(tracker.current_pos, 0);
        assert_eq!(tracker.total_errors, 0);
        assert_eq!(tracker.status, TypingStatus::NotStarted);
    }

    #[test]
    fn test_start_typing() {
        let mut tracker = Tracker::new("termitype".to_string(), Mode::with_time(5));
        tracker.start_typing();
        assert_eq!(tracker.status, TypingStatus::InProgress);
        assert!(tracker.start_time.is_some());
    }

    #[test]
    fn test_status_change() {
        let mut tracker = Tracker::new("random".to_string(), Mode::with_time(60));
        assert_eq!(tracker.status, TypingStatus::NotStarted);
        tracker.toggle_pause();
        assert_eq!(tracker.status, TypingStatus::NotStarted);
        tracker.toggle_pause();

        tracker.start_typing();
        tracker.toggle_pause();
        assert_eq!(tracker.status, TypingStatus::Paused);
        tracker.toggle_pause();
        assert_eq!(tracker.status, TypingStatus::Resuming);
        tracker.toggle_pause();
        tracker.type_char('c').unwrap();
        assert_eq!(tracker.status, TypingStatus::InProgress);
        tracker.toggle_pause();
        assert_eq!(tracker.status, TypingStatus::Paused);
        tracker.toggle_pause();
        assert_eq!(tracker.status, TypingStatus::Resuming);
        tracker.type_char('c').unwrap();
        assert_eq!(tracker.status, TypingStatus::InProgress);
    }

    #[test]
    fn test_type_correct_char() {
        let mut tracker = Tracker::new("hi".to_string(), Mode::with_time(5));
        tracker.start_typing();

        assert!(tracker.type_char('h').is_ok());
        assert_eq!(tracker.current_pos, 1);
        assert_eq!(tracker.typed_text, "h");
        assert_eq!(tracker.total_errors, 0);
    }

    #[test]
    fn test_type_incorrect_char() {
        let mut tracker = Tracker::new("hi".to_string(), Mode::with_time(5));
        tracker.start_typing();
        assert!(tracker.type_char('e').is_ok());
        assert_eq!(tracker.current_pos, 1);
        assert_eq!(tracker.typed_text, "e");
        assert_eq!(tracker.total_errors, 1);
    }

    #[test]
    fn test_complete_short_word_typing_test_with_time_mode() {
        let mut tracker = Tracker::new("hi".to_string(), Mode::with_time(60));
        tracker.start_typing();

        tracker.type_char('h').unwrap();
        tracker.type_char('i').unwrap();

        assert!(tracker.check_completion());
        assert_eq!(tracker.status, TypingStatus::Completed);
    }

    #[test]
    fn test_word_mode_completion() {
        let mut tracker = Tracker::new("hello world".to_string(), Mode::with_words(2));
        tracker.start_typing();
        for c in "hello ".chars() {
            tracker.type_char(c).unwrap()
        }

        assert!(!tracker.check_completion());

        for c in "world".chars() {
            tracker.type_char(c).unwrap()
        }

        assert!(tracker.check_completion())
    }

    #[test]
    fn test_progress_words_mode() {
        let text = "testing termitype";
        let mut tracker = Tracker::new(text.to_string(), Mode::Words(10));
        tracker.current_pos = 5;
        assert_eq!(tracker.progress(), 5.0 / text.len() as f64);

        tracker.current_pos = text.len();
        assert_eq!(tracker.progress(), 1.0);

        let empty_tracker = Tracker::new("".to_string(), Mode::Words(10));
        assert_eq!(empty_tracker.progress(), 1.0);
    }

    #[test]
    fn test_progress_time_mode() {
        let total_seconds = 10;
        let mut tracker = Tracker::new("test".to_string(), Mode::Time(total_seconds));

        // NotStarted
        assert_eq!(tracker.progress(), 0.0);

        // InProgress: 5 seconds in
        tracker.start_time = Some(Instant::now() - Duration::from_secs(5));
        tracker.status = TypingStatus::InProgress;
        let progress = tracker.progress();
        assert!((0.4..=0.6).contains(&progress)); // approximate due to timing

        // Completed
        tracker.status = TypingStatus::Completed;
        assert_eq!(tracker.progress(), 1.0);

        // elapsed more than total test time, this shouldnt not happen but just in case we want
        // it to cap the progress at 100%
        tracker.start_time = Some(Instant::now() - Duration::from_secs(15));
        tracker.status = TypingStatus::InProgress;
        assert_eq!(tracker.progress(), 1.0);
    }

    #[test]
    fn test_summary() {
        let str = "hello termitype".to_string();
        let mut tracker = Tracker::new(str.clone(), Mode::with_time(30));
        tracker.start_typing();

        for c in str.chars() {
            tracker.type_char(c).unwrap();
        }

        tracker.start_time = Some(Instant::now() - Duration::from_secs(15));
        tracker.check_completion(); // Complete the test to update metrics

        let summary = tracker.summary();
        assert!(summary.wpm >= 0.0);
        assert!(summary.wps >= 0.0);
        assert!(summary.accuracy > 0.0);
        assert_eq!(summary.total_chars, str.len());
        assert_eq!(summary.correct_chars, str.len());
        assert_eq!(summary.total_errors, 0);
        assert!(summary.elapsed_time >= Duration::from_secs(10));
        assert!((summary.wps - summary.wpm / 60.0).abs() < 0.001);
    }

    #[test]
    fn test_reset() {
        let mut tracker = Tracker::new("hello world".to_string(), Mode::with_time(60));
        tracker.start_typing();
        tracker.type_char('h').unwrap();
        tracker.type_char('e').unwrap();

        assert_eq!(tracker.status, TypingStatus::InProgress);
        assert_eq!(tracker.current_pos, 2);
        assert_eq!(tracker.typed_text, "he");
        assert_eq!(tracker.total_errors, 0);
        assert!(tracker.start_time.is_some());

        let new_text = "new test".to_string();
        let new_mode = Mode::with_words(5);
        tracker.reset(new_text.clone(), new_mode);

        assert_eq!(tracker.status, TypingStatus::NotStarted);
        assert_eq!(tracker.text, new_text);
        assert_eq!(tracker.mode, new_mode);
        assert_eq!(tracker.current_pos, 0);
        assert_eq!(tracker.current_word_idx, 0);
        assert_eq!(tracker.typed_text, "");
        assert_eq!(tracker.total_errors, 0);
        assert!(tracker.start_time.is_none());
        assert!(tracker.end_time.is_none());
        assert_eq!(tracker.words.len(), 2); // "new test"
        assert_eq!(tracker.tokens.len(), new_text.len());
    }

    #[test]
    fn test_word_index() {
        let mut tracker = Tracker::new("hi you test".to_string(), Mode::with_words(3));
        tracker.start_typing();
        assert_eq!(tracker.current_word_idx, 0);
        tracker.type_char('h').unwrap();
        tracker.type_char('i').unwrap();
        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_word_idx, 1);
        assert_eq!(tracker.current_pos, 3);
        tracker.type_char('y').unwrap();
        tracker.type_char('o').unwrap();
        assert_eq!(tracker.current_word_idx, 1);
        assert_eq!(tracker.current_pos, 5);
    }

    #[test]
    fn test_token_tracking() {
        let mut tracker = Tracker::new("hi you test".to_string(), Mode::with_words(3));
        tracker.start_typing();

        assert!(!tracker.tokens.first().unwrap().is_wrong);
        assert!(tracker.tokens.first().unwrap().typed.is_none());
        assert_eq!(tracker.tokens.first().unwrap().target, 'h');

        tracker.type_char('f').unwrap();
        assert!(tracker.tokens.first().unwrap().is_wrong);
        assert!(tracker.tokens.first().unwrap().typed.is_some());
        assert_eq!(tracker.tokens.first().unwrap().typed, Some('f'));
        assert_eq!(tracker.tokens.first().unwrap().target, 'h');

        tracker.backspace().unwrap();
        assert!(!tracker.tokens.first().unwrap().is_wrong);
        assert!(tracker.tokens.first().unwrap().typed.is_none());
        assert_eq!(tracker.tokens.first().unwrap().target, 'h');

        tracker.type_char('h').unwrap();
        assert!(!tracker.tokens.first().unwrap().is_wrong);
        assert!(tracker.tokens.first().unwrap().typed.is_some());
        assert_eq!(tracker.tokens.first().unwrap().typed, Some('h'));
    }

    #[test]
    fn test_word_tracking() {
        let mut tracker = Tracker::new("hi you test".to_string(), Mode::with_words(3));
        tracker.start_typing();

        assert!(!tracker.words.first().unwrap().completed);
        assert_eq!(tracker.words.first().unwrap().error_count, 0);

        tracker.type_char('n').unwrap();
        assert!(!tracker.words.first().unwrap().completed);
        assert_eq!(tracker.words.first().unwrap().error_count, 1);

        tracker.type_char('o').unwrap();
        assert!(!tracker.words.first().unwrap().completed);
        assert_eq!(tracker.words.first().unwrap().error_count, 2);

        tracker.backspace().unwrap();
        assert_eq!(tracker.words.first().unwrap().error_count, 1);
        tracker.backspace().unwrap();
        assert_eq!(tracker.words.first().unwrap().error_count, 0);

        tracker.type_char('h').unwrap();
        tracker.type_char('i').unwrap();
        tracker.type_char(' ').unwrap(); // we only mark a word as completed after we move from it with <space>
        assert_eq!(tracker.words.first().unwrap().error_count, 0);
        assert!(tracker.words.first().unwrap().completed);
    }

    #[test]
    fn test_illegal_space() {
        let mut tracker = Tracker::new("hello world".to_string(), Mode::with_time(60));
        let space_input = tracker.type_char(' ');
        println!("space_input: {space_input:?}");
        assert!(matches!(space_input, Err(AppError::IllegalSpaceCharacter))); // error
        assert_eq!(tracker.status, TypingStatus::NotStarted);

        tracker.type_char('h').unwrap();
        tracker.type_char('e').unwrap();
        tracker.type_char('l').unwrap();
        tracker.type_char('l').unwrap();
        tracker.type_char('o').unwrap();
        let space_input = tracker.type_char(' '); // we have typed `hello `
        assert!(!matches!(space_input, Err(AppError::IllegalSpaceCharacter))); // not an error
        assert_eq!(tracker.current_pos, 6);

        let space_input = tracker.type_char(' ');
        assert!(matches!(space_input, Err(AppError::IllegalSpaceCharacter))); // error
        assert_eq!(tracker.current_pos, 6);
        assert_eq!(tracker.typed_text, "hello ");
    }

    #[test]
    fn test_pause_time_tracking() {
        let mut tracker = Tracker::new("test".to_string(), Mode::with_time(60));
        tracker.type_char('t').unwrap();
        assert_eq!(tracker.status, TypingStatus::InProgress);
        assert_eq!(tracker.total_paused_time, Duration::ZERO);

        // pause the typing test
        tracker.toggle_pause();
        assert_eq!(tracker.status, TypingStatus::Paused);
        assert!(tracker.paused_at.is_some());

        // simulate a 100ms pause
        tracker.paused_at = Some(Instant::now() - Duration::from_millis(100));

        // unpause
        tracker.toggle_pause();
        assert_eq!(tracker.status, TypingStatus::Resuming);
        assert!(tracker.paused_at.is_some());
        assert_eq!(tracker.total_paused_time, Duration::ZERO); // we don't update paused_tiem until we get to `InProgress`

        // we resume the typing test
        tracker.type_char('e').unwrap();
        assert_eq!(tracker.status, TypingStatus::InProgress);
        assert!(tracker.paused_at.is_none());
        assert!(tracker.total_paused_time >= Duration::from_millis(100)); // now that we are in progress again we add to the paused time total

        // pause again, simulate 500ms pause
        tracker.toggle_pause();
        tracker.paused_at = Some(Instant::now() - Duration::from_millis(500));
        tracker.toggle_pause();
        tracker.type_char('s').unwrap();

        assert!(tracker.total_paused_time >= Duration::from_millis(600));

        let summary = tracker.summary();
        assert!(summary.elapsed_time < Duration::from_millis(50));
        assert!(summary.total_paused_time >= Duration::from_millis(600));
        assert!(summary.total_paused_time <= Duration::from_millis(601));
    }

    #[test]
    fn test_word_mode_fast_wpm_calculation() {
        let mut tracker = Tracker::new("test".to_string(), Mode::with_words(1));

        for c in "test".chars() {
            tracker.type_char(c).unwrap();
        }

        assert!(tracker.check_completion());
        let summary = tracker.summary();
        assert_eq!(tracker.status, TypingStatus::Completed);
        assert!(summary.wpm > 0.0);

        // 4 chars = 0.8 words, in 0.1 seconds = 0.8 / (0.1/60) = 480 WPM
        assert_eq!(summary.wpm, 480.0);
    }

    #[test]
    fn test_typing_wrong_char_on_word_boundary_should_add_extra_token() {
        let mut tracker = Tracker::new("another test".to_string(), Mode::with_words(2));
        let word_to_type = "another";
        for c in word_to_type.chars() {
            tracker.type_char(c).unwrap();
        }

        assert_eq!(tracker.current_pos, word_to_type.len());
        assert_eq!(tracker.correct_chars_count(), word_to_type.len());

        // wrong token at boundary, add it
        tracker.type_char('W').unwrap();
        assert_eq!(tracker.current_pos, word_to_type.len() + 1);
        assert_eq!(tracker.correct_chars_count(), word_to_type.len());
    }

    #[test]
    fn test_fast_wrong_input_keeps_wpm_low() {
        let target_text = "this is a longer piece of reference words for testing".to_string();
        let mut tracker = Tracker::new(target_text.clone(), Mode::with_time(60));

        for _ in 0..target_text.len() - 1 {
            if tracker.check_completion() {
                break;
            }
            for _ in 0..6 {
                if tracker.type_char('x').is_err() {
                    break;
                }
            }
            let _ = tracker.type_char(' ');
        }

        let wpm = tracker.wpm();
        assert_eq!(wpm, 0.0, "expected 0 wpm, got {wpm} wpm");

        let mut tracker = Tracker::new(target_text.clone(), Mode::with_words(target_text.len()));

        for _ in 0..target_text.len() - 1 {
            if tracker.check_completion() {
                break;
            }
            for _ in 0..6 {
                if tracker.type_char('x').is_err() {
                    break;
                }
            }
            let _ = tracker.type_char(' ');
        }

        let wpm = tracker.wpm();
        assert_eq!(wpm, 0.0, "expected 0 wpm, got {wpm} wpm");
    }

    #[test]
    fn test_disallow_backspace_at_boundary_after_correct_word() {
        let mut tracker = Tracker::new("termitype FAIL another".to_string(), Mode::with_words(3));

        let str = "termitype";
        for c in str.chars() {
            tracker.type_char(c).unwrap();
        }

        tracker.type_char(' ').unwrap();

        assert_eq!(tracker.current_pos, 10);
        assert_eq!(tracker.current_token().unwrap().target, 'F');

        tracker.backspace().unwrap(); // we should remain on the same spot

        assert_eq!(tracker.current_pos, 10);
        assert_eq!(tracker.current_token().unwrap().target, 'F');

        tracker.type_char('F').unwrap();
        assert_eq!(tracker.current_pos, 11);
        assert_eq!(tracker.current_token().unwrap().target, 'A');

        tracker.backspace().unwrap();

        assert_eq!(tracker.current_pos, 10);
        assert_eq!(tracker.current_token().unwrap().target, 'F');

        // NOTE(ema): the disallow rule only applies if the previous word is not fully correct

        // typo kind
        for c in "FsIL".chars() {
            tracker.type_char(c).unwrap();
        }
        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_pos, 15);
        assert_eq!(tracker.current_word_idx, 2); // another
        assert_eq!(tracker.current_token().unwrap().target, 'a');

        tracker.backspace().unwrap();
        tracker.backspace().unwrap();

        assert_eq!(tracker.current_pos, 13);
        assert_eq!(tracker.current_word_idx, 1); // FAIL
        assert_eq!(tracker.current_token().unwrap().target, 'L');
    }

    #[test]
    fn test_space_beyond_first_token_should_skip_to_next_word() {
        let mut tracker = Tracker::new("hello there test".to_string(), Mode::with_words(3));

        tracker.type_char('h').unwrap();
        assert_eq!(tracker.current_pos, 1);
        assert_eq!(tracker.current_word_idx, 0);
        assert_eq!(tracker.current_word().unwrap().target, "hello".to_string());
        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_pos, 6);
        assert_eq!(tracker.current_word_idx, 1);
        assert_eq!(tracker.current_word().unwrap().target, "there".to_string());

        tracker.type_char('t').unwrap(); // there
        assert_eq!(tracker.current_pos, 7);
        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_pos, 12);
        assert_eq!(tracker.current_word_idx, 2);
        assert_eq!(tracker.current_word().unwrap().target, "test".to_string());
    }

    #[test]
    fn test_jump_space_to_start_of_next_word() {
        let mut tracker = Tracker::new("another space jump test".to_string(), Mode::with_words(4));

        tracker.type_char('f').unwrap();
        assert_eq!(tracker.current_pos, 1);
        assert_eq!(tracker.current_word_idx, 0);

        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_pos, 8);
        assert_eq!(tracker.current_word_idx, 1);
        assert_eq!(tracker.current_word().unwrap().error_count, 0);

        tracker.type_char('f').unwrap();
        assert_eq!(tracker.current_pos, 9);
        assert_eq!(tracker.current_word_idx, 1);

        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_pos, 14);
        assert_eq!(tracker.current_word_idx, 2);
        assert_eq!(tracker.current_word().unwrap().error_count, 0);

        tracker.type_char('f').unwrap();
        assert_eq!(tracker.current_pos, 15);
        assert_eq!(tracker.current_word_idx, 2);
        assert_eq!(tracker.current_word().unwrap().error_count, 1);
    }

    #[test]
    fn test_space_in_boundary_shouldnt_skip() {
        let mut tracker = Tracker::new("hello world".to_string(), Mode::default());
        for c in "hello".chars() {
            tracker.type_char(c).unwrap();
        }
        assert_eq!(tracker.current_pos, 5);
        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_pos, 6);
        assert!(tracker.type_char(' ').is_err());
        assert_eq!(tracker.current_pos, 6);
    }

    #[test]
    fn test_space_jump_and_back_with_fixed_error() {
        let mut tracker =
            Tracker::new("another change to do here".to_string(), Mode::with_words(5));

        tracker.type_char('a').unwrap();
        tracker.type_char(' ').unwrap();
        tracker.backspace().unwrap();
        tracker.type_char('a').unwrap();
        tracker.backspace().unwrap();

        // complete the word
        for c in "nother".chars() {
            tracker.type_char(c).unwrap();
        }
        tracker.type_char(' ').unwrap();

        // first word is corrected and shouldn't be marked as wrong
        assert_eq!(tracker.words.first().unwrap().error_count, 0);
    }

    #[test]
    fn test_backspace_after_multiple_chained_spaces() {
        let target_text = "hello there termitype hope you doing good".to_string();
        let mut tracker = Tracker::new(target_text, Mode::with_time(30));
        tracker.type_char('h').unwrap();
        assert_eq!(tracker.current_pos, 1);
        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_pos, 6); // just before "there"
        tracker.type_char('t').unwrap();
        assert_eq!(tracker.current_pos, 7);
        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_pos, 12); // just before "termitype"
        tracker.backspace().unwrap();
        assert_eq!(tracker.current_pos, 7);
        tracker.backspace().unwrap();
        assert_eq!(tracker.current_pos, 6);
        tracker.backspace().unwrap();
        assert_eq!(tracker.current_pos, 1);
    }

    #[test]
    fn test_space_jump_long_word_with_offsets() {
        let text = "supercalifragilisticexpialidocious another".to_string();
        let long_word_len = "supercalifragilisticexpialidocious".len(); // 34
        let next_word_start = long_word_len + 1; // 35

        let offsets = [1, 5, 10, 20, 30];

        for &offset in &offsets {
            let mut tracker = Tracker::new(text.clone(), Mode::with_words(2));

            for c in text.chars().take(offset) {
                tracker.type_char(c).unwrap();
            }
            assert_eq!(tracker.current_pos, offset);
            assert_eq!(tracker.current_word_idx, 0);

            tracker.type_char(' ').unwrap();

            assert_eq!(tracker.current_pos, next_word_start);
            assert_eq!(tracker.current_word_idx, 1);
            assert_eq!(tracker.current_word().unwrap().target, "another");

            assert_eq!(tracker.typed_text.len(), next_word_start);
            assert!(tracker.typed_text[offset..].chars().all(|c| c == ' '));
        }
    }

    #[test]
    fn test_words_mode_completion_with_extra_tokens_at_boundary() {
        let mut tracker = Tracker::new("hello world test".to_string(), Mode::with_words(3));
        tracker.start_typing();

        for c in "hello".chars() {
            tracker.type_char(c).unwrap();
        }
        assert_eq!(tracker.current_word_idx, 0);
        assert!(!tracker.check_completion());

        // wrong tokens, should add extra tokens
        for c in "xxxyyyzzz".chars() {
            tracker.type_char(c).unwrap();
        }

        // we still at word `0`, not done yet
        assert_eq!(tracker.current_word_idx, 0);
        assert!(!tracker.check_completion());

        // move to next word
        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_word_idx, 1);
        assert!(!tracker.check_completion());

        for c in "world".chars() {
            tracker.type_char(c).unwrap();
        }
        assert!(!tracker.check_completion()); // we still in word_idx=1 out of 2, not done yet

        tracker.type_char(' ').unwrap();

        // word_idx=2, but we haven't completed the word so we are not done
        assert!(!tracker.check_completion());
        assert_eq!(tracker.current_word_idx, 2);

        for c in "test".chars() {
            tracker.type_char(c).unwrap();
        }

        assert!(tracker.check_completion());
    }

    #[test]
    fn test_consistency_perfect() {
        let mut tracker = Tracker::new("test".to_string(), Mode::with_time(60));
        // Simulate perfect consistency: all WPM samples the same
        tracker.wpm_snapshots.snapshots = vec![60.0, 60.0, 60.0, 60.0];
        tracker.update_metrics();
        assert_eq!(tracker.consistency(), 100.0);
    }

    #[test]
    fn test_consistency_varying() {
        let mut tracker = Tracker::new("test".to_string(), Mode::with_time(60));
        // Simulate varying WPM: mean 60, std dev 10
        tracker.wpm_snapshots.snapshots = vec![50.0, 70.0];
        tracker.update_metrics();
        let expected = 100.0 - (10.0 / 60.0) * 100.0; // 83.333...
        assert!((tracker.consistency() - expected).abs() < 0.001);
    }

    #[test]
    fn test_consistency_high_variation() {
        let mut tracker = Tracker::new("test".to_string(), Mode::with_time(60));
        // High variation: mean 60, std dev 60
        tracker.wpm_snapshots.snapshots = vec![0.0, 120.0];
        tracker.update_metrics();
        // Monkeytype gets closer and closer to zero, but does not stop there
        assert!((tracker.consistency() - 8.9).abs() < 0.001);
    }

    #[test]
    fn test_consistency_no_samples() {
        let mut tracker = Tracker::new("test".to_string(), Mode::with_time(60));
        // No samples
        tracker.wpm_snapshots.snapshots = vec![];
        tracker.update_metrics();
        assert_eq!(tracker.consistency(), 0.0);
    }

    #[test]
    fn test_consistency_zero_mean() {
        let mut tracker = Tracker::new("test".to_string(), Mode::with_time(60));
        // All zero WPM
        tracker.wpm_snapshots.snapshots = vec![0.0, 0.0];
        tracker.update_metrics();
        assert_eq!(tracker.consistency(), 0.0);
    }

    #[test]
    fn test_space_jump_skipped_words_no_error_count() {
        let mut tracker = Tracker::new("hello world test".to_string(), Mode::with_words(3));
        tracker.start_typing();

        tracker.type_char('h').unwrap();
        assert_eq!(tracker.current_pos, 1);
        assert_eq!(tracker.words[0].error_count, 0);

        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_pos, 6);
        assert_eq!(tracker.current_word_idx, 1);

        // NOTE: we count the space as wrong even tho we don't render it in the ui, hence the `5`
        assert_eq!(tracker.words[0].error_count, 5);
        assert!(tracker.is_word_wrong(0));

        assert_eq!(tracker.words[1].error_count, 0);
    }

    #[test]
    fn test_backspace_extra_tokens_at_boundary_should_fix_error_count() {
        let mut tracker = Tracker::new("hello world".to_string(), Mode::with_words(2));
        tracker.start_typing();

        for c in "hello".chars() {
            tracker.type_char(c).unwrap();
        }
        assert_eq!(tracker.current_pos, 5);
        assert_eq!(tracker.words[0].error_count, 0);
        assert_eq!(tracker.total_errors, 0);

        tracker.type_char('X').unwrap();
        tracker.type_char('Y').unwrap();
        tracker.type_char('Z').unwrap();

        tracker.backspace().unwrap();
        tracker.backspace().unwrap();
        tracker.backspace().unwrap();

        assert_eq!(tracker.current_pos, 5);
        assert_eq!(tracker.words[0].error_count, 0);
        assert_eq!(tracker.total_errors, 0);

        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_word_idx, 1);

        assert!(tracker.words[0].completed);
        assert_eq!(
            tracker.words[0].error_count, 0,
            "Completed word should have 0 errors after correction"
        );
    }

    #[test]
    fn test_complete_word_with_errors_then_backspace_and_fix() {
        let mut tracker = Tracker::new("hello world".to_string(), Mode::with_words(2));
        tracker.start_typing();

        tracker.type_char('h').unwrap();
        tracker.type_char('a').unwrap(); // wrong char!
        tracker.type_char('l').unwrap();
        tracker.type_char('l').unwrap();
        tracker.type_char('o').unwrap();
        assert_eq!(tracker.words[0].error_count, 1);

        tracker.type_char(' ').unwrap();
        assert!(tracker.words[0].completed);
        assert_eq!(tracker.words[0].error_count, 1);
        assert_eq!(tracker.current_word_idx, 1);

        tracker.backspace().unwrap();
        assert!(!tracker.words[0].completed);
        assert_eq!(tracker.current_word_idx, 0);

        tracker.backspace().unwrap();
        tracker.backspace().unwrap();
        tracker.backspace().unwrap();
        tracker.backspace().unwrap();
        assert_eq!(tracker.words[0].error_count, 0);

        tracker.type_char('e').unwrap();
        tracker.type_char('l').unwrap();
        tracker.type_char('l').unwrap();
        tracker.type_char('o').unwrap();
        assert_eq!(tracker.words[0].error_count, 0);

        tracker.type_char(' ').unwrap();
        assert!(tracker.words[0].completed);
        assert_eq!(tracker.words[0].error_count, 0);
    }

    #[test]
    fn test_word_with_errors_then_space_jump_then_backspace_and_fix() {
        let mut tracker = Tracker::new("hello world test".to_string(), Mode::with_words(3));
        tracker.start_typing();

        tracker.type_char('h').unwrap();
        tracker.type_char('a').unwrap(); // wrong char
        assert_eq!(tracker.words[0].error_count, 1);

        tracker.type_char(' ').unwrap();
        assert!(tracker.words[0].completed);
        assert_eq!(tracker.words[0].error_count, 5);
        assert!(tracker.is_word_wrong(0));
        assert_eq!(tracker.current_word_idx, 1);
        assert_eq!(tracker.current_pos, 6);

        tracker.backspace().unwrap();
        assert_eq!(tracker.current_pos, 2);

        assert_eq!(tracker.current_word_idx, 0);
        assert!(!tracker.words[0].completed,);

        tracker.backspace().unwrap();
        assert_eq!(tracker.words[0].error_count, 0);

        tracker.type_char('e').unwrap();
        tracker.type_char('l').unwrap();
        tracker.type_char('l').unwrap();
        tracker.type_char('o').unwrap();
        tracker.type_char(' ').unwrap();

        assert_eq!(tracker.words[0].error_count, 0);
        assert!(tracker.words[0].completed);
    }

    #[test]
    fn test_bug_reproduction_wrong_words_completed() {
        let text = "hello world test another text to test against".to_string();
        let mut tracker = Tracker::new(text, Mode::with_words(8));
        tracker.start_typing();

        for c in "hello worlff".chars() {
            tracker.type_char(c).unwrap();
        }

        tracker.backspace().unwrap();
        tracker.backspace().unwrap();

        for c in "d test ano".chars() {
            tracker.type_char(c).unwrap();
        }

        assert!(tracker.words[0].completed);
        assert!(!tracker.is_word_wrong(0));

        assert!(tracker.words[1].completed);
        assert!(!tracker.is_word_wrong(1));

        assert!(tracker.words[2].completed);
        assert!(!tracker.is_word_wrong(2));
    }

    #[test]
    fn test_allow_backspace_if_prev_word_is_correct_but_has_extra_chars() {
        let text = "hello another test".to_string();
        let mut tracker = Tracker::new(text, Mode::with_words(3));
        tracker.start_typing();

        for c in "helloFF".chars() {
            tracker.type_char(c).unwrap();
        }

        tracker.type_char(' ').unwrap();

        // at this point we have the `extra chars` and the word is typed correctly
        assert_eq!(tracker.current_word().unwrap().target, "another");

        tracker.backspace().unwrap();
        assert_eq!(tracker.current_word().unwrap().target, "hello"); // we should be able to go back
    }

    #[test]
    fn test_space_jump_should_mark_word_as_wrong() {
        let text = "hello another test".to_string();
        let mut tracker = Tracker::new(text, Mode::with_words(3));
        tracker.start_typing();
        tracker.type_char('h').unwrap();
        tracker.type_char(' ').unwrap();

        assert!(tracker.is_word_wrong(0));
    }

    #[test]
    fn test_should_be_able_to_backspace_after_a_pause() {
        let text = "correct word".to_string();
        let mut tracker = Tracker::new(text, Mode::with_words(2));
        tracker.start_typing();

        tracker.type_char('t').unwrap();
        tracker.type_char('e').unwrap();
        tracker.type_char('s').unwrap();
        tracker.type_char('t').unwrap();
        assert_eq!(tracker.current_pos, 4);
        tracker.backspace().unwrap();
        assert_eq!(tracker.current_pos, 3);

        tracker.toggle_pause();
        tracker.toggle_pause();
        tracker.backspace().unwrap();
        assert_eq!(tracker.current_pos, 2);
    }

    // ------------------------------------------------------------------------------------------
    // Monkeytype rules, see docs/monkeytype-rules.md
    // ------------------------------------------------------------------------------------------

    fn typed(target: &str, input: &str) -> Tracker {
        let words = target.split_whitespace().count();
        let mut tracker = Tracker::new(target.to_string(), Mode::with_words(words));
        type_str(&mut tracker, input);
        tracker
    }

    /// '<' is backspace
    fn type_str(tracker: &mut Tracker, input: &str) {
        for c in input.chars() {
            let _ = match c {
                '<' => tracker.backspace(),
                c => tracker.type_char(c),
            };
        }
    }

    /// Pretends that the last keys were typed `secs` ago
    fn age(tracker: &mut Tracker, secs: f64) {
        let start = tracker.start_time.unwrap();
        tracker.start_time = start.checked_sub(Duration::from_secs_f64(secs));
    }

    #[test]
    fn test_space_after_extra_letters_goes_to_the_next_word() {
        let mut tracker = typed("one two three", "onexx");
        tracker.type_char(' ').unwrap();
        assert_eq!(tracker.current_word().unwrap().target, "two");
        assert_eq!(tracker.current_token().unwrap().target, 't');
        // skipping the rest of a word must work after that, too
        type_str(&mut tracker, "t ");
        assert_eq!(tracker.current_word().unwrap().target, "three");
        assert_eq!(tracker.current_token().unwrap().target, 't');
        assert_eq!(tracker.current_pos, "onexx two ".len());
    }

    #[test]
    fn test_words_are_not_limited_to_ascii() {
        let mut tracker = typed("ñandú está aquí", "ñ ");
        assert_eq!(tracker.current_word().unwrap().target, "está");
        assert_eq!(tracker.current_pos, 6);
        type_str(&mut tracker, "está aquí");
        assert!(tracker.check_completion());
    }

    #[test]
    fn test_input_past_the_end_is_ignored() {
        let mut tracker = typed("hello world", "hello world");
        assert!(tracker.type_char('x').is_err());
        assert!(tracker.type_char(' ').is_err());
        assert!(tracker.backspace().is_err());
        assert!(tracker.check_completion());
        assert_eq!(tracker.summary().total_errors, 0);
    }

    #[test]
    fn test_last_word_has_to_be_correct_to_finish() {
        let mut tracker = typed("hello world", "hello worlx");
        assert!(!tracker.check_completion());
        type_str(&mut tracker, "<d");
        assert!(tracker.check_completion());
    }

    #[test]
    fn test_space_finishes_the_last_word_with_its_mistakes() {
        for input in ["hello worlx ", "hello wo ", "hello worlxyy "] {
            let mut tracker = typed("hello world", input.trim_end());
            assert!(!tracker.check_completion(), "{input}");
            type_str(&mut tracker, " ");
            assert!(tracker.check_completion(), "{input}");
            assert!(tracker.is_word_wrong(1), "{input}");
        }
    }

    #[test]
    fn test_number_of_extra_letters_is_limited() {
        let extras = "x".repeat(50);
        let tracker = typed("one two", &format!("one{extras}"));
        assert_eq!(tracker.current_pos, 3 + MAX_EXTRA_LETTERS + 1);
        // there is no space after the last word that would count
        let tracker = typed("one two", &format!("one twx{extras}"));
        assert_eq!(tracker.current_pos, 7 + MAX_EXTRA_LETTERS);
    }

    #[test]
    fn test_corrections_do_not_undo_the_loss_of_accuracy() {
        let mut tracker = typed("abcd", "abx<cd");
        assert!(tracker.check_completion());
        let summary = tracker.summary();
        assert_eq!(summary.accuracy, 4.0 / 5.0);
        assert_eq!((summary.correct_chars, summary.total_errors), (4, 1));
        assert_eq!(summary.backspaces, 1);
    }

    #[test]
    fn test_accuracy_of_spaces() {
        // target, input, correct keys, incorrect keys
        for (input, correct, incorrect) in [
            ("abc ", 4, 0),
            // too early
            ("a ", 1, 1),
            // the letter was wrong, but the space was not
            ("abx ", 3, 1),
            // too late
            ("abcx ", 3, 2),
            // ignored
            ("abc  ", 4, 0),
        ] {
            let tracker = typed("abc def", input);
            let keys = (tracker.correct_keys, tracker.incorrect_keys);
            assert_eq!(keys, (correct, incorrect), "{input:?}");
        }
    }

    /// The numbers are those of `chars.spec.ts`
    #[test]
    fn test_characters_that_count() {
        for (target, input, correct_strokes, all_chars) in [
            ("hello world", "hello ", 6, 6),
            ("hello world", "hel", 3, 3),
            ("hello world", "hex", 0, 3),
            ("hello world", "xello ", 0, 6),
            ("hello world", "helloxx ", 0, 8),
            ("hello world", "hel ", 0, 4),
            ("hello world", "hello world", 11, 11),
            ("hello world", "hello worlx ", 6, 11),
            ("hello world", "xello world", 5, 11),
        ] {
            let tracker = typed(target, input);
            let chars = (tracker.correct_strokes(), tracker.typed_strokes);
            assert_eq!(chars, (correct_strokes, all_chars), "{input:?}");
        }
    }

    #[test]
    fn test_counters_match_the_text_after_any_input() {
        use rand::{Rng, SeedableRng, rngs::StdRng};
        let mut rng = StdRng::seed_from_u64(1);
        for _ in 0..500 {
            let mut tracker = typed("the quick brown fox jumps over it", "");
            for _ in 0..rng.random_range(1..80) {
                let _ = match rng.random_range(0..10) {
                    0..=5 => match tracker.current_token() {
                        Some(token) => tracker.type_char(token.target),
                        None => Ok(()),
                    },
                    6 => tracker.type_char('x'),
                    7 => tracker.type_char(' '),
                    8 => tracker.backspace(),
                    _ => tracker.backspace_word(),
                };
            }
            if tracker.should_complete() {
                continue;
            }

            let typed = &tracker.tokens[..tracker.current_pos];
            assert!(typed.iter().all(|token| token.typed.is_some()));
            assert!(
                tracker.tokens[tracker.current_pos..]
                    .iter()
                    .all(|token| token.typed.is_none() && !token.is_wrong && !token.is_skipped)
            );
            assert_eq!(tracker.typed_text.chars().count(), tracker.current_pos);
            let errors = typed.iter().filter(|token| token.is_wrong).count();
            assert_eq!(tracker.total_errors, errors);

            // all words of the text with what was typed for them
            let mut correct = 0;
            let mut all = 0;
            for word in typed.split_inclusive(|token| token.target == ' ') {
                let is_committed = word.last().is_some_and(|token| token.target == ' ');
                if word.iter().all(|token| !token.is_wrong) {
                    correct += word.len();
                }
                let letters = word
                    .iter()
                    .filter(|token| token.target != ' ' && !token.is_skipped);
                all += letters.count() + usize::from(is_committed);
            }
            assert_eq!(tracker.correct_strokes(), correct);
            assert_eq!(tracker.typed_strokes, all);
        }
    }

    #[test]
    fn test_backspace_word() {
        let mut tracker = typed("hello world test", "hello wox");
        tracker.backspace_word().unwrap();
        assert_eq!(tracker.current_pos, 6);
        // the word before is correct and stays
        tracker.backspace_word().unwrap();
        assert_eq!(tracker.current_pos, 6);

        for input in ["hellx ", "hel ", "helloxx "] {
            let mut tracker = typed("hello world test", input);
            tracker.backspace_word().unwrap();
            assert_eq!(tracker.current_pos, 0, "{input:?}");
            assert_eq!(tracker.total_errors, 0, "{input:?}");
            assert_eq!(tracker.tokens.len(), "hello world test".len(), "{input:?}");
        }
    }

    #[test]
    fn test_word_with_only_extra_letters_is_wrong() {
        let tracker = typed("hello world", "hellox ");
        assert!(tracker.is_word_wrong(0));
    }

    #[test]
    fn test_characters_that_look_the_same() {
        let mut tracker = typed("it’s “fine” – ok", "it's \"fine\" - ok");
        assert!(tracker.check_completion());
        assert_eq!(tracker.summary().accuracy, 1.0);
        // the space of an input method for chinese or japanese
        let tracker = typed("one two", "one\u{3000}");
        assert_eq!(tracker.current_word_idx, 1);
    }

    #[test]
    fn test_symbols_can_be_typed_with_input_methods() {
        // what those of macOS type with the keys of the symbols
        let symbols = r"@#$%&*+={}[]|\/<>`~";
        for typed_text in [
            "@#¥%&*+=「」【】｜、/《》·～",
            "＠＃＄％＆＊＋＝『』「」｜￥・＜＞｀〜",
            // `<` is backspace here, so this one is as wide as in Japanese
            r"@#$%&*+={}[]|\/＜>₩~",
        ] {
            let mut tracker = typed(symbols, typed_text);
            assert!(tracker.check_completion(), "{typed_text}");
            assert_eq!(tracker.summary().accuracy, 1.0, "{typed_text}");
        }
        // but not the other way around
        assert_eq!(typed("【", "[").total_errors, 1);
    }

    #[test]
    fn test_text_with_any_whitespace_can_be_typed() {
        let mut tracker = typed("  two   words\n and\ttabs ", "two words and tabs");
        assert!(tracker.check_completion());
        assert_eq!(tracker.text, "two words and tabs");
    }

    #[test]
    fn test_speed_at_every_second() {
        let mut tracker = Tracker::new("aaaa bbbb cccc".to_string(), Mode::with_time(4));
        type_str(&mut tracker, "aaaa ");
        age(&mut tracker, 2.0);
        // this has to notice that two seconds went by before it counts the next key
        type_str(&mut tracker, "bbbb ");
        age(&mut tracker, 5.0);
        assert!(tracker.check_completion());

        // 5 characters in one second are 60 wpm
        assert_eq!(tracker.wpm_history.snapshots, [60.0, 30.0, 40.0, 30.0]);
        assert_eq!(tracker.wpm_snapshots.snapshots, [60.0, 0.0, 60.0, 0.0]);
        // nobody looked for too long, but a test of 4 seconds takes 4 seconds
        let summary = tracker.summary();
        assert_eq!(summary.elapsed_time, Duration::from_secs(4));
        assert_eq!(summary.wpm, 30.0);
    }

    #[test]
    fn test_time_is_up_for_the_next_key() {
        let mut tracker = Tracker::new("aaaa bbbb".to_string(), Mode::with_time(1));
        type_str(&mut tracker, "aa");
        age(&mut tracker, 1.0);
        assert!(tracker.type_char('a').is_err());
        assert_eq!(tracker.current_pos, 2);
    }

    #[test]
    fn test_last_part_of_a_second_counts_from_the_middle() {
        for (secs, snapshots) in [(1.4, 1), (1.6, 2)] {
            let mut tracker = typed("aaaa bbbb", "aaaa bbb");
            age(&mut tracker, secs);
            type_str(&mut tracker, "b");
            assert!(tracker.check_completion());
            assert_eq!(tracker.wpm_history.len(), snapshots, "{secs} seconds");
        }
    }

    #[test]
    fn test_afk() {
        let mut tracker = Tracker::new("aaaa bbbb".to_string(), Mode::with_time(10));
        type_str(&mut tracker, "aaaa");
        age(&mut tracker, 4.5);
        type_str(&mut tracker, " ");
        age(&mut tracker, 5.0);
        assert!(!tracker.is_afk());
        age(&mut tracker, 1.0);
        assert!(tracker.check_completion());
        assert!(tracker.is_afk());
    }

    /// It must not matter which part of a second the last key falls into
    #[test]
    fn test_last_key_after_a_break_is_not_afk() {
        for secs in [6.0, 6.2, 6.49, 6.51, 6.9] {
            for (input, last) in [("aaaa bbb", "b"), ("aaaa bbbx", " "), ("aaaa bbb", "x ")] {
                let mut tracker = typed("aaaa bbbb", input);
                age(&mut tracker, secs);
                type_str(&mut tracker, last);
                assert!(tracker.check_completion());
                assert!(
                    !tracker.is_afk(),
                    "{input:?}, {last:?} after {secs} seconds"
                );
            }
        }
    }

    #[test]
    fn test_next_second() {
        let mut tracker = typed("hello world", "");
        assert_eq!(tracker.time_to_next_second(), None);
        type_str(&mut tracker, "h");
        age(&mut tracker, 2.75);
        let wait = tracker.time_to_next_second().unwrap();
        assert!(wait <= Duration::from_millis(250) && wait > Duration::from_millis(150));
        tracker.toggle_pause();
        assert_eq!(tracker.time_to_next_second(), None);
    }

    #[test]
    fn test_extending_the_text() {
        let mut tracker = Tracker::new("one two".to_string(), Mode::with_time(30));
        type_str(&mut tracker, "one t");
        tracker.extend("three four");
        assert_eq!(tracker.text, "one two three four");
        type_str(&mut tracker, "wo three four");
        assert!(tracker.check_completion());
        assert_eq!(tracker.summary().total_errors, 0);
    }

    #[test]
    fn test_char_counts() {
        let counts = |target, input| typed(target, input).summary().chars;
        let expected = |correct, incorrect, extra, missed| CharCounts {
            correct,
            incorrect,
            extra,
            missed,
        };
        assert_eq!(counts("one two", "one two"), expected(7, 0, 0, 0));
        assert_eq!(counts("one two", "oxe two"), expected(3, 2, 0, 0));
        assert_eq!(counts("one two", "onexx two"), expected(3, 1, 2, 0));
        assert_eq!(counts("one two", "o two"), expected(3, 1, 0, 2));
        // there is no space in the text after the last word
        assert_eq!(counts("one two", "one twx "), expected(4, 1, 1, 0));
        assert_eq!(counts("one two", "one twxoo "), expected(4, 1, 3, 0));
        assert_eq!(counts("one two", "one t "), expected(4, 1, 0, 1));
        // these are the numbers of monkeytype.com
        assert_eq!(
            counts(
                "only call like open nation seem because now early develop",
                "only calx like openn nation seem because now early develop",
            ),
            expected(47, 3, 1, 0)
        );
        // what was corrected does not count
        assert_eq!(counts("one two", "ox<ne two"), expected(7, 0, 0, 0));
    }

    #[test]
    fn test_position_does_not_count_extra_letters() {
        let mut tracker = Tracker::new("ab cd ef".to_string(), Mode::with_words(3));
        tracker.start_typing();
        for chr in "abxx c".chars() {
            tracker.type_char(chr).unwrap();
        }
        assert_eq!((tracker.current_pos, tracker.position()), (6, 4));
        assert_eq!(tracker.length(), 8);
        let targets: String = (0..8)
            .map(|position| tracker.tokens[tracker.token_at(position)].target)
            .collect();
        assert_eq!(targets, "ab cd ef");
        assert_eq!(tracker.token_at(8), tracker.tokens.len());

        let steps = tracker.replay.end_position();
        assert_eq!(steps, 4);
        tracker.backspace_word().unwrap();
        assert_eq!(tracker.replay.end_position(), 3);
    }

    #[test]
    fn test_places_in_the_text_after_any_input() {
        use rand::{Rng, SeedableRng, rngs::StdRng};
        let mut rng = StdRng::seed_from_u64(1);
        for round in 0..200 {
            let mut tracker = Tracker::new("a quick fox é to".to_string(), Mode::with_time(300));
            tracker.start_typing();
            // some hardly make mistakes, others mostly do
            let mistakes = [2, 10, 40][round % 3];
            for _ in 0..rng.random_range(1..400) {
                if tracker.words.len() - tracker.current_word_idx < 3 {
                    tracker.extend("jumps over a dog");
                }
                let _ = match rng.random_range(0..100) {
                    dice if dice >= mistakes => {
                        let target = tracker.current_token().unwrap().target;
                        tracker.type_char(target)
                    }
                    _ => match rng.random_range(0..8) {
                        0 => tracker.type_char(' '),
                        1 | 2 => tracker.backspace(),
                        3 => tracker.backspace_word(),
                        // at the end of a word these are extra letters
                        _ => (0..rng.random_range(1..4)).try_for_each(|_| tracker.type_char('x')),
                    },
                };

                let letters = (0..tracker.tokens.len())
                    .filter(|token| !tracker.tokens[*token].is_extra_token());
                let past_the_end = [tracker.tokens.len(); 2];
                for (position, token) in letters.chain(past_the_end).enumerate() {
                    assert_eq!(tracker.token_at(position), token, "{}", tracker.typed_text);
                }
            }
        }
    }

    /// Plays a recording and returns what is in the text at the end: what is wrong in which place, and
    /// how many extra letters there are
    fn play(recording: &Recording) -> (BTreeMap<usize, char>, usize) {
        use crate::{mistakes::Kind, replay::Cursor};
        let mut cursor = Cursor::default();
        let mut steps = std::iter::from_fn(|| recording.replay.next_step(&mut cursor)).peekable();
        let mut mistakes = recording.mistakes.iter().peekable();
        let mut position = 0;
        let mut wrong = BTreeMap::new();
        let mut extras: BTreeMap<usize, usize> = BTreeMap::new();
        while let Some(at) = first_of([
            steps.peek().map(|step| step.at),
            mistakes.peek().map(|mistake| mistake.at),
        ]) {
            let step = steps.next_if(|step| step.at == at);
            let is_jump = step.is_some_and(|step| step.position != position + 1);
            while let Some(mistake) = mistakes.next_if(|mistake| mistake.at == at) {
                match mistake.kind {
                    Kind::DeletedExtra => {
                        let count = extras.iter_mut().rev().find(|(_, count)| **count > 0);
                        *count.unwrap().1 -= 1;
                    }
                    _ if step.is_none() => *extras.entry(mistake.position).or_default() += 1,
                    _ if is_jump => {}
                    Kind::Typed(chr) => drop(wrong.insert(mistake.position, chr)),
                    Kind::Hidden => drop(wrong.insert(mistake.position, '?')),
                }
            }
            if let Some(step) = step {
                position = step.position;
                wrong.retain(|wrong, _| *wrong < position);
            }
        }
        assert_eq!(position, recording.replay.end_position());
        (wrong, extras.values().sum())
    }

    /// Nothing else is needed to know how a test looked at the end
    #[test]
    fn test_a_recording_is_complete() {
        use rand::{Rng, SeedableRng, rngs::StdRng};
        let mut rng = StdRng::seed_from_u64(2);
        for round in 0..200 {
            let mut tracker = Tracker::new("a quick fox é to".to_string(), Mode::with_time(300));
            tracker.start_typing();
            let mistakes = [2, 10, 40][round % 3];
            for _ in 0..rng.random_range(1..400) {
                if tracker.words.len() - tracker.current_word_idx < 3 {
                    tracker.extend("jumps over a dog");
                }
                age(&mut tracker, 0.01);
                let _ = match rng.random_range(0..100) {
                    dice if dice >= mistakes => {
                        let target = tracker.current_token().unwrap().target;
                        tracker.type_char(target)
                    }
                    _ => match rng.random_range(0..8) {
                        0 => tracker.type_char(' '),
                        1 | 2 => tracker.backspace(),
                        3 => tracker.backspace_word(),
                        _ => tracker.type_char(rng.random_range('w'..='z')),
                    },
                };
            }
            let recording = tracker.recording(false);
            let (wrong, extras) = play(&recording);
            assert_eq!(extras, tracker.extras);
            let letters = tracker
                .tokens
                .iter()
                .filter(|token| !token.is_extra_token());
            let expected: BTreeMap<usize, char> = letters
                .enumerate()
                .filter(|(_, token)| token.is_wrong && !token.is_skipped)
                .map(|(position, token)| (position, token.typed.unwrap()))
                .collect();
            assert!(wrong.keys().eq(expected.keys()), "{}", tracker.typed_text);
            for (position, chr) in wrong {
                assert!(chr == '?' || chr == expected[&position]);
            }
            let text = recording.text.unwrap();
            assert!(tracker.text.starts_with(&text));
            assert!(text.chars().count() >= recording.replay.furthest_position());

            let private = tracker.recording(true);
            assert_eq!(private.text, None);
            assert!(play(&private).0.values().all(|chr| *chr == '?'));
        }
    }

    #[test]
    fn test_a_recording_has_nothing_but_mistakes() {
        use crate::mistakes::{Kind, Mistake};
        let record = |text: &str, typed: &str| -> Vec<(usize, Kind)> {
            let mut tracker = Tracker::new(text.to_string(), Mode::with_words(9));
            type_str(&mut tracker, typed);
            let recording = tracker.recording(false);
            let what = |mistake: &Mistake| (mistake.position, mistake.kind);
            recording.mistakes.iter().map(what).collect()
        };
        assert_eq!(record("one two", "one two"), []);
        assert_eq!(record("don’t", "don't"), []);
        assert_eq!(record("one two", "onx two"), [(2, Kind::Typed('x'))]);
        assert_eq!(
            record("one two", "onex< t "),
            [
                (3, Kind::Typed('x')),
                (3, Kind::DeletedExtra),
                (5, Kind::Typed(' ')),
            ]
        );
        // somebody meant another window
        assert_eq!(
            record("one two", "hunter2"),
            [0, 1, 2, 3, 3, 3, 3].map(|position| (position, Kind::Hidden))
        );
    }

    #[test]
    fn test_only_the_text_that_was_reached_is_recorded() {
        let mut tracker = Tracker::new("ñandú two three".to_string(), Mode::with_time(30));
        type_str(&mut tracker, "ñandú tw");
        assert_eq!(tracker.recording(false).text.unwrap(), "ñandú two");
        // going back does not undo it
        type_str(&mut tracker, "x <<<<<<");
        assert_eq!(tracker.recording(false).text.unwrap(), "ñandú two three");
    }

    #[test]
    fn test_errors_of_each_second() {
        let mut tracker = Tracker::new("aaaaaaaa".to_string(), Mode::with_words(1));
        type_str(&mut tracker, "axx<<");
        age(&mut tracker, 1.0);
        tracker.try_metrics_update();
        type_str(&mut tracker, "aa");
        age(&mut tracker, 1.0);
        tracker.try_metrics_update();
        assert_eq!(tracker.error_history, [2, 0]);
        // a rest that is too short for a second of its own must not lose its errors
        type_str(&mut tracker, "x<aaaaa");
        assert!(tracker.check_completion());
        assert_eq!(tracker.summary().error_snapshots, [2, 1]);
    }

    #[test]
    fn test_korean_is_measured_in_keys() {
        let mut tracker = Tracker::new("한국 값".to_string(), Mode::with_words(2));
        for (chr, correct, typed) in [
            ('한', 3, 3),
            ('굴', 0, 6),
            ('국', 6, 6),
            (' ', 7, 7),
            ('값', 11, 11),
        ] {
            if chr == '국' {
                tracker.backspace().unwrap();
            }
            tracker.type_char(chr).unwrap();
            let strokes = (tracker.correct_strokes(), tracker.typed_strokes);
            assert_eq!(strokes, (correct, typed), "{chr}");
        }
        assert!(tracker.check_completion());
        assert_eq!(tracker.summary().chars.correct, 4);
    }

    #[test]
    fn each_visible_letter_counts_once_across_input_methods() {
        let target = "cafe\u{301} \u{200b}test café ệ が 한";
        let visible = "café test café ệ が 한";
        for input in [
            visible.to_owned(),
            visible.nfd().collect(),
            "café test café e\u{302}\u{323} が 한".to_owned(),
            "cafe\u{301} test café ẹ\u{302} か\u{3099} 하\u{11ab}".to_owned(),
        ] {
            let mut tracker = typed(target, &input);
            assert_eq!(tracker.text, visible);
            assert_eq!(tracker.typed_text, visible);
            assert!(tracker.check_completion());
            assert_eq!(tracker.summary().accuracy, 1.0);
            assert_eq!(tracker.correct_keys, visible.chars().count());
            assert_eq!(tracker.mistakes.iter().count(), 0);
            assert_eq!(tracker.replay.furthest_position(), tracker.length());
        }
    }

    #[test]
    fn missing_or_wrong_accents_are_real_mistakes() {
        for input in ["e a", "e\u{300} a", "e<é a"] {
            let mut tracker = typed("é a", input);
            assert!(tracker.check_completion(), "{input}");
            assert_eq!(tracker.incorrect_keys, 1, "{input}");
            assert_eq!(tracker.mistakes.iter().count(), 1);
        }
        let mut timed = Tracker::new("é".into(), Mode::Time(1));
        timed.type_char('e').unwrap();
        age(&mut timed, 2.0);
        assert!(timed.check_completion());
        assert_eq!(timed.incorrect_keys, 1);
    }

    #[test]
    fn an_unfinished_accent_counts_when_the_key_was_pressed() {
        let mut tracker = Tracker::new("école".into(), Mode::Time(15));
        tracker.type_char('e').unwrap();
        age(&mut tracker, 15.1);
        assert!(tracker.try_metrics_update());
        assert!(tracker.check_completion());
        assert!(tracker.is_afk());
        assert_eq!(tracker.error_history[0], 1);
        assert_eq!(tracker.incorrect_keys, 1);
        let first = tracker.replay.next_step(&mut Default::default()).unwrap();
        assert!(first.at < Duration::from_secs(1));
    }

    #[test]
    fn timer_ticks_do_not_split_an_accent() {
        let mut tracker = Tracker::new("aé".into(), Mode::Words(1));
        tracker.type_char('a').unwrap();
        age(&mut tracker, 0.98);
        tracker.type_char('e').unwrap();
        age(&mut tracker, 0.03);
        tracker.try_metrics_update();
        tracker.type_char('\u{301}').unwrap();
        assert!(tracker.check_completion());
        assert_eq!(tracker.incorrect_keys, 0);
        assert_eq!(tracker.typed_text, "aé");
    }

    #[test]
    fn invisible_input_does_not_start_a_test_or_take_a_position() {
        let mut tracker = Tracker::new(
            "\u{200b}a\u{fe0f} \u{301} \u{feff}b\u{200d}".into(),
            Mode::Words(2),
        );
        assert_eq!(tracker.text, "a b");
        type_str(&mut tracker, "\u{200d}\u{301}");
        assert!(tracker.is_idle());
        type_str(&mut tracker, "a\u{fe0f} \u{200b}b");
        assert!(tracker.check_completion());
        assert_eq!(tracker.typed_text, "a b");
        assert_eq!(tracker.summary().accuracy, 1.0);
        assert_eq!(tracker.correct_keys, 3);
    }

    #[test]
    fn test_input_methods_type_wide_marks() {
        let mut tracker = Tracker::new("我们， - 好。".to_string(), Mode::with_words(3));
        for chr in "我们,\u{3000}ー\u{3000}好．".chars() {
            tracker.type_char(chr).unwrap();
        }
        assert!(tracker.check_completion());
        assert_eq!(tracker.summary().total_errors, 0);
    }
}
