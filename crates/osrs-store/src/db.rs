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
PRAGMA user_version = 1;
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
    fn snapshots_match_names_case_insensitively() {
        let s = Store::open_in_memory().unwrap();
        s.record_snapshot("Lynx Titan", 1, "{}").unwrap();
        s.record_snapshot("lynx titan", 2, "{}").unwrap();
        assert_eq!(s.snapshot_count("LYNX TITAN").unwrap(), 2);
    }
}
