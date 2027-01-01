//! The first qualifying run, or the closest single attempt until then.
//! At most one row per badge, even for somebody who has typed for years.
use super::Db;
use crate::{
    badges::{Attempt, Awards, Badge, Collection, Entry, Evidence, RULE_VERSION},
    error::AppResult,
};
use rusqlite::{Connection, params};

impl Db {
    pub(super) fn create_badges(conn: &Connection) -> AppResult<()> {
        conn.execute(
            "CREATE TABLE IF NOT EXISTS badge_records (
                badge TEXT PRIMARY KEY,
                version INTEGER NOT NULL,
                result_id INTEGER NOT NULL REFERENCES results(id) ON DELETE CASCADE,
                earned INTEGER NOT NULL,
                strokes INTEGER NOT NULL,
                correct_keys INTEGER NOT NULL,
                pace BLOB NOT NULL,
                trial TEXT
             )",
            [],
        )?;
        if !conn.column_exists(Some("main"), "badge_records", "trial")? {
            conn.execute("ALTER TABLE badge_records ADD COLUMN trial TEXT", [])?;
        }
        Ok(())
    }

    pub(crate) fn badges(&self) -> AppResult<Collection> {
        let mut book = Collection::default();
        // An older database may still be read-only or waiting for its writer.
        // Keep errors for an existing table visible.
        if !self.conn.table_exists(Some("main"), "badge_records")? {
            return Ok(book);
        }
        let mut query = self.conn.prepare(
            "SELECT b.*, r.error_count, date(r.created_at, 'localtime') AS local_date
             FROM badge_records b JOIN results r ON r.id = b.result_id",
        )?;
        // A read-only v7 file has all the original evidence and no trial column.
        let trial = query.column_index("trial").ok();
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get("badge")?;
            // Leave badges from a newer version alone.
            let Ok(badge) = name.parse::<Badge>() else {
                continue;
            };
            let proof: Option<String> = match trial {
                Some(i) if badge.is_trial() => row.get(i)?,
                _ => None,
            };
            book.0.insert(
                badge,
                Entry {
                    version: row.get("version")?,
                    earned: row.get("earned")?,
                    evidence: Evidence {
                        strokes: row.get("strokes")?,
                        correct: row.get("correct_keys")?,
                        errors: row.get("error_count")?,
                        pace: row.get("pace")?,
                        trial: proof.as_deref().map(serde_json::from_str).transpose()?,
                    },
                    date: row.get("local_date")?,
                },
            );
        }
        Ok(book)
    }

    /// Only called inside the transaction that has just inserted this result.
    /// The writer lock makes the decision and the update indivisible across instances.
    pub(super) fn save_badges(&self, id: i64, attempt: &Attempt) -> AppResult<Awards> {
        // Opening an older file may have deferred its upgrade due to another writer.
        Self::create_badges(&self.conn)?;
        let prior = self.badges()?;
        let mut unlocked = Vec::new();
        let mut improved = Vec::new();
        let run = &attempt.evidence;
        for &badge in &attempt.targets {
            let gap = badge.gap(run);
            if let Some(old) = prior.0.get(&badge)
                && (old.earned
                    || old.version > RULE_VERSION
                    || old.version == RULE_VERSION && badge.gap(&old.evidence).rank() <= gap.rank())
            {
                continue;
            }
            self.conn.execute(
                "INSERT INTO badge_records (badge, version, result_id, earned, strokes, correct_keys, pace, trial)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(badge) DO UPDATE SET version=excluded.version, result_id=excluded.result_id,
                    earned=excluded.earned, strokes=excluded.strokes, correct_keys=excluded.correct_keys,
                    pace=excluded.pace, trial=excluded.trial",
                params![badge.id(), RULE_VERSION, id, gap.earned(), run.strokes, run.correct, run.pace,
                    run.trial.as_ref().map(serde_json::to_string).transpose()?],
            )?;
            if gap.earned() {
                unlocked.push(badge);
            } else {
                improved.push(badge);
            }
        }
        Ok(Awards {
            collection: self.badges()?,
            unlocked,
            improved,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{Config, Mode},
        db::{SCHEMA_VERSION, TestSettings},
        tracker::Summary,
    };
    use std::time::Duration;

    fn save(db: &Db, secs: usize, count: usize, errors: usize) -> AppResult<Awards> {
        let mut cfg = Config::default();
        cfg.change_mode(Mode::Time(secs))?;
        let summary = Summary {
            is_completed: true,
            elapsed_time: Duration::from_secs(secs as u64),
            correct_chars: count,
            total_errors: errors,
            counted_strokes: count,
            wpm: count as f64 * 12. / secs as f64,
            ..Summary::default()
        };
        save_summary(db, &cfg, &summary)
    }

    fn save_summary(db: &Db, cfg: &Config, summary: &Summary) -> AppResult<Awards> {
        let attempt = Attempt::capture(cfg, summary).unwrap();
        db.save_run(Db::result_from_summary(cfg, summary), None, Some(&attempt))
            .map(Option::unwrap)
    }

    fn pulse(db: &Db, [a, b, c]: [usize; 3]) -> Awards {
        let mut cfg = Config::default();
        cfg.change_mode(Mode::Time(30)).unwrap();
        let summary = Summary {
            is_completed: true,
            elapsed_time: Duration::from_secs(30),
            correct_chars: a + b + c,
            counted_strokes: a + b + c,
            checkpoints: [a, a + b],
            wpm: (a + b + c) as f64 * 0.4,
            ..Summary::default()
        };
        save_summary(db, &cfg, &summary).unwrap()
    }

    #[test]
    fn pulse_ranks_complete_splits_by_total_then_worst_deficit_then_first() {
        let db = Db::new_in_memory().unwrap();
        let first = pulse(&db, [96, 110, 110]);
        assert_eq!(first.improved, [Badge::Pulse]);
        assert!(pulse(&db, [98, 98, 99]).improved.is_empty());
        let second = pulse(&db, [98, 98, 100]);
        assert_eq!(second.improved, [Badge::Pulse]);
        assert_eq!(pulse(&db, [140, 98, 98]).collection, second.collection);
        assert_eq!(pulse(&db, [100, 97, 100]).improved, [Badge::Pulse]);
        let first_pass = pulse(&db, [102, 100, 100]);
        assert_eq!(first_pass.unlocked, [Badge::Pulse]);
        assert_eq!(first_pass.collection.completed(), 0);
        assert_eq!(
            pulse(&db, [150, 150, 150]).collection,
            first_pass.collection
        );
        assert_eq!(
            first_pass.collection.0[&Badge::Pulse].evidence.splits(),
            Some([102, 100, 100])
        );
    }

    #[test]
    fn trial_evidence_survives_reopening_and_prompt_has_its_own_best_and_ghost() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.db");
        let db = Db::open(&path, Duration::ZERO).unwrap();
        let mut cfg = Config::default();
        cfg.change_mode(Mode::Words(50)).unwrap();
        let english = TestSettings::new(&cfg);
        let mut s = Summary {
            is_completed: true,
            elapsed_time: Duration::from_millis(31_320),
            completed_words: 50,
            total_words: 50,
            total_chars: 261,
            counted_strokes: 261,
            correct_chars: 261,
            wpm: 100.0,
            ..Summary::default()
        };
        assert_eq!(save_summary(&db, &cfg, &s).unwrap().unlocked, [Badge::Seal]);
        cfg.challenge = Some(Badge::Prompt);
        let prompt = TestSettings::new(&cfg);
        assert_ne!(prompt, english);
        assert!(db.history(&prompt).unwrap().best.is_none());
        s.total_chars = 300;
        s.counted_strokes = 300;
        s.correct_chars = 300;
        s.wpm = 80.0;
        s.elapsed_time = Duration::from_nanos(45_000_000_001);
        let miss = save_summary(&db, &cfg, &s).unwrap();
        assert!(miss.unlocked.is_empty());
        assert_eq!(miss.improved, [Badge::Prompt]);
        assert_eq!(db.best_wpm(&english).unwrap(), Some(100));
        assert_eq!(db.best_wpm(&prompt).unwrap(), Some(80));
        s.elapsed_time = Duration::from_secs(45);
        assert_eq!(
            save_summary(&db, &cfg, &s).unwrap().unlocked,
            [Badge::Prompt]
        );
        cfg.challenge = Some(Badge::Quill);
        cfg.change_language("french".into());
        s.total_chars = 364;
        s.counted_strokes = 364;
        s.correct_chars = 364;
        s.total_errors = 2;
        s.elapsed_time = Duration::from_secs(48);
        s.wpm = 91.0;
        assert_eq!(
            save_summary(&db, &cfg, &s).unwrap().unlocked,
            [Badge::Quill]
        );
        let all = pulse(&db, [101, 100, 104]).collection;
        assert_eq!(all.completed(), 0);
        assert_eq!(all.0.len(), 4);
        drop(db);
        let db = Db::open(&path, Duration::ZERO).unwrap();
        db.delete_replays().unwrap();
        let saved = db.badges().unwrap();
        assert_eq!(saved, all);
        for badge in Badge::TRIALS {
            let run = &saved.0[&badge].evidence;
            assert!(badge.gap(run).earned());
            assert!(run.speed(badge) >= f64::from(badge.wpm()));
        }
        db.reset().unwrap();
        assert_eq!(db.badges().unwrap(), Collection::default());
    }

    #[test]
    fn a_v7_case_is_readable_during_a_deferred_upgrade_and_keeps_every_old_record() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.db");
        let db = Db::open(&path, Duration::ZERO).unwrap();
        let prior = save(&db, 60, 999, 0).unwrap().collection;
        db.conn
            .execute_batch(
                "ALTER TABLE badge_records DROP COLUMN trial;
             UPDATE schema_version SET version=7; BEGIN IMMEDIATE",
            )
            .unwrap();
        let writer = Db::open(&path, Duration::ZERO).unwrap();
        assert!(
            !writer
                .conn
                .column_exists(Some("main"), "badge_records", "trial")
                .unwrap()
        );
        assert_eq!(writer.badges().unwrap(), prior);
        db.conn.execute_batch("COMMIT").unwrap();
        let upgraded = pulse(&writer, [102, 99, 101]).collection;
        assert_eq!(upgraded.0.len(), prior.0.len() + 1);
        for (badge, old) in prior.0 {
            assert_eq!(upgraded.0[&badge], old);
        }
        assert_eq!(
            Db::open(&path, Duration::ZERO).unwrap().badges().unwrap(),
            upgraded
        );
    }

    #[test]
    fn badges_keep_the_first_award_and_never_merge_attempts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.db");
        let db = Db::open(&path, Duration::ZERO).unwrap();
        let miss = save(&db, 60, 999, 1).unwrap();
        assert!(miss.unlocked.is_empty());
        let next = save(&db, 60, 620, 0).unwrap();
        assert_eq!(next.unlocked, [Badge::Iris]);
        assert!(!next.collection.earned(Badge::Zero));
        assert_eq!(next.collection.0[&Badge::OneK].evidence.strokes, 999);
        let first = save(&db, 60, 1000, 0).unwrap();
        assert_eq!(first.unlocked, [Badge::OneK, Badge::Zero]);
        assert!(save(&db, 60, 1012, 0).unwrap().unlocked.is_empty());
        drop(db);

        let db = Db::open(&path, Duration::ZERO).unwrap();
        assert_eq!(save(&db, 60, 720, 0).unwrap().collection, first.collection);
        assert_eq!(save(&db, 120, 900, 0).unwrap().unlocked, [Badge::Anchor]);
        let simultaneous = save(&db, 15, 375, 0).unwrap();
        assert_eq!(
            simultaneous.unlocked,
            [Badge::Eclipse, Badge::Rocket, Badge::Bolt]
        );
        assert_eq!(simultaneous.collection.completed(), 3);
        db.delete_replays().unwrap();
        assert_eq!(db.badges().unwrap(), simultaneous.collection);
        db.reset().unwrap();
        assert_eq!(db.badges().unwrap(), Collection::default());
    }

    #[test]
    fn badge_write_and_score_roll_back_together() {
        let db = Db::new_in_memory().unwrap();
        db.conn
            .execute_batch(
                "CREATE TRIGGER fail_award BEFORE INSERT ON badge_records
            WHEN NEW.badge = 'zero' BEGIN SELECT RAISE(ABORT, 'failed award'); END;",
            )
            .unwrap();
        assert!(save(&db, 60, 1000, 0).is_err());
        assert!(db.stats().unwrap().tests.is_empty());
        assert_eq!(db.badges().unwrap(), Collection::default());
        db.conn.execute_batch("DROP TRIGGER fail_award").unwrap();
        assert_eq!(save(&db, 60, 1000, 0).unwrap().unlocked.len(), 3);
    }

    #[test]
    fn badge_migration_does_not_guess_from_rounded_scores() {
        let mut db = Db::new_in_memory().unwrap();
        save(&db, 60, 999, 0).unwrap();
        db.conn
            .execute_batch("DROP TABLE badge_records; UPDATE schema_version SET version=6")
            .unwrap();
        db.init(Duration::ZERO).unwrap();
        assert_eq!(
            db.conn
                .query_row("SELECT MAX(version) FROM schema_version", [], |r| r
                    .get::<_, i32>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
        assert_eq!(db.stats().unwrap().tests.len(), 1);
        assert_eq!(db.badges().unwrap(), Collection::default());
        assert_eq!(save(&db, 60, 1000, 0).unwrap().unlocked.len(), 3);
    }
}
