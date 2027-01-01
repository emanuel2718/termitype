use super::*;
use crate::{assets, builders::lexicon_builder::Lexicon, common::quote, tracker::Tracker};
use std::time::{Duration, Instant};

fn evidence(config: &Config, summary: &Summary, badge: Badge) -> Evidence {
    let attempt = Attempt::capture(config, summary).unwrap();
    assert_eq!(attempt.targets, [badge]);
    attempt.evidence
}

#[test]
fn pulse_distinguishes_identical_graphs_and_counts_the_boundary_key_in_the_next_split() {
    let mut cfg = Config::default();
    cfg.change_mode(Mode::Time(30)).unwrap();
    let test = |early| {
        let text = "word ".repeat(80);
        let mut t = Tracker::new(text.clone(), cfg.current_mode());
        t.start_typing();
        let start = Instant::now() - Duration::from_secs(31);
        t.start_time = Some(start);
        for (i, key) in text.chars().take(302).enumerate() {
            let ms = match i {
                0..=101 => i * 97,
                102..=200 => 10_040 + (i - 102) * 100,
                201 if early => 19_999,
                201 => 20_000,
                _ => 20_140 + (i - 202) * 98,
            };
            t.end_time = Some(start + Duration::from_millis(ms as u64));
            t.type_char(key).unwrap();
        }
        t.end_time = None;
        assert!(t.check_completion());
        let s = t.summary();
        let run = evidence(&cfg, &s, Badge::Pulse);
        assert_eq!(run.speed(Badge::Pulse), 120.8);
        (s.snapshots.iter().copied().collect::<Vec<_>>(), run)
    };
    let (a, miss) = test(false);
    let (b, pass) = test(true);
    assert_eq!(a, b);
    assert_eq!(miss.splits(), Some([102, 99, 101]));
    assert_eq!(pass.splits(), Some([102, 100, 100]));
    let gap = Badge::Pulse.gap(&miss);
    assert_eq!(gap.describe(), "middle · 1 stroke short");
    assert!(!gap.is_close(Badge::Pulse));
    assert!(Badge::Pulse.gap(&pass).earned());
}

#[test]
fn an_unfinished_word_can_lose_credit_across_a_split() {
    let mut t = Tracker::new("three words here".into(), Mode::Time(30));
    t.start_typing();
    let start = Instant::now() - Duration::from_secs(31);
    t.start_time = Some(start);
    t.end_time = Some(start + Duration::from_secs(9));
    for ch in "thre".chars() {
        t.type_char(ch).unwrap();
    }
    t.end_time = Some(start + Duration::from_secs(10));
    t.type_char('x').unwrap();
    assert_eq!(t.current_split(), (2, -4));
    t.end_time = Some(start + Duration::from_secs(20));
    t.backspace().unwrap();
    assert_eq!(t.current_split(), (3, 4));
    t.end_time = None;
    assert!(t.check_completion());
    let mut cfg = Config::default();
    cfg.change_mode(Mode::Time(30)).unwrap();
    let run = evidence(&cfg, &t.summary(), Badge::Pulse);
    assert_eq!(run.splits(), Some([4, -4, 4]));
    assert_eq!(
        Badge::Pulse.gap(&run).describe(),
        "middle · 104 strokes short"
    );
}

#[derive(Clone, Copy)]
enum Input {
    Clean,
    Corrected,
    LeftWrong,
    Delete,
    DeleteWord,
    Ignored,
}

fn finish(text: &str, input: Input) -> Summary {
    let mut t = Tracker::new(
        text.to_owned(),
        Mode::Words(text.split_whitespace().count()),
    );
    let mut keys = text.chars();
    match input {
        Input::Clean => {}
        Input::Corrected | Input::LeftWrong => {
            t.type_char('~').unwrap();
            if matches!(input, Input::Corrected) {
                t.backspace().unwrap();
            } else {
                keys.next();
            }
        }
        Input::Delete | Input::DeleteWord => {
            t.type_char(keys.clone().next().unwrap()).unwrap();
            if matches!(input, Input::DeleteWord) {
                t.backspace_word().unwrap();
            } else {
                t.backspace().unwrap();
            }
        }
        Input::Ignored => {
            for c in keys.by_ref() {
                t.type_char(c).unwrap();
                if c == ' ' {
                    break;
                }
            }
            // A clean committed word cannot be reopened.
            t.backspace().unwrap();
            t.backspace_word().unwrap();
        }
    }
    for c in keys {
        t.type_char(c).unwrap();
    }
    assert!(t.is_complete() || t.check_completion());
    t.summary()
}

#[test]
fn seal_requires_a_single_pass_and_an_exact_draw_specific_deadline() {
    let mut cfg = Config::default();
    cfg.change_mode(Mode::Words(50)).unwrap();
    let text = "apple ".repeat(12) + &"pear ".repeat(38);
    let text = text.trim();
    assert_eq!(text.len(), 261);
    for (input, message) in [
        (Input::Clean, "earned"),
        (Input::Ignored, "earned"),
        (Input::Delete, "1 deletion"),
        (Input::DeleteWord, "1 deletion"),
        (Input::Corrected, "1 wrong key"),
        (Input::LeftWrong, "1 wrong key"),
    ] {
        let mut s = finish(text, input);
        s.elapsed_time = Duration::from_millis(31_320);
        let run = evidence(&cfg, &s, Badge::Seal);
        assert_eq!(Badge::Seal.gap(&run).describe(), message);
    }
    let mut s = finish(text, Input::Clean);
    s.elapsed_time = Duration::from_nanos(31_320_000_001);
    let run = evidence(&cfg, &s, Badge::Seal);
    assert_eq!(Badge::Seal.gap(&run).describe(), "0.01s over");
    s.completed_words = 49;
    assert!(Attempt::capture(&cfg, &s).is_none());
}

#[test]
fn quill_uses_each_actual_passage_and_allows_corrections() {
    let mut cfg = Config::default();
    cfg.change_mode(Mode::Quote(QuoteLength::Any)).unwrap();
    for language in assets::list_quotes() {
        cfg.change_language(language.clone());
        for q in quote::parse(assets::get_quotes(&language).unwrap()) {
            let chars = q.text.chars().count();
            if chars <= 300 {
                assert!(!Badge::Quill.matches(&cfg, chars));
                continue;
            }
            let limit = Duration::from_nanos(chars as u64 * 12_000_000_000 / 90);
            for input in [Input::Clean, Input::Corrected, Input::LeftWrong] {
                let mut s = finish(q.text, input);
                s.elapsed_time = limit;
                let run = evidence(&cfg, &s, Badge::Quill);
                assert!(
                    matches!(&run.trial, Some(Trial::Quill {language: lang,..}) if lang == &language)
                );
                let gap = Badge::Quill.gap(&run);
                if matches!(input, Input::LeftWrong) {
                    assert_eq!(gap.describe(), "1 word left wrong");
                } else {
                    assert!(gap.earned(), "{language}: {gap:?}");
                    s.elapsed_time += Duration::from_nanos(1);
                    let run = evidence(&cfg, &s, Badge::Quill);
                    assert_eq!(Badge::Quill.gap(&run).describe(), "0.01s over");
                }
            }
        }
    }
    cfg.change_language("code_rust".into());
    cfg.challenge = Some(Badge::Quill);
    let text = Lexicon::new(&cfg).unwrap().words;
    let mut s = finish(&text, Input::Clean);
    s.elapsed_time = Duration::from_secs(35);
    let run = evidence(&cfg, &s, Badge::Quill);
    assert!(matches!(run.trial, Some(Trial::Quill {language,..}) if language == "english"));
}

#[test]
fn prompt_only_uses_the_dedicated_exercise_and_keeps_overtime_finishes() {
    let mut cfg = Config::default();
    cfg.change_mode(Mode::Words(50)).unwrap();
    assert!(!Badge::Prompt.matches(&cfg, 300));
    cfg.challenge = Some(Badge::Prompt);
    assert_eq!(cfg.test_language(), "prompt");
    let text = Lexicon::new(&cfg).unwrap().words;
    assert_eq!(text.len(), 300);
    assert!(!Badge::Seal.matches(&cfg, 300));
    for (input, elapsed, message) in [
        (Input::Clean, 45_000, "earned"),
        (Input::Corrected, 45_000, "earned"),
        (Input::LeftWrong, 40_000, "1 word left wrong"),
        (Input::Clean, 45_240, "0.24s over"),
        (Input::LeftWrong, 45_240, "1 word left wrong · 0.24s over"),
    ] {
        let mut s = finish(&text, input);
        s.elapsed_time = Duration::from_millis(elapsed);
        let run = evidence(&cfg, &s, Badge::Prompt);
        assert_eq!(Badge::Prompt.gap(&run).describe(), message);
    }
}

#[test]
fn trials_require_a_fresh_saved_test_and_the_right_settings() {
    for badge in Badge::TRIALS {
        let mut cfg = Config::default();
        cfg.challenge = Some(badge);
        let lexicon = Lexicon::new(&cfg).unwrap();
        let mut s = if badge == Badge::Pulse {
            Summary {
                is_completed: true,
                ..Summary::default()
            }
        } else {
            finish(&lexicon.words, Input::Clean)
        };
        s.elapsed_time = Duration::from_secs(30);
        assert!(Attempt::capture(&cfg, &s).is_some());
        s.total_paused_time = Duration::from_nanos(1);
        assert!(Attempt::capture(&cfg, &s).is_none());
        s.total_paused_time = Duration::ZERO;
        cfg.toggle(&Setting::SaveResults).unwrap();
        assert!(Attempt::capture(&cfg, &s).is_none());
        cfg.toggle(&Setting::SaveResults).unwrap();
        cfg.challenge = None;
        cfg.use_own_words(lexicon.words);
        assert!(Attempt::capture(&cfg, &s).is_none());
        if matches!(badge, Badge::Pulse | Badge::Seal) {
            cfg.change_mode(badge.mode()).unwrap();
            for setting in [Setting::Punctuation, Setting::Numbers, Setting::Symbols] {
                cfg.toggle(&setting).unwrap();
                assert!(Attempt::capture(&cfg, &s).is_none());
                cfg.toggle(&setting).unwrap();
            }
            cfg.change_language("english_5k".into());
            assert!(Attempt::capture(&cfg, &s).is_none());
        }
    }
}
