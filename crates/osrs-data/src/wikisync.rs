//! WikiSync: quest, diary and level data that players choose to share with
//! the OSRS Wiki through its RuneLite plugin. Optional: most players won't
//! have it, and then quests and diaries are reported as unknown.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{DataError, Result, hiscores::normalize_name, http::get_json};

pub const DEFAULT_BASE: &str = "https://sync.runescape.wiki";

/// Progress on one quest, as WikiSync reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum QuestState {
    NotStarted,
    Started,
    Done,
}

impl QuestState {
    fn from_code(code: i64) -> Self {
        match code {
            2 => QuestState::Done,
            1 => QuestState::Started,
            _ => QuestState::NotStarted,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncData {
    pub username: String,
    /// When the plugin last synced, as the API reports it (ISO 8601).
    pub synced_at: String,
    /// Quest name -> progress.
    pub quests: HashMap<String, QuestState>,
    /// Diary region ("Varrock") -> tier ("Elite") -> complete.
    pub diaries: HashMap<String, HashMap<String, bool>>,
    /// Real skill levels, including skills too low for the hiscores.
    pub levels: HashMap<String, u32>,
}

impl SyncData {
    pub fn quest(&self, name: &str) -> QuestState {
        self.quests
            .iter()
            .find(|(q, _)| q.eq_ignore_ascii_case(name))
            .map(|(_, s)| *s)
            .unwrap_or(QuestState::NotStarted)
    }

    pub fn diary_done(&self, region: &str, tier: &str) -> bool {
        self.diaries
            .iter()
            .find(|(r, _)| r.eq_ignore_ascii_case(region))
            .and_then(|(_, tiers)| tiers.iter().find(|(t, _)| t.eq_ignore_ascii_case(tier)))
            .is_some_and(|(_, done)| *done)
    }
}

#[derive(Deserialize)]
struct RawSync {
    username: String,
    timestamp: String,
    // Real responses contain nulls here and there (a diary tier with
    // `"complete": null`), so every value is optional.
    #[serde(default)]
    quests: HashMap<String, Option<i64>>,
    #[serde(default)]
    achievement_diaries: HashMap<String, HashMap<String, Option<RawDiaryTier>>>,
    #[serde(default)]
    levels: HashMap<String, Option<u32>>,
}

impl RawSync {
    fn into_data(self) -> SyncData {
        SyncData {
            username: self.username,
            synced_at: self.timestamp,
            quests: self
                .quests
                .into_iter()
                .map(|(q, code)| (q, QuestState::from_code(code.unwrap_or(0))))
                .collect(),
            diaries: self
                .achievement_diaries
                .into_iter()
                .map(|(region, tiers)| {
                    let tiers = tiers
                        .into_iter()
                        .map(|(t, d)| (t, d.and_then(|d| d.complete).unwrap_or(false)))
                        .collect();
                    (region, tiers)
                })
                .collect(),
            levels: self
                .levels
                .into_iter()
                .filter_map(|(k, v)| Some((k, v?)))
                .collect(),
        }
    }
}

impl SyncData {
    /// Parse a WikiSync API response body.
    pub fn from_json(body: &str) -> serde_json::Result<SyncData> {
        serde_json::from_str::<RawSync>(body).map(RawSync::into_data)
    }
}

#[derive(Deserialize)]
struct RawDiaryTier {
    #[serde(default)]
    complete: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct WikiSyncClient {
    http: reqwest::Client,
    base: String,
}

impl WikiSyncClient {
    pub fn new(http: reqwest::Client) -> Self {
        Self::with_base(http, DEFAULT_BASE)
    }

    pub fn with_base(http: reqwest::Client, base: impl Into<String>) -> Self {
        Self {
            http,
            base: base.into().trim_end_matches('/').to_string(),
        }
    }

    /// The player's synced data, or `None` if they haven't used the plugin.
    pub async fn lookup(&self, name: &str) -> Result<Option<SyncData>> {
        let name = normalize_name(name)?;
        let url = format!("{}/runelite/player/{}/STANDARD", self.base, name);
        match get_json::<RawSync>(self.http.get(url)).await {
            Ok(raw) => Ok(Some(raw.into_data())),
            // The API answers 400 "NO_USER_DATA" for players who never synced.
            Err(DataError::Status {
                status: 400 | 404, ..
            }) => Ok(None),
            Err(e) => Err(e),
        }
    }
}
