//! DPS against a monster with the player's gear, and the best upgrades for
//! a budget.

use std::collections::{BTreeMap, HashMap};

use osrs_engine::GeTax;
use osrs_engine::dps::{
    self, Buffs, Dps, Gear, Levels, MagicBoost, MagicPrayer, MeleePotion, MeleePrayer, Monster,
    RangedPrayer, Slot,
};
use osrs_engine::gear::{self as engine_gear, Equipment, Upgrade, UpgradeInput};
use osrs_engine::money::requirements::{Check, check_all};
use osrs_engine::money::{Account, PriceBook, Requirement};
use osrs_store::config::CombatConfig;
use osrs_store::{Hub, Refresh, Result, StoreError};
use serde::Serialize;

/// Who is fighting, with what. Built from the config.
#[derive(Debug, Clone)]
pub struct Setup {
    pub player: String,
    pub members: bool,
    /// Slot name -> item name, as saved.
    pub gear: BTreeMap<String, String>,
    pub combat: CombatConfig,
    pub on_slayer_task: bool,
    /// Levels the player entered for skills the hiscores don't rank.
    pub entered_levels: BTreeMap<String, u32>,
}

pub fn slot_named(name: &str) -> Option<Slot> {
    Slot::ALL
        .iter()
        .copied()
        .find(|s| format!("{s:?}").eq_ignore_ascii_case(name.trim()))
        .or(match name.trim().to_lowercase().as_str() {
            "helmet" | "helm" | "hat" => Some(Slot::Head),
            "amulet" | "necklace" => Some(Slot::Neck),
            "arrows" | "bolts" | "quiver" => Some(Slot::Ammo),
            "chest" | "top" | "platebody" => Some(Slot::Body),
            "offhand" | "defender" => Some(Slot::Shield),
            "gloves" | "bracelet" => Some(Slot::Hands),
            "boots" => Some(Slot::Feet),
            "legs" | "platelegs" | "skirt" => Some(Slot::Legs),
            _ => None,
        })
}

/// Everything loaded once for DPS questions.
pub struct Context {
    pub account: Account,
    pub levels: Levels,
    pub buffs: Buffs,
    pub gear: Gear,
    /// Saved item names the wiki data doesn't know.
    pub unknown_items: Vec<String>,
    pub equipment: Vec<Equipment>,
    pub monsters: Vec<(Monster, bool)>,
    pub prices: PriceBook,
    pub prices_fetched_at: i64,
    /// Combat skills with no known level (not ranked, no WikiSync, not entered).
    pub unknown_levels: Vec<String>,
    /// Assumptions worth telling the player ("Piety off: can't confirm King's Ransom").
    pub notes: Vec<String>,
}

/// The skills that matter for combat.
pub const COMBAT_SKILLS: &[&str] = &[
    "Attack",
    "Strength",
    "Defence",
    "Ranged",
    "Magic",
    "Prayer",
    "Hitpoints",
];

/// Find an item by name: exact (ignoring case) first, then the shortest
/// name that starts with it, then the shortest that contains it.
pub fn find_item<'e>(equipment: &'e [Equipment], query: &str) -> Option<&'e Equipment> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    let by = |f: &dyn Fn(&str) -> bool| {
        equipment
            .iter()
            .filter(|e| f(&e.item.name.to_lowercase()))
            .min_by_key(|e| e.item.name.len())
    };
    by(&|n| n == q)
        .or_else(|| by(&|n| n.starts_with(&q)))
        .or_else(|| by(&|n| n.contains(&q)))
}

fn quest_done(account: &Account, quest: &str) -> Option<bool> {
    let c = check_all(
        &[Requirement::Quest {
            quest: quest.into(),
            started: false,
            why: None,
        }],
        account,
    );
    match c.first().map(|c| &c.check) {
        Some(Check::Met) => Some(true),
        Some(Check::Unmet { .. }) => Some(false),
        _ => None,
    }
}

/// The best prayers and potions the account can use, and notes on what
/// was assumed.
fn buffs_for(
    account: &Account,
    combat: &CombatConfig,
    on_task: bool,
    notes: &mut Vec<String>,
) -> Buffs {
    let level = |s: &str| account.level(s).unwrap_or(1);
    let (prayer, defence) = (level("Prayer"), level("Defence"));
    if account.level("Prayer").is_none() {
        notes.push("Your Prayer level isn't on the hiscores, so no prayers are assumed (WikiSync would fill it in).".into());
    }
    let has = |p: &str| {
        combat
            .unlocked_prayers
            .iter()
            .any(|x| x.eq_ignore_ascii_case(p))
    };
    let kings_ransom = quest_done(account, "King's Ransom");
    let melee_prayer = if prayer >= 70 && defence >= 70 && kings_ransom == Some(true) {
        MeleePrayer::Piety
    } else if prayer >= 60 && defence >= 65 && kings_ransom == Some(true) {
        MeleePrayer::Chivalry
    } else if prayer >= 34 {
        if prayer >= 60 && kings_ransom.is_none() {
            notes.push(
                "Piety and Chivalry left off: King's Ransom can't be confirmed without WikiSync."
                    .into(),
            );
        }
        MeleePrayer::UltimateStrength
    } else {
        MeleePrayer::None
    };
    let ranged_prayer = if prayer >= 74 && defence >= 70 && has("rigour") {
        RangedPrayer::Rigour
    } else if prayer >= 62 && has("deadeye") {
        RangedPrayer::Deadeye
    } else if prayer >= 44 {
        RangedPrayer::EagleEye
    } else {
        RangedPrayer::None
    };
    let magic_prayer = if prayer >= 77 && defence >= 70 && has("augury") {
        MagicPrayer::Augury
    } else if prayer >= 63 && has("mystic-vigour") {
        MagicPrayer::MysticVigour
    } else if prayer >= 45 {
        MagicPrayer::MysticMight
    } else {
        MagicPrayer::None
    };
    if prayer >= 74 && combat.unlocked_prayers.is_empty() {
        notes.push("Rigour and Augury left off: say in Settings if you've unlocked them.".into());
    }
    let potion = match combat.potion.as_deref().unwrap_or("super") {
        "none" => MeleePotion::None,
        "regular" => MeleePotion::Regular,
        _ => MeleePotion::Super,
    };
    Buffs {
        melee_potion: potion,
        ranging_potion: potion != MeleePotion::None,
        magic_boost: if potion == MeleePotion::None {
            MagicBoost::None
        } else {
            MagicBoost::Potion
        },
        melee_prayer,
        ranged_prayer,
        magic_prayer,
        on_slayer_task: on_task,
    }
}

pub async fn load(hub: &Hub, setup: &Setup) -> Result<Context> {
    let player = hub.player(&setup.player, Refresh::IfStale).await?;
    let sync = hub
        .wikisync(&setup.player, Refresh::IfStale)
        .await
        .ok()
        .and_then(|f| f.value);
    let account = Account::new(&player.value, sync.as_ref(), setup.members)
        .with_entered(&setup.entered_levels);
    let lvl = |s: &str| account.level(s).unwrap_or(1);
    let unknown_levels: Vec<String> = COMBAT_SKILLS
        .iter()
        .filter(|s| account.level(s).is_none())
        .map(|s| s.to_string())
        .collect();
    let levels = Levels {
        attack: lvl("Attack"),
        strength: lvl("Strength"),
        ranged: lvl("Ranged"),
        magic: lvl("Magic"),
    };
    let mut notes = Vec::new();
    let buffs = buffs_for(&account, &setup.combat, setup.on_slayer_task, &mut notes);

    let equipment = engine_gear::equipment_from_wiki(&hub.equipment().await?.value);
    let monsters = engine_gear::monsters_from_wiki(&hub.monsters().await?.value);
    let mut gear = Gear::default();
    let mut unknown_items = Vec::new();
    for name in setup.gear.values() {
        match find_item(&equipment, name) {
            Some(e) => gear = gear.with(e.item.clone()),
            None => unknown_items.push(name.clone()),
        }
    }

    let mapping = hub.mapping(Refresh::IfStale).await?;
    let latest = hub.latest(Refresh::IfStale).await?;
    let hour = hub.recent_hour(Refresh::IfStale).await?;
    let prices = PriceBook::new(&mapping.value, &latest.value, &hour.value.data);
    if !unknown_levels.is_empty() {
        notes.insert(
            0,
            format!(
                "{} {} on the hiscores, so {} as level 1. Enter {} to fix this.",
                unknown_levels.join(", "),
                if unknown_levels.len() == 1 {
                    "isn't"
                } else {
                    "aren't"
                },
                if unknown_levels.len() == 1 {
                    "it counts"
                } else {
                    "they count"
                },
                if unknown_levels.len() == 1 {
                    "it"
                } else {
                    "them"
                },
            ),
        );
    }
    Ok(Context {
        unknown_levels,
        account,
        levels,
        buffs,
        gear,
        unknown_items,
        equipment,
        monsters,
        prices,
        prices_fetched_at: latest.fetched_at,
        notes,
    })
}

impl Context {
    pub fn monster(&self, query: &str) -> Result<Monster> {
        engine_gear::find_monsters(&self.monsters, query)
            .first()
            .map(|m| (*m).clone())
            .ok_or_else(|| {
                StoreError::Invalid(format!("No monster called \"{query}\" on the wiki."))
            })
    }

    /// The gear with these items swapped in.
    pub fn with_items(&self, names: &[String]) -> Result<Gear> {
        let mut g = self.gear.clone();
        for name in names {
            let e = find_item(&self.equipment, name)
                .ok_or_else(|| StoreError::Invalid(format!("No equipment called \"{name}\".")))?;
            g = g.with(e.item.clone());
        }
        Ok(g)
    }

    pub fn dps(&self, gear: &Gear, monster: &Monster) -> Option<Dps> {
        dps::best(&self.levels, gear, &self.buffs, monster)
    }
}

/// The prayers and potions assumed, in words.
pub fn buffs_summary(b: &Buffs) -> String {
    let melee = match b.melee_prayer {
        MeleePrayer::None => None,
        MeleePrayer::UltimateStrength => Some("Ultimate Strength + Incredible Reflexes"),
        MeleePrayer::Chivalry => Some("Chivalry"),
        MeleePrayer::Piety => Some("Piety"),
    };
    let ranged = match b.ranged_prayer {
        RangedPrayer::None => None,
        RangedPrayer::EagleEye => Some("Eagle Eye"),
        RangedPrayer::Deadeye => Some("Deadeye"),
        RangedPrayer::Rigour => Some("Rigour"),
    };
    let magic = match b.magic_prayer {
        MagicPrayer::None => None,
        MagicPrayer::MysticMight => Some("Mystic Might"),
        MagicPrayer::MysticVigour => Some("Mystic Vigour"),
        MagicPrayer::Augury => Some("Augury"),
    };
    let potion = match b.melee_potion {
        MeleePotion::None => "no potions",
        MeleePotion::Regular => "regular potions",
        MeleePotion::Super => "super combat / ranging / magic potions",
    };
    let prayers: Vec<&str> = [melee, ranged, magic].into_iter().flatten().collect();
    format!(
        "{}; {potion}{}",
        if prayers.is_empty() {
            "no prayers".to_string()
        } else {
            prayers.join(", ")
        },
        if b.on_slayer_task {
            "; on a slayer task"
        } else {
            ""
        }
    )
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeView {
    pub monster: Monster,
    pub current: Option<Dps>,
    pub upgrades: Vec<Upgrade>,
    pub budget: f64,
    pub buffs: String,
    pub notes: Vec<String>,
    pub unknown_items: Vec<String>,
}

/// The best upgrades against a monster within a budget. Wear requirements
/// are read from the wiki's item descriptions for the candidates only.
pub async fn upgrades(
    hub: &Hub,
    ctx: &Context,
    monster: &Monster,
    budget: f64,
    limit: usize,
) -> Result<UpgradeView> {
    let tax = GeTax::default();
    let input = UpgradeInput {
        levels: &ctx.levels,
        buffs: &ctx.buffs,
        gear: &ctx.gear,
        monster,
        account: &ctx.account,
        prices: &ctx.prices,
        tax: &tax,
        budget,
    };
    // First pass without requirements, to find which pages to read.
    let rough = engine_gear::upgrades(&input, &ctx.equipment, &HashMap::new());
    let pages: Vec<String> = rough
        .iter()
        .take(limit * 4)
        .map(|u| u.item.name.clone())
        .collect();
    let leads = hub.page_leads(&pages).await?;
    let requirements: HashMap<String, Option<Vec<Requirement>>> = pages
        .iter()
        .map(|p| {
            let lead = leads.get(p).map(String::as_str).unwrap_or("");
            (p.clone(), engine_gear::wear_requirements(lead))
        })
        .collect();
    let candidates: Vec<Equipment> = ctx
        .equipment
        .iter()
        .filter(|e| requirements.contains_key(&e.page))
        .cloned()
        .collect();
    let mut upgrades = engine_gear::upgrades(&input, &candidates, &requirements);
    upgrades.truncate(limit);
    Ok(UpgradeView {
        monster: monster.clone(),
        current: ctx.dps(&ctx.gear, monster),
        upgrades,
        budget,
        buffs: buffs_summary(&ctx.buffs),
        notes: ctx.notes.clone(),
        unknown_items: ctx.unknown_items.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_names() {
        assert_eq!(slot_named("weapon"), Some(Slot::Weapon));
        assert_eq!(slot_named("Boots"), Some(Slot::Feet));
        assert_eq!(slot_named("amulet"), Some(Slot::Neck));
        assert_eq!(slot_named("pants"), None);
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupView {
    pub monster: Monster,
    pub budget: f64,
    pub setup: osrs_engine::gear::BestSetup,
    pub buffs: String,
    pub notes: Vec<String>,
}

/// "melee", "ranged", "magic" (or "mage", "range").
pub fn class_named(name: &str) -> Option<osrs_engine::dps::CombatClass> {
    use osrs_engine::dps::CombatClass::*;
    match name.trim().to_lowercase().as_str() {
        "melee" => Some(Melee),
        "ranged" | "range" | "ranging" => Some(Ranged),
        "magic" | "mage" | "maging" => Some(Magic),
        _ => None,
    }
}

impl Context {
    /// The class of the worn weapon, or melee.
    pub fn current_class(&self) -> osrs_engine::dps::CombatClass {
        self.gear
            .get(Slot::Weapon)
            .map(osrs_engine::dps::weapon_class)
            .unwrap_or(osrs_engine::dps::CombatClass::Melee)
    }
}

/// The best whole setup for a budget in one combat class, starting from the
/// worn gear. Requirements are read for a shortlist of the strongest items.
pub async fn best_setup(
    hub: &Hub,
    ctx: &Context,
    monster: &Monster,
    budget: f64,
    class: osrs_engine::dps::CombatClass,
) -> Result<SetupView> {
    let tax = GeTax::default();
    let input = osrs_engine::gear::SetupInput {
        levels: &ctx.levels,
        buffs: &ctx.buffs,
        monster,
        account: &ctx.account,
        prices: &ctx.prices,
        tax: &tax,
        budget,
        class,
    };
    let short = osrs_engine::gear::shortlist(&input, &ctx.gear, &ctx.equipment, 12);
    let pages: Vec<String> = short.iter().map(|e| e.page.clone()).collect();
    let leads = hub.page_leads(&pages).await?;
    let requirements: HashMap<String, Option<Vec<Requirement>>> = pages
        .iter()
        .map(|p| {
            let lead = leads.get(p).map(String::as_str).unwrap_or("");
            (p.clone(), engine_gear::wear_requirements(lead))
        })
        .collect();
    let pool: Vec<Equipment> = short.into_iter().cloned().collect();
    let setup = osrs_engine::gear::best_setup(&input, &ctx.gear, &pool, &requirements);
    let mut notes = ctx.notes.clone();
    notes.push("Built for damage only: bring defence and supplies the fight needs.".into());
    Ok(SetupView {
        monster: monster.clone(),
        budget,
        setup,
        buffs: buffs_summary(&ctx.buffs),
        notes,
    })
}
