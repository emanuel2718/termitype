//! Proof that cannot be reconstructed from rounded WPM or the speed graph.
use super::{Badge, Config, Evidence, Summary};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trial {
    Pulse {
        checkpoints: [u32; 2],
    },
    Seal {
        elapsed: Duration,
        chars: u32,
        deletions: u32,
    },
    Quill {
        elapsed: Duration,
        chars: u32,
        unclean: u32,
        language: String,
    },
    Prompt {
        elapsed: Duration,
        unclean: u32,
    },
}

impl Trial {
    pub(super) fn capture(badge: Badge, config: &Config, summary: &Summary) -> Option<Self> {
        let elapsed = summary.elapsed_time;
        let chars = summary.total_chars as u32;
        let unclean = summary.unclean_words as u32;
        match badge {
            Badge::Pulse => Some(Self::Pulse {
                checkpoints: summary.checkpoints.map(|n| n as u32),
            }),
            Badge::Seal => Some(Self::Seal {
                elapsed,
                chars,
                deletions: summary.backspaces as u32,
            }),
            Badge::Quill => Some(Self::Quill {
                elapsed,
                chars,
                unclean,
                language: config.test_language(),
            }),
            Badge::Prompt => Some(Self::Prompt { elapsed, unclean }),
            _ => None,
        }
    }

    pub(crate) fn elapsed(&self) -> Option<Duration> {
        match self {
            Self::Pulse { .. } => None,
            Self::Seal { elapsed, .. }
            | Self::Quill { elapsed, .. }
            | Self::Prompt { elapsed, .. } => Some(*elapsed),
        }
    }

    pub(crate) fn clock(&self) -> String {
        self.elapsed().map_or_else(|| "30s".to_owned(), hundredths)
    }

    pub(super) fn gap(&self, badge: Badge, run: &Evidence) -> Gap {
        match (badge, self) {
            (Badge::Pulse, Self::Pulse { .. }) => {
                let short = run.splits().unwrap().map(|gain| (100 - gain).max(0) as u64);
                Gap::Pulse { short }
            }
            (
                Badge::Seal,
                Self::Seal {
                    elapsed,
                    chars,
                    deletions,
                },
            ) => {
                // A correction already includes the wrong key. Give the typist
                // the original cause, without charging twice for fixing it.
                let (count, fault) = if run.errors > 0 {
                    (run.errors, Fault::Key)
                } else if *deletions > 0 {
                    (*deletions, Fault::Deletion)
                } else {
                    (u32::from(*chars != run.strokes), Fault::Word)
                };
                Gap::Finish {
                    count,
                    fault,
                    over: overtime(*elapsed, *chars, badge.wpm()),
                }
            }
            (
                Badge::Quill,
                Self::Quill {
                    elapsed,
                    chars,
                    unclean,
                    ..
                },
            ) => Gap::Finish {
                count: (*unclean).max(u32::from(*chars != run.strokes)),
                fault: Fault::Word,
                over: overtime(*elapsed, *chars, badge.wpm()),
            },
            (Badge::Prompt, Self::Prompt { elapsed, unclean }) => Gap::Finish {
                count: (*unclean).max(u32::from(run.strokes != 300)),
                fault: Fault::Word,
                over: elapsed.saturating_sub(Duration::from_secs(45)),
            },
            _ => Gap::Unavailable,
        }
    }
}

/// Keep the finish time consistent with the margin. Even a 1 ns miss must
/// never display as a qualifying time or as zero seconds over.
fn hundredths(duration: Duration) -> String {
    let n = duration.as_nanos().div_ceil(10_000_000);
    format!("{}.{:02}s", n / 100, n % 100)
}

/// A clean finish counts the entire draw. Use that length to explain the time
/// independently of any words left wrong. Floor the deadline to the last
/// qualifying nanosecond. A rounded WPM display never decides an award.
fn overtime(elapsed: Duration, chars: u32, wpm: u32) -> Duration {
    let deadline = u128::from(chars) * 12_000_000_000 / u128::from(wpm);
    elapsed.saturating_sub(Duration::from_nanos(deadline as u64))
}

impl Evidence {
    /// A mistake in a partial word can make net progress negative.
    pub fn splits(&self) -> Option<[i64; 3]> {
        let Trial::Pulse { checkpoints } = self.trial.as_ref()? else {
            return None;
        };
        let [first, second] = checkpoints.map(i64::from);
        Some([first, second - first, i64::from(self.strokes) - second])
    }

    pub(crate) fn split_label(&self, separator: &str) -> Option<String> {
        let [a, b, c] = self.splits()?;
        Some(format!("{a}{separator}{b}{separator}{c}"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Key,
    Deletion,
    Word,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    Timed {
        excess: u32,
        missing: u32,
    },
    Pulse {
        short: [u64; 3],
    },
    Finish {
        count: u32,
        fault: Fault,
        over: Duration,
    },
    Unavailable,
}

impl Gap {
    /// Compare whole attempts at the same badge. Earlier attempts win ties.
    /// For Pulse, minimize total lost credit, then the worst individual split.
    pub(crate) fn rank(self) -> (u64, u128) {
        match self {
            Self::Timed { excess, missing } => (excess.into(), missing.into()),
            Self::Pulse { short } => (short.iter().sum(), short.into_iter().max().unwrap().into()),
            Self::Finish { count, over, .. } => (count.into(), over.as_nanos()),
            Self::Unavailable => (u64::MAX, u128::MAX),
        }
    }

    pub fn earned(self) -> bool {
        self.rank() == (0, 0)
    }

    /// Ordinary runs can hint at a single narrow miss on a skill or rare
    /// feat. Trial misses belong in the case or on a deliberately chosen goal.
    pub(crate) fn is_close(self, badge: Badge) -> bool {
        match self {
            Self::Timed {
                missing: 0,
                excess: 1,
            } => true,
            Self::Timed {
                missing: n,
                excess: 0,
            } => n > 0 && badge.strokes().is_some_and(|target| n <= target / 50),
            _ => false,
        }
    }

    pub fn describe(self) -> String {
        self.label(false)
    }

    pub(crate) fn compact(self) -> String {
        self.label(true)
    }

    fn label(self, compact: bool) -> String {
        if self.earned() {
            return "earned".into();
        }
        match self {
            Self::Timed {
                missing: m,
                excess: n,
            } => {
                let strokes = if m == 1 { "stroke" } else { "strokes" };
                let errors = if n == 1 { "error" } else { "errors" };
                match (m, n, compact) {
                    (0, n, true) => format!("+{n} err"),
                    (m, 0, true) => format!("−{m}"),
                    (m, n, true) => format!("−{m} +{n}err"),
                    (0, n, _) => format!("{n} {errors} over"),
                    (m, 0, _) => format!("{m} {strokes} short"),
                    _ => format!("{m} {strokes} short · {n} {errors} over"),
                }
            }
            Self::Pulse { short } => {
                let worst = short.into_iter().max().unwrap();
                let i = short.iter().position(|&n| n == worst).unwrap();
                let name = ["first", "middle", "last"][i];
                if compact {
                    format!("{name} −{worst}")
                } else {
                    let unit = if worst == 1 { "stroke" } else { "strokes" };
                    format!("{name} · {worst} {unit} short")
                }
            }
            Self::Finish { count, fault, over } => {
                let problem = match (fault, compact) {
                    (Fault::Key, true) => format!("{count} err"),
                    (Fault::Deletion, true) => format!("{count} del"),
                    (Fault::Word, true) => format!("{count} wrong"),
                    (Fault::Key, false) => {
                        format!("{count} wrong key{}", if count == 1 { "" } else { "s" })
                    }
                    (Fault::Deletion, false) => {
                        format!("{count} deletion{}", if count == 1 { "" } else { "s" })
                    }
                    (Fault::Word, false) => format!(
                        "{count} word{} left wrong",
                        if count == 1 { "" } else { "s" }
                    ),
                };
                if over.is_zero() {
                    return problem;
                }
                let time = hundredths(over);
                match (count, compact) {
                    (0, true) => format!("+{time}"),
                    (0, false) => format!("{time} over"),
                    (_, true) => format!("{problem} +{time}"),
                    (_, false) => format!("{problem} · {time} over"),
                }
            }
            Self::Unavailable => "fresh test needed".into(),
        }
    }
}
