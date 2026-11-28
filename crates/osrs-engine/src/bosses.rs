//! "Am I ready for Vorkath?": a boss's requirements and recommended levels
//! (from its wiki strategy guide, in `data/bosses`) against the account.
//!
//! Verdict:
//! - **Not yet**: a hard requirement is unmet, or the recommended levels are
//!   more than 10 levels short in total.
//! - **Almost**: within 10 levels, or something can't be confirmed (a quest
//!   without WikiSync, a level the hiscores don't know).
//! - **Ready**: every requirement met and every recommended level reached.

use serde::{Deserialize, Serialize};

use crate::dps::CombatClass;
use crate::money::model::embedded::BOSSES;
use crate::money::requirements::{Check, check_all};
use crate::money::{Account, Requirement};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recommended {
    pub skill: String,
    pub level: u32,
    /// Only for this style; `None` for every style.
    #[serde(default)]
    pub style: Option<CombatClass>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all(serialize = "camelCase"))]
pub struct Boss {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub wiki: String,
    /// The wiki monster, for a DPS estimate.
    #[serde(default)]
    pub monster: Option<String>,
    /// The hiscores activity name.
    pub kill_count: String,
    pub members: bool,
    #[serde(default)]
    pub styles: Vec<CombatClass>,
    #[serde(default)]
    pub requires: Vec<Requirement>,
    #[serde(default)]
    pub recommended: Vec<Recommended>,
    #[serde(default)]
    pub notes: Vec<String>,
}

pub fn bosses() -> Result<Vec<Boss>, String> {
    BOSSES
        .iter()
        .map(|(id, text)| {
            let mut b: Boss =
                toml::from_str(text).map_err(|e| format!("data/bosses/{id}.toml: {e}"))?;
            b.id = id.to_string();
            Ok(b)
        })
        .collect()
}

/// Bosses whose name matches the query, best first.
pub fn find<'b>(bosses: &'b [Boss], query: &str) -> Option<&'b Boss> {
    let q = query.trim().to_lowercase().replace(['\'', '-'], "");
    let norm = |s: &str| s.to_lowercase().replace(['\'', '-'], "");
    bosses
        .iter()
        .find(|b| norm(&b.name) == q || b.id.replace('-', "") == q.replace(' ', ""))
        .or_else(|| bosses.iter().find(|b| norm(&b.name).starts_with(&q)))
        .or_else(|| bosses.iter().find(|b| norm(&b.name).contains(&q)))
        .or_else(|| {
            // "jad", "fire cape", "kq", "kbd"...
            let alias = match q.as_str() {
                "kq" => "kalphite queen",
                "kbd" => "king black dragon",
                "bandos" | "graardor" => "general graardor",
                "arma" | "armadyl" => "kreearra",
                "sara" | "saradomin" | "zily" => "commander zilyana",
                "zammy" | "zamorak" | "kril" => "kril tsutsaroth",
                "mole" => "giant mole",
                "wt" | "todt" => "wintertodt",
                "vork" => "vorkath",
                _ => return None,
            };
            bosses.iter().find(|b| norm(&b.name) == alias)
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    Ready,
    Almost,
    NotYet,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelGap {
    pub skill: String,
    pub have: Option<u32>,
    pub recommended: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Readiness {
    pub boss: Boss,
    /// The style judged (the most ready of the boss's styles, or the one asked for).
    pub style: Option<CombatClass>,
    pub verdict: Verdict,
    /// Hard requirements not met, e.g. "Dragon Slayer II".
    pub missing: Vec<String>,
    /// Things that can't be confirmed, e.g. "Dragon Slayer II (no WikiSync)".
    pub unconfirmed: Vec<String>,
    /// Advice that can't be checked ("a giant key to enter").
    pub check_yourself: Vec<String>,
    /// Recommended levels not reached (or unknown).
    pub level_gaps: Vec<LevelGap>,
    pub levels_short: u32,
    /// Kill count from the hiscores; `None` when not ranked.
    pub kills: Option<u64>,
}

/// How ready the account is, for one style (or the most ready style).
pub fn readiness(
    boss: &Boss,
    account: &Account,
    kills: Option<u64>,
    style: Option<CombatClass>,
) -> Readiness {
    let mut missing = Vec::new();
    let mut unconfirmed = Vec::new();
    let mut check_yourself = Vec::new();
    for (req, c) in boss.requires.iter().zip(check_all(&boss.requires, account)) {
        match (&c.check, req) {
            (_, Requirement::Note { note }) => check_yourself.push(note.clone()),
            (Check::Met, _) => {}
            // "finish Dragon Slayer II" already names it; "70 Strength" needs the gap.
            (Check::Unmet { missing: m, .. }, _)
                if m.to_lowercase().contains(&c.label.to_lowercase()) =>
            {
                let mut ch = m.chars();
                missing.push(
                    ch.next()
                        .map(|f| f.to_uppercase().chain(ch).collect())
                        .unwrap_or_default(),
                )
            }
            (Check::Unmet { missing: m, .. }, _) => missing.push(format!("{} ({m})", c.label)),
            (Check::Unknown { reason }, _) => unconfirmed.push(format!("{} ({reason})", c.label)),
        }
    }
    if boss.members && !account.members {
        missing.push("Membership".into());
    }

    let gaps_for = |style: Option<CombatClass>| -> (Vec<LevelGap>, u32, bool) {
        let mut gaps = Vec::new();
        let mut short = 0;
        let mut unknown = false;
        for r in boss
            .recommended
            .iter()
            .filter(|r| r.style.is_none() || r.style == style)
        {
            match account.level(&r.skill) {
                Some(have) if have >= r.level => {}
                Some(have) => {
                    short += r.level - have;
                    gaps.push(LevelGap {
                        skill: r.skill.clone(),
                        have: Some(have),
                        recommended: r.level,
                    });
                }
                None => {
                    unknown = true;
                    gaps.push(LevelGap {
                        skill: r.skill.clone(),
                        have: None,
                        recommended: r.level,
                    });
                }
            }
        }
        (gaps, short, unknown)
    };
    let candidates: Vec<Option<CombatClass>> = match style {
        Some(s) => vec![Some(s)],
        None if boss.styles.is_empty() => vec![None],
        None => boss.styles.iter().map(|s| Some(*s)).collect(),
    };
    let (chosen, (level_gaps, levels_short, unknown_level)) = candidates
        .into_iter()
        .map(|s| (s, gaps_for(s)))
        .min_by_key(|(_, (_, short, unknown))| (*short, *unknown))
        .unwrap_or((None, (Vec::new(), 0, false)));

    // A combat boss with no recommended levels in the data can't be judged
    // "Ready" from levels alone.
    let no_level_data = boss.recommended.is_empty() && !boss.styles.is_empty();
    if no_level_data {
        check_yourself
            .push("The guide gives no recommended levels; check it before you go.".into());
    }
    let verdict = if !missing.is_empty() || levels_short > 10 {
        Verdict::NotYet
    } else if levels_short > 0 || unknown_level || !unconfirmed.is_empty() || no_level_data {
        Verdict::Almost
    } else {
        Verdict::Ready
    };
    Readiness {
        boss: boss.clone(),
        style: chosen,
        verdict,
        missing,
        unconfirmed,
        check_yourself,
        level_gaps,
        levels_short,
        kills,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_boss_file_parses() {
        let all = bosses().unwrap();
        assert!(all.len() >= 10);
        for b in &all {
            assert!(
                b.wiki.starts_with("https://oldschool.runescape.wiki/"),
                "{}",
                b.id
            );
            for r in &b.recommended {
                if let Some(s) = r.style {
                    assert!(
                        b.styles.contains(&s),
                        "{}: {:?} isn't one of its styles",
                        b.id,
                        s
                    );
                }
            }
        }
    }

    #[test]
    fn finds_by_name_and_nickname() {
        let all = bosses().unwrap();
        assert_eq!(find(&all, "vorkath").unwrap().name, "Vorkath");
        assert_eq!(find(&all, "kq").unwrap().name, "Kalphite Queen");
        assert_eq!(find(&all, "kree'arra").unwrap().name, "Kree'arra");
        assert_eq!(find(&all, "bandos").unwrap().name, "General Graardor");
        assert!(find(&all, "xyzzy").is_none());
    }
}
