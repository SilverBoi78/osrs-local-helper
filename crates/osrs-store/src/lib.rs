//! Everything the helper keeps on the player's machine: the config file, the
//! SQLite cache and stat history, plus [`Hub`], which serves data from the
//! cache when it is fresh and falls back to stale data when offline.

pub mod config;
pub mod db;
pub mod hub;
pub mod paths;

pub use config::Config;
pub use db::Store;
pub use hub::{Fresh, Hub, Origin, PriceView, Refresh};

use thiserror::Error;

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("database error")]
    Sql(#[from] rusqlite::Error),
    #[error("could not read or write {path}")]
    Io {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("config file {path} is not valid TOML")]
    ConfigParse {
        path: std::path::PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("could not save the config file")]
    ConfigWrite(#[from] toml::ser::Error),
    #[error("cached data is corrupt")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
    #[error("no item with id {0}")]
    UnknownItem(u32),
    #[error("no home folder found to store settings in")]
    NoHomeDir,
    #[error(transparent)]
    Data(#[from] osrs_data::DataError),
}

/// Current time in unix seconds.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// Short human description of how long ago a unix timestamp was ("just now",
/// "5 min ago", "3 h ago", "2 days ago").
pub fn describe_age(then: i64, now: i64) -> String {
    let secs = (now - then).max(0);
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        _ => match secs / 86_400 {
            1 => "1 day ago".into(),
            d => format!("{d} days ago"),
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ages() {
        use super::describe_age as a;
        assert_eq!(a(100, 100), "just now");
        assert_eq!(a(0, 300), "5 min ago");
        assert_eq!(a(0, 7200), "2 h ago");
        assert_eq!(a(0, 86_400), "1 day ago");
        assert_eq!(a(0, 3 * 86_400), "3 days ago");
    }
}
