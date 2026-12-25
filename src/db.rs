use crate::{
    common::filesystem::config_dir,
    config::{Config, Setting},
    constants::db_file,
    error::{AppError, AppResult},
    log_debug, log_info,
    tracker::Tracker,
};
use chrono::{DateTime, FixedOffset, Utc};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

const SCHEMA_VERSION: i32 = 3;
/// Dates are stored as text in UTC
const DATE_FORMAT: &str = "%F %T%.f%:z";
const DEFAULT_LEADERBOARD_LIMIT: usize = 25;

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

pub struct Db {
    conn: Connection,
}

impl Db {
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

    /// The highest speed so far in tests with the same settings as this one
    pub fn best_wpm(&self, result: &LeaderboardResult) -> AppResult<Option<u16>> {
        let best: Option<f64> = self.conn.query_row(
            "SELECT MAX(wpm) FROM results
             WHERE mode_kind = ?1 AND mode_value = ?2 AND language = ?3
               AND numbers = ?4 AND punctuation = ?5 AND symbols = ?6",
            params![
                result.mode_kind,
                result.mode_value,
                result.language,
                result.numbers,
                result.punctuation,
                result.symbols,
            ],
            |row| row.get(0),
        )?;
        Ok(best.map(|wpm| wpm.round() as u16))
    }

    pub fn reset(&self) -> AppResult<usize> {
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

    pub fn query_data(&self, query: &LeaderboardQuery) -> AppResult<LeaderboardState> {
        if !self.is_valid_column(&query.sort_by) {
            return Err(AppError::TermiDB(format!(
                "Invalid sort column: {}",
                query.sort_by.to_value()
            )));
        }
        let sort_direction = query.sort_order.to_value();
        let sort_col = query.sort_by.to_value();
        let count: usize = self
            .conn
            .query_row("SELECT COUNT(*) FROM results", [], |row| row.get(0))?;

        let sql_payload = format!(
            "SELECT
                id,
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
                unixepoch(created_at),
                unixepoch(created_at, 'localtime')
              FROM results
             ORDER BY {} {}
             LIMIT {} OFFSET {}",
            sort_col, sort_direction, query.limit, query.offset
        );

        let mut statement = self.conn.prepare(&sql_payload)?;

        let results: Result<Vec<LeaderboardResult>, rusqlite::Error> = statement
            .query_map([], |row| {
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
            })?
            .collect();
        let results = results?;
        let has_more = query.offset + results.len() < count;

        Ok(LeaderboardState {
            count,
            has_more,
            data: results,
        })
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

    #[test]
    fn test_best_wpm_has_the_same_settings() {
        let mut db = create_test_db();
        let mut result = Db::build_result(
            &Config::default(),
            &Tracker::new("a".to_string(), Mode::with_time(30)),
        );
        assert_eq!(db.best_wpm(&result).unwrap(), None);
        for wpm in [80, 92, 85] {
            result.wpm = wpm;
            db.write_result(result.clone()).unwrap();
        }
        assert_eq!(db.best_wpm(&result).unwrap(), Some(92));
        for change in [
            |result: &mut LeaderboardResult| result.mode_value = 60,
            |result: &mut LeaderboardResult| result.mode_kind = "Words".to_string(),
            |result: &mut LeaderboardResult| result.language = "spanish".to_string(),
            |result: &mut LeaderboardResult| result.numbers = true,
            |result: &mut LeaderboardResult| result.symbols = true,
            |result: &mut LeaderboardResult| result.punctuation = true,
        ] {
            let mut other = result.clone();
            change(&mut other);
            assert_eq!(db.best_wpm(&other).unwrap(), None);
        }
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
