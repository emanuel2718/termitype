mod badges;

use crate::{
    badges::{Attempt, Awards},
    common::filesystem::config_dir,
    config::{CUSTOM_LANGUAGE, Config, ModeKind, Setting},
    constants::{MIN_SECONDS_TO_COUNT, MIN_WORDS_TO_COUNT, db_file},
    error::{AppError, AppResult},
    log_debug, log_info,
    mistakes::Mistakes,
    race::{History, Run},
    replay::{Recording, Replay},
    stats::{self, DAYS_TO_COMPARE, Day, SECONDS_PER_DAY, Stats, Test},
    tracker::{Summary, Tracker},
};
use chrono::{DateTime, FixedOffset, Utc};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::Path, time::Duration};

const SCHEMA_VERSION: i32 = 8;
/// Dates are stored as text in UTC
const DATE_FORMAT: &str = "%F %T%.f%:z";
/// From this version on there is everything that it takes to read results. Later ones have `idx_best`
/// and `mistakes`
const OLDEST_READABLE_VERSION: i32 = 4;
/// How long to wait for another termitype that is just saving something. Nothing can be typed until
/// then
const BUSY_TIMEOUT: Duration = Duration::from_millis(100);
/// The same if there is nothing else left to do
pub const PATIENT_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_LEADERBOARD_LIMIT: usize = 25;
/// How many of the last replays tell how you type, so that it changes when you get better
const REPLAYS_FOR_STATS: usize = 500;
/// And how many older ones there are to compare them to
const REPLAYS_TO_COMPARE: usize = 100;
/// The number of the day that Unix time starts at
const FIRST_UNIX_DAY: Day = 2_440_588;
/// How many ids to look up at once if it takes a sort to find them
const MIN_IDS_AHEAD: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaderboardResult {
    pub id: Option<i64>,
    pub mode_kind: String,
    pub mode_value: i32,
    pub language: String,
    pub wpm: u16,
    pub raw_wpm: u16,
    pub accuracy: u16,
    pub consistency: u16,
    pub error_count: u32,
    pub numbers: bool,
    pub symbols: bool,
    pub punctuation: bool,
    /// In the local time zone if it comes from the database
    pub created_at: DateTime<FixedOffset>,
}

/// Results can only be compared if all of this is the same
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestSettings {
    mode_kind: String,
    mode_value: i32,
    language: String,
    numbers: bool,
    symbols: bool,
    punctuation: bool,
}

impl TestSettings {
    pub fn new(config: &Config) -> Self {
        let mode = config.current_mode();
        Self {
            mode_kind: mode.kind().to_display(),
            mode_value: mode.value() as i32,
            language: stored_language(config),
            numbers: config.adds(Setting::Numbers),
            symbols: config.adds(Setting::Symbols),
            punctuation: config.adds(Setting::Punctuation),
        }
    }
}

/// The language of a result, and which text it was if it is one of your own. Two of them have nothing in
/// common but their length.
///
/// Up to 0.0.11 nothing but `Custom` was stored. Nobody knows which text that was, so those are not
/// compared to anything.
fn stored_language(config: &Config) -> String {
    match config.own_words() {
        Some(words) => format!("{CUSTOM_LANGUAGE} {:016x}", fingerprint(words)),
        None => config.test_language(),
    }
}

/// Nobody wants to see the number
fn shown_language(stored: String) -> String {
    match stored.strip_prefix(CUSTOM_LANGUAGE) {
        Some(rest) if rest.starts_with(' ') => CUSTOM_LANGUAGE.to_string(),
        _ => stored,
    }
}

/// FNV-1a. The one from the standard library may change with any version of Rust, but this is stored
fn fingerprint(words: &str) -> u64 {
    words
        .split_whitespace()
        .flat_map(|word| word.bytes().chain([b' ']))
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Restricts a query to results with the same settings. Goes with `same_settings_params`
const SAME_SETTINGS: &str = "mode_kind = ?1 AND mode_value = ?2 AND language = ?3
    AND numbers = ?4 AND punctuation = ?5 AND symbols = ?6";

/// Restricts a query to tests that are long enough to be the best one. Up to 0.0.11 those that are too
/// short were saved as well, and nobody can beat the speed of a test with three words.
fn long_enough() -> String {
    format!(
        "mode_value >= CASE mode_kind WHEN 'Time' THEN {MIN_SECONDS_TO_COUNT} WHEN 'Quote' THEN 0 ELSE {MIN_WORDS_TO_COUNT} END"
    )
}

macro_rules! same_settings_params {
    ($settings:expr) => {
        params![
            $settings.mode_kind,
            $settings.mode_value,
            $settings.language,
            $settings.numbers,
            $settings.punctuation,
            $settings.symbols,
        ]
    };
}

#[derive(Debug, Clone)]
pub enum LeaderboardColumn {
    ModeKind,
    ModeValue,
    Language,
    Wpm,
    RawWpm,
    Accuracy,
    Consistency,
    ErrorCount,
    Numbers,
    Symbols,
    Punctuation,
    CreatedAt,
}

impl LeaderboardColumn {
    pub fn to_value(&self) -> &'static str {
        match self {
            LeaderboardColumn::ModeKind => "mode_kind",
            LeaderboardColumn::ModeValue => "mode_value",
            LeaderboardColumn::Language => "language",
            LeaderboardColumn::Wpm => "wpm",
            LeaderboardColumn::RawWpm => "raw_wpm",
            LeaderboardColumn::Accuracy => "accuracy",
            LeaderboardColumn::Consistency => "consistency",
            LeaderboardColumn::ErrorCount => "error_count",
            LeaderboardColumn::Numbers => "numbers",
            LeaderboardColumn::Symbols => "symbols",
            LeaderboardColumn::Punctuation => "punctuation",
            LeaderboardColumn::CreatedAt => "created_at",
        }
    }

    /// Whether there is an index that has the results in the order of this column
    pub const fn has_index(&self) -> bool {
        matches!(
            self,
            LeaderboardColumn::ModeKind
                | LeaderboardColumn::Wpm
                | LeaderboardColumn::Accuracy
                | LeaderboardColumn::Consistency
                | LeaderboardColumn::CreatedAt
        )
    }
}

#[derive(Debug, Clone)]
pub enum SortOrder {
    Ascending,
    Descending,
}

impl SortOrder {
    pub fn to_value(&self) -> &'static str {
        match self {
            SortOrder::Ascending => "ASC",
            SortOrder::Descending => "DESC",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LeaderboardState {
    pub count: usize,
    pub has_more: bool,
    pub data: Vec<LeaderboardResult>,
}

#[derive(Debug, Clone)]
pub struct LeaderboardQuery {
    pub limit: usize,
    pub offset: usize,
    pub sort_by: LeaderboardColumn, //  TODO: was `sort_col` must be an enum
    pub sort_order: SortOrder,
}

impl Default for LeaderboardQuery {
    fn default() -> Self {
        Self {
            limit: DEFAULT_LEADERBOARD_LIMIT,
            offset: 0,
            sort_by: LeaderboardColumn::Wpm,
            sort_order: SortOrder::Descending,
        }
    }
}

/// What `read_result` needs
const RESULT_COLUMNS: &str = "id, mode_kind, mode_value, language, wpm, raw_wpm, accuracy,
    consistency, error_count, numbers, symbols, punctuation,
    unixepoch(created_at), unixepoch(created_at, 'localtime')";

fn read_result(row: &rusqlite::Row) -> rusqlite::Result<LeaderboardResult> {
    let created_at = local_time(row.get(12)?, row.get(13)?)
        .ok_or(rusqlite::Error::IntegralValueOutOfRange(12, 0))?;

    Ok(LeaderboardResult {
        id: Some(row.get(0)?),
        mode_kind: row.get(1)?,
        mode_value: row.get(2)?,
        language: shown_language(row.get(3)?),
        wpm: row.get::<_, f64>(4)?.round() as u16,
        raw_wpm: row.get::<_, f64>(5).unwrap_or(0.0).round() as u16,
        accuracy: row.get(6)?,
        consistency: row.get::<_, f64>(7)?.round() as u16,
        error_count: row.get(8)?,
        numbers: row.get(9)?,
        symbols: row.get(10)?,
        punctuation: row.get(11)?,
        created_at,
    })
}

/// Builds a date from two unix timestamps. The second one is what the first one would be if the
/// clocks of the local time zone showed UTC.
///
/// SQLite can tell the local time with nothing but the C library. For chrono we would need a
/// library that takes longer to load than all of the rest of termitype.
fn local_time(timestamp: i64, local_timestamp: i64) -> Option<DateTime<FixedOffset>> {
    let offset = i32::try_from(local_timestamp - timestamp).ok()?;
    let date = DateTime::from_timestamp(timestamp, 0)?;
    Some(date.with_timezone(&FixedOffset::east_opt(offset)?))
}

/// SQL for the number of the day of a date in the local time zone
fn day_of(date: &str) -> String {
    format!("CAST(julianday({date}, 'localtime', 'start of day') + 0.5 AS INTEGER)")
}

/// Days in a row with a test
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Streak {
    pub days: u32,
    /// The day it was counted and the last result at that time. It is the same as long as they are
    today: Day,
    last_id: Option<i64>,
}

pub struct Db {
    conn: Connection,
}

impl Db {
    /// Whether there are any results on this computer. Opening a database creates it
    pub fn exists(filename: &str) -> bool {
        config_dir().is_ok_and(|dir| dir.join(filename).is_file())
    }

    pub fn new(filename: &str) -> AppResult<Self> {
        Self::with_timeout(filename, BUSY_TIMEOUT)
    }

    /// Waits this long if another program is using the database, now and later
    pub fn with_timeout(filename: &str, timeout: Duration) -> AppResult<Self> {
        let dir = config_dir()?;
        if !dir.exists() {
            std::fs::create_dir_all(&dir)?;
        }

        Self::open(&dir.join(filename), timeout)
    }

    pub(crate) fn open(path: &Path, timeout: Duration) -> AppResult<Self> {
        let connection = Connection::open(path)?;
        connection.busy_timeout(timeout)?;
        let mut db = Self { conn: connection };

        db.init(timeout)?;

        Ok(db)
    }

    #[cfg(test)]
    pub fn new_in_memory() -> AppResult<Self> {
        let connection = Connection::open_in_memory()?;
        let mut db = Self { conn: connection };

        db.init(BUSY_TIMEOUT)?;

        Ok(db)
    }

    fn init(&mut self, timeout: Duration) -> AppResult<()> {
        self.conn.execute("PRAGMA foreign_keys = ON", [])?;
        // in KiB. Everything that is read is small, and it is hardly ever read twice
        self.conn.execute_batch("PRAGMA cache_size = -256")?;

        self.conn.execute(
            "CREATE TABLE IF NOT EXISTS schema_version (version INTEGER PRIMARY KEY)",
            [],
        )?;

        let current_version: i32 = self
            .conn
            .query_row(
                "SELECT version FROM schema_version ORDER BY version DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);

        if (OLDEST_READABLE_VERSION..SCHEMA_VERSION).contains(&current_version) {
            // Reading works without what is new, if slower. So a file that can not be written to is
            // still good to read, and there is no reason to wait for whoever is using it.
            self.conn.busy_timeout(Duration::ZERO)?;
            if let Err(err) = self.upgrade() {
                log_info!("DB: schema not updated for now: {err}");
            }
            self.conn.busy_timeout(timeout)?;
        } else if current_version < SCHEMA_VERSION {
            self.upgrade()?;
        }

        Ok(())
    }

    /// All or nothing, so that it does not matter if it gets interrupted
    fn upgrade(&mut self) -> AppResult<()> {
        let transaction = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::create(&transaction)?;
        transaction.execute(
            "INSERT OR REPLACE INTO schema_version (version) VALUES (?1)",
            params![SCHEMA_VERSION],
        )?;
        transaction.commit()?;
        log_info!("DB: schema updated to version {}", SCHEMA_VERSION);
        Ok(())
    }

    fn create(conn: &Connection) -> AppResult<()> {
        conn.execute(
            "CREATE TABLE IF NOT EXISTS results (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                mode_kind TEXT NOT NULL,
                mode_value INTEGER NOT NULL,
                language TEXT NOT NULL,
                wpm REAL NOT NULL,
                raw_wpm REAL DEFAULT 0,
                accuracy INTEGER NOT NULL,
                consistency INTEGER NOT NULL,
                error_count INTEGER NOT NULL,
                numbers BOOLEAN NOT NULL,
                punctuation BOOLEAN NOT NULL,
                symbols BOOLEAN NOT NULL,
                created_at TEXT NOT NULL
            )",
            [],
        )?;

        // apart from the results, as nobody needs these to look at a list of results
        conn.execute(
            "CREATE TABLE IF NOT EXISTS replays (
                result_id INTEGER PRIMARY KEY REFERENCES results (id) ON DELETE CASCADE,
                data BLOB NOT NULL
            )",
            [],
        )?;

        Self::create_mistakes(conn)?;
        Self::create_badges(conn)?;
        Self::create_indexes(conn)?;
        log_debug!("DB: tables and indexes created successfully");

        Ok(())
    }

    /// The rest of a replay. In a table of its own, as nobody needs it for a race. The text is missing if
    /// it was one of your own.
    fn create_mistakes(conn: &Connection) -> AppResult<()> {
        conn.execute(
            "CREATE TABLE IF NOT EXISTS mistakes (
                result_id INTEGER PRIMARY KEY REFERENCES results (id) ON DELETE CASCADE,
                text TEXT,
                data BLOB NOT NULL
            )",
            [],
        )?;
        Ok(())
    }

    fn create_indexes(conn: &Connection) -> AppResult<()> {
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_filters ON results (
                mode_kind, mode_value, language, numbers, punctuation, symbols
            )",
            [],
        )?;

        // The best result is the last one in here. Not instead of the one above, where the last
        // one is the latest.
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_best ON results (
                mode_kind, mode_value, language, numbers, punctuation, symbols, wpm
            )",
            [],
        )?;

        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_wpm ON results (wpm DESC)",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_accuracy ON results (accuracy DESC)",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_consistency ON results (consistency DESC)",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_created_at ON results (created_at DESC)",
            [],
        )?;

        Ok(())
    }

    pub fn build_result(config: &Config, tracker: &Tracker) -> LeaderboardResult {
        Self::result_from_summary(config, &tracker.summary())
    }

    pub(crate) fn result_from_summary(config: &Config, summary: &Summary) -> LeaderboardResult {
        let current_mode = config.current_mode();
        LeaderboardResult {
            id: None,
            mode_kind: current_mode.kind().to_display(),
            mode_value: current_mode.value() as i32,
            language: stored_language(config),
            wpm: summary.wpm.round() as u16,
            raw_wpm: summary.raw_wpm().round() as u16,
            accuracy: (summary.accuracy * 100.0) as u16,
            consistency: summary.consistency as u16,
            error_count: summary.total_errors as u32,
            numbers: config.adds(Setting::Numbers),
            symbols: config.adds(Setting::Symbols),
            punctuation: config.adds(Setting::Punctuation),
            created_at: Utc::now().fixed_offset(),
        }
    }

    pub fn write(&mut self, config: &Config, tracker: &Tracker) -> AppResult<i64> {
        let result = Self::build_result(config, tracker);
        self.write_result(result)
    }

    /// Either everything is saved or nothing
    pub fn save(&self, result: LeaderboardResult, recording: Option<&Recording>) -> AppResult<()> {
        self.save_run(result, recording, None).map(|_| ())
    }

    pub(crate) fn save_run(
        &self,
        result: LeaderboardResult,
        recording: Option<&Recording>,
        attempt: Option<&Attempt>,
    ) -> AppResult<Option<Awards>> {
        let transaction = self.conn.unchecked_transaction()?;
        let id = self.write_result(result)?;
        if let Some(recording) = recording {
            self.write_replay(id, &recording.replay)?;
            // the upgrade may still be waiting, see `init`
            Self::create_mistakes(&self.conn)?;
            self.conn.execute(
                "INSERT INTO mistakes (result_id, text, data) VALUES (?1, ?2, ?3)",
                params![id, recording.text, recording.mistakes.to_bytes()],
            )?;
        }
        let awards = attempt.map(|run| self.save_badges(id, run)).transpose()?;
        transaction.commit()?;
        Ok(awards)
    }

    pub fn write_result(&self, result: LeaderboardResult) -> AppResult<i64> {
        self.conn.execute(
            "INSERT INTO results (
                mode_kind,
                mode_value,
                language,
                wpm,
                raw_wpm,
                accuracy,
                consistency,
                error_count,
                numbers,
                symbols,
                punctuation,
                created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                result.mode_kind,
                result.mode_value,
                result.language,
                result.wpm,
                result.raw_wpm,
                result.accuracy,
                result.consistency,
                result.error_count,
                result.numbers,
                result.symbols,
                result.punctuation,
                result
                    .created_at
                    .with_timezone(&Utc)
                    .format(DATE_FORMAT)
                    .to_string()
            ],
        )?;

        let id = self.conn.last_insert_rowid();

        log_debug!("DB: saved test result to database with ID: '{id}'");

        Ok(id)
    }

    pub fn write_replay(&self, result_id: i64, replay: &Replay) -> AppResult<()> {
        self.conn.execute(
            "INSERT INTO replays (result_id, data) VALUES (?1, ?2)",
            params![result_id, replay.as_bytes()],
        )?;
        Ok(())
    }

    /// The replay of a result with everything that belongs to it. None if there is none, or if it is
    /// from before mistakes were saved
    pub fn recording(&self, result_id: i64) -> AppResult<Option<Recording>> {
        Ok(self
            .conn
            .query_row(
                "SELECT replays.data, mistakes.data, text
                 FROM replays JOIN mistakes USING (result_id) WHERE result_id = ?1",
                [result_id],
                |row| {
                    Ok(Recording {
                        replay: Replay::from_bytes(row.get(0)?),
                        mistakes: Mistakes::from_bytes(row.get_ref(1)?.as_blob()?),
                        text: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Returns how many there were. The results stay
    pub fn delete_replays(&self) -> AppResult<usize> {
        self.forget_deleted()?;
        let transaction = self.conn.unchecked_transaction()?;
        Self::create_mistakes(&self.conn)?;
        transaction.execute("DELETE FROM mistakes", [])?;
        let count = transaction.execute("DELETE FROM replays", [])?;
        transaction.commit()?;
        log_info!("DB: deleted {count} replays");
        Ok(count)
    }

    #[cfg(test)]
    pub fn replay_count(&self) -> usize {
        let count = "SELECT COUNT(*) FROM replays";
        self.conn.query_row(count, [], |row| row.get(0)).unwrap()
    }

    /// Without this, what is deleted stays in the file until something else takes its place
    fn forget_deleted(&self) -> AppResult<()> {
        Ok(self.conn.execute_batch("PRAGMA secure_delete = ON")?)
    }

    /// The highest speed so far in tests with these settings
    pub fn best_wpm(&self, settings: &TestSettings) -> AppResult<Option<u16>> {
        let best: Option<f64> = self.conn.query_row(
            &format!(
                "SELECT MAX(wpm) FROM results WHERE {SAME_SETTINGS} AND {}",
                long_enough()
            ),
            same_settings_params!(settings),
            |row| row.get(0),
        )?;
        Ok(best.map(|wpm| wpm.round() as u16))
    }

    /// What there is to race against
    pub fn history(&self, settings: &TestSettings) -> AppResult<History> {
        let run = |filter: &str, order: &str| {
            self.conn
                .query_row(
                    &format!(
                        // first which one it is, so that no other replay has to be read
                        "SELECT wpm, data FROM results LEFT JOIN replays ON result_id = id
                         WHERE id = (
                            SELECT id FROM results WHERE {SAME_SETTINGS} AND {filter}
                            ORDER BY {order} LIMIT 1
                         )"
                    ),
                    same_settings_params!(settings),
                    |row| {
                        Ok(Run {
                            wpm: row.get::<_, f64>(0)?.round() as u16,
                            replay: row.get::<_, Option<Vec<u8>>>(1)?.map(Replay::from_bytes),
                        })
                    },
                )
                .optional()
        };
        let usual_wpm: Option<f64> = self.conn.query_row(
            &format!(
                "SELECT AVG(wpm) FROM (
                    SELECT wpm FROM results WHERE {SAME_SETTINGS} ORDER BY id DESC LIMIT 10
                )"
            ),
            same_settings_params!(settings),
            |row| row.get(0),
        )?;
        Ok(History {
            best: run(&long_enough(), "wpm DESC, id DESC")?,
            last: run("TRUE", "id DESC")?,
            usual_wpm: usual_wpm.map(|wpm| wpm.round() as u16),
        })
    }

    fn today(&self) -> AppResult<Day> {
        let sql = format!("SELECT {}", day_of("'now'"));
        Ok(self.conn.query_row(&sql, [], |row| row.get(0))?)
    }

    /// Days in a row with a test. They are only counted again if it may not be `known` any more
    pub fn streak(&self, known: Streak) -> AppResult<Streak> {
        let today = self.today()?;
        let last_id = self
            .conn
            .query_row("SELECT MAX(id) FROM results", [], |row| row.get(0))?;
        if (known.today, known.last_id) == (today, last_id) {
            return Ok(known);
        }
        let mut statement = self.conn.prepare(&format!(
            // dates are stored as text with a time zone, so sorting by them is not reliable
            "SELECT {} FROM results ORDER BY id DESC",
            day_of("created_at")
        ))?;
        // rows are only read for as long as they are part of it
        let days = statement.query_map([], |row| row.get(0))?;
        Ok(Streak {
            days: stats::current_streak(days.map_while(Result::ok), today),
            today,
            last_id,
        })
    }

    pub fn stats(&self) -> AppResult<Stats> {
        let today = self.today()?;
        let mut last_old_id = 0;
        let mut ids = HashMap::new();
        let mut languages: Vec<String> = Vec::new();
        let mut tests = Vec::new();
        let mut statement = self.conn.prepare(
            "SELECT id, mode_kind, mode_value, language, wpm, accuracy, consistency,
                unixepoch(created_at, 'localtime') AS time
             FROM results WHERE time IS NOT NULL ORDER BY id",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let kind = ModeKind::from_display(row.get_ref(1)?.as_str().unwrap_or_default());
            let language = shown_language(row.get(3)?);
            let language = languages
                .iter()
                .position(|known| *known == language)
                .unwrap_or_else(|| {
                    languages.push(language);
                    languages.len() - 1
                });
            let time: i64 = row.get(7)?;
            let day = time.div_euclid(SECONDS_PER_DAY) + FIRST_UNIX_DAY;
            let id: i64 = row.get(0)?;
            if day <= today - DAYS_TO_COMPARE {
                last_old_id = id;
            }
            ids.insert(id, tests.len());
            tests.push(Test {
                length: (kind, row.get(2)?),
                language,
                wpm: row.get(4)?,
                accuracy: row.get(5)?,
                consistency: row.get(6)?,
                day,
                second: time.rem_euclid(SECONDS_PER_DAY),
            });
        }

        // it is only one part of it, and missing if the upgrade is still waiting, see `init`
        let recordings = self
            .recordings_for_stats(&ids, last_old_id)
            .unwrap_or_else(|err| {
                log_info!("DB: no replays to read: {err}");
                Vec::new()
            });
        Ok(Stats::new(tests, languages, recordings, today))
    }

    /// The last ones, and a few up to the old one. Comes with the place of each test, which is what the
    /// ids lead to
    fn recordings_for_stats(
        &self,
        ids: &HashMap<i64, usize>,
        last_old_id: i64,
    ) -> AppResult<Vec<(usize, Recording)>> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT result_id, replays.data, mistakes.data, text
             FROM replays LEFT JOIN mistakes USING (result_id)
             WHERE result_id IN (
                SELECT result_id FROM replays ORDER BY result_id DESC LIMIT {REPLAYS_FOR_STATS}
             ) OR result_id IN (
                SELECT result_id FROM replays WHERE result_id <= ?1
                ORDER BY result_id DESC LIMIT {REPLAYS_TO_COMPARE}
             )"
        ))?;
        let mut rows = statement.query([last_old_id])?;
        let mut recordings = Vec::new();
        while let Some(row) = rows.next()? {
            let Some(idx) = ids.get(&row.get(0)?) else {
                continue;
            };
            let mistakes = row
                .get_ref(2)?
                .as_blob_or_null()
                .map_err(rusqlite::Error::from)?
                .unwrap_or_default();
            let recording = Recording {
                replay: Replay::from_bytes(row.get(1)?),
                mistakes: Mistakes::from_bytes(mistakes),
                text: row.get(3)?,
            };
            recordings.push((*idx, recording));
        }
        Ok(recordings)
    }

    pub fn reset(&self) -> AppResult<usize> {
        self.forget_deleted()?;
        let transaction = self.conn.unchecked_transaction()?;
        Self::create_mistakes(&self.conn)?;
        transaction.execute("DELETE FROM mistakes", [])?;
        transaction.execute("DELETE FROM replays", [])?;
        let affected_rows = transaction.execute("DELETE FROM results", [])?;
        transaction.commit()?;
        log_info!("DB: reset database, deleted {affected_rows} results");
        Ok(affected_rows)
    }

    pub fn insert_dummy_result(&mut self, result: LeaderboardResult) -> AppResult<i64> {
        self.write_result(result)
    }

    #[cfg(test)]
    pub fn insert_test_result(
        &mut self,
        mode_kind: &str,
        mode_value: i32,
        language: &str,
        wpm: u16,
        accuracy: u16,
    ) {
        let created_at_str = "2023-10-18T12:00:00+00:00";
        self.conn.execute(
            "INSERT INTO results (mode_kind, mode_value, language, wpm, raw_wpm, accuracy, consistency, error_count, numbers, symbols, punctuation, created_at)
             VALUES (?, ?, ?, ?, 0, ?, 100, 0, 0, 0, 0, ?)",
            params![mode_kind, mode_value, language, wpm, accuracy, created_at_str],
        ).unwrap();
    }

    #[cfg(test)]
    pub fn execute(&self, sql: &str) {
        self.conn.execute_batch(sql).unwrap();
    }

    pub fn query_data(&self, query: &LeaderboardQuery) -> AppResult<LeaderboardState> {
        if !self.is_valid_column(&query.sort_by) {
            return Err(AppError::TermiDB(format!(
                "Invalid sort column: {}",
                query.sort_by.to_value()
            )));
        }
        let sort_direction = query.sort_order.to_value();
        let sort_col = query.sort_by.to_value();
        let count = self.count()?;

        let sql_payload = format!(
            "SELECT {RESULT_COLUMNS}
              FROM results
             ORDER BY {} {}
             LIMIT {} OFFSET {}",
            sort_col, sort_direction, query.limit, query.offset
        );

        let mut statement = self.conn.prepare(&sql_payload)?;

        let results: Result<Vec<LeaderboardResult>, rusqlite::Error> =
            statement.query_map([], read_result)?.collect();
        let results = results?;
        let has_more = query.offset + results.len() < count;

        Ok(LeaderboardState {
            count,
            has_more,
            data: results,
        })
    }

    /// The same as `query_data`, but faster if it is used for one page after the other.
    ///
    /// Without an index, all results have to be sorted to find out which ones are on a page. So the
    /// ids of those on the next pages are kept in `ids_ahead`, which has to be empty at first and
    /// whenever the order changes.
    pub fn query_next(
        &self,
        query: &LeaderboardQuery,
        ids_ahead: &mut std::vec::IntoIter<i64>,
    ) -> AppResult<LeaderboardState> {
        // most lists are never scrolled, and the first few are found without sorting the rest
        if query.offset == 0 || query.sort_by.has_index() {
            return self.query_data(query);
        }
        if ids_ahead.len() == 0 {
            // as many as there are already, as those have to be sorted again as well
            let count = query.offset.max(MIN_IDS_AHEAD);
            *ids_ahead = self.sorted_ids(query, count)?.into_iter();
        }

        let mut statement = self.conn.prepare(&format!(
            "SELECT {RESULT_COLUMNS} FROM results WHERE id = ?1"
        ))?;
        let results = ids_ahead.filter_map(|id| {
            // it may have been deleted in the meantime
            let result = statement.query_row([id], read_result).optional();
            result.transpose()
        });
        let data = results.take(query.limit).collect::<Result<Vec<_>, _>>()?;
        let count = self.count()?;
        Ok(LeaderboardState {
            count,
            has_more: query.offset + data.len() < count,
            data,
        })
    }

    /// Results with the same value are in the order they were saved in, whatever the direction.
    /// That is how `query_data` has them as well if there is no index.
    fn sorted_ids(&self, query: &LeaderboardQuery, count: usize) -> AppResult<Vec<i64>> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT id FROM results ORDER BY {} {}, id LIMIT {count} OFFSET {}",
            query.sort_by.to_value(),
            query.sort_order.to_value(),
            query.offset
        ))?;
        let ids = statement.query_map([], |row| row.get(0))?;
        Ok(ids.collect::<Result<_, _>>()?)
    }

    fn count(&self) -> AppResult<usize> {
        let sql = "SELECT COUNT(*) FROM results";
        Ok(self.conn.query_row(sql, [], |row| row.get(0))?)
    }

    fn is_valid_column(&self, column: &LeaderboardColumn) -> bool {
        let col = column.to_value();
        let valid_cols = [
            "mode_kind",
            "mode_value",
            "language",
            "wpm",
            "raw_wpm",
            "accuracy",
            "consistency",
            "error_count",
            "numbers",
            "punctuation",
            "symbols",
            "created_at",
        ];

        valid_cols.contains(&col)
    }
}

/// Returns how many results there were
pub fn reset_database() -> anyhow::Result<usize> {
    delete("results", Db::reset)
}

pub fn delete_replays() -> anyhow::Result<usize> {
    delete("replays", Db::delete_replays)
}

fn delete(what: &str, delete: impl FnOnce(&Db) -> AppResult<usize>) -> anyhow::Result<usize> {
    if !Db::exists(db_file()) {
        return Ok(0);
    }
    Db::with_timeout(db_file(), PATIENT_TIMEOUT)
        .and_then(|db| delete(&db))
        .map_err(|err| {
            let path = config_dir().unwrap_or_default().join(db_file());
            anyhow::anyhow!("could not delete the {what} in {}: {err}", path.display())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::{cli::Cli, config::Mode};
    use rand::Rng;
    use rusqlite::OpenFlags;

    fn create_test_db() -> Db {
        Db::new_in_memory().expect("Failed to create test database")
    }

    fn insert_test_result(
        db: &mut Db,
        mode_kind: &str,
        mode_value: i32,
        language: &str,
        wpm: u16,
        accuracy: u16,
    ) {
        let created_at_str = "2023-10-18T12:00:00+00:00";
        db.conn.execute(
            "INSERT INTO results (mode_kind, mode_value, language, wpm, raw_wpm, accuracy, consistency, error_count, numbers, symbols, punctuation, created_at)
             VALUES (?, ?, ?, ?, 0, ?, 100, 0, 0, 0, 0, ?)",
            params![mode_kind, mode_value, language, wpm, accuracy, created_at_str],
        ).unwrap();
    }

    fn insert(db: &mut Db, settings: &TestSettings, wpm: u16, days_ago: i64) -> i64 {
        db.write_result(LeaderboardResult {
            id: None,
            mode_kind: settings.mode_kind.clone(),
            mode_value: settings.mode_value,
            language: settings.language.clone(),
            wpm,
            raw_wpm: wpm,
            accuracy: 100,
            consistency: 100,
            error_count: 0,
            numbers: settings.numbers,
            symbols: settings.symbols,
            punctuation: settings.punctuation,
            created_at: Utc::now().fixed_offset() - chrono::TimeDelta::days(days_ago),
        })
        .unwrap()
    }

    /// Results from before there were replays are still there, and still can be raced against
    #[test]
    fn test_upgrade_keeps_results() {
        let mut db = create_test_db();
        let settings = TestSettings::new(&Config::default());
        insert(&mut db, &settings, 71, 0);
        db.conn
            .execute_batch("DROP TABLE replays; DELETE FROM schema_version; INSERT INTO schema_version VALUES (3);")
            .unwrap();
        db.init(BUSY_TIMEOUT).unwrap();

        let run = Some(Run {
            wpm: 71,
            replay: None,
        });
        assert_eq!(db.history(&settings).unwrap().best, run);
        let id = insert(&mut db, &settings, 72, 0);
        db.write_replay(id, &Replay::default()).unwrap();
    }

    /// A database of the previous version, on disk so that there can be several connections to it
    fn create_old_db(path: &std::path::Path) -> TestSettings {
        let mut db = Db {
            conn: Connection::open(path).unwrap(),
        };
        db.init(BUSY_TIMEOUT).unwrap();
        let settings = TestSettings::new(&Config::default());
        for wpm in [70, 72, 71] {
            insert(&mut db, &settings, wpm, 0);
        }
        db.conn
            .execute_batch(
                "DROP INDEX idx_best; DROP TABLE mistakes; DROP TABLE badge_records;
                 UPDATE schema_version SET version = 4;",
            )
            .unwrap();
        settings
    }

    fn open(path: &std::path::Path, flags: OpenFlags) -> AppResult<Db> {
        let conn = Connection::open_with_flags(path, flags)?;
        let mut db = Db { conn };
        db.init(BUSY_TIMEOUT)?;
        Ok(db)
    }

    fn version_and_best_indexes(db: &Db) -> (i32, i32) {
        let sql =
            "SELECT MAX(version), (SELECT COUNT(*) FROM sqlite_master WHERE name = 'idx_best')
                   FROM schema_version";
        db.conn
            .query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
    }

    /// The new index only makes it faster, so it must not keep anybody from their results
    #[test]
    fn test_upgrade_can_wait() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let settings = create_old_db(&path);

        let read_only = open(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(version_and_best_indexes(&read_only), (4, 0));
        assert_eq!(read_only.best_wpm(&settings).unwrap(), Some(72));
        assert_eq!(read_only.stats().unwrap().tests.len(), 3);
        assert_eq!(read_only.badges().unwrap(), Default::default());

        let tracker = Tracker::new("a".to_string(), Mode::default());
        let new = Db::build_result(&Config::default(), &tracker);
        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let mut db = open(&path, OpenFlags::default()).unwrap();
        assert_eq!(version_and_best_indexes(&db), (4, 0));
        assert_eq!(db.badges().unwrap(), Default::default());
        assert_eq!(db.history(&settings).unwrap().best.unwrap().wpm, 72);
        assert_eq!(db.streak(Streak::default()).unwrap().days, 1);
        assert!(db.save(new.clone(), Some(&Recording::default())).is_err());
        other.execute_batch("COMMIT").unwrap();
        // whoever could not upgrade can still save
        db.save(new, Some(&Recording::default())).unwrap();

        db.init(BUSY_TIMEOUT).unwrap();
        assert_eq!(version_and_best_indexes(&db), (SCHEMA_VERSION, 1));
        assert_eq!(db.best_wpm(&settings).unwrap(), Some(72));
        assert_eq!(version_and_best_indexes(&read_only), (SCHEMA_VERSION, 1));
        assert_eq!(read_only.best_wpm(&settings).unwrap(), Some(72));
    }

    /// Finds the best result and the latest one without looking at all of them
    #[test]
    fn test_nothing_has_to_be_sorted() {
        let db = create_test_db();
        let plan = |order: &str| -> Vec<String> {
            let sql = format!(
                "EXPLAIN QUERY PLAN SELECT id FROM results WHERE {SAME_SETTINGS} ORDER BY {order}"
            );
            let settings = TestSettings::new(&Config::default());
            let mut statement = db.conn.prepare(&sql).unwrap();
            let rows = statement.query_map(same_settings_params!(settings), |row| row.get(3));
            rows.unwrap().map(Result::unwrap).collect()
        };
        for (order, index) in [
            ("wpm DESC, id DESC", "idx_best"),
            ("id DESC", "idx_filters"),
        ] {
            let plan = plan(order);
            assert!(plan.len() == 1 && plan[0].contains(index), "{plan:?}");
        }
    }

    #[test]
    fn test_history_of_random_results() {
        let mut rng = rand::rng();
        for _ in 0..30 {
            let mut db = create_test_db();
            let all: Vec<TestSettings> = [15, 30, 60]
                .map(|mode_value| TestSettings {
                    mode_value,
                    punctuation: mode_value == 60,
                    ..TestSettings::new(&Config::default())
                })
                .into();
            let mut results: Vec<Vec<Run>> = vec![Vec::new(); all.len()];
            // few enough speeds that there are lots of equal ones
            let slowest = rng.random_range(0..200);
            for _ in 0..rng.random_range(0..150) {
                let idx = rng.random_range(0..all.len());
                let wpm = slowest + rng.random_range(0..8);
                let id = insert(&mut db, &all[idx], wpm, 0);
                let replay = rng.random_bool(0.7).then(|| {
                    let mut replay = Replay::default();
                    replay.record(Duration::from_millis(id as u64), 1);
                    replay
                });
                if let Some(replay) = &replay {
                    db.write_replay(id, replay).unwrap();
                }
                results[idx].push(Run { wpm, replay });
            }
            // it has to be the same for those who could not get the new index yet
            for sql in ["", "DROP INDEX idx_best"] {
                db.conn.execute_batch(sql).unwrap();
                for (settings, runs) in all.iter().zip(&results) {
                    // the later one if there are several
                    let best = runs.iter().max_by_key(|run| run.wpm).cloned();
                    assert_eq!(db.best_wpm(settings).unwrap(), best.as_ref().map(|b| b.wpm));
                    let recent = runs.iter().rev().take(10).map(|run| f64::from(run.wpm));
                    let usual = recent.clone().sum::<f64>() / recent.len() as f64;
                    let expected = History {
                        best,
                        last: runs.last().cloned(),
                        usual_wpm: (!runs.is_empty()).then(|| usual.round() as u16),
                    };
                    assert_eq!(db.history(settings).unwrap(), expected);
                }
            }
        }
    }

    #[test]
    fn test_save_all_or_nothing() {
        let db = create_test_db();
        let tracker = Tracker::new("a".to_string(), Mode::with_words(1));
        let result = Db::build_result(&Config::default(), &tracker);
        let count = |table: &str| -> i64 {
            let sql = format!("SELECT COUNT(*) FROM {table}");
            db.conn.query_row(&sql, [], |row| row.get(0)).unwrap()
        };
        db.conn
            .execute_batch(
                "CREATE TRIGGER full BEFORE INSERT ON replays
                 BEGIN SELECT RAISE(ABORT, 'the disk is full'); END",
            )
            .unwrap();
        let recording = Recording::default();
        assert!(db.save(result.clone(), Some(&recording)).is_err());
        assert_eq!((count("results"), count("replays")), (0, 0));

        db.conn.execute_batch("DROP TRIGGER full").unwrap();
        db.save(result, Some(&recording)).unwrap();
        assert_eq!((count("results"), count("replays")), (1, 1));
    }

    #[test]
    fn test_recordings() {
        let config = Config::default();
        let mut tracker = Tracker::new("one two".to_string(), Mode::Words(2));
        for chr in "onx two".chars() {
            tracker.type_char(chr).unwrap();
        }
        let result = Db::build_result(&config, &tracker);
        let db = create_test_db();
        let recordings = [
            Some(tracker.recording(false)),
            Some(tracker.recording(true)),
            None,
        ];
        for recording in &recordings {
            db.save(result.clone(), recording.as_ref()).unwrap();
        }
        for (id, recording) in (1..).zip(&recordings) {
            let restored = db.recording(id).unwrap();
            let bytes = |recording: &Recording| recording.mistakes.to_bytes();
            assert_eq!(restored.as_ref().map(bytes), recording.as_ref().map(bytes));
            assert_eq!(
                restored.map(|recording| (recording.replay, recording.text)),
                recording
                    .clone()
                    .map(|recording| (recording.replay, recording.text))
            );
        }

        // nobody knows what the text of the second one was
        assert_eq!(db.stats().unwrap().report.typing.tests, 1);

        assert_eq!(db.delete_replays().unwrap(), 2);
        assert_eq!(db.count().unwrap(), 3);
        assert!((1..=3).all(|id| db.recording(id).unwrap().is_none()));
        assert_eq!(db.delete_replays().unwrap(), 0);
    }

    /// What was deleted must not be found in the file
    #[test]
    fn test_deleted_replays_are_gone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let has_text = || {
            let bytes = std::fs::read(&path).unwrap();
            bytes.windows(6).any(|part| part == b"zebra ")
        };
        for delete in [Db::delete_replays, Db::reset] {
            let db = Db::open(&path, BUSY_TIMEOUT).unwrap();
            let tracker = Tracker::new("zebra yak".to_string(), Mode::Words(2));
            let recording = Recording {
                text: Some("zebra yak".to_string()),
                ..Recording::default()
            };
            let result = Db::build_result(&Config::default(), &tracker);
            db.save(result, Some(&recording)).unwrap();
            assert!(has_text());
            delete(&db).unwrap();
            drop(db);
            assert!(!has_text());
        }
    }

    #[test]
    fn test_streak_is_counted_again_if_it_may_have_changed() {
        let mut db = create_test_db();
        let settings = TestSettings::new(&Config::default());
        let empty = db.streak(Streak::default()).unwrap();
        assert_eq!(empty.days, 0);
        insert(&mut db, &settings, 80, 2);
        insert(&mut db, &settings, 80, 1);
        let yesterday = db.streak(empty).unwrap();
        assert_eq!(yesterday.days, 2);
        insert(&mut db, &settings, 80, 0);
        let today = db.streak(yesterday).unwrap();
        assert_eq!(today.days, 3);

        // with the same results on the same day nobody looks at them
        let marked = Streak { days: 99, ..today };
        assert_eq!(db.streak(marked).unwrap(), marked);
        // after midnight they do
        let day_before = Streak {
            today: today.today - 1,
            ..marked
        };
        assert_eq!(db.streak(day_before).unwrap(), today);
        db.reset().unwrap();
        assert_eq!(db.streak(today).unwrap().days, 0);
        insert(&mut db, &settings, 80, 0);
        assert_eq!(db.streak(today).unwrap().days, 1);
    }

    #[test]
    fn test_history_has_the_same_settings() {
        let mut db = create_test_db();
        let settings = TestSettings::new(&Config::default());
        assert_eq!(db.history(&settings).unwrap(), History::default());
        assert_eq!(db.best_wpm(&settings).unwrap(), None);

        let mut replay = Replay::default();
        replay.record(std::time::Duration::from_millis(70), 1);
        for (wpm, replay) in [(80, None), (92, Some(&replay)), (85, None)] {
            let id = insert(&mut db, &settings, wpm, 0);
            if let Some(replay) = replay {
                db.write_replay(id, replay).unwrap();
            }
        }
        assert_eq!(db.best_wpm(&settings).unwrap(), Some(92));
        let run = |wpm, replay| Some(Run { wpm, replay });
        let expected = History {
            best: run(92, Some(replay)),
            last: run(85, None),
            usual_wpm: Some(86),
        };
        assert_eq!(db.history(&settings).unwrap(), expected);

        for change in [
            |settings: &mut TestSettings| settings.mode_value = 61,
            |settings: &mut TestSettings| settings.mode_kind = "Words".to_string(),
            |settings: &mut TestSettings| settings.language = "spanish".to_string(),
            |settings: &mut TestSettings| settings.numbers = true,
            |settings: &mut TestSettings| settings.symbols = true,
            |settings: &mut TestSettings| settings.punctuation = true,
        ] {
            let mut other = settings.clone();
            change(&mut other);
            assert_eq!(db.best_wpm(&other).unwrap(), None);
            assert_eq!(db.history(&other).unwrap(), History::default());
        }
        db.reset().unwrap();
        assert_eq!(db.history(&settings).unwrap(), History::default());
    }

    #[test]
    fn test_own_words_are_only_compared_to_the_same_ones() {
        let with_words = |words: &str| {
            let mut config = Config::default();
            config.apply_cli_args(Cli {
                words: Some(words.to_string()),
                ..Cli::default()
            });
            config.cli.words = Some(words.to_string());
            config
        };
        let words = "one two three four five six seven eight nine ten";
        let config = with_words(words);
        let mut db = create_test_db();
        // from before there was a way to tell
        db.insert_test_result("Words", 10, "Custom", 300, 100);
        assert_eq!(db.best_wpm(&TestSettings::new(&config)).unwrap(), None);

        let mut result =
            Db::build_result(&config, &Tracker::new(words.to_string(), Mode::Words(10)));
        result.wpm = 80;
        db.write_result(result).unwrap();
        let best = |words: &str| db.best_wpm(&TestSettings::new(&with_words(words))).unwrap();
        assert_eq!(best(words), Some(80));
        assert_eq!(best(&words.replace(' ', "\n  ")), Some(80));
        assert_eq!(best(&words.replace("ten", "zen")), None);
        assert_eq!(
            best("onet wo three four five six seven eight nine ten"),
            None
        );

        let shown = db.query_data(&LeaderboardQuery::default()).unwrap().data;
        assert!(shown.iter().all(|result| result.language == "Custom"));
    }

    /// It is stored, so it must never change
    #[test]
    fn test_fingerprint() {
        assert_eq!(fingerprint(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fingerprint("a"), fingerprint(" a\n"));
        assert_eq!(fingerprint("a"), 0x089c_0207_b545_2844);
    }

    #[test]
    fn test_stats() {
        let mut db = create_test_db();
        assert_eq!(db.stats().unwrap().tests.len(), 0);
        assert_eq!(db.streak(Streak::default()).unwrap().days, 0);

        let mut settings = TestSettings::new(&Config::default());
        settings.mode_value = 30;
        for (wpm, days_ago) in [(60, 9), (61, 8), (62, 7), (63, 6), (90, 1), (70, 0)] {
            insert(&mut db, &settings, wpm, days_ago);
        }
        settings.mode_kind = "Words".to_string();
        settings.mode_value = 50;
        insert(&mut db, &settings, 100, 0);

        assert_eq!(db.streak(Streak::default()).unwrap().days, 2);
        // the same moments in other time zones
        for (hours, idx) in [(-11, 5), (13, 6), (5, 7)] {
            let zone = chrono::FixedOffset::east_opt(hours * 3600).unwrap();
            let date: String = db
                .conn
                .query_row(
                    "SELECT created_at FROM results WHERE id = ?1",
                    [idx],
                    |row| row.get(0),
                )
                .unwrap();
            let date = chrono::DateTime::parse_from_rfc3339(&date).unwrap();
            db.conn
                .execute(
                    "UPDATE results SET created_at = ?1 WHERE id = ?2",
                    params![date.with_timezone(&zone).to_rfc3339(), idx],
                )
                .unwrap();
        }
        assert_eq!(db.streak(Streak::default()).unwrap().days, 2);
        let stats = db.stats().unwrap();
        assert_eq!((stats.streak, stats.longest_streak), (2, 4));
        let report = &stats.report;
        assert_eq!((report.tests, report.best), (7, Some((100.0, stats.today))));
        // fifty words at that speed take half a minute as well
        assert_eq!(report.seconds, 7.0 * 30.0);
        let best = |kind, value| {
            let mut lengths = report.lengths.iter();
            lengths.find(|report| report.length == (kind, value))?.best
        };
        assert_eq!(best(ModeKind::Time, 30), Some(90.0));
        assert_eq!(best(ModeKind::Words, 50), Some(100.0));
        assert_eq!(best(ModeKind::Words, 10), None);
        assert_eq!(report.tests_per_day[&stats.today], 2);
        // the hour is the one on the clock, which SQLite knows as well
        let hour: i64 = db
            .conn
            .query_row(
                "SELECT CAST(strftime('%H', created_at, 'localtime') AS INTEGER)
                 FROM results WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stats.tests[0].hour(), hour);
    }

    /// Previous versions saved them as well
    #[test]
    fn test_tests_that_are_too_short_are_not_the_best() {
        let mut db = create_test_db();
        let mut settings = TestSettings::new(&Config::default());
        for (kind, value, wpm, best) in [
            ("Time", 14, 200, None),
            ("Words", 9, 210, None),
            ("Time", 15, 80, Some(80)),
            ("Words", 10, 90, Some(90)),
        ] {
            settings.mode_kind = kind.to_string();
            settings.mode_value = value;
            insert(&mut db, &settings, wpm, 0);
            assert_eq!(db.best_wpm(&settings).unwrap(), best, "{kind} {value}");
            let history = db.history(&settings).unwrap();
            assert_eq!(history.best.map(|run| run.wpm), best, "{kind} {value}");
            // they still are part of the history
            assert_eq!(history.last.map(|run| run.wpm), Some(wpm));
            assert_eq!(history.usual_wpm, Some(wpm));
        }

        let stats = db.stats().unwrap();
        let best = stats.report.best.map(|(wpm, _)| wpm);
        assert_eq!((stats.report.tests, best), (4, Some(90.0)));
        assert_eq!(stats.report.recent.wpm, 145.0);
        assert_eq!(
            db.query_data(&LeaderboardQuery::default()).unwrap().count,
            4
        );
    }

    #[test]
    fn test_local_time() {
        let date = local_time(1_700_000_000, 1_700_000_000 - 5 * 3600).unwrap();
        assert_eq!(date.to_rfc3339(), "2023-11-14T17:13:20-05:00");
        assert!(local_time(0, i64::MAX).is_none());
    }

    /// Databases of previous versions have to stay readable
    #[test]
    fn test_dates_of_previous_versions() {
        let mut db = create_test_db();
        insert_test_result(&mut db, "Time", 60, "english", 80, 95);
        for date in [
            "2023-11-14 22:13:20.123456789+00:00",
            "2023-11-14 22:13:20+00:00",
            "2023-11-14T22:13:20.5+00:00",
            "2023-11-14 22:13:20",
        ] {
            db.conn
                .execute("UPDATE results SET created_at = ?", [date])
                .unwrap();
            let state = db.query_data(&LeaderboardQuery::default()).unwrap();
            assert_eq!(state.data[0].created_at.timestamp(), 1_700_000_000);
        }
    }

    #[test]
    fn test_date_survives_the_database() {
        let db = create_test_db();
        let tracker = Tracker::new("a".to_string(), Mode::with_words(1));
        let result = Db::build_result(&Config::default(), &tracker);
        let created_at = result.created_at.timestamp();
        db.write_result(result).unwrap();
        let text: String = db
            .conn
            .query_row("SELECT created_at FROM results", [], |row| row.get(0))
            .unwrap();
        assert!(text.ends_with("+00:00"), "{text}");
        let state = db.query_data(&LeaderboardQuery::default()).unwrap();
        assert_eq!(state.data[0].created_at.timestamp(), created_at);
    }

    #[test]
    fn test_save_results() {
        let mut db = create_test_db();
        let config = Config::default();
        let mut tracker = Tracker::new("test".to_string(), Mode::with_words(1));
        tracker.start_typing();
        for c in "test".chars() {
            tracker.type_char(c).unwrap()
        }

        tracker.complete();

        let id = db.write(&config, &tracker).unwrap();

        assert!(id > 0)
    }

    #[test]
    fn test_query_data() {
        let mut db = create_test_db();
        db.reset().unwrap();
        insert_test_result(&mut db, "time", 60, "english", 80, 95);
        insert_test_result(&mut db, "words", 25, "english", 70, 90);

        let query = LeaderboardQuery::default();
        let state = db.query_data(&query).unwrap();

        assert_eq!(state.count, 2);
        assert_eq!(state.data.len(), 2);
        assert!(!state.has_more);
    }

    #[test]
    fn test_query_data_sorting() {
        let mut db = create_test_db();
        db.reset().unwrap();
        insert_test_result(&mut db, "words", 25, "english", 70, 90);
        insert_test_result(&mut db, "time", 60, "english", 80, 95);

        let query = LeaderboardQuery {
            sort_by: LeaderboardColumn::Wpm,
            sort_order: SortOrder::Descending,
            ..Default::default()
        };
        let state = db.query_data(&query).unwrap();

        assert_eq!(state.data[0].wpm, 80);
        assert_eq!(state.data[1].wpm, 70);
    }

    /// Pages are read in a different way if there is no index
    #[test]
    fn test_columns_with_an_index() {
        let db = create_test_db();
        for column in [
            LeaderboardColumn::ModeKind,
            LeaderboardColumn::ModeValue,
            LeaderboardColumn::Language,
            LeaderboardColumn::Wpm,
            LeaderboardColumn::RawWpm,
            LeaderboardColumn::Accuracy,
            LeaderboardColumn::Consistency,
            LeaderboardColumn::ErrorCount,
            LeaderboardColumn::Numbers,
            LeaderboardColumn::Symbols,
            LeaderboardColumn::Punctuation,
            LeaderboardColumn::CreatedAt,
        ] {
            let name = column.to_value();
            let sql = format!("EXPLAIN QUERY PLAN SELECT * FROM results ORDER BY {name} LIMIT 25");
            let mut statement = db.conn.prepare(&sql).unwrap();
            let steps = statement.query_map([], |row| row.get("detail")).unwrap();
            let steps: Vec<String> = steps.collect::<Result<_, _>>().unwrap();
            let has_to_sort = steps.iter().any(|step| step.contains("TEMP B-TREE"));
            assert_eq!(column.has_index(), !has_to_sort, "{name}: {steps:?}");
        }
    }

    #[test]
    fn test_query_data_limit_offset() {
        let mut db = create_test_db();
        // db.conn.execute("DELETE FROM results", []).unwrap();
        db.reset().unwrap();
        for i in 0..5 {
            insert_test_result(&mut db, "time", 60, "english", (50 + i) as u16, 90);
        }

        let query = LeaderboardQuery {
            limit: 2,
            offset: 0,
            ..Default::default()
        };
        let state = db.query_data(&query).unwrap();

        assert_eq!(state.count, 5);
        assert_eq!(state.data.len(), 2);
        assert!(state.has_more);

        let query2 = LeaderboardQuery {
            limit: 2,
            offset: 2,
            ..Default::default()
        };
        let state2 = db.query_data(&query2).unwrap();
        assert_eq!(state2.data.len(), 2);
        assert!(state2.has_more);
    }
}
