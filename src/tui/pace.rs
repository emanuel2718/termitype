//! Keeps frames from piling up on their way to the terminal.
//!
//! Over a slow connection an animation can be more than what gets through, and then everything after
//! it has to wait in line. Writing does not block before megabytes are waiting there, so that tells
//! nothing. But terminals answer questions in the order in which they arrive. So there is one behind
//! each frame, and the answer means that the frame got there.
//!
//! Only frames are held back, never a letter. As what a frame looks like depends on nothing but the
//! time, those that are left out are not missed.

use super::screen::Screen;
use std::{
    collections::VecDeque,
    io::{self, Write},
    time::{Duration, Instant},
};

/// Asks whether the terminal is alright. See `terminal::Event`
const QUESTION: &[u8] = b"\x1b[5n";

/// Frames may be this late before we do something about it. Less than that is also what a connection
/// causes that is fast, but not steady
const SLACK: Duration = Duration::from_millis(50);
/// The same for a frame that had the connection for itself. Then it is only about what is between two
/// answers that belong together, and we find out before there is a lot on the way
const SLACK_ALONE: Duration = Duration::from_millis(25);

/// A slow connection gets the next frame when there is less than this on the way
const SLOW_WINDOW: usize = 4 * 1024;

/// A connection that takes this many bytes per second is not slow any more
const FAST: f64 = 320.0 * 1024.0;

/// What arrives together, so there is no telling how long this part of a frame took
const PACKET: usize = 1448;

/// Nothing waits longer than this for an answer, because it may never come
const PATIENCE: Duration = Duration::from_secs(2);
/// The same for a slow connection, where a single large frame can take seconds
const SLOW_PATIENCE: Duration = Duration::from_secs(6);
/// The same for quitting if the terminal never answered. Most likely it does not know how to
const QUIT_PATIENCE: Duration = Duration::from_millis(50);

/// Updates smaller than this are not worth a question
const MIN_SIZE: usize = 256;

#[derive(Debug)]
struct Question {
    at: Instant,
    /// Size of the frame before it
    size: usize,
    /// Nothing else was on the way
    is_alone: bool,
}

#[derive(Debug, Default)]
pub struct Pace {
    /// Those that are not answered yet
    asked: VecDeque<Question>,
    /// How long an answer takes if nothing is in its way. None as long as there never was one
    round_trip: Option<Duration>,
    is_slow: bool,
    /// Counts all of them, no matter how long ago that was
    unanswered: usize,
    last_asked: Option<Instant>,
}

impl Pace {
    /// Sends what is on the screen
    pub fn flush(&mut self, screen: &mut Screen, terminal: &mut impl Write) -> io::Result<()> {
        self.flush_at(screen, terminal, Instant::now())
    }

    pub fn flush_at(
        &mut self,
        screen: &mut Screen,
        terminal: &mut impl Write,
        now: Instant,
    ) -> io::Result<()> {
        let first = self.asked.front();
        if self.round_trip.is_some()
            && first.is_some_and(|first| self.left_since(first.at, now).is_none())
        {
            // an answer got lost, or there are none any more. The next question is the last one then
            self.asked.clear();
            self.round_trip = None;
        }
        let size = screen.pending();
        // elsewhere the answers would look like keys
        let is_asking =
            cfg!(unix) && size >= MIN_SIZE && (self.round_trip.is_some() || self.asked.is_empty());
        if !is_asking {
            return screen.flush(terminal);
        }
        // with nothing on the way there is a question on both sides of the frame, and what is
        // between the answers is the time that the frame took
        let is_alone = self.asked.is_empty();
        if is_alone {
            self.ask(now, 0, true);
        }
        self.ask(now, size, is_alone);
        let before = if is_alone { QUESTION } else { b"" };
        screen.flush_between(before, QUESTION, terminal)
    }

    fn ask(&mut self, at: Instant, size: usize, is_alone: bool) {
        self.asked.push_back(Question { at, size, is_alone });
        self.unanswered += 1;
        self.last_asked = Some(at);
    }

    /// Takes the answer to the first question that has none
    pub fn answer(&mut self, now: Instant) {
        self.unanswered = self.unanswered.saturating_sub(1);
        let Some(question) = self.asked.pop_front() else {
            return;
        };
        let took = now.saturating_duration_since(question.at);
        let Some(round_trip) = self.round_trip.filter(|_| question.size > 0) else {
            self.round_trip = Some(took);
            return;
        };
        let late = took.saturating_sub(round_trip);
        let slack = if question.is_alone {
            SLACK_ALONE
        } else {
            SLACK
        };
        if late > slack {
            self.is_slow = true;
        } else if question.is_alone
            && late.as_secs_f64() * FAST < question.size.saturating_sub(PACKET) as f64
        {
            self.is_slow = false;
        }
    }

    /// Whether the next frame has to wait
    pub fn is_behind(&self, now: Instant) -> bool {
        let (Some(round_trip), Some(first)) = (self.round_trip, self.asked.front()) else {
            return false;
        };
        let is_late = if self.is_slow {
            let on_the_way: usize = self.asked.iter().map(|question| question.size).sum();
            on_the_way >= SLOW_WINDOW
        } else {
            now.saturating_duration_since(first.at) > round_trip + SLACK
        };
        is_late && self.left_since(first.at, now).is_some()
    }

    /// How long the next frame has to wait at most. None if it does not have to
    pub fn time_left(&self, now: Instant) -> Option<Duration> {
        let first = self.asked.front()?;
        self.left_since(first.at, now)
            .filter(|_| self.is_behind(now))
    }

    /// For how long there may still be an answer on the way. None if there is not
    pub fn time_to_last_answer(&self, now: Instant) -> Option<Duration> {
        self.left_since(self.last_asked.filter(|_| self.unanswered > 0)?, now)
    }

    /// How long to wait for the rest of the answers. None if there is nothing to wait for
    pub fn time_to_quit(&self, quit_at: Instant, now: Instant) -> Option<Duration> {
        let left = self.time_to_last_answer(now)?;
        if self.round_trip.is_some() {
            return Some(left);
        }
        let waited = now.saturating_duration_since(quit_at);
        Some(left.min(QUIT_PATIENCE.checked_sub(waited)?)).filter(|left| !left.is_zero())
    }

    fn left_since(&self, at: Instant, now: Instant) -> Option<Duration> {
        let patience = if self.is_slow {
            SLOW_PATIENCE
        } else {
            PATIENCE
        };
        let left = patience.saturating_sub(now.saturating_duration_since(at));
        Some(left).filter(|left| !left.is_zero())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{Rng, SeedableRng, rngs::StdRng};

    const FRAME: Duration = Duration::from_micros(16_667);
    /// How many frames can be left out at once. That is as long as `SLOW_PATIENCE`
    const MAX_HOLD: usize = 361;

    /// A connection with a terminal at the other end
    struct Link {
        /// Bytes per second
        rate: f64,
        round_trip: Duration,
        free_at: Instant,
        answers: VecDeque<Instant>,
        rng: StdRng,
        /// How many of 100 answers get lost, and how many arrive twice
        lost: u32,
        doubled: u32,
    }

    impl Link {
        fn new(rate: f64, round_trip: u64) -> Self {
            Self {
                rate,
                round_trip: Duration::from_millis(round_trip),
                free_at: Instant::now(),
                answers: VecDeque::new(),
                rng: StdRng::seed_from_u64(7),
                lost: 0,
                doubled: 0,
            }
        }

        fn send(&mut self, output: &[u8], now: Instant) {
            let mut start = 0;
            let ends = output.windows(QUESTION.len()).enumerate();
            for end in ends.filter_map(|(at, part)| (part == QUESTION).then_some(at + part.len())) {
                self.carry(end - start, now);
                start = end;
                let count = match self.rng.random_range(0..100) {
                    n if n < self.lost => 0,
                    n if n < self.lost + self.doubled => 2,
                    _ => 1,
                };
                for _ in 0..count {
                    self.answers.push_back(self.free_at + self.round_trip);
                }
            }
            self.carry(output.len() - start, now);
        }

        fn carry(&mut self, size: usize, now: Instant) {
            let time = Duration::from_secs_f64(size as f64 / self.rate);
            self.free_at = self.free_at.max(now) + time;
        }

        fn queue(&self, now: Instant) -> Duration {
            self.free_at.saturating_duration_since(now)
        }
    }

    struct Outcome {
        sent: usize,
        held: usize,
        longest_hold: usize,
        longest_queue: Duration,
        questions: usize,
    }

    /// Wants to send a frame of this many bytes 60 times per second
    fn animate(
        pace: &mut Pace,
        link: &mut Link,
        now: &mut Instant,
        frames: usize,
        size: usize,
    ) -> Outcome {
        let mut screen = Screen::new(100, size.div_ceil(100) as u16);
        screen.flush(&mut Vec::new()).unwrap();
        let mut outcome = Outcome {
            sent: 0,
            held: 0,
            longest_hold: 0,
            longest_queue: Duration::ZERO,
            questions: 0,
        };
        let mut hold = 0;
        for _ in 0..frames {
            while link.answers.front().is_some_and(|at| at <= now) {
                let at = link.answers.pop_front().unwrap();
                pace.answer(at);
            }
            if pace.is_behind(*now) {
                assert!(pace.time_left(*now).is_some());
                outcome.held += 1;
                hold += 1;
            } else {
                assert!(pace.time_left(*now).is_none());
                fill(&mut screen, size, outcome.sent);
                let mut output = Vec::new();
                pace.flush_at(&mut screen, &mut output, *now).unwrap();
                assert_eq!(screen.pending(), 0);
                let parts = output.windows(QUESTION.len());
                outcome.questions += parts.filter(|part| *part == QUESTION).count();
                link.send(&output, *now);
                outcome.sent += 1;
                hold = 0;
            }
            outcome.longest_hold = outcome.longest_hold.max(hold);
            outcome.longest_queue = outcome.longest_queue.max(link.queue(*now));
            *now += FRAME;
        }
        outcome
    }

    fn fill(screen: &mut Screen, size: usize, frame: usize) {
        let letter = if frame % 2 == 0 { "a" } else { "b" };
        screen.draw(|canvas| {
            for cell in canvas.buffer_mut().content.iter_mut().take(size) {
                cell.set_symbol(letter);
            }
        });
        assert!(screen.pending() >= size);
    }

    #[test]
    fn test_fast_connections_get_every_frame() {
        for rate in [2e6, 1e8] {
            for round_trip in [0, 20, 150, 300, 1000] {
                let (mut link, mut now) = (Link::new(rate, round_trip), Instant::now());
                let mut pace = Pace::default();
                for size in [300, 1000, 5000] {
                    let outcome = animate(&mut pace, &mut link, &mut now, 90, size);
                    assert_eq!(outcome.held, 0, "{rate} {round_trip} {size}");
                    now += Duration::from_secs(1);
                }
            }
        }
    }

    #[test]
    fn test_nothing_piles_up_on_slow_connections() {
        for rate in [10e3, 60e3, 250e3] {
            for round_trip in [0, 50, 150, 300] {
                let (mut link, mut now) = (Link::new(rate, round_trip), Instant::now());
                let mut pace = Pace::default();
                // like the first screen, long before anything moves
                animate(&mut pace, &mut link, &mut now, 1, 10_000);
                now += Duration::from_secs(9);
                for size in [5000, 20_000] {
                    let outcome = animate(&mut pace, &mut link, &mut now, 400, size);
                    let queue = outcome.longest_queue.as_secs_f64();
                    let limit = 0.2 + (SLOW_WINDOW + size) as f64 / rate;
                    assert!(queue < limit, "{rate} {round_trip} {size}: {queue}");
                    assert!(outcome.sent > 1 && outcome.held > 0);
                    now += Duration::from_secs(9);
                }
            }
        }
    }

    #[test]
    fn test_a_connection_can_get_fast_again() {
        let (mut link, mut now) = (Link::new(60e3, 50), Instant::now());
        let mut pace = Pace::default();
        let outcome = animate(&mut pace, &mut link, &mut now, 200, 5000);
        assert!(outcome.held > 50);
        link.rate = 1e7;
        animate(&mut pace, &mut link, &mut now, 60, 5000);
        let outcome = animate(&mut pace, &mut link, &mut now, 100, 5000);
        assert_eq!(outcome.held, 0);
    }

    #[test]
    fn test_no_answers_at_all() {
        let (mut link, mut now) = (Link::new(60e3, 50), Instant::now());
        link.lost = 100;
        let outcome = animate(&mut Pace::default(), &mut link, &mut now, 1000, 5000);
        assert_eq!((outcome.held, outcome.questions), (0, 2));
    }

    #[test]
    fn test_no_answers_any_more() {
        let (mut link, mut now) = (Link::new(60e3, 50), Instant::now());
        let mut pace = Pace::default();
        animate(&mut pace, &mut link, &mut now, 100, 5000);
        link.lost = 100;
        link.answers.clear();
        let outcome = animate(&mut pace, &mut link, &mut now, 1000, 5000);
        assert!(outcome.longest_hold <= MAX_HOLD);
        assert!(outcome.held <= MAX_HOLD && outcome.questions <= 6);
    }

    #[test]
    fn test_wrong_number_of_answers() {
        for (lost, doubled) in [(5, 0), (0, 20), (5, 20), (50, 0), (0, 100)] {
            for (rate, round_trip) in [(60e3, 50), (1e8, 0), (1e8, 150)] {
                let (mut link, mut now) = (Link::new(rate, round_trip), Instant::now());
                (link.lost, link.doubled) = (lost, doubled);
                let mut pace = Pace::default();
                for _ in 0..4 {
                    let outcome = animate(&mut pace, &mut link, &mut now, 200, 1500);
                    assert!(outcome.longest_hold <= MAX_HOLD, "{lost} {doubled} {rate}");
                }
            }
        }
    }

    #[test]
    fn test_last_answers() {
        let (mut link, mut now) = (Link::new(1e8, 300), Instant::now());
        let mut pace = Pace::default();
        assert_eq!(pace.time_to_last_answer(now), None);
        animate(&mut pace, &mut link, &mut now, 30, 5000);
        while let Some(at) = link.answers.pop_front() {
            assert!(pace.time_to_last_answer(at).is_some());
            pace.answer(at);
        }
        assert_eq!(pace.time_to_last_answer(now), None);

        // it does not take forever
        animate(&mut pace, &mut link, &mut now, 1, 5000);
        assert!(pace.time_to_last_answer(now).is_some());
        assert_eq!(pace.time_to_last_answer(now + PATIENCE), None);
    }

    #[test]
    fn test_quitting() {
        let (mut link, mut now) = (Link::new(1e8, 300), Instant::now());
        let mut pace = Pace::default();
        assert_eq!(pace.time_to_quit(now, now), None);
        animate(&mut pace, &mut link, &mut now, 1, 5000);
        // there is no point in waiting for long if there never was an answer
        assert_eq!(pace.time_to_quit(now, now), Some(QUIT_PATIENCE));
        assert_eq!(pace.time_to_quit(now, now + QUIT_PATIENCE), None);
        // but if there was one then the others will come too
        pace.answer(now);
        assert!(pace.time_to_quit(now, now + QUIT_PATIENCE).is_some());
        pace.answer(now);
        assert_eq!(pace.time_to_quit(now, now), None);
    }

    #[test]
    fn test_small_updates_have_no_questions() {
        let mut screen = Screen::new(100, 100);
        screen.flush(&mut Vec::new()).unwrap();
        fill(&mut screen, 100, 0);
        let mut output = Vec::new();
        Pace::default().flush(&mut screen, &mut output).unwrap();
        assert!(!output.windows(QUESTION.len()).any(|part| part == QUESTION));
    }
}
