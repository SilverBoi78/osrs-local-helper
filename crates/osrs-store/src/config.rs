//! The TOML config file.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Result, StoreError, paths};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub player: PlayerConfig,
    pub model: ModelConfig,
    pub storage: StorageConfig,
    pub sources: SourcesConfig,
    /// What the player is wearing, by slot (head, cape, neck, ammo, weapon,
    /// body, shield, legs, hands, feet, ring) -> item name.
    pub gear: std::collections::BTreeMap<String, String>,
    pub combat: CombatConfig,
    /// Levels the player entered for skills the hiscores don't rank
    /// (skill -> level). Ranked skills always come from the hiscores.
    pub levels: std::collections::BTreeMap<String, u32>,
}

/// Combat assumptions for DPS.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CombatConfig {
    /// "none", "regular" or "super" (super attack/strength, super combat).
    pub potion: Option<String>,
    /// Prayers unlocked by scrolls, which the hiscores can't show:
    /// "rigour", "augury", "deadeye", "mystic-vigour".
    pub unlocked_prayers: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerConfig {
    /// The RuneScape name the app is set up for.
    pub name: Option<String>,
    /// Whether the account has membership. Unset means yes; the hiscores
    /// can't tell us.
    pub members: Option<bool>,
}

impl PlayerConfig {
    pub fn is_member(&self) -> bool {
        self.members.unwrap_or(true)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelConfig {
    /// OpenAI-compatible base URL, for example `http://localhost:11434/v1`.
    pub endpoint: Option<String>,
    /// Model name as the server lists it.
    pub model: Option<String>,
    /// Start the runner for `endpoint` (Ollama or LM Studio) when the
    /// desktop app opens, if it isn't running. The app stops it on exit.
    pub start_runner: bool,
    /// Which model answers the chat: `"chatgpt"` for the player's ChatGPT
    /// plan (Sign in with ChatGPT) or `"local"` for the model above. Unset
    /// means ChatGPT, unless a local server was set up before ChatGPT was
    /// the default.
    pub provider: Option<String>,
    /// The ChatGPT model to use, as OpenAI lists it for the account.
    pub chatgpt_model: Option<String>,
}

impl ModelConfig {
    /// ChatGPT was chosen by name (the CLI only follows an explicit choice).
    pub fn uses_chatgpt(&self) -> bool {
        self.provider.as_deref() == Some("chatgpt")
    }

    /// Whether the desktop chat uses the local model. ChatGPT is the
    /// default; the local model is opt-in.
    pub fn local_chat(&self) -> bool {
        match self.provider.as_deref() {
            Some("chatgpt") => false,
            Some(_) => true,
            None => self.endpoint.is_some(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageConfig {
    /// Overrides the default data folder.
    pub data_dir: Option<PathBuf>,
}

/// Endpoint overrides, in case an API moves before the app is updated.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourcesConfig {
    pub hiscores: Option<String>,
    pub prices: Option<String>,
}

impl Config {
    /// Load from `path`. A missing file gives the defaults.
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|source| StoreError::ConfigParse {
                path: path.to_path_buf(),
                source,
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(StoreError::Io {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let io = |source| StoreError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let text = toml::to_string_pretty(self)?;
        std::fs::write(path, text).map_err(io)
    }

    /// The data folder: the configured override, or the per-OS default.
    pub fn data_dir(&self) -> Result<PathBuf> {
        match &self.storage.data_dir {
            Some(dir) => Ok(dir.clone()),
            None => paths::default_data_dir(),
        }
    }

    pub fn db_path(&self) -> Result<PathBuf> {
        Ok(self.data_dir()?.join(paths::DB_FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_default_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/config.toml");
        assert_eq!(Config::load(&path).unwrap(), Config::default());

        let mut cfg = Config::default();
        cfg.player.name = Some("Lynx Titan".into());
        cfg.model.endpoint = Some("http://localhost:11434/v1".into());
        cfg.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), cfg);
    }

    #[test]
    fn partial_file_fills_defaults() {
        let cfg: Config = toml::from_str("[player]\nname = \"Zezima\"\n").unwrap();
        assert_eq!(cfg.player.name.as_deref(), Some("Zezima"));
        assert_eq!(cfg.model, ModelConfig::default());
    }

    #[test]
    fn chatgpt_is_the_default_chat() {
        let mut m = ModelConfig::default();
        assert!(!m.local_chat());
        // Set up before ChatGPT was the default: keep using it.
        m.endpoint = Some("http://localhost:11434/v1".into());
        assert!(m.local_chat());
        m.provider = Some("chatgpt".into());
        assert!(!m.local_chat());
        m.provider = Some("local".into());
        m.endpoint = None;
        assert!(m.local_chat());
    }
}
