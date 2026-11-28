//! Training that pays for itself: every recipe the account can make, priced
//! at live GE prices, so a player can train a skill without losing money (or
//! while making some).
//!
//! For each recipe: materials at the instant-buy price, the product at the
//! instant-sell price minus GE tax, the XP it gives, and an estimate of how
//! many you can make per hour. The useful comparison is GP per XP: zero or
//! better means the training is free.
//!
//! Recipes come from the wiki's structured data, downloaded to the player's
//! computer. Anything that can't be priced (untradeable materials or
//! products, XP written as a formula) is skipped rather than guessed.

use std::collections::HashMap;

use osrs_data::WikiRecipe;
use serde::Serialize;
use serde_json::Value;

use crate::ge::GeTax;
use crate::money::{Account, PriceBook};

/// How long a bank trip takes, in seconds, for the per-hour estimate.
const BANK_TRIP_SECONDS: f64 = 12.0;
const TICK_SECONDS: f64 = 0.6;
const INVENTORY: u32 = 28;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkillUse {
    pub skill: String,
    pub level: u32,
    /// XP per action; `None` when the wiki gives a formula or "varies".
    pub xp: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Amount {
    pub item: String,
    pub quantity: f64,
}

/// One way of making something.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recipe {
    /// The wiki page the recipe is on.
    pub page: String,
    pub skills: Vec<SkillUse>,
    pub materials: Vec<Amount>,
    pub output: Amount,
    /// Game ticks per action; `None` when unknown. The wiki writes 0 for
    /// "instant" actions (darts, bolts), which are limited by clicking.
    pub ticks: Option<u32>,
    pub members: Option<bool>,
    pub tools: Vec<String>,
    pub facility: Option<String>,
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', "").parse().ok(),
        _ => None,
    }
    .filter(|n: &f64| n.is_finite())
}

fn text(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

impl Recipe {
    /// Read one recipe from the wiki's data. `None` for recipes that don't
    /// make an item from materials (agility obstacles, spells with no
    /// product, and so on).
    pub fn from_wiki(raw: &WikiRecipe) -> Option<Recipe> {
        let d = &raw.data;
        let output = d.get("output")?;
        let output = Amount {
            item: text(output.get("name")?)?,
            quantity: output.get("quantity").and_then(number).unwrap_or(1.0),
        };
        let materials: Vec<Amount> = d
            .get("materials")?
            .as_array()?
            .iter()
            .map(|m| {
                Some(Amount {
                    item: text(m.get("name")?)?,
                    quantity: m.get("quantity").and_then(number)?,
                })
            })
            .collect::<Option<_>>()?;
        if materials.is_empty() || output.quantity <= 0.0 {
            return None;
        }
        let skills: Vec<SkillUse> = d
            .get("skills")?
            .as_array()?
            .iter()
            .filter_map(|s| {
                Some(SkillUse {
                    skill: text(s.get("name")?)?,
                    level: s.get("level").and_then(number).unwrap_or(1.0).max(1.0) as u32,
                    xp: s.get("experience").and_then(number).filter(|x| *x > 0.0),
                })
            })
            .collect();
        if skills.is_empty() {
            return None;
        }
        let ticks = d
            .get("ticks")
            .and_then(number)
            .filter(|t| *t >= 0.0)
            .map(|t| t as u32);
        let members = match d.get("members") {
            Some(Value::Bool(b)) => Some(*b),
            _ => None,
        };
        let tools = d
            .get("tools")
            .and_then(Value::as_str)
            .map(|t| {
                t.split(',')
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Some(Recipe {
            page: raw.page.clone(),
            skills,
            materials,
            output,
            ticks,
            members,
            tools,
            facility: d.get("facilities").and_then(text),
        })
    }

    pub fn wiki_url(&self) -> String {
        osrs_data::wiki::page_url(&self.page)
    }
}

/// What to optimise for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Goal {
    /// Most GP per hour that still trains the skill.
    #[default]
    Profit,
    /// Most XP per hour within the loss allowed.
    Xp,
}

#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Only recipes that train this skill. `None` for every skill.
    pub skill: Option<String>,
    pub goal: Goal,
    /// GP the player is willing to lose per XP. 0 means break even or better.
    pub max_loss_per_xp: f64,
    /// Also list recipes this many levels away, as "unlocks soon".
    pub lookahead_levels: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Priced {
    pub item: String,
    pub quantity: f64,
    /// Price each, instantly (instant buy for materials, instant sell for
    /// the product).
    pub price: f64,
    /// Price each with a patient GE offer, if known.
    pub offer_price: Option<f64>,
    /// GE buy limit per 4 hours.
    pub buy_limit: Option<u32>,
}

/// One recipe, priced for this account.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainingOption {
    pub name: String,
    pub wiki: String,
    pub skill: String,
    pub level: u32,
    pub xp_per_action: f64,
    pub materials: Vec<Priced>,
    pub product: Priced,
    /// Materials bought on the GE, per action.
    pub cost_per_action: f64,
    /// Product sold on the GE after tax, per action.
    pub revenue_per_action: f64,
    pub profit_per_action: f64,
    /// Profit per action buying and selling with patient offers instead.
    pub offer_profit_per_action: Option<f64>,
    /// Profit per XP: zero or more means the training pays for itself.
    pub gp_per_xp: f64,
    /// Estimated actions per hour, including bank trips and capped by what
    /// the GE lets you buy and sell. `None` when the speed is unknown.
    pub actions_per_hour: Option<f64>,
    /// Why the hourly figures are lower than the recipe's speed: "fast
    /// clicking", "GE buy limit", "market".
    pub limited_by: Option<String>,
    pub xp_per_hour: Option<f64>,
    pub gp_per_hour: Option<f64>,
    /// How many of the product traded on the GE last hour.
    pub product_traded_last_hour: u64,
    pub tools: Vec<String>,
    pub facility: Option<String>,
    /// Other skill levels the recipe needs, e.g. "60 Smithing".
    pub also_needs: Vec<String>,
    /// Market problems: thin volume, buy limits.
    pub warnings: Vec<String>,
    /// For locked recipes: what's missing, e.g. "3 more Fletching levels".
    pub missing: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainingReport {
    /// Can make now, within the loss allowed, best first.
    pub options: Vec<TrainingOption>,
    /// Would qualify, but need a few more levels.
    pub unlocks_soon: Vec<TrainingOption>,
    /// Recipes for the skill(s) considered.
    pub considered: usize,
    /// Left out: something in them can't be bought or sold on the GE.
    pub not_tradeable: usize,
    /// Left out: the product didn't trade at all in the last hour.
    pub no_market: usize,
    /// Left out: lose more than allowed.
    pub too_costly: usize,
    /// Skills the account has no known level in, so their recipes were skipped.
    pub unknown_levels: Vec<String>,
}

/// Names that stack in the inventory, so they take one slot however many
/// you carry. A heuristic: the item data doesn't say.
fn stacks(item: &str) -> bool {
    let i = item.to_lowercase();
    i.ends_with(" rune")
        || i == "coins"
        || i == "feather"
        || i.contains("arrow shaft")
        || i.contains("arrowtips")
        || i.contains("dart tip")
        || i.contains("bolt tips")
        || i.contains("bolts")
        || i.ends_with(" arrows")
        || i.ends_with(" dart")
        || i.ends_with(" darts")
        || i.ends_with(" nails")
        || i.contains("scales")
        || i.ends_with(" seed")
        || i.contains("cannonball")
}

/// Estimated actions per hour: the recipe's speed plus bank trips for a new
/// inventory of materials.
fn actions_per_hour(recipe: &Recipe) -> Option<f64> {
    // "Instant" actions: about one per tick with fast clicking.
    let ticks = recipe.ticks?.max(1);
    let per_action = ticks as f64 * TICK_SECONDS;
    let stackable_slots = recipe.materials.iter().filter(|m| stacks(&m.item)).count() as u32;
    let slots_per_action: f64 = recipe
        .materials
        .iter()
        .filter(|m| !stacks(&m.item))
        .map(|m| m.quantity)
        .sum();
    let free = INVENTORY.saturating_sub(recipe.tools.len() as u32 + stackable_slots) as f64;
    let bank_per_action = if slots_per_action <= 0.0 {
        0.0
    } else {
        let per_inventory = (free / slots_per_action).floor().max(1.0);
        BANK_TRIP_SECONDS / per_inventory
    };
    Some(3600.0 / (per_action + bank_per_action))
}

/// How much of last hour's trading a method may need before we warn.
const VOLUME_SHARE: f64 = 0.5;

fn price_option(
    recipe: &Recipe,
    skill: &SkillUse,
    xp: f64,
    prices: &PriceBook,
    tax: &GeTax,
) -> Result<TrainingOption, Skip> {
    let mut materials = Vec::new();
    let mut cost = 0.0;
    let mut offer_cost = Some(0.0);
    let mut warnings = Vec::new();
    let speed = actions_per_hour(recipe);
    let mut rate = speed;
    let mut limited_by = (recipe.ticks == Some(0)).then(|| "fast clicking".to_string());
    for m in &recipe.materials {
        let price = if m.item.eq_ignore_ascii_case("coins") {
            1.0
        } else {
            prices
                .get(&m.item)
                .and_then(|p| p.buy)
                .ok_or(Skip::NotTradeable)?
        };
        cost += price * m.quantity;
        // The GE buy limit (per 4 hours) can all be used in the first hour,
        // so it only lowers the rate when it can't cover one hour.
        if let (Some(r), Some(limit)) = (rate, prices.get(&m.item).and_then(|p| p.limit))
            && r * m.quantity * 4.0 > limit as f64
        {
            let hours = limit as f64 / (r * m.quantity);
            if hours < 1.0 {
                rate = Some(limit as f64 / m.quantity);
                limited_by = Some("GE buy limit".into());
                warnings.push(format!(
                    "The GE buy limit on {} ({} per 4 hours) caps this at about {} an hour",
                    m.item,
                    limit,
                    (limit as f64 / m.quantity).round()
                ));
            } else {
                warnings.push(format!(
                    "The GE buy limit on {} ({} per 4 hours) covers about {:.1} hours of this, then you wait for it to reset",
                    m.item, limit, hours
                ));
            }
        }
        let item = prices.get(&m.item);
        let offer = if m.item.eq_ignore_ascii_case("coins") {
            Some(1.0)
        } else {
            item.and_then(|p| p.offer_buy)
        };
        offer_cost = offer_cost.zip(offer).map(|(c, o)| c + o * m.quantity);
        materials.push(Priced {
            item: m.item.clone(),
            quantity: m.quantity,
            price,
            offer_price: offer,
            buy_limit: item.and_then(|p| p.limit),
        });
    }
    let out = prices.get(&recipe.output.item).ok_or(Skip::NotTradeable)?;
    let sell = out.sell.ok_or(Skip::NotTradeable)?;
    let volume = out.hour_volume.unwrap_or(0);
    if volume == 0 {
        return Err(Skip::NoMarket);
    }
    // ...and sell, without flooding the market.
    if let Some(r) = rate {
        let sellable = volume as f64 * VOLUME_SHARE / recipe.output.quantity;
        if r > sellable {
            rate = Some(sellable);
            limited_by = Some("market".into());
            warnings.push(format!(
                "Only {} {} traded last hour, so this assumes you make about {} an hour",
                volume,
                recipe.output.item,
                sellable.round()
            ));
        }
    }
    if speed.is_some() && rate < speed && limited_by.as_deref() == Some("fast clicking") {
        limited_by = Some("market".into());
    }
    let each_after_tax = sell - tax.tax_on(sell.round() as u64) as f64;
    let revenue = each_after_tax * recipe.output.quantity;
    let profit = revenue - cost;
    let offer_profit = out
        .offer_sell
        .zip(offer_cost)
        .map(|(o, c)| (o - tax.tax_on(o.round() as u64) as f64) * recipe.output.quantity - c);
    let also_needs = recipe
        .skills
        .iter()
        .filter(|s| !s.skill.eq_ignore_ascii_case(&skill.skill) && s.level > 1)
        .map(|s| format!("{} {}", s.level, s.skill))
        .collect();
    Ok(TrainingOption {
        name: recipe.output.item.clone(),
        wiki: recipe.wiki_url(),
        skill: skill.skill.clone(),
        level: skill.level,
        xp_per_action: xp,
        materials,
        product: Priced {
            item: recipe.output.item.clone(),
            quantity: recipe.output.quantity,
            price: sell,
            offer_price: out.offer_sell,
            buy_limit: out.limit,
        },
        cost_per_action: cost,
        revenue_per_action: revenue,
        profit_per_action: profit,
        offer_profit_per_action: offer_profit,
        gp_per_xp: profit / xp,
        actions_per_hour: rate,
        limited_by,
        xp_per_hour: rate.map(|r| r * xp),
        gp_per_hour: rate.map(|r| r * profit),
        product_traded_last_hour: volume,
        tools: recipe.tools.clone(),
        facility: recipe.facility.clone(),
        also_needs,
        warnings,
        missing: None,
    })
}

enum Skip {
    NotTradeable,
    NoMarket,
}

/// Whether a recipe needs membership (the recipe says so, or an item in it
/// is members-only).
pub fn members_only(recipe: &Recipe, prices: &PriceBook) -> bool {
    recipe.members.unwrap_or(false)
        || prices.get(&recipe.output.item).is_some_and(|p| p.members)
        || recipe
            .materials
            .iter()
            .any(|m| prices.get(&m.item).is_some_and(|p| p.members))
}

/// Price one recipe for one skill, whatever the player's level: used by the
/// planner, which looks ahead to levels not reached yet. `None` when the
/// recipe doesn't train the skill or can't be priced.
pub fn price_for_skill(
    recipe: &Recipe,
    skill: &str,
    prices: &PriceBook,
    tax: &GeTax,
) -> Option<TrainingOption> {
    let s = recipe
        .skills
        .iter()
        .find(|s| s.skill.eq_ignore_ascii_case(skill) && s.xp.is_some())?;
    price_option(recipe, s, s.xp?, prices, tax).ok()
}

/// Levels short of a recipe, or `Err(skill)` if a level is unknown.
fn levels_short(recipe: &Recipe, account: &Account) -> Result<Vec<(String, u32)>, String> {
    let mut short = Vec::new();
    for s in &recipe.skills {
        if s.level <= 1 {
            continue;
        }
        match account.level(&s.skill) {
            Some(have) if have >= s.level => {}
            Some(have) => short.push((s.skill.clone(), s.level - have)),
            None => return Err(s.skill.clone()),
        }
    }
    Ok(short)
}

fn sort_key(o: &TrainingOption, goal: Goal) -> (bool, f64) {
    // Options with a known speed first, then by the goal.
    match goal {
        Goal::Profit => (
            o.gp_per_hour.is_some(),
            o.gp_per_hour.unwrap_or(o.profit_per_action),
        ),
        Goal::Xp => (
            o.xp_per_hour.is_some(),
            o.xp_per_hour.unwrap_or(o.xp_per_action),
        ),
    }
}

/// Price every recipe the account can make (and a few it nearly can).
pub fn rank(
    recipes: &[Recipe],
    account: &Account,
    prices: &PriceBook,
    tax: &GeTax,
    query: &Query,
) -> TrainingReport {
    let mut report = TrainingReport::default();
    // The same product can appear on several pages; keep the best version.
    let mut best: HashMap<String, TrainingOption> = HashMap::new();
    let mut soon: HashMap<String, TrainingOption> = HashMap::new();

    for recipe in recipes {
        let skill = match &query.skill {
            Some(want) => recipe
                .skills
                .iter()
                .find(|s| s.skill.eq_ignore_ascii_case(want) && s.xp.is_some()),
            None => recipe.skills.iter().find(|s| s.xp.is_some()),
        };
        let Some(skill) = skill else { continue };
        let Some(xp) = skill.xp else { continue };
        if members_only(recipe, prices) && !account.members {
            continue;
        }
        report.considered += 1;

        let short = match levels_short(recipe, account) {
            Ok(short) => short,
            Err(skill) => {
                if !report.unknown_levels.contains(&skill) {
                    report.unknown_levels.push(skill);
                }
                continue;
            }
        };
        let total_short: u32 = short.iter().map(|(_, n)| n).sum();
        if total_short > query.lookahead_levels {
            continue;
        }

        let mut option = match price_option(recipe, skill, xp, prices, tax) {
            Ok(o) => o,
            Err(Skip::NotTradeable) => {
                report.not_tradeable += 1;
                continue;
            }
            Err(Skip::NoMarket) => {
                report.no_market += 1;
                continue;
            }
        };
        if option.gp_per_xp < -query.max_loss_per_xp {
            report.too_costly += 1;
            continue;
        }
        let key = format!(
            "{}|{}",
            option.name.to_lowercase(),
            option.skill.to_lowercase()
        );
        let target = if short.is_empty() {
            &mut best
        } else {
            option.missing = Some(
                short
                    .iter()
                    .map(|(skill, n)| {
                        format!("{n} more {skill} level{}", if *n == 1 { "" } else { "s" })
                    })
                    .collect::<Vec<_>>()
                    .join(" and "),
            );
            &mut soon
        };
        let better = target
            .get(&key)
            .is_none_or(|old| sort_key(&option, query.goal) > sort_key(old, query.goal));
        if better {
            target.insert(key, option);
        }
    }

    let order = |a: &TrainingOption, b: &TrainingOption| {
        sort_key(b, query.goal)
            .partial_cmp(&sort_key(a, query.goal))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.name.cmp(&b.name))
    };
    report.options = best.into_values().collect();
    report.options.sort_by(order);
    report.unlocks_soon = soon.into_values().collect();
    report.unlocks_soon.sort_by(order);
    report.unknown_levels.sort();
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn raw(data: Value) -> WikiRecipe {
        WikiRecipe {
            page: "Test page".into(),
            data,
        }
    }

    #[test]
    fn parses_a_normal_recipe() {
        let r = Recipe::from_wiki(&raw(json!({
            "ticks": "3",
            "materials": [{"quantity": "1", "name": "Yew logs"}],
            "tools": "Knife",
            "skills": [{"experience": "75", "level": "70", "name": "Fletching"}],
            "members": true,
            "output": {"quantity": "1", "name": "Yew longbow (u)"}
        })))
        .unwrap();
        assert_eq!(r.output.item, "Yew longbow (u)");
        assert_eq!(r.skills[0].xp, Some(75.0));
        assert_eq!(r.ticks, Some(3));
        assert_eq!(r.tools, vec!["Knife"]);
    }

    #[test]
    fn skips_what_cant_be_priced() {
        // No product.
        assert!(Recipe::from_wiki(&raw(json!({
            "materials": [], "skills": [{"experience": "10", "level": "1", "name": "Agility"}], "output": ""
        })))
        .is_none());
        // A formula for XP is kept as "unknown XP"; 0 ticks means instant.
        let r = Recipe::from_wiki(&raw(json!({
            "ticks": "0",
            "materials": [{"quantity": "10", "name": "Adamant dart tip"}, {"quantity": "10", "name": "Feather"}],
            "skills": [{"experience": "Varies", "level": "67", "name": "Fletching"}],
            "output": {"quantity": "10", "name": "Adamant dart"}
        })))
        .unwrap();
        assert_eq!(r.skills[0].xp, None);
        assert_eq!(r.ticks, Some(0));
    }

    #[test]
    fn rate_includes_bank_trips() {
        let one = |materials: Vec<Amount>, tools: Vec<&str>| Recipe {
            page: String::new(),
            skills: vec![],
            materials,
            output: Amount {
                item: "x".into(),
                quantity: 1.0,
            },
            ticks: Some(3),
            members: None,
            tools: tools.into_iter().map(str::to_string).collect(),
            facility: None,
        };
        let a = |item: &str, quantity: f64| Amount {
            item: item.into(),
            quantity,
        };
        // 27 logs a trip (knife takes a slot): 3600 / (1.8 + 12/27).
        let logs = actions_per_hour(&one(vec![a("Yew logs", 1.0)], vec!["Knife"])).unwrap();
        assert!((logs - 3600.0 / (1.8 + 12.0 / 27.0)).abs() < 0.01);
        // Two materials each: half as many per trip, so more banking.
        let string = actions_per_hour(&one(
            vec![a("Yew longbow (u)", 1.0), a("Bow string", 1.0)],
            vec![],
        ))
        .unwrap();
        assert!(string < logs);
        // Stackable materials never need a bank trip.
        let darts = actions_per_hour(&one(
            vec![a("Rune dart tip", 10.0), a("Feather", 10.0)],
            vec![],
        ))
        .unwrap();
        assert!((darts - 2000.0).abs() < 0.01);
    }
}
