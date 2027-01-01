//! The text to type, which scrolls by as it is typed, below a line with the progress.
//!
//! Only the visible lines are ever looked at. Where lines break is remembered from one key press to
//! the next, because it only changes if letters are added to a word that do not belong there.

use super::{mode_bar, race_track};
use crate::{
    app::App,
    badges::Badge,
    common::color::mix,
    config::Mode,
    constants::DEFAULT_LINE_COUNT,
    race::ordinal,
    theme::Theme,
    tracker::{Token, Tracker},
    tui::{
        layout::{AppLayout, HEADER_HEIGHT},
        screen::{Canvas, Frame, Ink},
    },
};
use ratatui::{
    layout::{Position, Rect},
    style::Color,
};
use std::{io::Write, ops::Range};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const EVERYTHING: Range<usize> = 0..usize::MAX;

/// Remembers where the lines of the text start
#[derive(Debug, Default)]
pub struct TypingView {
    width: u16,
    /// First token of each line that was needed so far
    line_starts: Vec<usize>,
    /// The end of the text was reached, there are no more lines to find
    is_complete: bool,
    /// What is on the screen, if it is still there
    shown: Option<Shown>,
    /// Cells that are marked because somebody else in the race is there
    ghosts: [Option<Position>; race_track::MAX_RACERS],
}

#[derive(Debug, Clone, Copy)]
struct Shown {
    first_line: usize,
    top: u16,
    bottom: u16,
    progress: Option<Progress>,
    header_end: u16,
}

/// All that the line above the text depends on while somebody is typing
#[derive(Debug, Clone, Copy, PartialEq)]
struct Progress {
    /// Seconds that are left, or words that are done
    count: usize,
    wpm: f64,
    standing: Option<(i64, usize)>,
    clipped: bool,
    trial: Option<LiveTrial>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum LiveTrial {
    Split(usize, i64),
    Elapsed(u64),
}

impl Progress {
    /// None if the line is about something else
    fn of(app: &App, lanes: u16) -> Option<Self> {
        let tracker = &app.tracker;
        tracker.in_progress().then(|| Self {
            count: match tracker.mode {
                Mode::Time(secs) => secs.saturating_sub(tracker.elapsed_time().as_secs() as usize),
                Mode::Words(_) | Mode::Quote(_) => tracker.completed_words(),
            },
            wpm: tracker.wpm(),
            trial: match app.active_badge() {
                Some(Badge::Pulse) => {
                    let (number, gain) = tracker.current_split();
                    Some(LiveTrial::Split(number, gain))
                }
                Some(Badge::Prompt) => Some(LiveTrial::Elapsed(tracker.elapsed_time().as_secs())),
                _ => None,
            },
            standing: app.race.as_ref().map(|race| race.summary),
            clipped: app
                .race
                .as_ref()
                .is_some_and(|race| usize::from(lanes) <= race.racers.len()),
        })
    }
}

/// The part of the text that is visible
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Viewport {
    first_line: usize,
    line_count: usize,
    cursor_line: usize,
}

impl TypingView {
    /// Lays out the text up to and including the lines that have to be visible.
    ///
    /// The line of the cursor is the last but one, unless there is nothing to scroll.
    fn update(
        &mut self,
        tracker: &Tracker,
        edit: Option<usize>,
        width: u16,
        max_lines: usize,
    ) -> Viewport {
        if self.width != width || self.line_starts.is_empty() || edit == Some(0) {
            self.width = width;
            self.line_starts.clear();
            self.line_starts.push(0);
            self.is_complete = false;
        } else if let Some(edit) = edit {
            // a word that got shorter may fit on the line before it again
            let line = self.line_of(edit);
            self.line_starts.truncate(line.max(1));
            self.is_complete = false;
        }

        let max_lines = max_lines.max(1);
        while !self.is_complete
            && self.line_starts[self.line_starts.len() - 1] <= tracker.current_pos
        {
            self.find_next_line(&tracker.tokens);
        }
        let cursor_line = self.line_of(tracker.current_pos);
        let first_line = cursor_line.saturating_sub(max_lines.saturating_sub(2));
        // one more than there is to see, because a line ends where the next one starts
        while !self.is_complete && self.line_starts.len() <= first_line + max_lines {
            self.find_next_line(&tracker.tokens);
        }
        // If the entire test fits, entering its last line should not scroll it.
        let first_line = if self.is_complete && self.line_starts.len() <= max_lines {
            0
        } else {
            first_line
        };
        let line_count = self.line_starts.len().min(max_lines);
        Viewport {
            first_line,
            line_count,
            cursor_line,
        }
    }

    fn line_of(&self, token: usize) -> usize {
        self.line_starts
            .partition_point(|start| *start <= token)
            .saturating_sub(1)
    }

    /// The tokens of a line
    fn line<'a>(&self, tokens: &'a [Token], line: usize) -> (usize, &'a [Token]) {
        let Some(&start) = self.line_starts.get(line) else {
            return (tokens.len(), &[]);
        };
        let end = match self.line_starts.get(line + 1) {
            Some(&end) => end,
            None if self.is_complete => tokens.len(),
            None => find_line_end(tokens, start, self.width),
        };
        (start, &tokens[start..end])
    }

    fn find_next_line(&mut self, tokens: &[Token]) {
        let start = self.line_starts[self.line_starts.len() - 1];
        let end = find_line_end(tokens, start, self.width);
        if end < tokens.len() {
            self.line_starts.push(end);
        } else {
            self.is_complete = true;
        }
    }

    /// Whether one more letter at the end of the current word pushes the word to the next line.
    ///
    /// Monkeytype does not accept such a letter, so that the text stays where it is while typing.
    pub fn would_extra_letter_wrap(&self, tracker: &Tracker, letter: char) -> bool {
        if self.width == 0 || self.line_starts.is_empty() {
            return false;
        }
        let line_start = self.line_starts[self.line_of(tracker.current_word_start())];
        let word_end = (tracker.current_pos + 1).min(tracker.tokens.len());
        let width: usize = tracker
            .tokens
            .get(line_start..word_end)
            .unwrap_or_default()
            .iter()
            .map(|token| char_width(token.target))
            .sum();
        width + char_width(letter) > usize::from(self.width)
    }
}

/// A large line setting is a maximum. Keep the usual three-line composition
/// for short tests, unless the user explicitly asked for fewer. Measure the
/// original text so extra letters and scrolling can never move the block.
pub fn visible_lines(tracker: &Tracker, requested: u8, width: u16) -> u8 {
    if requested <= DEFAULT_LINE_COUNT || tracker.mode.is_time_mode() {
        return requested;
    }
    let mut chars = tracker.text.chars();
    let mut lines = 0;
    while lines < requested && !chars.as_str().is_empty() {
        let len = line_length(chars.clone(), width);
        chars.nth(len - 1);
        lines += 1;
    }
    lines.max(DEFAULT_LINE_COUNT)
}

fn find_line_end(tokens: &[Token], start: usize, max_width: u16) -> usize {
    start + line_length(tokens[start..].iter().map(|t| t.target), max_width)
}

/// Keep a word with its following space. Split a word only when it
/// does not fit on a line by itself.
fn line_length(chars: impl Iterator<Item = char>, max_width: u16) -> usize {
    let mut width = 0;
    let mut after_last_space = None;
    let mut len = 0;
    for chr in chars {
        width += char_width(chr);
        if width > usize::from(max_width) {
            return after_last_space.unwrap_or(len).max(1);
        }
        len += 1;
        if chr == ' ' {
            after_last_space = Some(len);
        }
    }
    len
}

fn char_width(chr: char) -> usize {
    if chr.is_ascii() {
        1
    } else {
        chr.width().unwrap_or(0)
    }
}

/// Renders all of the typing area and returns the position of the cursor
pub fn render(
    frame: &mut Frame,
    app: &mut App,
    theme: &Theme,
    layout: AppLayout,
) -> Option<Position> {
    app.typing_view.shown = None;
    app.typing_view.ghosts = Default::default();
    render_changes(frame, app, theme, layout)
}

/// Renders what is different from the last time and returns the position of the cursor.
///
/// Nothing else is even looked at. Between two key presses there is enough time for all of it to
/// drop out of the CPU caches, and then reading memory is what takes most of the time.
pub fn render_changes(
    canvas: &mut impl Canvas,
    app: &mut App,
    theme: &Theme,
    layout: AppLayout,
) -> Option<Position> {
    let area = layout.text;
    // A short terminal may fit fewer lines than the configured count. Scroll as soon
    // as the caret reaches the last visible line.
    let max_lines = usize::from(area.height.saturating_sub(HEADER_HEIGHT));
    let changes = app.tracker.take_changes();
    let viewport = app
        .typing_view
        .update(&app.tracker, changes.layout_from, area.width, max_lines);
    let top = area.y;
    let bottom = area.bottom();

    let mut shown = app.typing_view.shown.take();
    let is_in_place = changes.layout_from.is_none()
        && shown.is_some_and(|shown| shown.first_line == viewport.first_line && shown.top == top);
    if !is_in_place {
        // what is marked is about to be somewhere else
        for position in std::mem::take(&mut app.typing_view.ghosts)
            .into_iter()
            .flatten()
        {
            canvas.tint(position.x, position.y, theme.bg());
        }
    }
    if let Some(previous) = shown
        && (previous.top, previous.bottom) != (top, bottom)
    {
        // there is one more line or one less, so everything moved
        for y in previous.top..previous.bottom {
            clear(canvas, area.x..area.right(), y);
        }
        shown = None;
    }
    let progress = Progress::of(app, layout.track.height);
    let header_end = match shown {
        Some(shown) if progress.is_some() && shown.progress == progress => shown.header_end,
        _ => {
            let shown_until = shown.map_or(area.x, |shown| shown.header_end);
            render_header(canvas, app, theme, layout, progress, shown_until)
        }
    };

    // lines can stay as they are if they do not move
    let tokens = match shown {
        Some(shown) if shown.first_line == viewport.first_line && changes.layout_from.is_none() => {
            changes.tokens
        }
        _ => EVERYTHING,
    };

    let mut cursor = None;
    for (row, y) in (top + HEADER_HEIGHT..bottom).enumerate() {
        if row >= viewport.line_count {
            // there may have been a line before a word got shorter
            if tokens == EVERYTHING {
                clear(canvas, area.x..area.right(), y);
            }
            continue;
        }
        let line = viewport.first_line + row;
        let line_area = Rect { y, ..area };
        render_line(canvas, app, theme, line, line_area, &tokens);
        if line == viewport.cursor_line {
            cursor = Some(Position::new(cursor_column(app, line, area), y));
        }
    }
    app.typing_view.shown = Some(Shown {
        first_line: viewport.first_line,
        top,
        bottom,
        progress,
        header_end,
    });
    if app.race.is_some() && app.tracker.in_progress() {
        let first_row = Rect {
            y: top + HEADER_HEIGHT,
            ..area
        };
        render_ghosts(canvas, app, theme, viewport, first_row, area.bottom());
    }
    cursor
}

/// The letter that has to be typed next. None if more than that letter and the cursor would change
pub fn next_letter(app: &App) -> Option<char> {
    let tracker = &app.tracker;
    let view = &app.typing_view;
    let next = tracker.current_pos + 1;
    let letter = tracker.tokens.get(tracker.current_pos)?.target;
    let is_allowed = letter != ' ' || tracker.is_at_word_end();
    let stays_on_line =
        next < tracker.tokens.len() && view.line_of(next) == view.line_of(tracker.current_pos);
    (is_allowed && stays_on_line && char_width(letter) == 1 && !tracker.should_complete())
        .then_some(letter)
}

/// Marks where the others are in the text. Their cursor is nothing but a different background, as
/// they must not get in the way of reading.
fn render_ghosts(
    canvas: &mut impl Canvas,
    app: &mut App,
    theme: &Theme,
    viewport: Viewport,
    first_row: Rect,
    end: u16,
) {
    let Some(race) = &app.race else {
        return;
    };
    let mut ghosts = [None; race_track::MAX_RACERS];
    for (ghost, racer) in ghosts.iter_mut().zip(&race.racers) {
        let token = app.tracker.token_at(racer.position);
        let line = app.typing_view.line_of(token);
        let Some(row) = line.checked_sub(viewport.first_line) else {
            continue;
        };
        let y = first_row.y + row as u16;
        if row >= viewport.line_count || y >= end || token >= app.tracker.tokens.len() {
            continue;
        }
        let x = column_of(app, token, line, first_row);
        // it is too far ahead to be visible if this is not even part of the last line
        if x < first_row.right() {
            *ghost = Some(Position::new(x, y));
        }
    }

    let previous = std::mem::replace(&mut app.typing_view.ghosts, ghosts);
    for position in previous.into_iter().flatten() {
        if !ghosts.contains(&Some(position)) {
            canvas.tint(position.x, position.y, theme.bg());
        }
    }
    if previous == ghosts {
        return;
    }
    let colors = race_track::colors(theme);
    for ((ghost, racer), color) in ghosts.into_iter().zip(&race.racers).zip(colors) {
        if let Some(position) = ghost {
            let color = if racer.is_ghost && !race.has_track {
                theme.fg()
            } else {
                color
            };
            canvas.tint(position.x, position.y, mix(theme.bg(), color, 0.3));
        }
    }
}

/// Renders those of the `wanted` tokens that are on the line
fn render_line(
    canvas: &mut impl Canvas,
    app: &App,
    theme: &Theme,
    line: usize,
    area: Rect,
    wanted: &Range<usize>,
) {
    let tracker = &app.tracker;
    let (start, tokens) = app.typing_view.line(&tracker.tokens, line);
    if wanted.end <= start || start + tokens.len() <= wanted.start && !tokens.is_empty() {
        return;
    }
    let mut word = tracker.word_at(start);
    let mut is_word_wrong = tracker.is_word_wrong(word);

    // the same as in monkeytype: what is typed lights up, and only mistakes have a color
    let pending = Ink::new(theme.sub());
    let mut x = area.x;
    for (idx, token) in (start..wanted.end).zip(tokens) {
        if token.target == ' ' {
            word += 1;
            is_word_wrong = tracker.is_word_wrong(word);
        }
        let width = char_width(token.target) as u16;
        if idx >= wanted.start && width > 0 {
            let mut ink = if token.is_skipped || idx >= tracker.current_pos {
                pending
            } else if token.is_extra_token() {
                Ink::new(theme.extra())
            } else if token.is_wrong {
                Ink::new(theme.error())
            } else {
                Ink::new(theme.fg())
            };
            if is_word_wrong && token.target != ' ' {
                ink = ink.underlined(theme.error());
            }
            canvas.put(x, area.y, token.target, ink);
        }
        x += width;
    }
    if *wanted == EVERYTHING {
        clear(canvas, x..area.right(), area.y);
    }
}

fn cursor_column(app: &App, line: usize, area: Rect) -> u16 {
    column_of(app, app.tracker.current_pos, line, area)
}

fn column_of(app: &App, token: usize, line: usize, area: Rect) -> u16 {
    let (start, tokens) = app.typing_view.line(&app.tracker.tokens, line);
    let before_cursor = token.saturating_sub(start);
    let width: usize = tokens
        .iter()
        .take(before_cursor)
        .map(|token| char_width(token.target))
        .sum();
    area.x + width as u16
}

fn clear(canvas: &mut impl Canvas, columns: Range<u16>, y: u16) {
    for x in columns {
        canvas.put(x, y, ' ', Ink::new(Color::Reset));
    }
}

/// Renders the line above the text and returns the column where it ends
fn render_header(
    canvas: &mut impl Canvas,
    app: &App,
    theme: &Theme,
    layout: AppLayout,
    progress: Option<Progress>,
    shown_until: u16,
) -> u16 {
    let area = layout.text;
    if area.is_empty() {
        return shown_until;
    }
    let end = match progress {
        Some(progress) => render_progress(canvas, app, theme, area, progress),
        // On the shortest screens the arrows still change the test. Keep
        // their selection visible beside the language or quote source.
        None if layout.mode_bar.is_none() => {
            let mode = mode_bar::selected_mode(app);
            let label = mode.kind().describe(mode.value());
            let x = area.right() - label.width() as u16;
            let caption = Rect {
                width: x - area.x - 2,
                ..area
            };
            render_announcement(canvas, app, theme, caption);
            put_str(canvas, x, area, &label, Ink::new(theme.main()).bold())
        }
        None => render_announcement(canvas, app, theme, area),
    };
    clear(canvas, end..shown_until, area.y);
    end
}

/// What this test is going to be about
fn render_announcement(canvas: &mut impl Canvas, app: &App, theme: &Theme, area: Rect) -> u16 {
    let ink = Ink::new(theme.sub());
    let goal = app.active_badge();
    let end = match app.quote_source() {
        Some(source) => {
            let start = if goal == Some(Badge::Quill) {
                let label = if area.width >= 22 {
                    "Quill · 90 wpm · exact"
                } else {
                    "Quill · 90 wpm"
                };
                let end = put_str(canvas, area.x, area, label, Ink::new(theme.main()));
                if end + 15 > area.right() {
                    return end;
                }
                end + 3
            } else {
                area.x
            };
            // it is a sentence like the text below, so it must not look like the start of it
            let ink = Ink::new(mix(theme.sub(), theme.bg(), 0.35));
            let x = put_str(canvas, start, area, "from ", ink);
            // Prefer the title to a cut-off author. Mark a title that still doesn't fit.
            let room = usize::from(area.right() - x);
            let caption = if source.width() <= room {
                source
            } else {
                source.rsplit_once(", ").map_or(source, |(title, _)| title)
            };
            if caption.width() <= room {
                put_str(canvas, x, area, caption, ink)
            } else {
                let shorter = Rect {
                    width: area.width - 1,
                    ..area
                };
                let x = put_str(canvas, x, shorter, caption, ink);
                put_str(canvas, x, area, "…", ink)
            }
        }
        None if app.is_practice() => put_str(canvas, area.x, area, "missed words", ink),
        None => {
            let language = app.config.test_language().to_lowercase();
            if let Some(badge) = goal {
                let full = format!("{} · {}", badge.name(), badge.rule());
                let short = format!("{} · {}", badge.name(), badge.short_rule());
                let tiny = match badge {
                    Badge::Pulse => "Pulse 100 each 10s",
                    Badge::Seal => "Seal 100 wpm 1 pass",
                    Badge::Prompt => "Prompt 45s exact",
                    _ => badge.name(),
                };
                // Keep a trial's target visible when the mode shares this row.
                let show_language = badge != Badge::Prompt
                    && (!badge.is_trial()
                        || language.width() + 3 + short.width() <= usize::from(area.width));
                let start = if show_language {
                    put_str(canvas, area.x, area, &language, ink) + 3
                } else {
                    area.x
                };
                let room = usize::from(area.right().saturating_sub(start));
                let label = [full.as_str(), short.as_str(), tiny, badge.name()]
                    .into_iter()
                    .find(|s| s.width() <= room)
                    .unwrap_or_default();
                put_str(canvas, start, area, label, Ink::new(theme.main()))
            } else {
                put_str(canvas, area.x, area, &language, ink)
            }
        }
    };
    let opponent = app.config.current_opponent().full_name();
    let name = match &app.race {
        Some(race) => match race.racers.as_slice() {
            [racer] => format!("{opponent} {}", racer.wpm),
            _ => opponent.to_string(),
        },
        None if app.has_nobody_to_race() => format!("{opponent} (none yet)"),
        None => return end,
    };
    let label = "against ";
    let total = (label.width() + name.width()) as u16;
    let Some(x) = area.right().checked_sub(total).filter(|x| *x > end + 1) else {
        return end;
    };
    let x = put_str(canvas, x, area, label, ink);
    put_str(canvas, x, area, &name, Ink::new(theme.fg()))
}

fn render_progress(
    canvas: &mut impl Canvas,
    app: &App,
    theme: &Theme,
    area: Rect,
    progress: Progress,
) -> u16 {
    let Progress {
        count,
        wpm,
        standing,
        clipped,
        trial,
    } = progress;
    let mut text = [0; 64];
    let mut rest = &mut text[..];
    // Numbers get longer and shorter, and what comes after them must not move. There is enough space
    // for all of them, and if not then they are cut off.
    let _ = match app.tracker.mode {
        Mode::Time(secs) => write!(rest, "{count:<0$}", digits(secs)),
        Mode::Words(_) | Mode::Quote(_) => {
            let total = app.tracker.words.len();
            write!(rest, "{count:>0$}/{total}", digits(total))
        }
    };
    let length = 64 - rest.len();
    let progress = str::from_utf8(&text[..length]).unwrap_or_default();
    let x = put_str(
        canvas,
        area.x,
        area,
        progress,
        Ink::new(theme.main()).bold(),
    );
    let x = if app.config.should_hide_live_wpm() {
        x
    } else {
        let mut rest = &mut text[..];
        let _ = write!(rest, "  {wpm:<3.0}");
        let length = 64 - rest.len();
        let wpm = str::from_utf8(&text[..length]).unwrap_or_default();
        put_str(canvas, x, area, wpm, Ink::new(theme.sub()))
    };
    // Keep ordinary typing quiet, and leave room for an active race.
    let x = if let Some(trial) = trial {
        let mut rest = &mut text[..];
        let _ = match trial {
            LiveTrial::Split(index, gain) => write!(rest, "  split {index}/3  {gain:>3}/100"),
            LiveTrial::Elapsed(seconds) => write!(rest, "  {seconds:>2}s / 45s"),
        };
        let length = 64 - rest.len();
        let reserve = if standing.is_some() { 12 } else { 0 };
        if x + length as u16 + reserve <= area.right() {
            put_str(
                canvas,
                x,
                area,
                str::from_utf8(&text[..length]).unwrap_or_default(),
                Ink::new(theme.sub()),
            )
        } else {
            x
        }
    } else {
        x
    };
    let (Some(race), Some((lead, place))) = (&app.race, standing) else {
        return x;
    };
    let is_first = place == 1;
    let color = if is_first {
        theme.success()
    } else {
        theme.sub()
    };
    let standing = if race.has_track && clipped {
        format!("{} of {}", ordinal(place), race.racers.len() + 1)
    } else if race.has_track {
        ordinal(place)
    } else {
        format!("{lead:+}")
    };
    let x = put_str(canvas, x, area, "  ", Ink::new(color));
    put_str(canvas, x, area, &standing, Ink::new(color))
}

fn digits(number: usize) -> usize {
    number.checked_ilog10().unwrap_or(0) as usize + 1
}

/// Returns the column after the text
fn put_str(canvas: &mut impl Canvas, mut x: u16, area: Rect, text: &str, ink: Ink) -> u16 {
    for chr in text.chars() {
        let width = char_width(chr) as u16;
        if x + width > area.right() {
            break;
        }
        if width > 0 {
            canvas.put(x, area.y, chr, ink);
            x += width;
        }
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str, width: u16) -> Vec<String> {
        let tracker = Tracker::new(text.to_string(), Mode::with_time(30));
        let mut view = TypingView::default();
        view.update(&tracker, None, width, 100);
        (0..view.line_starts.len())
            .map(|line| {
                let (_, tokens) = view.line(&tracker.tokens, line);
                tokens.iter().map(|token| token.target).collect()
            })
            .collect()
    }

    #[test]
    fn only_short_finite_tests_use_fewer_than_the_requested_lines() {
        let text = "日本 日本 日本 日本 日本";
        let mut tracker = Tracker::new(text.into(), Mode::Words(5));
        for (width, count) in [(8, 5), (10, 3), (30, 3)] {
            assert_eq!(visible_lines(&tracker, 10, width), count);
            assert_eq!(visible_lines(&tracker, 2, width), 2);
        }
        tracker.mode = Mode::Time(30);
        assert_eq!(visible_lines(&tracker, 10, 30), 10);
    }

    #[test]
    fn test_words_wrap_together_with_their_space() {
        assert_eq!(lines("aaa bbb ccc", 8), ["aaa bbb ", "ccc"]);
        // the last word does not need any space after it
        assert_eq!(lines("aaa bbb ccc", 7), ["aaa ", "bbb ccc"]);
        assert_eq!(lines("aaa", 80), ["aaa"]);
        assert_eq!(lines("", 80), [""]);
    }

    #[test]
    fn test_long_words_are_split() {
        assert_eq!(lines("a bcdefgh", 4), ["a ", "bcde", "fgh"]);
        assert_eq!(lines("abcd e", 4), ["abcd", " e"]);
    }

    #[test]
    fn test_width_is_measured_in_columns() {
        // two bytes, but only one column each
        assert_eq!(lines("ñññ ñññ", 7), ["ñññ ñññ"]);
        assert_eq!(lines("日本 日本", 8), ["日本 ", "日本"]);
    }

    #[test]
    fn a_test_that_fits_stays_still_through_its_last_letter() {
        for lines in 2..=10 {
            let text = "aaa ".repeat(lines);
            let mut tracker = Tracker::new(text.trim_end().into(), Mode::Words(lines));
            let mut view = TypingView::default();
            for chr in text.trim_end().chars() {
                let viewport = view.update(&tracker, None, 4, lines);
                assert_eq!(viewport.first_line, 0);
                assert_eq!(viewport.line_count, lines);
                tracker.type_char(chr).unwrap();
            }
            assert!(tracker.check_completion());
        }
    }

    #[test]
    fn test_viewport_scrolls_with_the_cursor() {
        let text = "aaa bbb ccc ddd eee fff";
        let mut tracker = Tracker::new(text.to_string(), Mode::with_words(6));
        let mut view = TypingView::default();
        let mut seen = Vec::new();
        for chr in text.chars() {
            let viewport = view.update(&tracker, None, 4, 3);
            assert_eq!(viewport.line_count, 3);
            seen.push(viewport.first_line);
            tracker.type_char(chr).unwrap();
        }
        seen.dedup();
        assert_eq!(seen, [0, 1, 2, 3, 4]);
    }

    /// However we got there, the lines must be those of a layout from scratch
    #[test]
    fn test_layout_is_updated_correctly() {
        use rand::{Rng, SeedableRng, rngs::StdRng};
        let mut rng = StdRng::seed_from_u64(7);
        for _ in 0..300 {
            let words = ["a", "to", "the", "ñandú", "日本", "supercalifragilistic"];
            let text: Vec<&str> = (0..40).map(|_| words[rng.random_range(0..6)]).collect();
            let mut tracker = Tracker::new(text.join(" "), Mode::with_words(40));
            let mut view = TypingView::default();
            let width = rng.random_range(3..30);
            for _ in 0..200 {
                let _ = match rng.random_range(0..12) {
                    0..=4 => match tracker.tokens.get(tracker.current_pos) {
                        Some(token) => tracker.type_char(token.target),
                        None => Ok(()),
                    },
                    5..=7 => tracker.type_char('x'),
                    8 => tracker.type_char('界'),
                    9 => tracker.type_char(' '),
                    10 => tracker.backspace(),
                    _ => tracker.backspace_word(),
                };
                if rng.random_bool(0.5) {
                    let edit = tracker.take_changes().layout_from;
                    let viewport = view.update(&tracker, edit, width, 3);
                    let mut fresh = TypingView {
                        width,
                        line_starts: vec![0],
                        ..TypingView::default()
                    };
                    assert_eq!(viewport, fresh.update(&tracker, None, width, 3));
                    let known = view.line_starts.len().min(fresh.line_starts.len());
                    assert_eq!(view.line_starts[..known], fresh.line_starts[..known]);
                }
            }
        }
    }
}
