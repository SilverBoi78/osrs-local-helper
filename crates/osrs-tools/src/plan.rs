//! "What's the best way to train X from here to level Y?"

use osrs_engine::GeTax;
use osrs_engine::money::{Account, PriceBook};
use osrs_engine::planner::{self, Excluded, Goal, Plan, Unlock};
use osrs_engine::training::Recipe;
use osrs_engine::xp::{MAX_LEVEL, level_for_xp, xp_for_level};
use osrs_store::{Hub, Refresh, Result, StoreError};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanView {
    pub player: String,
    pub skill: String,
    pub current_level: u32,
    pub current_xp: u64,
    /// True when the XP is estimated from a WikiSync level (the hiscores
    /// don't rank the skill yet).
    pub xp_estimated: bool,
    pub target_level: u32,
    pub xp_needed: u64,
    pub fastest: Plan,
    pub cheapest: Plan,
    pub afk: Plan,
    /// Better methods a few levels away.
    pub unlocks: Vec<Unlock>,
    /// Methods left out because a requirement isn't met (or known).
    pub excluded: Vec<Excluded>,
    /// How many methods the plans could choose from.
    pub methods: usize,
    pub prices_fetched_at: i64,
}

pub async fn training_plan(
    hub: &Hub,
    name: &str,
    members: bool,
    skill: &str,
    target_level: u32,
) -> Result<PlanView> {
    let skill = crate::training::skill_name(skill)
        .ok_or_else(|| StoreError::Invalid(format!("\"{skill}\" isn't a skill")))?;
    let player = hub.player(name, Refresh::IfStale).await?;
    let sync = hub
        .wikisync(name, Refresh::IfStale)
        .await
        .ok()
        .and_then(|f| f.value);
    let account = Account::new(&player.value, sync.as_ref(), members);

    let (current_xp, xp_estimated) = match player.value.skill(skill).and_then(|s| s.xp) {
        Some(xp) => (xp, false),
        None => (
            account
                .level(skill)
                .map(xp_for_level)
                .unwrap_or(if skill == "Hitpoints" {
                    xp_for_level(10)
                } else {
                    0
                }),
            true,
        ),
    };
    let current_level = level_for_xp(current_xp);
    let target_level = target_level.clamp(current_level + 1, MAX_LEVEL);

    let mapping = hub.mapping(Refresh::IfStale).await?;
    let latest = hub.latest(Refresh::IfStale).await?;
    let hour = hub.recent_hour(Refresh::IfStale).await?;
    let prices = PriceBook::new(&mapping.value, &latest.value, &hour.value.data);
    let recipes: Vec<Recipe> = match hub.recipes().await {
        Ok(raw) => raw.value.iter().filter_map(Recipe::from_wiki).collect(),
        Err(err) => {
            tracing::warn!(error = %err, "recipes unavailable; planning without them");
            Vec::new()
        }
    };

    let (candidates, excluded) =
        planner::candidates(skill, &account, &prices, &GeTax::default(), &recipes)
            .map_err(StoreError::Invalid)?;
    let plan = |goal| planner::plan(&candidates, current_xp, target_level, goal);
    Ok(PlanView {
        player: player.value.name.clone(),
        skill: skill.to_string(),
        current_level,
        current_xp,
        xp_estimated,
        target_level,
        xp_needed: xp_for_level(target_level).saturating_sub(current_xp),
        fastest: plan(Goal::Fastest),
        cheapest: plan(Goal::Cheapest),
        afk: plan(Goal::Afk),
        unlocks: planner::nearby_unlocks(&candidates, current_level, 5),
        excluded,
        methods: candidates.len(),
        prices_fetched_at: latest.fetched_at,
    })
}
