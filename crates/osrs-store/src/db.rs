//! The SQLite file: a key/value cache with fetch times, and stat history.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};

use crate::{Result, StoreError};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS cache (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    fetched_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS player_snapshots (
    id       INTEGER PRIMARY KEY,
    player   TEXT NOT NULL COLLATE NOCASE,
    taken_at INTEGER NOT NULL,
    data     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS player_snapshots_by_player
    ON player_snapshots (player, taken_at);
CREATE TABLE IF NOT EXISTS goals (
    id         INTEGER PRIMARY KEY,
    data       TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS notes (
    id         INTEGER PRIMARY KEY,
    text       TEXT NOT NULL,
    approved   INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
PRAGMA user_version = 2;
";

/// A cached value and when it was fetched (unix seconds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheRow {
    pub value: String,
    pub fetched_at: i64,
}

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|source| StoreError::Io {
                path: dir.to_path_buf(),
                source,
            })?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        // A panic while holding the lock can't leave SQLite half-written, so
        // recovering from poisoning is safe.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn cache_get(&self, key: &str) -> Result<Option<CacheRow>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT value, fetched_at FROM cache WHERE key = ?1",
                [key],
                |r| {
                    Ok(CacheRow {
                        value: r.get(0)?,
                        fetched_at: r.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn cache_put(&self, key: &str, value: &str, fetched_at: i64) -> Result<()> {
        self.conn().execute(
            "INSERT INTO cache (key, value, fetched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, fetched_at = excluded.fetched_at",
            params![key, value, fetched_at],
        )?;
        Ok(())
    }

    pub fn cache_delete(&self, key: &str) -> Result<()> {
        self.conn()
            .execute("DELETE FROM cache WHERE key = ?1", params![key])?;
        Ok(())
    }

    /// Remove every cached response. Stat history is kept.
    pub fn clear_cache(&self) -> Result<()> {
        self.conn().execute("DELETE FROM cache", [])?;
        Ok(())
    }

    pub fn record_snapshot(&self, player: &str, taken_at: i64, data: &str) -> Result<()> {
        self.conn().execute(
            "INSERT INTO player_snapshots (player, taken_at, data) VALUES (?1, ?2, ?3)",
            params![player, taken_at, data],
        )?;
        Ok(())
    }

    /// Stat snapshots taken at or after `since`, oldest first, plus the
    /// newest one from before it (the starting point for "gained since").
    pub fn snapshots_since(&self, player: &str, since: i64) -> Result<Vec<(i64, String)>> {
        let conn = self.conn();
        let before: Option<(i64, String)> = conn
            .query_row(
                "SELECT taken_at, data FROM player_snapshots WHERE player = ?1 AND taken_at < ?2
                 ORDER BY taken_at DESC LIMIT 1",
                params![player, since],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let mut stmt = conn.prepare(
            "SELECT taken_at, data FROM player_snapshots WHERE player = ?1 AND taken_at >= ?2
             ORDER BY taken_at",
        )?;
        let rows = stmt.query_map(params![player, since], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut out: Vec<(i64, String)> = before.into_iter().collect();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// The player's goals, as (id, JSON).
    pub fn goals(&self) -> Result<Vec<(i64, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, data FROM goals ORDER BY id")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.map(|r| r.map_err(StoreError::from)).collect()
    }

    pub fn add_goal(&self, data: &str, at: i64) -> Result<i64> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO goals (data, created_at) VALUES (?1, ?2)",
            params![data, at],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn update_goal(&self, id: i64, data: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE goals SET data = ?2 WHERE id = ?1",
            params![id, data],
        )?;
        Ok(())
    }

    pub fn remove_goal(&self, id: i64) -> Result<()> {
        self.conn()
            .execute("DELETE FROM goals WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Notes for the chat, as (id, text, approved).
    pub fn notes(&self) -> Result<Vec<(i64, String, bool)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, text, approved FROM notes ORDER BY id")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)))?;
        rows.map(|r| r.map_err(StoreError::from)).collect()
    }

    pub fn add_note(&self, text: &str, approved: bool, at: i64) -> Result<i64> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO notes (text, approved, created_at) VALUES (?1, ?2, ?3)",
            params![text, approved as i64, at],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn approve_note(&self, id: i64) -> Result<()> {
        self.conn()
            .execute("UPDATE notes SET approved = 1 WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn remove_note(&self, id: i64) -> Result<()> {
        self.conn()
            .execute("DELETE FROM notes WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn snapshot_count(&self, player: &str) -> Result<u64> {
        let count: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM player_snapshots WHERE player = ?1",
            [player],
            |r| r.get(0),
        )?;
        Ok(count.max(0) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_upserts() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.cache_get("k").unwrap(), None);
        s.cache_put("k", "1", 10).unwrap();
        s.cache_put("k", "2", 20).unwrap();
        let row = s.cache_get("k").unwrap().unwrap();
        assert_eq!((row.value.as_str(), row.fetched_at), ("2", 20));
        s.clear_cache().unwrap();
        assert_eq!(s.cache_get("k").unwrap(), None);
    }

    #[test]
    fn goals_notes_and_history() {
        let s = Store::open_in_memory().unwrap();
        let g = s
            .add_goal(r#"{"level":{"skill":"Fishing","level":80}}"#, 1)
            .unwrap();
        assert_eq!(s.goals().unwrap().len(), 1);
        s.remove_goal(g).unwrap();
        assert!(s.goals().unwrap().is_empty());
        let n = s.add_note("I play on mobile", false, 1).unwrap();
        assert!(!s.notes().unwrap()[0].2);
        s.approve_note(n).unwrap();
        assert!(s.notes().unwrap()[0].2);
        s.record_snapshot("A", 100, "old").unwrap();
        s.record_snapshot("A", 200, "mid").unwrap();
        s.record_snapshot("A", 300, "new").unwrap();
        let since = s.snapshots_since("a", 150).unwrap();
        let data: Vec<&str> = since.iter().map(|(_, d)| d.as_str()).collect();
        assert_eq!(
            data,
            vec!["old", "mid", "new"],
            "starts from the last one before"
        );
    }

    #[test]
    fn snapshots_match_names_case_insensitively() {
        let s = Store::open_in_memory().unwrap();
        s.record_snapshot("Lynx Titan", 1, "{}").unwrap();
        s.record_snapshot("lynx titan", 2, "{}").unwrap();
        assert_eq!(s.snapshot_count("LYNX TITAN").unwrap(), 2);
    }
}
