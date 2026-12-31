use crate::db::{
    Db, LeaderboardColumn, LeaderboardQuery, LeaderboardResult, LeaderboardState, SortOrder,
};
use ratatui::widgets::TableState;
use std::vec::IntoIter;

#[derive(Debug, Clone, PartialEq)]
pub enum SortColumn {
    Mode,
    Language,
    Wpm,
    RawWpm,
    Accuracy,
    Consistency,
    ErrorCount,
    CreatedAt,
}

impl SortColumn {
    /// Converts `SortColumn` into a `LeaderboardColumn` compatible value
    pub fn to_value(&self) -> &'static str {
        match self {
            SortColumn::Mode => "mode_kind",
            SortColumn::Language => "language",
            SortColumn::Wpm => "wpm",
            SortColumn::RawWpm => "raw_wpm",
            SortColumn::Accuracy => "accuracy",
            SortColumn::Consistency => "consistency",
            SortColumn::ErrorCount => "error_count",
            SortColumn::CreatedAt => "created_at",
        }
    }

    /// Converts a `SortColumn` into a readable title
    pub fn to_display(&self) -> &'static str {
        match self {
            SortColumn::Mode => "Mode",
            SortColumn::Language => "Language",
            SortColumn::Wpm => "WPM",
            SortColumn::RawWpm => "Raw",
            SortColumn::Accuracy => "Accuracy",
            SortColumn::Consistency => "Consistency",
            SortColumn::ErrorCount => "Errors",
            SortColumn::CreatedAt => "Date",
        }
    }

    /// Returns all the available `SortColumn`
    pub fn all() -> Vec<SortColumn> {
        vec![
            SortColumn::Mode,
            SortColumn::Language,
            SortColumn::Wpm,
            SortColumn::RawWpm,
            SortColumn::Accuracy,
            SortColumn::Consistency,
            SortColumn::ErrorCount,
            SortColumn::CreatedAt,
        ]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LeaderboardMotion {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

pub enum LoadType {
    /// First load
    Initial,
    /// Load more data
    More,
    /// Reload current data
    Refresh,
}

#[derive(Default, Debug, Clone)]
pub enum LeaderboardStatus {
    Open,
    #[default]
    Closed,
    Loading,
    Error(String),
}

#[derive(Default, Debug, Clone)]
pub struct Leaderboard {
    status: LeaderboardStatus,
    query: LeaderboardQuery,
    /// See `Db::query_next`
    ids_ahead: IntoIter<i64>,
    pub state: Option<LeaderboardState>,
    pub table: TableState,
    /// How many results there is space for
    pub visible_rows: usize,
}

/// How many results it reads at once on the way to the last one
const MAX_ROWS_AT_ONCE: usize = 10_000;

impl Leaderboard {
    pub fn new() -> Self {
        let mut leaderboard = Self::default();
        leaderboard.table.select(Some(0));
        leaderboard
    }

    pub fn open(&mut self, db: &Db) {
        self.status = LeaderboardStatus::Closed;
        self.load(db, LoadType::Initial);
        self.table.select(Some(0));
    }

    pub fn close(&mut self) {
        self.clear();
    }

    pub fn toggle(&mut self, db: &Db) {
        if self.is_open() {
            self.close();
        } else {
            self.open(db);
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self.status, LeaderboardStatus::Open)
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.status, LeaderboardStatus::Loading)
    }

    fn clear(&mut self) {
        self.status = LeaderboardStatus::Closed;
        self.state = None;
        self.ids_ahead = IntoIter::default();
        self.query.offset = 0;
        self.table = TableState::default();
    }

    pub fn data(&self) -> &[LeaderboardResult] {
        if let Some(state) = &self.state {
            &state.data
        } else {
            &[]
        }
    }

    pub fn is_empty(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.data.is_empty())
    }

    pub fn has_more(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.has_more)
    }

    fn load(&mut self, db: &Db, load_type: LoadType) {
        if matches!(load_type, LoadType::More) && !self.has_more() {
            return;
        }

        self.status = LeaderboardStatus::Loading;

        match load_type {
            LoadType::Initial | LoadType::Refresh => {
                self.query.offset = 0;
                self.ids_ahead = IntoIter::default();
            }
            LoadType::More => {
                if let Some(state) = &self.state {
                    self.query.offset = state.data.len();
                } else {
                    self.query.offset = 0;
                }
            }
        }

        match db.query_next(&self.query, &mut self.ids_ahead) {
            Ok(new_state) => {
                match load_type {
                    LoadType::Initial | LoadType::Refresh => {
                        self.state = Some(new_state);
                    }
                    LoadType::More => {
                        if let Some(existing) = &mut self.state {
                            existing.data.extend(new_state.data);
                            existing.has_more = new_state.has_more;
                            existing.count = new_state.count;
                        } else {
                            self.state = Some(new_state);
                        }
                    }
                }
                self.status = LeaderboardStatus::Open;
            }
            Err(e) => {
                // some of these are gone, so a second attempt has to start over
                self.ids_ahead = IntoIter::default();
                self.status = LeaderboardStatus::Error(e.to_string());
            }
        }
    }

    pub fn navigate(&mut self, db: &Db, motion: LeaderboardMotion) {
        if self.data().is_empty() {
            return;
        }
        // the last one is still there after a page, to see where it goes on
        let page = self.visible_rows.saturating_sub(1).max(1);
        let current = self.table.selected().unwrap_or(0);
        let wanted = match motion {
            LeaderboardMotion::Up => current.saturating_sub(1),
            LeaderboardMotion::Down => current + 1,
            LeaderboardMotion::PageUp => current.saturating_sub(page),
            LeaderboardMotion::PageDown => current + page,
            LeaderboardMotion::Home => 0,
            LeaderboardMotion::End => usize::MAX,
        };
        self.load_up_to(db, wanted);
        self.table
            .select(Some(wanted.min(self.data().len().saturating_sub(1))));
    }

    fn load_up_to(&mut self, db: &Db, idx: usize) {
        let usual_limit = self.query.limit;
        if idx == usize::MAX {
            self.query.limit = MAX_ROWS_AT_ONCE;
        }
        while self.data().len() <= idx && self.has_more() {
            let count = self.data().len();
            self.load(db, LoadType::More);
            // something went wrong, or somebody else deleted the rest
            if self.data().len() == count {
                break;
            }
        }
        self.query.limit = usual_limit;
    }

    pub fn sort(&mut self, col: SortColumn, db: &Db) {
        let target_column = match col {
            SortColumn::Mode => LeaderboardColumn::ModeKind,
            SortColumn::Language => LeaderboardColumn::Language,
            SortColumn::Wpm => LeaderboardColumn::Wpm,
            SortColumn::RawWpm => LeaderboardColumn::RawWpm,
            SortColumn::Accuracy => LeaderboardColumn::Accuracy,
            SortColumn::Consistency => LeaderboardColumn::Consistency,
            SortColumn::ErrorCount => LeaderboardColumn::ErrorCount,
            SortColumn::CreatedAt => LeaderboardColumn::CreatedAt,
        };

        let current_col_str = self.query.sort_by.to_value();
        let target_col_str = target_column.to_value();

        if current_col_str == target_col_str {
            self.query.sort_order = match self.query.sort_order {
                SortOrder::Descending => SortOrder::Ascending,
                SortOrder::Ascending => SortOrder::Descending,
            };
        } else {
            self.query.sort_by = target_column;
            self.query.sort_order = SortOrder::Descending;
        }

        self.load(db, LoadType::Refresh);
        self.table.select(Some(0));
    }

    pub fn current_sort(&self) -> (&LeaderboardColumn, &SortOrder) {
        (&self.query.sort_by, &self.query.sort_order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;
    use rand::{Rng, SeedableRng, rngs::StdRng};

    fn create_test_db() -> Db {
        Db::new_in_memory().expect("Failed to create test database")
    }

    #[test]
    fn test_leaderboard_setup() {
        let leaderboard = Leaderboard::new();
        assert!(!leaderboard.is_open());
        assert!(leaderboard.data().is_empty());
        assert_eq!(leaderboard.data().len(), 0);
    }

    #[test]
    fn test_leaderboard_load_initial() {
        let mut db = create_test_db();
        db.reset().unwrap();
        db.insert_test_result("time", 60, "english", 80, 95);
        db.insert_test_result("words", 25, "english", 70, 90);

        let mut leaderboard = Leaderboard::new();
        leaderboard.open(&db);

        assert!(leaderboard.is_open());
        assert_eq!(leaderboard.data().len(), 2);
    }

    #[test]
    fn test_leaderboard_load_empty() {
        let db = create_test_db();
        db.reset().unwrap();

        let mut leaderboard = Leaderboard::new();
        leaderboard.open(&db);

        assert!(leaderboard.is_open());
        assert!(leaderboard.data().is_empty());
    }

    #[test]
    fn test_load_more_no_state() {
        let mut db = create_test_db();
        db.reset().unwrap();
        db.insert_test_result("time", 60, "english", 80, 95);

        let mut leaderboard = Leaderboard::new();
        leaderboard.load(&db, LoadType::More);

        assert!(!leaderboard.is_open());
        assert!(leaderboard.data().is_empty());
    }

    #[test]
    fn test_load_more_when_no_more_data() {
        let mut db = create_test_db();
        db.reset().unwrap();
        db.insert_test_result("time", 60, "english", 80, 95);
        db.insert_test_result("words", 25, "english", 70, 90);

        let mut leaderboard = Leaderboard::new();
        leaderboard.open(&db);

        let initial_len = leaderboard.data().len();
        assert_eq!(initial_len, 2);

        leaderboard.load(&db, LoadType::More);

        assert_eq!(leaderboard.data().len(), initial_len);
        assert!(leaderboard.is_open());
    }

    #[test]
    fn test_offset_calculation() {
        let mut db = create_test_db();
        db.reset().unwrap();
        for i in 0..3 {
            db.insert_test_result("time", 60, "english", (80 + i) as u16, 95);
        }

        let mut leaderboard = Leaderboard::new();
        leaderboard.query.limit = 1;
        leaderboard.open(&db);

        assert_eq!(leaderboard.data().len(), 1);
        assert_eq!(leaderboard.query.offset, 0);
        assert!(leaderboard.has_more());

        leaderboard.load(&db, LoadType::More); // offset = 1

        assert_eq!(leaderboard.data().len(), 2);
        assert!(leaderboard.has_more());
        assert_eq!(leaderboard.query.offset, 1);

        leaderboard.load(&db, LoadType::More); // offset = 2
        assert_eq!(leaderboard.data().len(), 3);
        assert!(!leaderboard.has_more());
        assert_eq!(leaderboard.query.offset, 2);
    }

    /// Lots of results with the same values, as that is where an order can go wrong
    fn insert_random_results(db: &mut Db, count: usize) {
        let mut rng = StdRng::seed_from_u64(count as u64);
        for _ in 0..count {
            let language = ["english", "English", "spanish", "日本語", ""][rng.random_range(0..5)];
            let created_at = DateTime::from_timestamp(rng.random_range(0..2_000_000_000), 0);
            db.write_result(LeaderboardResult {
                id: None,
                mode_kind: ["Time", "Words"][rng.random_range(0..2)].to_string(),
                mode_value: rng.random_range(1..4) * 15,
                language: language.to_string(),
                wpm: rng.random_range(60..90),
                raw_wpm: rng.random_range(60..90),
                accuracy: rng.random_range(80..=100),
                consistency: rng.random_range(50..=100),
                error_count: rng.random_range(0..12),
                numbers: rng.random(),
                symbols: rng.random(),
                punctuation: rng.random(),
                created_at: created_at.unwrap().fixed_offset(),
            })
            .unwrap();
        }
        // of a version that did not know it yet, and results that are not there anymore
        db.execute("UPDATE results SET raw_wpm = NULL WHERE id % 17 = 0");
        db.execute("DELETE FROM results WHERE id % 13 = 0");
    }

    fn assert_same(left: &[LeaderboardResult], right: &[LeaderboardResult]) {
        assert_eq!(format!("{left:?}"), format!("{right:?}"));
    }

    fn ids(leaderboard: &Leaderboard) -> Vec<i64> {
        let ids = leaderboard.data().iter().filter_map(|result| result.id);
        ids.collect()
    }

    fn go_to_the_end(leaderboard: &mut Leaderboard, db: &Db) {
        while leaderboard.has_more() {
            leaderboard.navigate(db, LeaderboardMotion::End);
            leaderboard.navigate(db, LeaderboardMotion::Down);
        }
    }

    /// All ways to sort have to show the same as one query for each page. The last one needs more
    /// ids than are looked up at once.
    #[test]
    fn test_pages_are_the_same_as_with_an_offset() {
        for count in [0, 1, 25, 26, 27, 28, 54, 1200] {
            let mut db = create_test_db();
            insert_random_results(&mut db, count);
            let mut leaderboard = Leaderboard::new();
            leaderboard.open(&db);
            for column in SortColumn::all() {
                // the second time is the other way around
                for _ in 0..2 {
                    leaderboard.sort(column.clone(), &db);
                    let mut query = leaderboard.query.clone();
                    let mut expected = db.query_data(&query).unwrap();
                    loop {
                        assert_same(leaderboard.data(), &expected.data);
                        let state = leaderboard.state.as_ref().unwrap();
                        assert_eq!(state.count, expected.count);
                        assert_eq!(state.has_more, expected.has_more);
                        if !expected.has_more {
                            break;
                        }
                        query.offset = expected.data.len();
                        let page = db.query_data(&query).unwrap();
                        expected.data.extend(page.data);
                        expected.has_more = page.has_more;

                        leaderboard.table.select(Some(query.offset - 1));
                        leaderboard.navigate(&db, LeaderboardMotion::Down);
                        assert_eq!(leaderboard.table.selected(), Some(query.offset));
                    }
                }
            }
        }
    }

    #[test]
    fn test_moving_by_pages_and_to_the_ends() {
        // more ids than are looked up at once
        let mut db = create_test_db();
        insert_random_results(&mut db, 1200);
        for column in SortColumn::all() {
            let mut leaderboard = Leaderboard::new();
            leaderboard.open(&db);
            leaderboard.sort(column, &db);
            let count = leaderboard.state.as_ref().unwrap().count;
            leaderboard.visible_rows = 21;
            let mut go = |motion| {
                leaderboard.navigate(&db, motion);
                let selected = leaderboard.table.selected().unwrap();
                assert!(selected < leaderboard.data().len());
                selected
            };
            assert_eq!(go(LeaderboardMotion::PageUp), 0);
            assert_eq!(go(LeaderboardMotion::PageDown), 20);
            assert_eq!(go(LeaderboardMotion::PageDown), 40);
            assert_eq!(go(LeaderboardMotion::PageUp), 20);
            assert_eq!(go(LeaderboardMotion::End), count - 1);
            assert_eq!(go(LeaderboardMotion::PageDown), count - 1);
            assert_eq!(go(LeaderboardMotion::Home), 0);

            let mut query = leaderboard.query.clone();
            assert_eq!(query.limit, 25);
            (query.offset, query.limit) = (0, count);
            assert_same(leaderboard.data(), &db.query_data(&query).unwrap().data);
        }
    }

    #[test]
    fn test_the_best_result_is_first() {
        let mut db = create_test_db();
        for wpm in [70, 90, 80] {
            db.insert_test_result("Time", 60, "english", wpm, 95);
        }
        let mut leaderboard = Leaderboard::new();
        leaderboard.open(&db);
        assert_eq!(leaderboard.data()[0].wpm, 90);
    }

    #[test]
    fn test_sorting_and_reopening_start_over() {
        let mut db = create_test_db();
        insert_random_results(&mut db, 200);
        let mut leaderboard = Leaderboard::new();
        leaderboard.open(&db);
        leaderboard.sort(SortColumn::ErrorCount, &db);
        leaderboard.load(&db, LoadType::More);
        for column in [SortColumn::RawWpm, SortColumn::Wpm, SortColumn::Language] {
            leaderboard.sort(column, &db);
            assert_eq!(leaderboard.data().len(), 25);
            leaderboard.load(&db, LoadType::More);
            let mut query = leaderboard.query.clone();
            (query.offset, query.limit) = (0, 50);
            assert_same(leaderboard.data(), &db.query_data(&query).unwrap().data);
        }

        // both with and without closing it first
        for is_closed in [false, true] {
            if is_closed {
                leaderboard.close();
            }
            db.insert_test_result("Time", 60, "zulu", 80, 95);
            leaderboard.open(&db);
            go_to_the_end(&mut leaderboard, &db);
            let mut query = leaderboard.query.clone();
            (query.offset, query.limit) = (0, 1000);
            assert_same(leaderboard.data(), &db.query_data(&query).unwrap().data);
        }
    }

    /// Another termitype may save or delete results while the list is open
    #[test]
    fn test_results_change_while_open() {
        let mut db = create_test_db();
        for errors in 0..100 {
            db.insert_test_result("Time", 60, "english", 80, 95);
            db.execute(&format!(
                "UPDATE results SET error_count = {errors} WHERE id = last_insert_rowid()"
            ));
        }
        let mut leaderboard = Leaderboard::new();
        leaderboard.open(&db);
        leaderboard.sort(SortColumn::ErrorCount, &db);
        leaderboard.load(&db, LoadType::More);

        // the new one is not there before it is sorted again, but nothing is shown twice
        db.insert_test_result("Time", 60, "english", 80, 95);
        db.execute("UPDATE results SET error_count = 1000 WHERE id = 101");
        // one that is on the screen already, and most of those that would be next
        db.execute("DELETE FROM results WHERE id = 99 OR id BETWEEN 11 AND 49");
        leaderboard.load(&db, LoadType::More);
        let expected: Vec<i64> = (50..=100).rev().chain((1..=10).rev()).collect();
        assert_eq!(ids(&leaderboard), expected);
        assert!(!leaderboard.has_more());
        assert_eq!(leaderboard.state.as_ref().unwrap().count, expected.len());

        leaderboard.sort(SortColumn::RawWpm, &db);
        leaderboard.sort(SortColumn::ErrorCount, &db);
        assert_eq!(ids(&leaderboard)[..3], [101, 100, 98]);
    }

    #[test]
    fn test_reset_while_open() {
        for pages in [1, 2] {
            let mut db = create_test_db();
            insert_random_results(&mut db, 100);
            let mut leaderboard = Leaderboard::new();
            leaderboard.open(&db);
            leaderboard.sort(SortColumn::Language, &db);
            for _ in 1..pages {
                leaderboard.load(&db, LoadType::More);
            }
            let shown = ids(&leaderboard);
            db.reset().unwrap();
            go_to_the_end(&mut leaderboard, &db);
            assert_eq!(ids(&leaderboard), shown);
            assert!(leaderboard.is_open());
        }
    }

    #[test]
    fn test_nothing_is_missing_after_an_error() {
        let mut db = create_test_db();
        insert_random_results(&mut db, 200);
        let mut leaderboard = Leaderboard::new();
        leaderboard.open(&db);
        leaderboard.sort(SortColumn::Language, &db);
        let mut query = leaderboard.query.clone();
        query.limit = 1000;
        let expected = db.query_data(&query).unwrap();
        leaderboard.load(&db, LoadType::More);

        // in the middle of the next page
        let id = expected.data[60].id.unwrap();
        db.execute(&format!(
            "UPDATE results SET created_at = 'x' || created_at WHERE id = {id}"
        ));
        leaderboard.load(&db, LoadType::More);
        assert!(!leaderboard.is_open());
        db.execute(&format!(
            "UPDATE results SET created_at = substr(created_at, 2) WHERE id = {id}"
        ));
        go_to_the_end(&mut leaderboard, &db);
        assert!(leaderboard.is_open());
        assert_same(leaderboard.data(), &expected.data);
    }
}
