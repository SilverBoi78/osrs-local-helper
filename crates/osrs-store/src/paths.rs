//! Per-OS folders, via the `directories` crate.
//!
//! | OS      | Config                                   | Data                                        |
//! |---------|------------------------------------------|---------------------------------------------|
//! | Linux   | `~/.config/osrs-local-helper`            | `~/.local/share/osrs-local-helper`          |
//! | macOS   | `~/Library/Application Support/osrs-local-helper` | same                               |
//! | Windows | `%APPDATA%\osrs-local-helper\config`     | `%APPDATA%\osrs-local-helper\data`          |

use std::path::PathBuf;

use directories::ProjectDirs;

use crate::{Result, StoreError};

pub const APP_DIR_NAME: &str = "osrs-local-helper";
pub const CONFIG_FILE: &str = "config.toml";
pub const DB_FILE: &str = "helper.sqlite3";
pub const CHATGPT_FILE: &str = "chatgpt.json";

fn dirs() -> Result<ProjectDirs> {
    ProjectDirs::from("", "", APP_DIR_NAME).ok_or(StoreError::NoHomeDir)
}

/// Where the config file lives. `OSRS_HELPER_CONFIG` overrides it.
pub fn config_file() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("OSRS_HELPER_CONFIG") {
        return Ok(PathBuf::from(p));
    }
    Ok(dirs()?.config_dir().join(CONFIG_FILE))
}

/// The Sign in with ChatGPT tokens, next to the config file.
pub fn chatgpt_file() -> Result<PathBuf> {
    let config = config_file()?;
    Ok(config
        .parent()
        .map(|d| d.join(CHATGPT_FILE))
        .unwrap_or_else(|| PathBuf::from(CHATGPT_FILE)))
}

/// Default folder for the database (cache, history, goals).
pub fn default_data_dir() -> Result<PathBuf> {
    Ok(dirs()?.data_dir().to_path_buf())
}
