//! "How can I train this skill without losing money?"

use osrs_engine::GeTax;
use osrs_engine::money::{Account, PriceBook};
use osrs_engine::training::{self, Query, Recipe, TrainingReport};
use osrs_store::{Hub, Origin, Refresh, Result};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainingView {
    pub player: String,
    pub members: bool,
    /// The skill asked about, spelled as the hiscores spell it.
    pub skill: Option<String>,
    /// The player's level in it, if known.
    pub level: Option<u32>,
    pub report: TrainingReport,
    pub prices_fetched_at: i64,
    pub prices_origin: Origin,
    pub recipes: usize,
    pub recipes_fetched_at: i64,
}

/// The skill names the hiscores use, for matching what a player typed.
pub const SKILLS: &[&str] = &[
    "Attack",
    "Defence",
    "Strength",
    "Hitpoints",
    "Ranged",
    "Prayer",
    "Magic",
    "Cooking",
    "Woodcutting",
    "Fletching",
    "Fishing",
    "Firemaking",
    "Crafting",
    "Smithing",
    "Mining",
    "Herblore",
    "Agility",
    "Thieving",
    "Slayer",
    "Farming",
    "Runecraft",
    "Hunter",
    "Construction",
    "Sailing",
];

/// "fletch", "Fletching", "rc" -> the skill's proper name.
pub fn skill_name(input: &str) -> Option<&'static str> {
    let i = input.trim().to_lowercase();
    if i.is_empty() {
        return None;
    }
    let alias = match i.as_str() {
        "rc" | "runecrafting" => "runecraft",
        "hp" => "hitpoints",
        "def" => "defence",
        "defense" => "defence",
        "str" => "strength",
        "att" => "attack",
        "con" | "cons" => "construction",
        "wc" => "woodcutting",
        "fm" => "firemaking",
        "herb" => "herblore",
        "smith" => "smithing",
        "craft" => "crafting",
        "fletch" => "fletching",
        "cook" => "cooking",
        "mage" => "magic",
        "range" | "ranging" => "ranged",
        other => other,
    };
    SKILLS
        .iter()
        .find(|s| s.to_lowercase() == alias)
        .or_else(|| SKILLS.iter().find(|s| s.to_lowercase().starts_with(alias)))
        .copied()
}

pub async fn training_report(
    hub: &Hub,
    name: &str,
    members: bool,
    query: &Query,
    refresh: Refresh,
) -> Result<TrainingView> {
    let player = hub.player(name, refresh).await?;
    let sync = match hub.wikisync(name, refresh).await {
        Ok(fresh) => fresh.value,
        Err(err) => {
            tracing::warn!(error = %err, "WikiSync unavailable");
            None
        }
    };
    let account = Account::new(&player.value, sync.as_ref(), members);
    let mapping = hub.mapping(Refresh::IfStale).await?;
    let latest = hub.latest(refresh).await?;
    let hour = hub.recent_hour(refresh).await?;
    let prices = PriceBook::new(&mapping.value, &latest.value, &hour.value.data);

    let raw = hub.recipes().await?;
    let recipes: Vec<Recipe> = raw.value.iter().filter_map(Recipe::from_wiki).collect();
    let report = training::rank(&recipes, &account, &prices, &GeTax::default(), query);
    Ok(TrainingView {
        player: player.value.name.clone(),
        members,
        level: query.skill.as_deref().and_then(|s| account.level(s)),
        skill: query.skill.clone(),
        report,
        prices_fetched_at: latest.fetched_at,
        prices_origin: latest.origin,
        recipes: recipes.len(),
        recipes_fetched_at: raw.fetched_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_names() {
        assert_eq!(skill_name("fletch"), Some("Fletching"));
        assert_eq!(skill_name("Crafting"), Some("Crafting"));
        assert_eq!(skill_name("rc"), Some("Runecraft"));
        assert_eq!(skill_name("herb"), Some("Herblore"));
        assert_eq!(skill_name("smi"), Some("Smithing"));
        assert_eq!(skill_name("dancing"), None);
    }
}
