//! What the app remembers about the player: goals, approved chat notes and
//! progress over time, plus boss readiness.

use std::collections::BTreeMap;

use osrs_data::Player;
use osrs_engine::bosses::{self, Readiness};
use osrs_engine::dps::{CombatClass, Dps};
use osrs_engine::goals::{self, Gains, Goal, GoalProgress};
use osrs_engine::money::Account;
use osrs_store::{Hub, Refresh, Result, StoreError, now};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalView {
    pub id: i64,
    #[serde(flatten)]
    pub progress: GoalProgress,
}

pub fn goals(hub: &Hub) -> Result<Vec<(i64, Goal)>> {
    Ok(hub
        .store()
        .goals()?
        .into_iter()
        .filter_map(|(id, data)| serde_json::from_str(&data).ok().map(|g| (id, g)))
        .collect())
}

pub fn add_goal(hub: &Hub, goal: &Goal) -> Result<i64> {
    hub.store().add_goal(&serde_json::to_string(goal)?, now())
}

/// Tick a quest or custom goal off by hand (or untick it).
pub fn set_goal_done(hub: &Hub, id: i64, done: bool) -> Result<()> {
    let (_, mut goal) = goals(hub)?
        .into_iter()
        .find(|(i, _)| *i == id)
        .ok_or_else(|| StoreError::Invalid(format!("no goal {id}")))?;
    if !goal.set_done(done) {
        return Err(StoreError::Invalid(
            "only quest and custom goals are ticked off by hand".into(),
        ));
    }
    hub.store().update_goal(id, &serde_json::to_string(&goal)?)
}

pub fn remove_goal(hub: &Hub, id: i64) -> Result<()> {
    hub.store().remove_goal(id)
}

async fn account(
    hub: &Hub,
    name: &str,
    members: bool,
    entered: &BTreeMap<String, u32>,
) -> Result<(Player, Account)> {
    let player = hub.player(name, Refresh::IfStale).await?;
    let sync = hub
        .wikisync(name, Refresh::IfStale)
        .await
        .ok()
        .and_then(|f| f.value);
    let account = Account::new(&player.value, sync.as_ref(), members).with_entered(entered);
    Ok((player.value, account))
}

/// Every goal with its progress.
pub async fn goal_progress(
    hub: &Hub,
    name: &str,
    members: bool,
    entered: &BTreeMap<String, u32>,
) -> Result<Vec<GoalView>> {
    let list = goals(hub)?;
    if list.is_empty() {
        return Ok(Vec::new());
    }
    let (player, account) = account(hub, name, members, entered).await?;
    let all = bosses::bosses().map_err(StoreError::Invalid)?;
    Ok(list
        .into_iter()
        .map(|(id, g)| GoalView {
            id,
            progress: goals::progress(&g, &player, &account, &all),
        })
        .collect())
}

/// Skills the goals ask to train (for steering suggestions).
pub async fn goal_skills(
    hub: &Hub,
    name: &str,
    members: bool,
    entered: &BTreeMap<String, u32>,
) -> Vec<String> {
    let Ok(list) = goals(hub) else {
        return Vec::new();
    };
    if list.is_empty() {
        return Vec::new();
    }
    let Ok((_, account)) = account(hub, name, members, entered).await else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for (_, g) in list {
        for s in g.skills(&account) {
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressView {
    pub days: u32,
    /// When the oldest snapshot used was taken; `None` with no history yet.
    pub since: Option<i64>,
    pub gains: Option<Gains>,
    pub snapshots: usize,
}

/// XP gained over the last `days`, from saved hiscores snapshots (one is
/// saved each time the app fetches fresh stats).
pub fn progress(hub: &Hub, name: &str, days: u32) -> Result<ProgressView> {
    let since = now() - days as i64 * 86_400;
    let snaps = hub.store().snapshots_since(name, since)?;
    let parse = |d: &str| serde_json::from_str::<Player>(d).ok();
    let (first, last) = (snaps.first(), snaps.last());
    let gains = match (
        first.and_then(|(_, d)| parse(d)),
        last.and_then(|(_, d)| parse(d)),
    ) {
        (Some(a), Some(b)) if snaps.len() > 1 => Some(goals::gains(&a, &b)),
        _ => None,
    };
    Ok(ProgressView {
        days,
        since: first.map(|(t, _)| *t),
        gains,
        snapshots: snaps.len(),
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: i64,
    pub text: String,
    pub approved: bool,
}

pub fn notes(hub: &Hub) -> Result<Vec<Note>> {
    Ok(hub
        .store()
        .notes()?
        .into_iter()
        .map(|(id, text, approved)| Note { id, text, approved })
        .collect())
}

/// Approved notes, for the chat's player summary.
pub fn approved_notes(hub: &Hub) -> Vec<String> {
    notes(hub)
        .map(|n| {
            n.into_iter()
                .filter(|n| n.approved)
                .map(|n| n.text)
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BossView {
    pub readiness: Readiness,
    /// With the saved gear, if any, in the judged style.
    pub dps: Option<Dps>,
}

/// Readiness for every boss, or one.
pub async fn readiness(
    hub: &Hub,
    setup: &crate::gear::Setup,
    boss: Option<&str>,
    style: Option<CombatClass>,
) -> Result<Vec<BossView>> {
    let all = bosses::bosses().map_err(StoreError::Invalid)?;
    let chosen: Vec<&bosses::Boss> = match boss {
        Some(q) => vec![bosses::find(&all, q).ok_or_else(|| {
            StoreError::Invalid(format!("No boss called \"{q}\" in the app's list yet."))
        })?],
        None => all.iter().collect(),
    };
    // Gear for DPS estimates is optional: without it, only levels count.
    let ctx = if setup.gear.is_empty() {
        None
    } else {
        crate::gear::load(hub, setup).await.ok()
    };
    let (player, account) =
        account(hub, &setup.player, setup.members, &setup.entered_levels).await?;
    let mut out = Vec::new();
    for b in chosen {
        let kills = player
            .activities
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(&b.kill_count))
            .and_then(|a| a.score);
        let r = bosses::readiness(b, &account, kills, style);
        let dps = match (&ctx, &b.monster, r.style) {
            (Some(ctx), Some(m), Some(class)) => ctx.monster(m).ok().and_then(|m| {
                osrs_engine::dps::best_of(class, &ctx.levels, &ctx.gear, &ctx.buffs, &m)
            }),
            _ => None,
        };
        out.push(BossView { readiness: r, dps });
    }
    Ok(out)
}
