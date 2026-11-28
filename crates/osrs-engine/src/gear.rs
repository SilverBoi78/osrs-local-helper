//! Equipment and monsters from the wiki's tables, wear requirements read
//! from item descriptions, and ranking gear upgrades by DPS gained per GP.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use crate::dps::{self, Bonuses, Buffs, Defences, Dps, Gear, Item, Levels, Monster, Slot};
use crate::ge::GeTax;
use crate::money::requirements::{Check, Checked, check_all};
use crate::money::{Account, PriceBook, Requirement};

fn int(v: &Value, key: &str) -> i32 {
    v.get(key)
        .and_then(|x| {
            x.as_f64()
                .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(0.0) as i32
}

fn float(v: &Value, key: &str) -> f64 {
    v.get(key)
        .and_then(|x| {
            x.as_f64()
                .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(0.0)
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// A piece of equipment, keyed by its wiki page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Equipment {
    pub page: String,
    pub item: Item,
}

/// Which version of an item to keep when the wiki lists several (charge
/// states, poisoned arrows, where it was imbued). They nearly always share
/// bonuses; prefer the normal, charged, unpoisoned one.
fn version_rank(anchor: &str) -> u8 {
    let a = anchor.to_lowercase();
    if a.is_empty() || a == "normal" || a == "(unp)" || a == "charged" || a == "active" {
        0
    } else if a.contains("uncharged")
        || a.contains("broken")
        || a.contains("locked")
        || a.contains("inactive")
    {
        3
    } else if a.contains("partially") {
        2
    } else {
        1
    }
}

/// One item per wiki page from the wiki's `infobox_bonuses` rows.
pub fn equipment_from_wiki(rows: &[Value]) -> Vec<Equipment> {
    let mut by_page: HashMap<String, (u8, Equipment)> = HashMap::new();
    for row in rows {
        let Some(page) = text(row, "page_name") else {
            continue;
        };
        let Some((slot, two_handed)) = text(row, "equipment_slot").and_then(Slot::from_wiki) else {
            continue;
        };
        let anchor = text(row, "page_name_sub")
            .and_then(|s| s.split_once('#').map(|(_, a)| a))
            .unwrap_or("");
        let rank = version_rank(anchor);
        let item = Item {
            name: page.to_string(),
            slot,
            two_handed,
            bonuses: Bonuses {
                stab: int(row, "stab_attack_bonus"),
                slash: int(row, "slash_attack_bonus"),
                crush: int(row, "crush_attack_bonus"),
                magic: int(row, "magic_attack_bonus"),
                ranged: int(row, "range_attack_bonus"),
                strength: int(row, "strength_bonus"),
                ranged_strength: int(row, "ranged_strength_bonus"),
                magic_damage: float(row, "magic_damage_bonus"),
                prayer: int(row, "prayer_bonus"),
            },
            speed: (slot == Slot::Weapon)
                .then(|| int(row, "weapon_attack_speed"))
                .filter(|s| *s > 0)
                .map(|s| s as u32),
            category: (slot == Slot::Weapon)
                .then(|| text(row, "combat_style").map(normalize_category))
                .flatten(),
        };
        let better = by_page.get(page).is_none_or(|(r, _)| rank < *r);
        if better {
            by_page.insert(
                page.to_string(),
                (
                    rank,
                    Equipment {
                        page: page.to_string(),
                        item,
                    },
                ),
            );
        }
    }
    let mut out: Vec<Equipment> = by_page.into_values().map(|(_, e)| e).collect();
    out.sort_by(|a, b| a.page.cmp(&b.page));
    out
}

/// "slash sword" -> "Slash Sword": the wiki isn't consistent about case.
fn normalize_category(c: &str) -> String {
    c.split_whitespace()
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(f) => f
                    .to_uppercase()
                    .chain(ch.flat_map(char::to_lowercase))
                    .collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// Monsters from the wiki's `infobox_monster` rows, one per version.
pub fn monsters_from_wiki(rows: &[Value]) -> Vec<(Monster, bool)> {
    rows.iter()
        .filter_map(|row| {
            let name = text(row, "name").or_else(|| text(row, "page_name"))?;
            let hitpoints = int(row, "hitpoints");
            if hitpoints <= 0 {
                return None;
            }
            let ranged = match row.get("standard_range_defence_bonus") {
                Some(v) if !v.is_null() => int(row, "standard_range_defence_bonus"),
                _ => int(row, "range_defence_bonus"),
            };
            let attributes = match row.get("attribute") {
                Some(Value::Array(a)) => a
                    .iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect(),
                Some(Value::String(s)) => vec![s.clone()],
                _ => Vec::new(),
            };
            let monster = Monster {
                name: name.to_string(),
                version: text(row, "version_anchor").map(str::to_string),
                hitpoints: hitpoints as u32,
                defence_level: int(row, "defence_level").max(0) as u32,
                magic_level: int(row, "magic_level").max(0) as u32,
                defences: Defences {
                    stab: int(row, "stab_defence_bonus"),
                    slash: int(row, "slash_defence_bonus"),
                    crush: int(row, "crush_defence_bonus"),
                    ranged,
                    magic: int(row, "magic_defence_bonus"),
                },
                attributes,
                magic_attack: int(row, "magic_attack_bonus"),
            };
            // "default_version" is present (as an empty value) on the
            // default version of a multi-version page.
            let default = row.get("default_version").is_some();
            Some((monster, default))
        })
        .collect()
}

/// Monsters whose name best matches `query`, the default version first.
pub fn find_monsters<'m>(monsters: &'m [(Monster, bool)], query: &str) -> Vec<&'m Monster> {
    let found = rank_monsters(monsters, &query.trim().to_lowercase());
    if !found.is_empty() {
        return found;
    }
    // "abyssal demons" -> "abyssal demon", "goblins" -> "goblin".
    let q = query.trim().to_lowercase();
    let singular = q
        .strip_suffix("es")
        .filter(|s| s.ends_with("ss") || s.ends_with("sh") || s.ends_with("ch"))
        .or_else(|| q.strip_suffix('s'))
        .unwrap_or(&q);
    rank_monsters(monsters, singular)
}

fn rank_monsters<'m>(monsters: &'m [(Monster, bool)], q: &str) -> Vec<&'m Monster> {
    let q = q.to_string();
    let mut scored: Vec<(u8, bool, &Monster)> = monsters
        .iter()
        .filter_map(|(m, default)| {
            let n = m.name.to_lowercase();
            let score = if n == q {
                0
            } else if n.starts_with(&q) {
                1
            } else if n.contains(&q) {
                2
            } else {
                return None;
            };
            Some((score, !*default, m))
        })
        .collect();
    scored.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.name.len().cmp(&b.2.name.len()))
    });
    scored.into_iter().map(|(_, _, m)| m).collect()
}

const SKILLS: &[&str] = &[
    "Attack",
    "Strength",
    "Defence",
    "Ranged",
    "Prayer",
    "Magic",
    "Hitpoints",
    "Slayer",
    "Agility",
    "Herblore",
    "Thieving",
    "Crafting",
    "Fletching",
    "Mining",
    "Smithing",
    "Fishing",
    "Cooking",
    "Firemaking",
    "Woodcutting",
    "Runecraft",
    "Farming",
    "Hunter",
    "Construction",
    "Sailing",
];

fn skill_named(s: &str) -> Option<&'static str> {
    let s = s.trim();
    SKILLS.iter().find(|k| k.eq_ignore_ascii_case(s)).copied()
}

/// Wear requirements, read from the first sentence of an item's wiki text
/// that mentions requiring something to wield or wear it. `None` when the
/// text doesn't state any (most low-level items don't need anything).
pub fn wear_requirements(lead: &str) -> Option<Vec<Requirement>> {
    // The first sentence about wielding or wearing the item (not making,
    // enchanting or using it for something else).
    let sentence = lead.split(". ").find(|s| {
        let l = s.to_lowercase();
        let about_wearing = ["wield", "wear", "worn", "equip"]
            .iter()
            .any(|w| l.contains(w));
        let about_making = [
            "to create",
            "to make",
            "to craft",
            "to enchant",
            "to smith",
            "can be made",
            "does not need to be",
        ]
        .iter()
        .any(|w| l.contains(w));
        let needs = ["requir", "need", "who have", "level"]
            .iter()
            .any(|w| l.contains(w));
        about_wearing && needs && !about_making
    })?;
    let mut reqs: Vec<Requirement> = Vec::new();
    let mut quests: Vec<Requirement> = Vec::new();
    let mut add_skill = |skill: &str, level: u32| {
        if let Some(skill) = skill_named(skill)
            && level > 1
            && level <= 99
            && !reqs
                .iter()
                .any(|r| matches!(r, Requirement::Skill { skill: s, .. } if s == skill))
        {
            reqs.push(Requirement::Skill {
                skill: skill.to_string(),
                level,
                why: None,
            });
        }
    };
    let chars: Vec<char> = sentence.chars().collect();
    let s: String = chars.iter().collect();
    // "{{SCP|Attack|70}}"
    for part in s.split("{{SCP|").skip(1) {
        let mut bits = part.split(['|', '}']);
        if let (Some(skill), Some(level)) = (bits.next(), bits.next())
            && let Ok(level) = level.trim().parse()
        {
            add_skill(skill, level);
        }
    }
    // "70 [[Attack]]" and "an [[Attack]] level of 70"
    let mut rest = s.as_str();
    while let Some(i) = rest.find("[[") {
        let before = &rest[..i];
        let after = &rest[i + 2..];
        let Some(end) = after.find("]]") else { break };
        let link = &after[..end];
        let target = link.split('|').next().unwrap_or(link);
        let tail = &after[end + 2..];
        if skill_named(target).is_some() {
            let num_before: String = before
                .trim_end()
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            if let Ok(level) = num_before.parse() {
                add_skill(target, level);
            } else if let Some(t) = tail.trim_start().strip_prefix("level of") {
                let digits: String = t
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(level) = digits.parse() {
                    add_skill(target, level);
                }
            }
        } else if [
            "completion of",
            "completion of the",
            "completed",
            "completed the",
            "complete",
            "complete the",
            "completing",
            "completing the",
        ]
        .iter()
        .any(|p| before.to_lowercase().trim_end().ends_with(p))
        {
            quests.push(Requirement::Quest {
                quest: target.split('#').next().unwrap_or(target).replace('_', " "),
                started: false,
                why: None,
            });
        }
        rest = tail;
    }
    reqs.extend(quests);
    if reqs.is_empty() {
        // Something is required, but not a level or quest we can read
        // ("killed the Whisperer once"): keep it, as unknown.
        let plain: String = sentence
            .replace("[[", "")
            .replace("]]", "")
            .chars()
            .take(160)
            .collect();
        reqs.push(Requirement::Note {
            note: plain.trim().to_string(),
        });
    }
    Some(reqs)
}

/// An upgrade for one slot.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Upgrade {
    pub item: Item,
    /// What it replaces (a two-hander also replaces the shield).
    pub replaces: Vec<String>,
    pub buy_price: f64,
    /// What the replaced items sell for, after tax.
    pub resale: f64,
    /// Buy price minus resale.
    pub net_cost: f64,
    pub dps_before: f64,
    pub dps_after: f64,
    pub dps_gain: f64,
    /// DPS gained per million GP of net cost; `None` when it pays for itself.
    pub gain_per_million: Option<f64>,
    pub best_style: Dps,
    pub requirements: Vec<Checked>,
    /// The item's description doesn't say what it needs.
    pub requirements_unstated: bool,
}

pub struct UpgradeInput<'a> {
    pub levels: &'a Levels,
    pub buffs: &'a Buffs,
    pub gear: &'a Gear,
    pub monster: &'a Monster,
    pub account: &'a Account,
    pub prices: &'a PriceBook,
    pub tax: &'a GeTax,
    /// Most GP the player wants to spend (net of reselling the old item).
    pub budget: f64,
}

/// Every equipment piece that raises DPS against the monster, the account
/// can wear (or might: unknown requirements are kept but flagged), and fits
/// the budget. Best DPS per GP first; upgrades that pay for themselves lead.
pub fn upgrades(
    input: &UpgradeInput,
    candidates: &[Equipment],
    requirements: &HashMap<String, Option<Vec<Requirement>>>,
) -> Vec<Upgrade> {
    let before = dps::best(input.levels, input.gear, input.buffs, input.monster)
        .map(|d| d.dps)
        .unwrap_or(0.0);
    let resale_of = |name: &str| -> f64 {
        input
            .prices
            .get(name)
            .and_then(|p| p.sell)
            .map(|s| s - input.tax.tax_on(s.round() as u64) as f64)
            .unwrap_or(0.0)
    };
    let mut out = Vec::new();
    for eq in candidates {
        let item = &eq.item;
        if input.gear.wearing(&item.name) {
            continue;
        }
        let Some(buy) = input.prices.get(&item.name).and_then(|p| p.buy) else {
            continue;
        };
        if input.prices.get(&item.name).is_some_and(|p| p.members) && !input.account.members {
            continue;
        }
        let (reqs, unstated) = match requirements.get(&eq.page) {
            Some(Some(r)) => (r.clone(), false),
            _ => (Vec::new(), true),
        };
        let checks = check_all(&reqs, input.account);
        if checks
            .iter()
            .any(|c| matches!(c.check, Check::Unmet { .. }))
        {
            continue;
        }
        let new_gear = input.gear.with(item.clone());
        let Some(after) = dps::best(input.levels, &new_gear, input.buffs, input.monster) else {
            continue;
        };
        let gain = after.dps - before;
        if gain < 0.005 {
            continue;
        }
        let replaced: Vec<String> = input
            .gear
            .items
            .iter()
            .filter(|(slot, _)| !new_gear.items.contains_key(slot) || **slot == item.slot)
            .map(|(_, i)| i.name.clone())
            .collect();
        let resale: f64 = replaced.iter().map(|n| resale_of(n)).sum();
        let net = buy - resale;
        if net > input.budget {
            continue;
        }
        out.push(Upgrade {
            item: item.clone(),
            replaces: replaced,
            buy_price: buy,
            resale,
            net_cost: net,
            dps_before: before,
            dps_after: after.dps,
            dps_gain: gain,
            gain_per_million: (net > 0.0).then(|| gain / (net / 1e6)),
            best_style: after,
            requirements: checks,
            requirements_unstated: unstated,
        });
    }
    out.sort_by(|a, b| {
        let key = |u: &Upgrade| u.gain_per_million.unwrap_or(f64::INFINITY);
        key(b)
            .partial_cmp(&key(a))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                b.dps_gain
                    .partial_cmp(&a.dps_gain)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_wear_requirements_the_way_the_wiki_writes_them() {
        let whip = "The '''abyssal whip''' is a one-handed [[melee weapon]] which requires an [[Attack]] level of 70 to wield. It can be obtained as a drop from [[abyssal demon]]s. Players can attach a [[kraken tentacle]] ... which requires an [[Attack]] level of 75";
        assert_eq!(
            wear_requirements(whip),
            Some(vec![Requirement::Skill {
                skill: "Attack".into(),
                level: 70,
                why: None
            }])
        );
        let scim = "It can only be wielded by players who have 60 [[Attack]] and have completed the [[Monkey Madness I]] quest. A [[monkeyspeak amulet]] does not need to be worn, unless you have completed [[Monkey Madness II]] after which it is no longer required";
        let r = wear_requirements(scim).unwrap();
        assert_eq!(r.len(), 2);
        assert!(matches!(&r[1], Requirement::Quest { quest, .. } if quest == "Monkey Madness I"));
        let fury = "It can be made by enchanting an [[onyx amulet]] using [[Lvl-6 Enchant]], requiring a [[Magic]] level of 87.";
        assert_eq!(wear_requirements(fury), None);
        let ring =
            "The ring requires players to have killed [[the Whisperer]] at least once to wear";
        assert!(matches!(
            &wear_requirements(ring).unwrap()[0],
            Requirement::Note { .. }
        ));
        let bowfa = "The '''bow''' requires 80 [[Ranged]] and 70 [[Agility]] to wield, and completion of [[Song of the Elves]].";
        let r = wear_requirements(bowfa).unwrap();
        assert_eq!(r.len(), 3);
        assert!(matches!(&r[2], Requirement::Quest { quest, .. } if quest == "Song of the Elves"));
        let scp = "It requires {{SCP|Defence|45}} to wear.";
        assert_eq!(
            wear_requirements(scp),
            Some(vec![Requirement::Skill {
                skill: "Defence".into(),
                level: 45,
                why: None
            }])
        );
        assert_eq!(wear_requirements("A plain hat worn by farmers."), None);
    }

    #[test]
    fn one_item_per_page_preferring_the_normal_version() {
        let rows = vec![
            json!({"page_name": "Dragon defender", "page_name_sub": "Dragon defender#Broken", "equipment_slot": "shield", "strength_bonus": 0}),
            json!({"page_name": "Dragon defender", "page_name_sub": "Dragon defender#Normal", "equipment_slot": "shield", "strength_bonus": 6}),
            json!({"page_name": "Abyssal whip", "page_name_sub": "Abyssal whip", "equipment_slot": "weapon", "slash_attack_bonus": 82, "strength_bonus": 82, "weapon_attack_speed": 4, "combat_style": "whip"}),
        ];
        let eq = equipment_from_wiki(&rows);
        assert_eq!(eq.len(), 2);
        let defender = eq.iter().find(|e| e.page == "Dragon defender").unwrap();
        assert_eq!(defender.item.bonuses.strength, 6);
        let whip = eq.iter().find(|e| e.page == "Abyssal whip").unwrap();
        assert_eq!(whip.item.category.as_deref(), Some("Whip"));
        assert_eq!(whip.item.speed, Some(4));
    }

    #[test]
    fn monsters_and_default_versions() {
        let rows = vec![
            json!({"page_name": "Vorkath", "name": "Vorkath", "version_anchor": "Dragon Slayer II", "hitpoints": 460, "defence_level": 164, "magic_level": 148, "attribute": ["dragon", "undead"]}),
            json!({"page_name": "Vorkath", "name": "Vorkath", "version_anchor": "Post-quest", "default_version": "", "hitpoints": 750, "defence_level": 214, "magic_level": 150, "attribute": ["dragon", "undead"]}),
        ];
        let m = monsters_from_wiki(&rows);
        assert_eq!(find_monsters(&m, "vorkaths").len(), 2);
        let found = find_monsters(&m, "vorkath");
        assert_eq!(found[0].version.as_deref(), Some("Post-quest"));
        assert!(found[0].is("undead"));
    }
}

// ---- The best whole setup for a budget ----

/// How many arrows or bolts are counted as bought with a ranged weapon.
pub const AMMO_STACK: f64 = 500.0;

/// One slot that changes in the suggested setup.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub slot: Slot,
    pub item: Item,
    /// Price paid (for ammo, a stack of `AMMO_STACK`).
    pub buy_price: f64,
    /// The worn item it replaces, if any, and what that sells for.
    pub replaces: Option<String>,
    pub resale: f64,
    pub requirements: Vec<Checked>,
    pub requirements_unstated: bool,
    /// DPS lost if this one change were left out (its share of the gain).
    pub dps_gain: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BestSetup {
    pub class: dps::CombatClass,
    pub gear: Gear,
    pub changes: Vec<Change>,
    /// Bought minus resale of what was replaced.
    pub net_cost: f64,
    pub dps_before: f64,
    pub dps_after: f64,
    pub best_style: Option<Dps>,
}

pub struct SetupInput<'a> {
    pub levels: &'a Levels,
    pub buffs: &'a Buffs,
    pub monster: &'a Monster,
    pub account: &'a Account,
    pub prices: &'a PriceBook,
    pub tax: &'a GeTax,
    pub budget: f64,
    pub class: dps::CombatClass,
}

impl SetupInput<'_> {
    fn dps(&self, gear: &Gear) -> f64 {
        dps::best_of(self.class, self.levels, gear, self.buffs, self.monster)
            .map(|d| d.dps)
            .unwrap_or(0.0)
    }

    fn buy(&self, item: &Item) -> Option<f64> {
        let each = self.prices.get(&item.name).and_then(|p| p.buy)?;
        Some(if item.slot == Slot::Ammo {
            each * AMMO_STACK
        } else {
            each
        })
    }

    fn resale(&self, item: &Item) -> f64 {
        self.prices
            .get(&item.name)
            .and_then(|p| p.sell)
            .map(|s| s - self.tax.tax_on(s.round() as u64) as f64)
            .map(|s| {
                if item.slot == Slot::Ammo {
                    s * AMMO_STACK
                } else {
                    s
                }
            })
            .unwrap_or(0.0)
    }

    /// Can this be bought and worn by the account?
    fn usable(&self, eq: &Equipment, reqs: &HashMap<String, Option<Vec<Requirement>>>) -> bool {
        if self.buy(&eq.item).is_none() {
            return false;
        }
        if self.prices.get(&eq.item.name).is_some_and(|p| p.members) && !self.account.members {
            return false;
        }
        if eq.item.slot == Slot::Weapon && dps::weapon_class(&eq.item) != self.class {
            return false;
        }
        if let Some(Some(r)) = reqs.get(&eq.page) {
            return !check_all(r, self.account)
                .iter()
                .any(|c| matches!(c.check, Check::Unmet { .. }));
        }
        true
    }
}

/// With a bow or crossbow, also load the best affordable ammo it can fire.
fn with_ammo(input: &SetupInput, gear: Gear, ammo: &[&Equipment], money: f64) -> (Gear, f64) {
    let Some(weapon) = gear.get(Slot::Weapon).cloned() else {
        return (gear, 0.0);
    };
    if !dps::needs_ammo(&weapon) || !gear.missing_ammo() {
        return (gear, 0.0);
    }
    let mut best = (gear.clone(), 0.0, input.dps(&gear));
    for a in ammo
        .iter()
        .filter(|a| dps::ammo_fits(&weapon, &a.item.name))
    {
        let Some(cost) = input.buy(&a.item) else {
            continue;
        };
        if cost > money {
            continue;
        }
        let g = gear.with(a.item.clone());
        let d = input.dps(&g);
        if d > best.2 {
            best = (g, cost, d);
        }
    }
    (best.0, best.1)
}

/// The strongest few items per slot for this class, to read requirements
/// for: weapons on their own, then everything else with the best weapon.
pub fn shortlist<'e>(
    input: &SetupInput,
    start: &Gear,
    candidates: &'e [Equipment],
    per_slot: usize,
) -> Vec<&'e Equipment> {
    let none = HashMap::new();
    let usable: Vec<&Equipment> = candidates
        .iter()
        .filter(|e| input.usable(e, &none))
        .collect();
    let ammo: Vec<&Equipment> = usable
        .iter()
        .copied()
        .filter(|e| e.item.slot == Slot::Ammo)
        .collect();
    let mut out: Vec<&Equipment> = Vec::new();
    let mut weapons: Vec<(f64, &Equipment)> = usable
        .iter()
        .filter(|e| {
            e.item.slot == Slot::Weapon && input.buy(&e.item).is_some_and(|c| c <= input.budget)
        })
        .map(|e| {
            let (g, _) = with_ammo(input, start.with(e.item.clone()), &ammo, input.budget);
            (input.dps(&g), *e)
        })
        .collect();
    weapons.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let reference = match weapons.first() {
        Some((_, w))
            if input.dps(start) < 0.01
                || start
                    .get(Slot::Weapon)
                    .is_none_or(|cur| dps::weapon_class(cur) != input.class) =>
        {
            with_ammo(input, start.with(w.item.clone()), &ammo, input.budget).0
        }
        _ => start.clone(),
    };
    out.extend(weapons.iter().take(per_slot).map(|(_, e)| *e));
    let base = input.dps(&reference);
    for slot in Slot::ALL.iter().filter(|s| **s != Slot::Weapon) {
        let mut scored: Vec<(f64, &Equipment)> = usable
            .iter()
            .filter(|e| {
                e.item.slot == *slot && input.buy(&e.item).is_some_and(|c| c <= input.budget)
            })
            .filter(|e| {
                *slot != Slot::Ammo
                    || reference
                        .get(Slot::Weapon)
                        .is_some_and(|w| dps::ammo_fits(w, &e.item.name))
            })
            .map(|e| (input.dps(&reference.with(e.item.clone())) - base, *e))
            .filter(|(gain, _)| *gain > 0.001)
            .collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        out.extend(scored.into_iter().take(per_slot).map(|(_, e)| e));
    }
    out
}

/// Build the best setup for the budget, starting from what's worn. Each
/// step makes the swap with the most DPS per GP; a small minimum cost
/// (2% of the budget) stops near-free items with tiny gains from winning.
/// Replacing something worn counts its resale value.
pub fn best_setup(
    input: &SetupInput,
    start: &Gear,
    candidates: &[Equipment],
    requirements: &HashMap<String, Option<Vec<Requirement>>>,
) -> BestSetup {
    let usable: Vec<&Equipment> = candidates
        .iter()
        .filter(|e| input.usable(e, requirements))
        .collect();
    let ammo: Vec<&Equipment> = usable
        .iter()
        .copied()
        .filter(|e| e.item.slot == Slot::Ammo)
        .collect();
    let floor = (input.budget * 0.02).max(20_000.0);
    // Net money spent so far for a gear set, from the start.
    let spent = |g: &Gear| -> f64 {
        let mut total = 0.0;
        for slot in Slot::ALL {
            let (old, new) = (start.get(slot), g.get(slot));
            if old.map(|i| &i.name) == new.map(|i| &i.name) {
                continue;
            }
            if let Some(n) = new {
                total += input.buy(n).unwrap_or(0.0);
            }
            if let Some(o) = old {
                total -= input.resale(o);
            }
        }
        total
    };
    let dps_before = input.dps(start);
    let mut gear = start.clone();
    for _ in 0..40 {
        let now = input.dps(&gear);
        let now_spent = spent(&gear);
        let mut best: Option<(f64, Gear)> = None;
        for e in &usable {
            if gear.wearing(&e.item.name) {
                continue;
            }
            let (candidate, _) = with_ammo(
                input,
                gear.with(e.item.clone()),
                &ammo,
                input.budget - now_spent,
            );
            let total = spent(&candidate);
            if total > input.budget {
                continue;
            }
            let gain = input.dps(&candidate) - now;
            if gain < 0.005 {
                continue;
            }
            let score = gain / ((total - now_spent).max(0.0) + floor);
            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, candidate));
            }
        }
        match best {
            Some((_, g)) => gear = g,
            None => break,
        }
    }
    let changes = Slot::ALL
        .iter()
        .filter_map(|slot| {
            let new = gear.get(*slot)?;
            let old = start.get(*slot);
            if old.is_some_and(|o| o.name == new.name) {
                return None;
            }
            let page = candidates
                .iter()
                .find(|e| e.item.name == new.name)
                .map(|e| e.page.clone());
            let (reqs, unstated) = match page.as_ref().and_then(|p| requirements.get(p)) {
                Some(Some(r)) => (r.clone(), false),
                _ => (Vec::new(), true),
            };
            // This change's share: the setup without it (the old item back).
            let without = match old {
                Some(o) => gear.with(o.clone()),
                None => {
                    let mut g = gear.clone();
                    g.items.remove(slot);
                    g
                }
            };
            let dps_gain = input.dps(&gear) - input.dps(&without);
            Some(Change {
                dps_gain,
                slot: *slot,
                item: new.clone(),
                buy_price: input.buy(new).unwrap_or(0.0),
                replaces: old.map(|o| o.name.clone()),
                resale: old.map(|o| input.resale(o)).unwrap_or(0.0),
                requirements: check_all(&reqs, input.account),
                requirements_unstated: unstated,
            })
        })
        .collect();
    BestSetup {
        class: input.class,
        net_cost: spent(&gear),
        dps_before,
        dps_after: input.dps(&gear),
        best_style: dps::best_of(input.class, input.levels, &gear, input.buffs, input.monster),
        gear,
        changes,
    }
}
