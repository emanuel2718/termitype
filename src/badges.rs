//! A grade describes this run. A badge keeps the first run that met an exact rule.
//! Only the four skills count towards completing the case.
#[cfg(test)]
mod trial_tests;
mod trials;

use crate::{
    config::{Config, Mode, Setting},
    constants::DEFAULT_LANGUAGE,
    quotes::QuoteLength,
    tracker::Summary,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, str::FromStr};
pub use trials::{Gap, Trial};

pub const RULE_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Badge {
    #[default]
    Bolt,
    Iris,
    Shift,
    Anchor,
    OneK,
    Zero,
    Rocket,
    Endurance,
    Eclipse,
    Pulse,
    Seal,
    Quill,
    Prompt,
}

impl Badge {
    pub const SKILLS: [Self; 4] = [Self::Bolt, Self::Iris, Self::Shift, Self::Anchor];
    pub const FEATS: [Self; 5] = [
        Self::OneK,
        Self::Zero,
        Self::Rocket,
        Self::Endurance,
        Self::Eclipse,
    ];

    pub const TRIALS: [Self; 4] = [Self::Pulse, Self::Seal, Self::Quill, Self::Prompt];
    const ROWS: [&'static [Self]; 3] = [&Self::SKILLS, &Self::FEATS, &Self::TRIALS];

    pub fn all() -> impl Iterator<Item = Self> {
        Self::ROWS.into_iter().flatten().copied()
    }

    fn row(self) -> usize {
        Self::ROWS
            .iter()
            .position(|row| row.contains(&self))
            .unwrap()
    }

    pub fn is_trial(self) -> bool {
        Self::TRIALS.contains(&self)
    }

    /// The stable key in SQLite, on the command line and in the config file.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Bolt => "bolt",
            Self::Iris => "iris",
            Self::Shift => "shift",
            Self::Anchor => "anchor",
            Self::OneK => "1k",
            Self::Zero => "zero",
            Self::Rocket => "rocket",
            Self::Endurance => "120x120",
            Self::Eclipse => "eclipse",
            Self::Pulse => "pulse",
            Self::Seal => "seal",
            Self::Quill => "quill",
            Self::Prompt => "prompt",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Bolt => "Bolt",
            Self::Iris => "Iris",
            Self::Shift => "Shift",
            Self::Anchor => "Anchor",
            Self::OneK => "1K",
            Self::Zero => "Zero",
            Self::Rocket => "Rocket",
            Self::Endurance => "120×120",
            Self::Eclipse => "Eclipse",
            Self::Pulse => "Pulse",
            Self::Seal => "Seal",
            Self::Quill => "Quill",
            Self::Prompt => "Prompt",
        }
    }

    /// The test to start when the badge is chosen explicitly.
    pub const fn mode(self) -> Mode {
        match self {
            Self::Bolt | Self::Rocket | Self::Eclipse => Mode::Time(15),
            Self::Anchor | Self::Endurance => Mode::Time(120),
            Self::Iris | Self::Shift | Self::OneK | Self::Zero => Mode::Time(60),
            Self::Pulse => Mode::Time(30),
            Self::Seal | Self::Prompt => Mode::Words(50),
            Self::Quill => Mode::Quote(QuoteLength::Long),
        }
    }

    pub(crate) fn test_label(self) -> String {
        match self.mode() {
            Mode::Time(seconds) => format!("{seconds}s"),
            Mode::Words(_) if self == Self::Prompt => "300 chars".into(),
            Mode::Words(count) => format!("{count} words"),
            Mode::Quote(_) => "long quote".into(),
        }
    }

    pub const fn wpm(self) -> u32 {
        match self {
            Self::Bolt | Self::Endurance | Self::Pulse => 120,
            Self::Iris => 70,
            Self::Shift | Self::Prompt => 80,
            Self::Anchor | Self::Quill => 90,
            Self::Seal => 100,
            Self::OneK => 200,
            Self::Zero => 150,
            Self::Rocket => 250,
            Self::Eclipse => 300,
        }
    }

    pub const fn punctuation(self) -> bool {
        matches!(self, Self::Shift)
    }

    /// Only the original timed badges use a single stroke threshold.
    /// Rocket needs 313, even though 312 is already displayed as 250 WPM.
    pub fn strokes(self) -> Option<u32> {
        match self.mode() {
            Mode::Time(secs) if self != Self::Pulse => {
                Some((self.wpm() * secs as u32).div_ceil(12))
            }
            _ => None,
        }
    }

    pub(crate) fn target(self) -> String {
        match self {
            Self::OneK => "1,000 strokes".into(),
            Self::Pulse => "100 strokes".into(),
            Self::Prompt => "45s or less".into(),
            _ => format!("{} wpm", self.wpm()),
        }
    }

    pub fn short_rule(self) -> String {
        match self {
            Self::Iris | Self::Zero => format!("{} clean", self.target()),
            Self::Shift => format!("{} · 99%", self.target()),
            Self::Pulse => "100 each 10s".into(),
            Self::Seal => "100 wpm · no edits".into(),
            Self::Quill => "90 wpm · exact".into(),
            Self::Prompt => "45s · exact".into(),
            _ => self.target(),
        }
    }

    /// A self-contained rule for the case and the back of a small banner.
    pub(crate) fn compact_rule(self) -> String {
        match self {
            Self::Zero | Self::Iris => {
                format!("{} · {} · no errors", self.target(), self.test_label())
            }
            Self::Shift => format!("{} · {} · 99% punct.", self.target(), self.test_label()),
            Self::Pulse => "100 strokes per 10s · 30s".into(),
            Self::Seal => "100 wpm · 50w · no edits".into(),
            Self::Quill => "90 wpm · long quote · exact".into(),
            Self::Prompt => "300 chars · 45s · exact".into(),
            _ => format!("{} in {}", self.target(), self.test_label()),
        }
    }

    pub fn rule(self) -> String {
        let extra = match self {
            Self::Pulse => return "100 net strokes every 10s · 30s".into(),
            Self::Seal => return "100 wpm · 50 words · no errors or deletions".into(),
            Self::Quill => return "90 wpm · long quote · finish clean".into(),
            Self::Prompt => return "300 chars · 45s or less · finish clean".into(),
            Self::Iris | Self::Zero => " · no wrong keys",
            Self::Shift => " · 99% · punctuation",
            _ => "",
        };
        format!("{} · {}{extra}", self.target(), self.test_label())
    }

    pub fn discipline(self) -> &'static str {
        match self {
            Self::Bolt | Self::Rocket | Self::Eclipse => "sprint",
            Self::Iris | Self::Zero => "precision",
            Self::Shift => "punctuation",
            Self::Anchor | Self::Endurance => "endurance",
            Self::OneK => "one minute",
            Self::Pulse => "splits pace",
            Self::Seal => "words first pass",
            Self::Quill => "long quote",
            Self::Prompt => "terminal syntax",
        }
    }

    /// The setting alone cannot tell us the length of a quote drawn under Any.
    pub fn matches(self, config: &Config, chars: usize) -> bool {
        if config.has_own_words() {
            return false;
        }
        match self {
            Self::Quill => {
                matches!(
                    config.current_mode(),
                    Mode::Quote(QuoteLength::Any | QuoteLength::Long)
                ) && QuoteLength::Long.includes_chars(chars)
            }
            Self::Prompt => config.challenge == Some(self) && chars == 300,
            _ => {
                config.current_mode() == self.mode()
                    && config.language_name() == DEFAULT_LANGUAGE
                    && config.adds(Setting::Punctuation) == self.punctuation()
                    && !config.adds(Setting::Numbers)
                    && !config.adds(Setting::Symbols)
            }
        }
    }

    pub fn gap(self, run: &Evidence) -> Gap {
        let Some(target) = self.strokes() else {
            return run
                .trial
                .as_ref()
                .map_or(Gap::Unavailable, |trial| trial.gap(self, run));
        };
        let excess = match self {
            Self::Iris | Self::Zero => run.errors,
            // correct / (correct + wrong) >= 99 / 100 iff correct >= 99 * wrong.
            Self::Shift => run.errors.saturating_sub(run.correct / 99),
            _ => 0,
        };
        Gap::Timed {
            excess,
            missing: target.saturating_sub(run.strokes),
        }
    }
}

impl FromStr for Badge {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::all()
            .find(|badge| {
                badge.id().eq_ignore_ascii_case(name) || badge.name().eq_ignore_ascii_case(name)
            })
            .ok_or_else(|| format!("unknown badge '{name}'"))
    }
}

/// A missed threshold and a test that could not qualify have different
/// explanations. Keep the values numeric so narrow terminals can abbreviate them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Miss {
    Target(Gap),
    Ineligible(&'static str),
}

impl Miss {
    pub fn describe(self) -> String {
        match self {
            Self::Target(gap) => gap.describe(),
            Self::Ineligible(reason) => reason.to_owned(),
        }
    }

    pub fn compact(self) -> String {
        match self {
            Self::Target(gap) => gap.compact(),
            Self::Ineligible(reason) => reason.to_owned(),
        }
    }
}

/// Only aggregate counters and a tiny trace, never words, keys or a replay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Evidence {
    pub strokes: u32,
    pub correct: u32,
    pub errors: u32,
    /// Cumulative correct speed at twelve equal intervals, in units of 2 WPM.
    pub pace: Vec<u8>,
    pub trial: Option<Trial>,
}

impl Evidence {
    pub fn accuracy(&self) -> f64 {
        100.0 * f64::from(self.correct)
            / (f64::from(self.correct) + f64::from(self.errors)).max(1.0)
    }

    pub fn trace(&self, limit: usize) -> String {
        let speeds: Vec<_> = self.pace.iter().copied().map(f64::from).collect();
        crate::share::bars(&speeds, limit)
    }

    pub fn speed(&self, badge: Badge) -> f64 {
        let elapsed = badge
            .mode()
            .duration()
            .or_else(|| self.trial.as_ref()?.elapsed());
        elapsed
            .filter(|duration| !duration.is_zero())
            .map_or(0.0, |duration| {
                f64::from(self.strokes) * 12.0 / duration.as_secs_f64()
            })
    }
}

#[derive(Clone, Debug)]
pub struct Attempt {
    pub evidence: Evidence,
    /// The most exceptional simultaneous award is the one revealed on the results.
    pub targets: Vec<Badge>,
}

impl Attempt {
    /// Called only for saveable tests, after the practice, repeat and AFK checks.
    pub fn capture(config: &Config, summary: &Summary) -> Option<Self> {
        if !config.can_save_results()
            || !summary.is_completed
            || !summary.total_paused_time.is_zero()
            || config.has_own_words()
            || summary.elapsed_time.is_zero()
            || match config.current_mode() {
                Mode::Time(seconds) => {
                    summary.elapsed_time != std::time::Duration::from_secs(seconds as u64)
                }
                Mode::Words(count) => {
                    count != summary.total_words || count != summary.completed_words
                }
                Mode::Quote(_) => {
                    summary.total_words == 0 || summary.completed_words != summary.total_words
                }
            }
        {
            return None;
        }
        use Badge::*;
        let targets: Vec<_> = [Eclipse, Rocket, OneK, Zero, Endurance]
            .into_iter()
            .chain(Badge::SKILLS)
            .chain(Badge::TRIALS)
            .filter(|badge| badge.matches(config, summary.total_chars))
            .collect();
        let target = *targets.first()?;
        let samples = &summary.snapshots;
        let pace = samples
            .iter()
            .enumerate()
            .filter_map(|(i, wpm)| {
                let n = samples.len();
                ((i + 1) * 12 / n > i * 12 / n).then(|| (wpm * 0.5).round() as u8)
            })
            .collect();
        let evidence = Evidence {
            strokes: summary.counted_strokes as u32,
            correct: summary.correct_chars as u32,
            errors: summary.total_errors as u32,
            pace,
            trial: Trial::capture(target, config, summary),
        };
        Some(Self { evidence, targets })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub earned: bool,
    pub version: u32,
    pub date: String,
    pub evidence: Evidence,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Collection(pub BTreeMap<Badge, Entry>);

impl Collection {
    pub fn earned(&self, badge: Badge) -> bool {
        self.0.get(&badge).is_some_and(|entry| entry.earned)
    }

    pub fn completed(&self) -> usize {
        Badge::SKILLS
            .iter()
            .filter(|&&badge| self.earned(badge))
            .count()
    }
}

/// What changes when the results are saved, including when saving has to wait.
#[derive(Default)]
pub struct Awards {
    pub collection: Collection,
    pub unlocked: Vec<Badge>,
    /// Unfinished badges for which this save set a new closest attempt.
    pub(crate) improved: Vec<Badge>,
}

/// Selection survives closing Stats. The reveal, flip and copy preview belong to
/// exactly one test and must never follow the typist into the next one.
#[derive(Default)]
pub struct BadgeState {
    pub collection: Collection,
    pub selected: Badge,
    pub result: BadgeResult,
    /// The two optional groups share the lower row. Remember where the typist
    /// left each group, including the last one visible below Skills.
    remembered: [Option<Badge>; 3],
    trials_visible: bool,
    /// A proposed replacement. The banner stays untouched until confirmation.
    pub(crate) slot: Option<usize>,
}

impl BadgeState {
    pub(crate) fn focus(&mut self, badge: Badge) {
        self.slot = None;
        if !Badge::SKILLS.contains(&badge) {
            self.trials_visible = badge.is_trial();
        }
        self.selected = badge;
        self.remembered[badge.row()] = Some(badge);
    }

    pub(crate) fn shows_trials(&self) -> bool {
        self.selected.is_trial() || (Badge::SKILLS.contains(&self.selected) && self.trials_visible)
    }

    pub(crate) fn select_row(&mut self, next: bool) {
        if self.slot.is_some() {
            return;
        }
        let current = self.selected.row();
        let rows = Badge::ROWS;
        let target = (current + if next { 1 } else { rows.len() - 1 }) % rows.len();
        self.remembered[current] = Some(self.selected);
        let badge = self.remembered[target].unwrap_or_else(|| {
            let row = rows[current];
            let i = row
                .iter()
                .position(|&entry| entry == self.selected)
                .unwrap();
            // On the first visit, project the center onto the new group.
            let to = rows[target];
            to[(2 * i + 1) * to.len() / (2 * row.len())]
        });
        self.focus(badge);
    }

    pub(crate) fn select(&mut self, next: bool) {
        if let Some(slot) = &mut self.slot {
            *slot = (*slot + if next { 1 } else { 2 }) % 3;
            return;
        }
        let group = Badge::ROWS[self.selected.row()];
        let index = group.iter().position(|&b| b == self.selected).unwrap();
        let step = if next { 1 } else { group.len() - 1 };
        self.focus(group[(index + step) % group.len()]);
    }
}

#[derive(Default)]
pub struct BadgeResult {
    pub unlocked: Vec<Badge>,
    pub attempt: Option<Attempt>,
    pub(crate) improved: Vec<Badge>,
    pub flipped: bool,
    /// Keep the exact text the user approved, even if a pending save completes.
    pub preview: Option<String>,
}

/// Shown only if it is a name the typist deliberately supplied. Never read
/// a username or hostname for a banner.
pub fn banner_name(input: &str) -> Result<String, String> {
    use unicode_width::UnicodeWidthStr;
    let name = input.trim();
    if name.width() > 24
        || name.chars().count() > 24
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || "._- ".contains(c))
    {
        return Err("use up to 24 columns of letters, numbers, spaces, . _ or -".into());
    }
    Ok(name.to_string())
}

pub fn goal(input: &str) -> Result<Option<Badge>, String> {
    if input.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    input.parse().map(Some)
}

/// Order is significant. A manual swap never costs somebody an existing pin.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pins(Vec<Badge>);

impl FromStr for Pins {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut pins = Vec::new();
        if !text.eq_ignore_ascii_case("none") {
            for part in text.split(',') {
                let badge = part.trim().parse()?;
                if pins.len() == 3 || pins.contains(&badge) {
                    return Err("choose up to three different badges".into());
                }
                pins.push(badge);
            }
        }
        Ok(Self(pins))
    }
}

impl Pins {
    pub fn value(&self) -> String {
        if self.0.is_empty() {
            return "none".into();
        }
        self.0.iter().map(|b| b.id()).collect::<Vec<_>>().join(",")
    }

    pub fn visible(&self, book: &Collection) -> Vec<Badge> {
        self.0.iter().copied().filter(|&b| book.earned(b)).collect()
    }

    /// With no slot, add to the end or unpin. A numbered slot is an explicit
    /// request to exchange positions or replace the badge already there.
    pub fn change(
        &self,
        badge: Badge,
        slot: Option<usize>,
        book: &Collection,
    ) -> Result<Self, &'static str> {
        if !book.earned(badge) {
            return Err("earn this badge before pinning it");
        }
        let mut pins = self.visible(book);
        let previous = pins.iter().position(|&b| b == badge);
        match (previous, slot) {
            (Some(i), Some(j)) if j < pins.len() => pins.swap(i, j),
            (Some(i), Some(_)) => {
                pins.remove(i);
                pins.push(badge);
            }
            (Some(i), None) => {
                pins.remove(i);
            }
            (None, Some(i)) if i < pins.len() => pins[i] = badge,
            (None, _) if pins.len() < 3 => pins.push(badge),
            _ => return Err("all three pinned · choose a slot to replace"),
        }
        Ok(Self(pins))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn badge_navigation_wraps_within_a_row_and_returns_to_the_same_column() {
        use Badge::*;
        for (badge, above) in Badge::FEATS
            .into_iter()
            .zip([Bolt, Iris, Shift, Shift, Anchor])
        {
            let mut state = BadgeState::default();
            state.focus(badge);
            state.select_row(false);
            assert_eq!(state.selected, above);
            state.select_row(true);
            assert_eq!(state.selected, badge);
        }
        let mut state = BadgeState::default();
        assert!(!state.shows_trials());
        state.select(false);
        assert_eq!(state.selected, Anchor);
        state.select_row(true);
        assert_eq!(state.selected, Eclipse);
        state.select(true);
        assert_eq!(state.selected, OneK);
        state.select_row(true);
        assert_eq!(state.selected, Pulse);
        state.select(false);
        assert_eq!(state.selected, Prompt);
        state.select_row(true);
        assert_eq!(state.selected, Anchor);
        assert!(state.shows_trials());
        state.select_row(false);
        assert_eq!(state.selected, Prompt);
        state.select_row(false);
        assert_eq!(state.selected, OneK);
        assert!(!state.shows_trials());
        state.select_row(false);
        assert_eq!(state.selected, Anchor);
    }

    #[test]
    fn badge_boundaries_use_whole_counted_strokes() {
        for (badge, target) in Badge::all().zip([150, 350, 400, 900, 1000, 750, 313, 1200, 375]) {
            assert_eq!(badge.strokes(), Some(target));
            let run = |strokes| Evidence {
                strokes,
                correct: strokes,
                ..Evidence::default()
            };
            assert_eq!(badge.gap(&run(target - 1)).describe(), "1 stroke short");
            assert!(badge.gap(&run(target)).earned());
            assert!(badge.gap(&run(target + 1)).earned());
            assert_eq!(badge.id().parse(), Ok(badge));
        }
    }

    #[test]
    fn a_badge_hint_requires_one_close_condition() {
        for (missing, excess, close) in [
            (0, 0, false),
            (7, 0, true),
            (8, 0, false),
            (0, 1, true),
            (0, 2, false),
            (1, 1, false),
        ] {
            assert_eq!(Gap::Timed { missing, excess }.is_close(Badge::Iris), close);
        }
        let both = Gap::Timed {
            missing: 16,
            excess: 1,
        };
        assert_eq!(both.describe(), "16 strokes short · 1 error over");
        assert_eq!(both.compact(), "−16 +1err");
    }

    #[test]
    fn badge_precision_includes_corrected_errors_and_never_rounds_up() {
        let mut run = Evidence {
            strokes: 1000,
            correct: 1000,
            errors: 1,
            ..Evidence::default()
        };
        assert!(Badge::OneK.gap(&run).earned());
        assert!(!Badge::Zero.gap(&run).earned());
        assert!(!Badge::Iris.gap(&run).earned());
        run.errors = 10;
        run.correct = 990;
        assert!(Badge::Shift.gap(&run).earned());
        run.correct = 989;
        assert!(!Badge::Shift.gap(&run).earned());
    }

    #[test]
    fn badge_pins_only_show_earned_entries_and_never_replace_a_pin_implicitly() {
        use Badge::*;
        let mut book = Collection::default();
        for badge in [OneK, Iris, Anchor, Shift] {
            book.0.insert(
                badge,
                Entry {
                    earned: true,
                    version: RULE_VERSION,
                    date: "2026-12-31".into(),
                    evidence: Evidence::default(),
                },
            );
        }
        let pins = "rocket,1k".parse::<Pins>().unwrap();
        assert_eq!(pins.visible(&book), [OneK]);
        assert!(pins.change(Bolt, None, &book).is_err());
        let pins = pins
            .change(Iris, None, &book)
            .unwrap()
            .change(Anchor, None, &book)
            .unwrap();
        assert_eq!(pins.value(), "1k,iris,anchor");
        assert!(pins.change(Shift, None, &book).is_err());
        let pins = pins.change(OneK, Some(1), &book).unwrap();
        assert_eq!(pins.value(), "iris,1k,anchor");
        assert_eq!(pins.change(OneK, Some(1), &book), Ok(pins.clone()));
        let pins = pins.change(Shift, Some(0), &book).unwrap();
        assert_eq!(pins.value(), "shift,1k,anchor");
        let pins = pins.change(Shift, None, &book).unwrap();
        assert_eq!(pins.value(), "1k,anchor");
        assert_eq!("none".parse::<Pins>().unwrap().value(), "none");
        for bad in ["", "bolt,bolt", "1k,iris,anchor,zero", "silver"] {
            assert!(bad.parse::<Pins>().is_err());
        }
    }

    #[test]
    fn badge_names_fit_the_whole_share_preview() {
        assert_eq!(
            banner_name("  abc_2.0-名字 "),
            Ok("abc_2.0-名字".to_string())
        );
        assert!(banner_name(&"字".repeat(12)).is_ok());
        assert!(banner_name(&"字".repeat(13)).is_err());
        for bad in ["a\nb", "foo\x1b[0m", "a\u{202e}b", "a@host", "../x"] {
            assert!(banner_name(bad).is_err());
        }
    }

    #[test]
    fn badge_eligibility_checks_the_whole_run() {
        let mut cfg = Config::default();
        cfg.change_mode(Mode::Time(60)).unwrap();
        let mut summary = Summary {
            elapsed_time: Duration::from_secs(60),
            is_completed: true,
            ..Summary::default()
        };
        for speed in 1..=60 {
            summary.snapshots.push(f64::from(speed * 2));
        }
        let attempt = Attempt::capture(&cfg, &summary).unwrap();
        assert_eq!(attempt.targets, [Badge::OneK, Badge::Zero, Badge::Iris]);
        assert_eq!(
            attempt.evidence.pace,
            (5..=60).step_by(5).collect::<Vec<_>>()
        );
        cfg.toggle(&Setting::SaveResults).unwrap();
        assert!(Attempt::capture(&cfg, &summary).is_none());
        cfg.toggle(&Setting::SaveResults).unwrap();
        summary.is_completed = false;
        assert!(Attempt::capture(&cfg, &summary).is_none());
        summary.is_completed = true;
        summary.total_paused_time = Duration::from_nanos(1);
        assert!(Attempt::capture(&cfg, &summary).is_none());
        summary.total_paused_time = Duration::ZERO;
        summary.elapsed_time -= Duration::from_millis(1);
        assert!(Attempt::capture(&cfg, &summary).is_none());
        summary.elapsed_time = Duration::from_secs(60);
        for setting in [Setting::Numbers, Setting::Symbols] {
            cfg.toggle(&setting).unwrap();
            assert!(Attempt::capture(&cfg, &summary).is_none());
            cfg.toggle(&setting).unwrap();
        }
        cfg.toggle(&Setting::Punctuation).unwrap();
        assert_eq!(
            Attempt::capture(&cfg, &summary).unwrap().targets,
            [Badge::Shift]
        );
        cfg.change_language("chinese".to_owned());
        assert!(Attempt::capture(&cfg, &summary).is_none());
        cfg.use_own_words("a b c".into());
        assert!(Attempt::capture(&cfg, &summary).is_none());
    }
}
