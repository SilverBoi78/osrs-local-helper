//! XP and training planner: from the player's current XP to a target level,
//! three plans side by side (fastest, cheapest, most AFK). Each plan switches
//! method at the levels where a better one unlocks.
//!
//! Methods come from two places:
//! - `data/training/*.toml`: hand-entered XP rates by level, from the wiki's
//!   training guides, for skills like Woodcutting and Mining.
//! - the wiki's recipes, priced live, for skills that make things.
//!
//! XP rates between the levels a guide lists are interpolated linearly.

use serde::{Deserialize, Serialize};

use crate::ge::GeTax;
use crate::money::model::embedded::TRAINING;
use crate::money::requirements::{Check, check_all};
use crate::money::{Account, Intensity, PriceBook, Requirement};
use crate::training::{Recipe, members_only, price_for_skill};
use crate::xp::{MAX_LEVEL, MAX_XP, level_for_xp, xp_for_level};

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct SkillFile {
    skill: String,
    guide: String,
    #[serde(default)]
    method: Vec<GuideMethod>,
}

/// A training method from a wiki guide, with XP rates by level.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GuideMethod {
    pub name: String,
    pub level: u32,
    pub intensity: Intensity,
    /// XP per item, when the item is sold (`sell`).
    #[serde(default)]
    pub xp_each: Option<f64>,
    /// [level, XP per hour] pairs, by level.
    pub rates: Vec<(u32, f64)>,
    #[serde(default)]
    pub sell: Option<String>,
    #[serde(default)]
    pub requires: Vec<Requirement>,
    #[serde(default)]
    pub note: Option<String>,
}

/// All curated training methods, by skill: (skill, guide URL, methods).
pub fn guides() -> Result<Vec<(String, String, Vec<GuideMethod>)>, String> {
    TRAINING
        .iter()
        .map(|(id, text)| {
            let file: SkillFile =
                toml::from_str(text).map_err(|e| format!("data/training/{id}.toml: {e}"))?;
            for m in &file.method {
                if m.rates.is_empty() {
                    return Err(format!("{id}.toml: {} has no rates", m.name));
                }
                if m.rates.windows(2).any(|w| w[0].0 >= w[1].0) {
                    return Err(format!("{id}.toml: {} rates must go up by level", m.name));
                }
                if m.sell.is_some() && m.xp_each.is_none() {
                    return Err(format!(
                        "{id}.toml: {} sells something but has no xp_each",
                        m.name
                    ));
                }
            }
            Ok((file.skill, file.guide, file.method))
        })
        .collect()
}

/// XP per hour at `level`, interpolated between the listed levels.
fn rate_at(rates: &[(u32, f64)], level: u32) -> f64 {
    let (first, last) = (rates[0], rates[rates.len() - 1]);
    if level <= first.0 {
        return first.1;
    }
    if level >= last.0 {
        return last.1;
    }
    let i = rates
        .iter()
        .position(|(l, _)| *l > level)
        .unwrap_or(rates.len() - 1);
    let (l0, r0) = rates[i - 1];
    let (l1, r1) = rates[i];
    r0 + (r1 - r0) * (level - l0) as f64 / (l1 - l0) as f64
}

/// One method the planner can use.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub name: String,
    pub level: u32,
    pub intensity: Intensity,
    /// XP per hour by level (one entry for a flat rate).
    pub rates: Vec<(u32, f64)>,
    /// Profit per XP at live prices (negative costs money).
    pub gp_per_xp: f64,
    pub wiki: String,
    pub note: Option<String>,
    /// "guide" (hand-entered rates) or "recipe" (estimated from the recipe).
    pub source: &'static str,
}

impl Candidate {
    pub fn xp_per_hour(&self, level: u32) -> f64 {
        rate_at(&self.rates, level)
    }
}

/// A method that was left out, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Excluded {
    pub name: String,
    pub reason: String,
}

/// Every method for `skill` the account could use at some level: guide
/// methods whose other requirements it meets, and priced recipes.
pub fn candidates(
    skill: &str,
    account: &Account,
    prices: &PriceBook,
    tax: &GeTax,
    recipes: &[Recipe],
) -> Result<(Vec<Candidate>, Vec<Excluded>), String> {
    let mut out = Vec::new();
    let mut excluded = Vec::new();
    for (file_skill, guide, methods) in guides()? {
        if !file_skill.eq_ignore_ascii_case(skill) {
            continue;
        }
        for m in methods {
            let checks = check_all(&m.requires, account);
            if let Some(c) = checks.iter().find(|c| !c.check.is_met()) {
                excluded.push(Excluded {
                    name: m.name.clone(),
                    reason: match &c.check {
                        Check::Unknown { .. } => format!("can't check {}", c.label),
                        Check::Unmet { missing, .. } => format!("{missing} first"),
                        Check::Met => unreachable!(),
                    },
                });
                continue;
            }
            let gp_per_xp = match (&m.sell, m.xp_each) {
                (Some(item), Some(xp)) => prices
                    .get(item)
                    .and_then(|p| p.sell)
                    .map(|sell| (sell - tax.tax_on(sell.round() as u64) as f64) / xp)
                    .unwrap_or(0.0),
                _ => 0.0,
            };
            out.push(Candidate {
                name: m.name,
                level: m.level,
                intensity: m.intensity,
                rates: m.rates,
                gp_per_xp,
                wiki: guide.clone(),
                note: m.note,
                source: "guide",
            });
        }
    }
    for recipe in recipes {
        if members_only(recipe, prices) && !account.members {
            continue;
        }
        let Some(o) = price_for_skill(recipe, skill, prices, tax) else {
            continue;
        };
        // Other skills the recipe needs must already be there: the plan
        // only raises this one.
        let others_met = recipe.skills.iter().all(|s| {
            s.skill.eq_ignore_ascii_case(skill)
                || s.level <= 1
                || account.level(&s.skill).is_some_and(|l| l >= s.level)
        });
        let Some(rate) = o.xp_per_hour.filter(|r| *r > 0.0) else {
            continue;
        };
        if !others_met {
            continue;
        }
        out.push(Candidate {
            name: format!("Making {}", o.name.to_lowercase()),
            level: o.level,
            // "Instant" recipes (darts, bolts) go as fast as you can click.
            intensity: if recipe.ticks == Some(0) {
                Intensity::High
            } else {
                Intensity::Moderate
            },
            rates: vec![(o.level, rate)],
            gp_per_xp: o.gp_per_xp,
            wiki: o.wiki,
            note: o.limited_by.map(|l| format!("Rate limited by {l}.")),
            source: "recipe",
        });
    }
    Ok((out, excluded))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Goal {
    /// Most XP per hour.
    Fastest,
    /// Best GP per XP (least cost, or most profit), among methods at least
    /// a quarter as fast as the fastest, so it doesn't pick a crawl.
    Cheapest,
    /// Least attention, then most XP per hour.
    Afk,
}

/// One stretch of a plan using one method.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    /// `None` for levels no method in the data covers.
    pub method: Option<Candidate>,
    pub from_level: u32,
    pub to_level: u32,
    pub xp: u64,
    /// `None` when no method covers it.
    pub hours: Option<f64>,
    pub gp: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub goal: Goal,
    pub segments: Vec<Segment>,
    pub total_xp: u64,
    /// Hours for the levels the data covers.
    pub hours: f64,
    /// Profit (positive) or cost (negative) over the plan.
    pub gp: f64,
    /// Some levels have no method in the data, so the hours are incomplete.
    pub incomplete: bool,
}

/// Which candidate a goal picks at `level`.
fn best(candidates: &[Candidate], level: u32, goal: Goal) -> Option<&Candidate> {
    let usable: Vec<&Candidate> = candidates.iter().filter(|c| c.level <= level).collect();
    let fastest = usable
        .iter()
        .map(|c| c.xp_per_hour(level))
        .fold(0.0f64, f64::max);
    let cmp = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal);
    match goal {
        Goal::Fastest => usable
            .into_iter()
            .max_by(|a, b| cmp(a.xp_per_hour(level), b.xp_per_hour(level))),
        Goal::Cheapest => usable
            .into_iter()
            .filter(|c| c.xp_per_hour(level) >= fastest * 0.25)
            .max_by(|a, b| {
                cmp(a.gp_per_xp, b.gp_per_xp)
                    .then_with(|| cmp(a.xp_per_hour(level), b.xp_per_hour(level)))
            }),
        Goal::Afk => usable.into_iter().max_by(|a, b| {
            b.intensity
                .cmp(&a.intensity)
                .then_with(|| cmp(a.xp_per_hour(level), b.xp_per_hour(level)))
        }),
    }
}

/// Plan from `from_xp` to `to_level` for one goal.
pub fn plan(candidates: &[Candidate], from_xp: u64, to_level: u32, goal: Goal) -> Plan {
    let target = if to_level > MAX_LEVEL {
        MAX_XP
    } else {
        xp_for_level(to_level.max(1))
    };
    let mut segments: Vec<Segment> = Vec::new();
    let mut xp = from_xp;
    while xp < target {
        let level = level_for_xp(xp);
        let next = if level >= MAX_LEVEL {
            target
        } else {
            xp_for_level(level + 1).min(target)
        };
        let gained = next - xp;
        let pick = best(candidates, level, goal);
        let hours = pick.map(|c| gained as f64 / c.xp_per_hour(level));
        let gp = pick.map(|c| gained as f64 * c.gp_per_xp).unwrap_or(0.0);
        let same = segments
            .last()
            .is_some_and(|s| s.method.as_ref().map(|m| &m.name) == pick.map(|c| &c.name));
        if same {
            let s = segments.last_mut().unwrap();
            s.to_level = level_for_xp(next);
            s.xp += gained;
            s.hours = s.hours.zip(hours).map(|(a, b)| a + b);
            s.gp += gp;
        } else {
            segments.push(Segment {
                method: pick.cloned(),
                from_level: level,
                to_level: level_for_xp(next),
                xp: gained,
                hours,
                gp,
            });
        }
        xp = next;
    }
    Plan {
        goal,
        total_xp: target.saturating_sub(from_xp),
        hours: segments.iter().filter_map(|s| s.hours).sum(),
        gp: segments.iter().map(|s| s.gp).sum(),
        incomplete: segments.iter().any(|s| s.method.is_none()),
        segments,
    }
}

/// A method that unlocks within a few levels and beats what's usable now.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unlock {
    pub method: Candidate,
    pub levels_away: u32,
    /// Its XP per hour at its level, against the best now.
    pub xp_per_hour: f64,
    pub best_now_xp_per_hour: f64,
}

/// Methods unlocking within `within` levels that would be faster than
/// anything usable at `level`.
pub fn nearby_unlocks(candidates: &[Candidate], level: u32, within: u32) -> Vec<Unlock> {
    let best_now = best(candidates, level, Goal::Fastest)
        .map(|c| c.xp_per_hour(level))
        .unwrap_or(0.0);
    let mut out: Vec<Unlock> = candidates
        .iter()
        .filter(|c| c.level > level && c.level <= level + within)
        .filter(|c| c.xp_per_hour(c.level) > best_now)
        .map(|c| Unlock {
            levels_away: c.level - level,
            xp_per_hour: c.xp_per_hour(c.level),
            best_now_xp_per_hour: best_now,
            method: c.clone(),
        })
        .collect();
    out.sort_by_key(|u| u.levels_away);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(name: &str, level: u32, xp_hr: f64, intensity: Intensity, gp_per_xp: f64) -> Candidate {
        Candidate {
            name: name.into(),
            level,
            intensity,
            rates: vec![(level, xp_hr)],
            gp_per_xp,
            wiki: String::new(),
            note: None,
            source: "guide",
        }
    }

    #[test]
    fn every_training_file_parses() {
        let all = guides().unwrap();
        assert!(all.len() >= 3);
        for (skill, guide, methods) in &all {
            assert!(
                guide.starts_with("https://oldschool.runescape.wiki/"),
                "{skill}"
            );
            assert!(!methods.is_empty(), "{skill}");
        }
    }

    #[test]
    fn rates_interpolate() {
        let r = [(35, 34_000.0), (41, 42_000.0), (99, 93_000.0)];
        assert_eq!(rate_at(&r, 10), 34_000.0);
        assert_eq!(rate_at(&r, 38), 38_000.0);
        assert_eq!(rate_at(&r, 41), 42_000.0);
        assert_eq!(rate_at(&r, 99), 93_000.0);
    }

    /// The phase 5 check: 70 to 99 at a known rate matches a hand
    /// calculation. 99 is 13,034,431 XP and 70 is 737,627, so the plan
    /// needs 12,296,804 XP; at 100,000 an hour that's 122.968 hours.
    #[test]
    fn seventy_to_ninety_nine_matches_hand_calculation() {
        let methods = [flat("Steady method", 1, 100_000.0, Intensity::Low, -2.0)];
        let p = plan(&methods, 737_627, 99, Goal::Fastest);
        assert_eq!(p.total_xp, 12_296_804);
        assert!((p.hours - 122.968_04).abs() < 0.001, "{}", p.hours);
        assert!((p.gp - -24_593_608.0).abs() < 1.0);
        assert_eq!(p.segments.len(), 1);
        assert!(!p.incomplete);
    }

    /// Switching method when a faster one unlocks, by hand: 70 to 75 at
    /// 50k/h, then 75 to 80 at 100k/h.
    /// 70 = 737,627; 75 = 1,210,421; 80 = 1,986,068 XP.
    /// (1,210,421 - 737,627) / 50,000 = 9.455 88 h
    /// (1,986,068 - 1,210,421) / 100,000 = 7.756 47 h
    #[test]
    fn switches_when_a_better_method_unlocks() {
        let methods = [
            flat("Slow", 60, 50_000.0, Intensity::Low, 0.0),
            flat("Fast", 75, 100_000.0, Intensity::High, 0.0),
        ];
        let fastest = plan(&methods, 737_627, 80, Goal::Fastest);
        assert_eq!(fastest.segments.len(), 2);
        assert_eq!(fastest.segments[0].to_level, 75);
        assert!(
            (fastest.hours - (9.455_88 + 7.756_47)).abs() < 0.001,
            "{}",
            fastest.hours
        );

        // The AFK plan stays on the low-intensity method.
        let afk = plan(&methods, 737_627, 80, Goal::Afk);
        assert_eq!(afk.segments.len(), 1);
        assert!((afk.hours - (1_986_068 - 737_627) as f64 / 50_000.0).abs() < 0.001);
    }

    #[test]
    fn cheapest_skips_crawling_methods() {
        let methods = [
            flat("Fast but costly", 1, 100_000.0, Intensity::Moderate, -5.0),
            flat("Profitable", 1, 40_000.0, Intensity::Moderate, 3.0),
            flat(
                "Very profitable crawl",
                1,
                5_000.0,
                Intensity::Moderate,
                80.0,
            ),
        ];
        let p = plan(&methods, 0, 10, Goal::Cheapest);
        assert_eq!(p.segments[0].method.as_ref().unwrap().name, "Profitable");
    }

    #[test]
    fn gaps_are_reported_not_guessed() {
        let methods = [flat("From 35", 35, 50_000.0, Intensity::Low, 0.0)];
        let p = plan(&methods, xp_for_level(30), 40, Goal::Fastest);
        assert!(p.incomplete);
        assert!(p.segments[0].method.is_none());
        assert_eq!(p.segments[0].to_level, 35);
    }

    #[test]
    fn unlocks_nearby() {
        let methods = [
            flat("Now", 60, 50_000.0, Intensity::Low, 0.0),
            flat("Soon", 63, 80_000.0, Intensity::Low, 0.0),
            flat("Far", 80, 120_000.0, Intensity::Low, 0.0),
        ];
        let u = nearby_unlocks(&methods, 61, 5);
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].method.name, "Soon");
        assert_eq!(u[0].levels_away, 2);
    }
}
