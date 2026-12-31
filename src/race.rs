//! Somebody to type against: your own runs, or bots.
//!
//! All that a race knows about its racers is where they are at what time. The screen does not care
//! where that comes from. So a player on another computer would be one more [`Driver`].
//!
//! Nothing here looks at a clock or draws anything. The app asks how far everybody is, and when it
//! has to ask again.

use crate::{
    config::Mode,
    replay::{Cursor, Replay, Step},
};
use rand::{Rng, SeedableRng, rngs::StdRng};
use serde::{Deserialize, Serialize};
use std::{cmp::Ordering::Equal, time::Duration};

/// A colony can include your best run, a rival and two bots.
pub const MAX_RACERS: usize = 4;

/// The screen does not have to follow every single letter of every racer
const MIN_INTERVAL: Duration = Duration::from_millis(40);

/// A rival is this much faster than you usually are
const RIVAL_LEAD: f64 = 1.05;
/// Until there are any results to compare to
const DEFAULT_SPEED: u16 = 40;

/// How far the speed of a bot is from what it usually is, in either direction
const BOT_FORM: f64 = 0.04;
/// The longest and the shortest time between two letters of a bot, compared to the average one
const BOT_RHYTHM: (f64, f64) = (0.55, 1.45);
/// How often a bot has to stop and think, and for how many letters
const BOT_PAUSE: (f64, f64) = (0.02, 3.0);

/// The castes of a termite colony
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Caste {
    Nymph,
    Worker,
    Soldier,
    Alate,
    Queen,
}

impl Caste {
    pub const ALL: [Self; 5] = [
        Self::Nymph,
        Self::Worker,
        Self::Soldier,
        Self::Alate,
        Self::Queen,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Nymph => "nymph",
            Self::Worker => "worker",
            Self::Soldier => "soldier",
            Self::Alate => "alate",
            Self::Queen => "queen",
        }
    }

    pub const fn wpm(self) -> u16 {
        match self {
            Self::Nymph => 30,
            Self::Worker => 50,
            Self::Soldier => 75,
            Self::Alate => 105,
            Self::Queen => 140,
        }
    }
}

/// Who to race against
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Opponent {
    /// A race is something to ask for, so there is none by default
    #[default]
    Nobody,
    /// The fastest run with the same settings
    Best,
    /// The one before this
    Last,
    /// A bot that is always a little bit better than you
    Rival,
    Bot(Caste),
    /// Your best run and several bots
    Colony,
}

impl Opponent {
    pub fn all() -> impl Iterator<Item = Self> {
        [Self::Nobody, Self::Best, Self::Last, Self::Rival]
            .into_iter()
            .chain(Caste::ALL.map(Self::Bot))
            .chain([Self::Colony])
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Nobody => "nobody",
            Self::Best => "best",
            Self::Last => "last",
            Self::Rival => "rival",
            Self::Bot(caste) => caste.name(),
            Self::Colony => "colony",
        }
    }

    /// Who it is in the middle of a sentence
    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Best => "your best",
            Self::Last => "your last",
            Self::Colony => "the colony",
            _ => self.name(),
        }
    }

    pub fn description(self) -> String {
        match self {
            Self::Nobody => "just you".to_string(),
            Self::Best => "your fastest run".to_string(),
            Self::Last => "your last run".to_string(),
            Self::Rival => "a bit faster than you".to_string(),
            Self::Bot(caste) => format!("{} wpm", caste.wpm()),
            Self::Colony => "everybody at once".to_string(),
        }
    }

    /// Your own runs only haunt the text. Everybody else gets a lane.
    pub const fn has_track(self) -> bool {
        matches!(self, Self::Rival | Self::Bot(_) | Self::Colony)
    }

    /// Whether it depends on earlier results
    pub const fn needs_history(self) -> bool {
        !matches!(self, Self::Nobody | Self::Bot(_))
    }

    /// Everybody who takes part, given what is known about you
    pub fn contenders(self, history: &History) -> Vec<Contender> {
        let ghost = |name, run: &Option<Run>| {
            run.clone().map(|run| Contender {
                name,
                wpm: run.wpm,
                kind: Kind::Ghost(run.replay),
            })
        };
        let bot = |name, wpm| Contender {
            name,
            wpm,
            kind: Kind::Bot,
        };
        let usual = history.usual_wpm.unwrap_or(DEFAULT_SPEED);
        let rival = bot("rival", (f64::from(usual) * RIVAL_LEAD).ceil() as u16);
        match self {
            Self::Nobody => Vec::new(),
            Self::Best => ghost("best", &history.best).into_iter().collect(),
            Self::Last => ghost("last", &history.last).into_iter().collect(),
            Self::Rival => vec![rival],
            Self::Bot(caste) => vec![bot(caste.name(), caste.wpm())],
            Self::Colony => {
                // the two that are closest to you, so that it is a race and not a parade
                let mut castes = Caste::ALL;
                castes.sort_by_key(|caste| caste.wpm().abs_diff(usual));
                castes[..2].sort_by_key(|caste| std::cmp::Reverse(caste.wpm()));
                let castes = castes[..2]
                    .iter()
                    .map(|caste| bot(caste.name(), caste.wpm()));
                ghost("best", &history.best)
                    .into_iter()
                    .chain([rival])
                    .chain(castes)
                    .collect()
            }
        }
    }
}

impl std::str::FromStr for Opponent {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let name = name.to_lowercase();
        Self::all()
            .find(|opponent| opponent.name() == name)
            .ok_or_else(|| {
                let names: Vec<&str> = Self::all().map(Self::name).collect();
                format!("there is no '{name}', try one of: {}", names.join(", "))
            })
    }
}

/// An earlier result
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub wpm: u16,
    /// None for those from before there were replays
    pub replay: Option<Replay>,
}

/// Earlier results with the same settings
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    pub best: Option<Run>,
    pub last: Option<Run>,
    /// The average of the last few of them
    pub usual_wpm: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contender {
    pub name: &'static str,
    pub wpm: u16,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// Without a replay it goes at the same speed all the time
    Ghost(Option<Replay>),
    Bot,
}

/// Decides when a racer types its next letter
#[derive(Debug, Clone)]
enum Driver {
    Replay {
        replay: Replay,
        cursor: Cursor,
        /// Length of this text compared to the one that was typed back then
        scale: f64,
    },
    Steady,
    Bot {
        rng: Box<StdRng>,
    },
}

#[derive(Debug, Clone)]
pub struct Racer {
    pub name: &'static str,
    pub wpm: u16,
    /// Letters of the text that are behind it
    pub position: usize,
    /// None until it reaches the end of the text
    pub place: Option<usize>,
    /// One of your own runs
    pub is_ghost: bool,
    /// Seconds for each letter
    pace: f64,
    /// Keys for each letter, see `common::script`
    strokes: f64,
    driver: Driver,
    next: Option<Step>,
    /// When it got to where it is
    arrived_at: Duration,
    /// The exact speed, once the race is over
    speed: Option<f64>,
}

impl Racer {
    fn new(contender: &Contender, goal: Goal, strokes: f64, rng: &mut impl Rng) -> Self {
        let mut wpm = f64::from(contender.wpm.max(1));
        let driver = match &contender.kind {
            Kind::Ghost(Some(replay)) if !replay.is_empty() => Driver::Replay {
                replay: replay.clone(),
                cursor: Cursor::default(),
                scale: match goal {
                    Goal::Letters(count) => count as f64 / replay.end_position().max(1) as f64,
                    Goal::Time(_) => 1.0,
                },
            },
            Kind::Ghost(_) => Driver::Steady,
            Kind::Bot => {
                wpm *= rng.random_range(1.0 - BOT_FORM..1.0 + BOT_FORM);
                Driver::Bot {
                    rng: Box::new(StdRng::seed_from_u64(rng.random())),
                }
            }
        };
        let mut racer = Self {
            name: contender.name,
            wpm: wpm.round() as u16,
            position: 0,
            place: None,
            is_ghost: matches!(contender.kind, Kind::Ghost(_)),
            pace: 12.0 * strokes / wpm,
            strokes,
            driver,
            next: None,
            arrived_at: Duration::ZERO,
            speed: None,
        };
        racer.next = racer.next_step(Step::default());
        racer
    }

    fn next_step(&mut self, previous: Step) -> Option<Step> {
        let position = previous.position + 1;
        let on_time = position as f64 * self.pace;
        let at = match &mut self.driver {
            Driver::Replay {
                replay,
                cursor,
                scale,
            } => {
                let step = replay.next_step(cursor)?;
                return Some(Step {
                    at: step.at.mul_f64(*scale),
                    position: (step.position as f64 * *scale).round() as usize,
                });
            }
            Driver::Steady => on_time,
            Driver::Bot { rng } => {
                let mut wait = self.pace * rng.random_range(BOT_RHYTHM.0..BOT_RHYTHM.1);
                if rng.random_bool(BOT_PAUSE.0) {
                    wait += self.pace * BOT_PAUSE.1;
                }
                // hurries up when it is late, so that it is as fast as it says in the end
                let before = previous.at.as_secs_f64();
                let late = before + self.pace - on_time;
                before + (wait - late * 0.15).max(self.pace * 0.3)
            }
        };
        Some(Step {
            at: Duration::from_secs_f64(at),
            position,
        })
    }

    /// Returns true if it moved
    fn advance(&mut self, elapsed: Duration, end: usize) -> bool {
        let before = self.position;
        while let Some(step) = self.next.filter(|step| step.at <= elapsed) {
            self.position = step.position.min(end);
            self.arrived_at = step.at;
            self.next = if self.position == end {
                None
            } else {
                self.next_step(step)
            };
        }
        self.position != before
    }

    /// A bot is only about as fast as it says. What counts is how long it takes to the end, or how
    /// far it gets, or else somebody could be behind it all the time and still win.
    fn measure(&mut self, goal: Goal) {
        if self.is_ghost {
            return;
        }
        let (letters, time) = match goal {
            Goal::Letters(count) => {
                let mut rest = self.clone();
                rest.advance(Duration::MAX, count);
                (count, rest.arrived_at)
            }
            Goal::Time(limit) => (self.position, limit),
        };
        if !time.is_zero() {
            let speed = letters as f64 * self.strokes * 12.0 / time.as_secs_f64();
            self.wpm = speed.round() as u16;
            self.speed = Some(speed);
        }
    }
}

/// When it is over
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    Letters(usize),
    Time(Duration),
}

impl Goal {
    pub fn new(mode: Mode, letters: usize) -> Self {
        match mode {
            Mode::Time(secs) => Self::Time(Duration::from_secs(secs as u64)),
            Mode::Words(_) | Mode::Quote(_) => Self::Letters(letters),
        }
    }
}

/// Where somebody ended up
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    pub name: &'static str,
    pub wpm: u16,
    pub is_you: bool,
}

#[derive(Debug, Clone)]
pub struct Race {
    pub racers: Vec<Racer>,
    pub has_track: bool,
    /// Where you are. Only looked at now and then, so that a key press never has to wait for it
    pub position: usize,
    /// Changes whenever anybody moves
    pub revision: u64,
    /// Your lead and your place at the last full second. Nobody can read numbers that change with
    /// each letter
    pub summary: (i64, usize),
    goal: Goal,
    updated_at: Duration,
}

impl Race {
    /// `strokes` is how many keys there are for each letter of the text
    pub fn new(
        contenders: &[Contender],
        has_track: bool,
        goal: Goal,
        strokes: f64,
        rng: &mut impl Rng,
    ) -> Self {
        Self {
            racers: contenders
                .iter()
                .map(|contender| Racer::new(contender, goal, strokes, rng))
                .collect(),
            has_track,
            position: 0,
            revision: 0,
            summary: (0, 1),
            goal,
            updated_at: Duration::ZERO,
        }
    }

    /// Moves everybody to where they are by now. Returns true if that changed anything.
    pub fn advance(&mut self, elapsed: Duration, your_position: usize) -> bool {
        let (elapsed, end) = match self.goal {
            Goal::Letters(count) => (elapsed, count),
            Goal::Time(limit) => (elapsed.min(limit), usize::MAX),
        };
        let is_next_second = self.updated_at.as_secs() != elapsed.as_secs();
        self.updated_at = elapsed;
        let mut did_move = self.position != your_position;
        self.position = your_position;
        let mut finished = self
            .racers
            .iter()
            .filter(|racer| racer.place.is_some())
            .count();
        for racer in &mut self.racers {
            did_move |= racer.advance(elapsed, end);
            if racer.position == end && racer.place.is_none() {
                finished += 1;
                racer.place = Some(finished);
            }
        }
        self.revision += u64::from(did_move);
        if is_next_second {
            self.summary = (self.lead(), self.place());
        }
        did_move
    }

    /// The last move, however short ago the one before it was
    pub fn finish(&mut self, elapsed: Duration, your_position: usize) {
        self.advance(elapsed, your_position);
        for racer in &mut self.racers {
            racer.measure(self.goal);
        }
    }

    /// Letters that you are ahead of the first one of the others
    fn lead(&self) -> i64 {
        let leader = self.racers.iter().map(|racer| racer.position).max();
        self.position as i64 - leader.unwrap_or_default() as i64
    }

    /// Your place if it was over right now
    fn place(&self) -> usize {
        let is_ahead = |racer: &&Racer| racer.position > self.position;
        1 + self.racers.iter().filter(is_ahead).count()
    }

    /// How long it takes until somebody moves. None if they are all done.
    pub fn time_to_next_move(&self, elapsed: Duration) -> Option<Duration> {
        let next = self
            .racers
            .iter()
            .filter_map(|racer| racer.next)
            .map(|step| step.at)
            .min()?;
        let next = match self.updated_at {
            Duration::ZERO => next,
            updated_at => next.max(updated_at + MIN_INTERVAL),
        };
        if matches!(self.goal, Goal::Time(limit) if next > limit) {
            return None;
        }
        Some(next.saturating_sub(elapsed))
    }

    /// Letters from the start to the finish.
    ///
    /// There is no such thing if the time is what ends the test, so then it is as far as the
    /// fastest one is going to get.
    pub fn track_length(&self) -> usize {
        match self.goal {
            Goal::Letters(count) => count.max(1),
            Goal::Time(limit) => {
                let expected = |racer: &Racer| (limit.as_secs_f64() / racer.pace) as usize;
                let furthest = self.racers.iter().map(expected).max().unwrap_or_default();
                (furthest + furthest / 20).max(self.position).max(1)
            }
        }
    }

    /// Everybody from the first to the last place
    pub fn standings(&self, your_wpm: f64) -> Vec<Standing> {
        let you = Standing {
            name: "you",
            wpm: your_wpm.round() as u16,
            is_you: true,
        };
        // a tie is yours, unless a bot is faster by less than what the numbers show
        let is_ahead = |racer: &Racer| {
            racer.wpm > you.wpm
                || racer.wpm == you.wpm && racer.speed.is_some_and(|speed| speed > your_wpm)
        };
        let mut others: Vec<&Racer> = self.racers.iter().collect();
        others.sort_by(|a, b| {
            b.wpm
                .cmp(&a.wpm)
                .then(b.speed.partial_cmp(&a.speed).unwrap_or(Equal))
        });
        let place = others.iter().filter(|racer| is_ahead(racer)).count();
        let mut standings: Vec<Standing> = others
            .into_iter()
            .map(|racer| Standing {
                name: racer.name,
                wpm: racer.wpm,
                is_you: false,
            })
            .collect();
        standings.insert(place, you);
        standings
    }
}

/// Such as 1st
pub fn ordinal(place: usize) -> String {
    let ending = match (place % 10, place % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{place}{ending}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(secs: f64) -> Duration {
        Duration::from_secs_f64(secs)
    }

    fn race(opponent: Opponent, history: &History, goal: Goal) -> Race {
        let contenders = opponent.contenders(history);
        let mut rng = StdRng::seed_from_u64(7);
        Race::new(&contenders, opponent.has_track(), goal, 1.0, &mut rng)
    }

    impl Race {
        fn go_to(&mut self, elapsed: f64) {
            self.advance(secs(elapsed), 0);
        }
    }

    /// Lets the race run until nobody moves any more
    fn finish(race: &mut Race) -> Duration {
        let mut elapsed = Duration::ZERO;
        while let Some(wait) = race.time_to_next_move(elapsed) {
            assert!(wait > Duration::ZERO, "this would never end");
            elapsed += wait;
            race.advance(elapsed, 0);
        }
        elapsed
    }

    #[test]
    fn test_bots_are_as_fast_as_they_say() {
        for caste in Caste::ALL {
            for limit in [15.0, 60.0] {
                let goal = Goal::Time(secs(limit));
                let mut race = race(Opponent::Bot(caste), &History::default(), goal);
                finish(&mut race);
                race.go_to(limit);
                let wpm = race.racers[0].position as f64 / 5.0 / (limit / 60.0);
                let (said, usual) = (f64::from(race.racers[0].wpm), f64::from(caste.wpm()));
                assert!(
                    (wpm - said).abs() < 0.06 * said,
                    "{caste:?}: {wpm}, not {said}"
                );
                assert!((said - usual).abs() <= BOT_FORM * usual + 1.0);
            }
        }
    }

    #[test]
    fn test_ghost_repeats_what_happened() {
        let mut replay = Replay::default();
        for (at, position) in [(0, 1), (500, 2), (900, 1), (1000, 2), (3000, 10)] {
            replay.record(Duration::from_millis(at), position);
        }
        let history = History {
            best: Some(Run {
                wpm: 40,
                replay: Some(replay),
            }),
            ..History::default()
        };
        let mut timed = race(Opponent::Best, &history, Goal::Time(secs(15.0)));
        assert!(!timed.has_track);
        for (at, position) in [
            (0.0, 1),
            (0.6, 2),
            (0.95, 1),
            (2.9, 2),
            (3.0, 10),
            (9.0, 10),
        ] {
            timed.go_to(at);
            assert_eq!(timed.racers[0].position, position, "at {at}");
        }

        // a text that is twice as long takes twice as long
        let mut longer = race(Opponent::Best, &history, Goal::Letters(20));
        longer.go_to(5.9);
        assert_eq!(longer.racers[0].position, 4);
        longer.go_to(6.0);
        assert_eq!(longer.racers[0].position, 20);
        assert_eq!(longer.time_to_next_move(secs(6.0)), None);
    }

    #[test]
    fn test_old_results_go_at_a_steady_speed() {
        let history = History {
            last: Some(Run {
                wpm: 60,
                replay: None,
            }),
            ..History::default()
        };
        let mut race = race(Opponent::Last, &history, Goal::Letters(100));
        race.go_to(10.01);
        assert_eq!(race.racers[0].position, 50);
        assert_eq!(finish(&mut race).as_secs(), 20);
    }

    #[test]
    fn test_nobody_to_race_against() {
        for opponent in [Opponent::Nobody, Opponent::Best, Opponent::Last] {
            assert!(opponent.contenders(&History::default()).is_empty());
        }
        let race = race(Opponent::Nobody, &History::default(), Goal::Letters(9));
        assert_eq!(race.time_to_next_move(Duration::ZERO), None);
    }

    #[test]
    fn test_colony_is_close_to_you() {
        let history = History {
            best: Some(Run {
                wpm: 98,
                replay: None,
            }),
            last: None,
            usual_wpm: Some(90),
        };
        let names: Vec<_> = Opponent::Colony
            .contenders(&history)
            .iter()
            .map(|contender| (contender.name, contender.wpm))
            .collect();
        let expected = [("best", 98), ("rival", 95), ("alate", 105), ("soldier", 75)];
        assert_eq!(names, expected);
    }

    #[test]
    fn test_the_screen_is_not_updated_too_often() {
        let mut race = race(
            Opponent::Colony,
            &History::default(),
            Goal::Time(secs(10.0)),
        );
        let (mut elapsed, mut updates) = (Duration::ZERO, 0);
        while let Some(wait) = race.time_to_next_move(elapsed) {
            elapsed += wait;
            race.advance(elapsed, 0);
            updates += 1;
        }
        assert!(updates <= 250, "{updates}");
    }

    /// Whoever makes no mistakes ends up where the race showed them
    #[test]
    fn test_the_result_is_what_the_race_showed() {
        const LETTERS: usize = 150;
        const TIME: Duration = Duration::from_secs(30);
        for goal in [Goal::Letters(LETTERS), Goal::Time(TIME)] {
            for speed in 0..400 {
                let wpm = 70.0 + f64::from(speed) / 40.0;
                let pace = 12.0 / wpm;
                let mut race = race(Opponent::Bot(Caste::Soldier), &History::default(), goal);
                let (time, position) = match goal {
                    Goal::Letters(count) => (Duration::from_secs_f64(count as f64 * pace), count),
                    Goal::Time(time) => (time, (time.as_secs_f64() / pace) as usize),
                };
                race.finish(time, position);
                let wpm = position as f64 * 12.0 / time.as_secs_f64();
                let bot = &race.racers[0];
                let is_bot_ahead = match goal {
                    Goal::Letters(_) => bot.place.is_some() && bot.arrived_at < time,
                    Goal::Time(_) => bot.position > position,
                };
                let standings = race.standings(wpm);
                assert_eq!(standings[0].is_you, !is_bot_ahead, "{standings:?} {bot:?}");
            }
        }
    }

    #[test]
    fn test_standings() {
        let race = race(
            Opponent::Bot(Caste::Soldier),
            &History::default(),
            Goal::Letters(100),
        );
        let bot = race.racers[0].wpm;
        let places = |wpm| race.standings(wpm).iter().position(|racer| racer.is_you);
        assert_eq!(places(f64::from(bot)), Some(0));
        assert_eq!(places(f64::from(bot) - 1.0), Some(1));
        assert_eq!(
            [1, 2, 3, 4, 11, 22].map(ordinal),
            ["1st", "2nd", "3rd", "4th", "11th", "22nd"]
        );
    }

    #[test]
    fn test_parse_opponent() {
        for opponent in Opponent::all() {
            assert_eq!(opponent.name().parse(), Ok(opponent));
        }
        assert!("somebody".parse::<Opponent>().is_err());
    }
}
