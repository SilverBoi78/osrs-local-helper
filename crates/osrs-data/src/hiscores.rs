//! Official Old School hiscores (`index_lite.json`).
//!
//! Only the normal (main account) board is supported for now.

use serde::{Deserialize, Serialize};

use crate::{DataError, Result, http::get_json};

pub const DEFAULT_BASE: &str = "https://secure.runescape.com/m=hiscore_oldschool";

/// One skill row. `None` means the hiscores don't rank this skill for the
/// player, so the real value is unknown (it is *not* level 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillEntry {
    pub name: String,
    pub rank: Option<u64>,
    pub level: Option<u32>,
    pub xp: Option<u64>,
}

/// One activity row: boss kill count, clue scrolls, minigame score.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityEntry {
    pub name: String,
    pub rank: Option<u64>,
    pub score: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Player {
    /// Display name as the hiscores spell it.
    pub name: String,
    /// Skills in hiscores order, starting with "Overall".
    pub skills: Vec<SkillEntry>,
    pub activities: Vec<ActivityEntry>,
}

impl Player {
    /// Look up a skill by name, ignoring case.
    pub fn skill(&self, name: &str) -> Option<&SkillEntry> {
        self.skills
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
    }

    pub fn overall(&self) -> Option<&SkillEntry> {
        self.skill("Overall")
    }

    /// Parse a hiscores `index_lite.json` response body.
    pub fn from_hiscores_json(body: &str, fallback_name: &str) -> serde_json::Result<Player> {
        serde_json::from_str::<RawResponse>(body).map(|raw| raw.into_player(fallback_name))
    }

    /// Activities the player is ranked in.
    pub fn ranked_activities(&self) -> impl Iterator<Item = &ActivityEntry> {
        self.activities.iter().filter(|a| a.score.is_some())
    }
}

#[derive(Deserialize)]
struct RawResponse {
    name: Option<String>,
    skills: Vec<RawSkill>,
    #[serde(default)]
    activities: Vec<RawActivity>,
}

#[derive(Deserialize)]
struct RawSkill {
    name: String,
    rank: i64,
    level: i64,
    xp: i64,
}

#[derive(Deserialize)]
struct RawActivity {
    name: String,
    rank: i64,
    score: i64,
}

fn known(v: i64) -> Option<u64> {
    u64::try_from(v).ok()
}

impl RawResponse {
    fn into_player(self, fallback_name: &str) -> Player {
        let skills = self
            .skills
            .into_iter()
            .map(|s| {
                // Below the ranked top the API still sends the real level
                // and XP, with rank -1. Only XP -1 means it doesn't know
                // (the level is then a placeholder 1).
                let known_xp = s.xp >= 0;
                SkillEntry {
                    name: s.name,
                    rank: known(s.rank),
                    level: u32::try_from(s.level).ok().filter(|_| known_xp),
                    xp: known(s.xp),
                }
            })
            .collect();
        let activities = self
            .activities
            .into_iter()
            .map(|a| ActivityEntry {
                name: a.name,
                rank: known(a.rank),
                score: known(a.score).filter(|_| a.rank >= 0),
            })
            .collect();
        Player {
            name: self.name.unwrap_or_else(|| fallback_name.to_string()),
            skills,
            activities,
        }
    }
}

/// Trim a name and check it follows RuneScape naming rules.
pub fn normalize_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    let valid_len = (1..=12).contains(&trimmed.chars().count());
    let valid_chars = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '\u{a0}'));
    if valid_len && valid_chars {
        Ok(trimmed.replace('\u{a0}', " "))
    } else {
        Err(DataError::InvalidName(name.to_string()))
    }
}

#[derive(Debug, Clone)]
pub struct HiscoresClient {
    http: reqwest::Client,
    base: String,
}

/// Which kind of account a name belongs to, going by the hiscore boards it
/// appears on. The helper supports normal accounts only for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccountType {
    Normal,
    Ironman,
    HardcoreIronman,
    UltimateIronman,
}

impl AccountType {
    pub fn label(self) -> &'static str {
        match self {
            AccountType::Normal => "Normal account",
            AccountType::Ironman => "Ironman",
            AccountType::HardcoreIronman => "Hardcore ironman",
            AccountType::UltimateIronman => "Ultimate ironman",
        }
    }
}

impl HiscoresClient {
    pub fn new(http: reqwest::Client) -> Self {
        Self::with_base(http, DEFAULT_BASE)
    }

    pub fn with_base(http: reqwest::Client, base: impl Into<String>) -> Self {
        Self {
            http,
            base: base.into().trim_end_matches('/').to_string(),
        }
    }

    /// The same hiscores, another board ("ironman", "ultimate", ...).
    fn board(&self, suffix: &str) -> Self {
        Self::with_base(self.http.clone(), format!("{}_{suffix}", self.base))
    }

    async fn listed(&self, name: &str) -> Result<bool> {
        match self.lookup(name).await {
            Ok(_) => Ok(true),
            Err(DataError::PlayerNotFound(_)) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Ironmen of every kind are listed on the ironman board, so a normal
    /// account costs one request; ironmen take up to two more.
    pub async fn account_type(&self, name: &str) -> Result<AccountType> {
        if !self.board("ironman").listed(name).await? {
            return Ok(AccountType::Normal);
        }
        if self.board("ultimate").listed(name).await? {
            return Ok(AccountType::UltimateIronman);
        }
        if self.board("hardcore_ironman").listed(name).await? {
            return Ok(AccountType::HardcoreIronman);
        }
        Ok(AccountType::Ironman)
    }

    /// Fetch a player from the normal hiscores.
    pub async fn lookup(&self, name: &str) -> Result<Player> {
        let name = normalize_name(name)?;
        let req = self
            .http
            .get(format!("{}/index_lite.json", self.base))
            .query(&[("player", name.as_str())]);
        match get_json::<RawResponse>(req).await {
            Ok(raw) => Ok(raw.into_player(&name)),
            Err(DataError::Status { status: 404, .. }) => Err(DataError::PlayerNotFound(name)),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unranked_skills_keep_their_real_level() {
        let body = r#"{"name":"X","skills":[
            {"id":0,"name":"Overall","rank":500000,"level":1600,"xp":30000000},
            {"id":5,"name":"Ranged","rank":-1,"level":54,"xp":156206},
            {"id":6,"name":"Prayer","rank":-1,"level":1,"xp":-1}],"activities":[]}"#;
        let p = Player::from_hiscores_json(body, "X").unwrap();
        let ranged = p.skill("Ranged").unwrap();
        assert_eq!(
            (ranged.level, ranged.xp, ranged.rank),
            (Some(54), Some(156_206), None)
        );
        let prayer = p.skill("Prayer").unwrap();
        assert_eq!((prayer.level, prayer.xp), (None, None));
    }

    #[test]
    fn names_are_validated() {
        assert_eq!(normalize_name("  Lynx Titan ").unwrap(), "Lynx Titan");
        assert_eq!(normalize_name("a_b-c 12").unwrap(), "a_b-c 12");
        assert!(normalize_name("").is_err());
        assert!(normalize_name("thirteen_char").is_err());
        assert!(normalize_name("bad!name").is_err());
    }
}
