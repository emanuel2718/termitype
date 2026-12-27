use crate::{
    common::filesystem::config_dir,
    config::{Config, ModeKind, Setting},
    constants::db_file,
    error::{AppError, AppResult},
    log_debug, log_info,
    race::{History, Run},
    replay::Replay,
    stats::{self, Day, Stats},
    tracker::Tracker,
};
use chrono::{DateTime, FixedOffset, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

const SCHEMA_VERSION: i32 = 4;
/// Dates are stored as text in UTC
const DATE_FORMAT: &str = "%F %T%.f%:z";
const DEFAULT_LEADERBOARD_LIMIT: usize = 25;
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
            language: config.current_language(),
            numbers: config.is_enabled(Setting::Numbers),
            symbols: config.is_enabled(Setting::Symbols),
            punctuation: config.is_enabled(Setting::Punctuation),
        }
    }
}

/// Restricts a query to results with the same settings. Goes with `same_settings_params`
const SAME_SETTINGS: &str = "mode_kind = ?1 AND mode_value = ?2 AND language = ?3
    AND numbers = ?4 AND punctuation = ?5 AND symbols = ?6";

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
            sort_by: LeaderboardColumn::CreatedAt,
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
        language: row.get(3)?,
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

pub struct Db {
    conn: Connection,
}

impl Db {
    /// Whether there are any results on this computer. Opening a database creates it
    pub fn exists(filename: &str) -> bool {
        config_dir().is_ok_and(|dir| dir.join(filename).is_file())
    }

    pub fn new(filename: &str) -> AppResult<Self> {
        let dir = config_dir()?;
        if !dir.exists() {
            std::fs::create_dir_all(&dir)?;
        }

        let path = dir.join(filename);
        let connection = Connection::open(&path)?;
        let mut db = Self { conn: connection };

        db.init()?;

        Ok(db)
    }

    #[cfg(test)]
    pub fn new_in_memory() -> AppResult<Self> {
        let connection = Connection::open_in_memory()?;
        let mut db = Self { conn: connection };

        db.init()?;

        Ok(db)
    }

    fn init(&mut self) -> AppResult<()> {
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

        if current_version < SCHEMA_VERSION {
            self.create()?;
            self.conn.execute(
                "INSERT OR REPLACE INTO schema_version (version) VALUES (?1)",
                params![SCHEMA_VERSION],
            )?;
            log_info!("DB: schema updated to version {}", SCHEMA_VERSION);
        }

        Ok(())
    }

    fn create(&mut self) -> AppResult<()> {
        self.conn.execute(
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
        self.conn.execute(
            "CREATE TABLE IF NOT EXISTS replays (
                result_id INTEGER PRIMARY KEY REFERENCES results (id) ON DELETE CASCADE,
                data BLOB NOT NULL
            )",
            [],
        )?;

        self.create_indexes()?;
        log_debug!("DB: tables and indexes created successfully");

        Ok(())
    }

    fn create_indexes(&mut self) -> AppResult<()> {
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_filters ON results (
                mode_kind, mode_value, language, numbers, punctuation, symbols
            )",
            [],
        )?;

        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_wpm ON results (wpm DESC)",
            [],
        )?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_accuracy ON results (accuracy DESC)",
            [],
        )?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_consistency ON results (consistency DESC)",
            [],
        )?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_created_at ON results (created_at DESC)",
            [],
        )?;

        Ok(())
    }

    pub fn build_result(config: &Config, tracker: &Tracker) -> LeaderboardResult {
        let current_mode = config.current_mode();
        let summary = tracker.summary();
        LeaderboardResult {
            id: None,
            mode_kind: current_mode.kind().to_display(),
            mode_value: current_mode.value() as i32,
            language: config.current_language(),
            wpm: summary.wpm.round() as u16,
            raw_wpm: summary.raw_wpm().round() as u16,
            accuracy: (summary.accuracy * 100.0) as u16,
            consistency: summary.consistency as u16,
            error_count: summary.total_errors as u32,
            numbers: config.is_enabled(Setting::Numbers),
            symbols: config.is_enabled(Setting::Symbols),
            punctuation: config.is_enabled(Setting::Punctuation),
            created_at: Utc::now().fixed_offset(),
        }
    }

    pub fn write(&mut self, config: &Config, tracker: &Tracker) -> AppResult<i64> {
        let result = Self::build_result(config, tracker);
        self.write_result(result)
    }

    pub fn write_result(&mut self, result: LeaderboardResult) -> AppResult<i64> {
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

    pub fn write_replay(&mut self, result_id: i64, replay: &Replay) -> AppResult<()> {
        self.conn.execute(
            "INSERT INTO replays (result_id, data) VALUES (?1, ?2)",
            params![result_id, replay.as_bytes()],
        )?;
        Ok(())
    }

    /// The highest speed so far in tests with these settings
    pub fn best_wpm(&self, settings: &TestSettings) -> AppResult<Option<u16>> {
        let best: Option<f64> = self.conn.query_row(
            &format!("SELECT MAX(wpm) FROM results WHERE {SAME_SETTINGS}"),
            same_settings_params!(settings),
            |row| row.get(0),
        )?;
        Ok(best.map(|wpm| wpm.round() as u16))
    }

    /// What there is to race against
    pub fn history(&self, settings: &TestSettings) -> AppResult<History> {
        let run = |order: &str| {
            self.conn
                .query_row(
                    &format!(
                        "SELECT wpm, data FROM results LEFT JOIN replays ON result_id = id
                         WHERE {SAME_SETTINGS} ORDER BY {order} LIMIT 1"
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
            best: run("wpm DESC, id DESC")?,
            last: run("id DESC")?,
            usual_wpm: usual_wpm.map(|wpm| wpm.round() as u16),
        })
    }

    fn today(&self) -> AppResult<Day> {
        let sql = format!("SELECT {}", day_of("'now'"));
        Ok(self.conn.query_row(&sql, [], |row| row.get(0))?)
    }

    /// Days in a row with a test
    pub fn streak(&self) -> AppResult<u32> {
        let today = self.today()?;
        let mut statement = self.conn.prepare(&format!(
            // dates are stored as text with a time zone, so sorting by them is not reliable
            "SELECT {} FROM results ORDER BY id DESC",
            day_of("created_at")
        ))?;
        // rows are only read for as long as they are part of it
        let days = statement.query_map([], |row| row.get(0))?;
        Ok(stats::current_streak(days.map_while(Result::ok), today))
    }

    pub fn stats(&self) -> AppResult<Stats> {
        let today = self.today()?;
        let mut stats = self.conn.query_row(
            // the time that it takes to type words is not stored, but it follows from the speed
            "SELECT COUNT(*), AVG(wpm), MAX(wpm), SUM(
                CASE WHEN mode_kind = 'Time' THEN mode_value ELSE mode_value * 60 / MAX(wpm, 1.0) END
             ) FROM results",
            [],
            |row| {
                let number = |idx| row.get::<_, Option<f64>>(idx);
                Ok(Stats {
                    tests: row.get(0)?,
                    average_wpm: number(1)?.unwrap_or_default().round() as u16,
                    best_wpm: number(2)?.unwrap_or_default().round() as u16,
                    seconds: number(3)?.unwrap_or_default() as u64,
                    today,
                    ..Stats::default()
                })
            },
        )?;

        let mut statement = self.conn.prepare(
            "SELECT mode_kind, mode_value, MAX(wpm) FROM results GROUP BY mode_kind, mode_value",
        )?;
        let bests = statement.query_map([], |row| {
            let kind = match row.get_ref(0)?.as_str() {
                Ok("Time") => ModeKind::Time,
                _ => ModeKind::Words,
            };
            Ok((kind, row.get(1)?, row.get::<_, f64>(2)?.round() as u16))
        })?;
        stats.bests = bests.collect::<Result<_, _>>()?;

        let mut statement = self
            .conn
            .prepare("SELECT wpm FROM results ORDER BY id DESC LIMIT 200")?;
        let recent = statement.query_map([], |row| Ok(row.get::<_, f64>(0)?.round() as u16))?;
        stats.recent = recent.collect::<Result<_, _>>()?;
        stats.recent.reverse();

        let mut statement = self.conn.prepare(&format!(
            "SELECT {} AS day, COUNT(*) FROM results GROUP BY day ORDER BY day",
            day_of("created_at")
        ))?;
        let days: Vec<(Day, u32)> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?;
        stats.longest_streak = stats::longest_streak(days.iter().map(|day| day.0));
        stats.streak = stats::current_streak(days.iter().rev().map(|day| day.0), today);
        stats.tests_per_day = days.into_iter().collect();
        Ok(stats)
    }

    pub fn reset(&self) -> AppResult<usize> {
        self.conn.execute("DELETE FROM replays", [])?;
        let affected_rows = self.conn.execute("DELETE FROM results", [])?;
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

pub fn reset_database() -> anyhow::Result<()> {
    match Db::new(db_file()) {
        Ok(db) => {
            db.reset()?;
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::config::Mode;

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
        db.init().unwrap();

        let run = Some(Run {
            wpm: 71,
            replay: None,
        });
        assert_eq!(db.history(&settings).unwrap().best, run);
        let id = insert(&mut db, &settings, 72, 0);
        db.write_replay(id, &Replay::default()).unwrap();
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
    fn test_stats() {
        let mut db = create_test_db();
        assert_eq!(db.stats().unwrap().tests, 0);
        assert_eq!(db.streak().unwrap(), 0);

        let mut settings = TestSettings::new(&Config::default());
        settings.mode_value = 30;
        for (wpm, days_ago) in [(60, 9), (61, 8), (62, 7), (63, 6), (90, 1), (70, 0)] {
            insert(&mut db, &settings, wpm, days_ago);
        }
        settings.mode_kind = "Words".to_string();
        settings.mode_value = 50;
        insert(&mut db, &settings, 100, 0);

        assert_eq!(db.streak().unwrap(), 2);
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
        assert_eq!(db.streak().unwrap(), 2);
        let stats = db.stats().unwrap();
        assert_eq!((stats.streak, stats.longest_streak), (2, 4));
        assert_eq!((stats.tests, stats.best_wpm), (7, 100));
        assert_eq!(stats.recent, [60, 61, 62, 63, 90, 70, 100]);
        // fifty words at that speed take half a minute as well
        assert_eq!(stats.seconds, 7 * 30);
        assert_eq!(stats.best_of(ModeKind::Time, 30), Some(90));
        assert_eq!(stats.best_of(ModeKind::Words, 50), Some(100));
        assert_eq!(stats.best_of(ModeKind::Words, 10), None);
        assert_eq!(stats.tests_per_day[&stats.today], 2);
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
        let mut db = create_test_db();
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
