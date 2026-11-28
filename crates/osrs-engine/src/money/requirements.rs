//! Checking an account against requirements. Every check is Met, Unmet (with
//! the gap) or Unknown (with the reason). Unknown is never treated as met.

use std::collections::HashMap;

use osrs_data::{Player, QuestState, SyncData};
use serde::Serialize;

use super::model::Requirement;
use crate::combat::{CombatLevel, combat_from_levels};

/// What we know about an account.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Account {
    pub name: String,
    /// Known skill levels, keyed by lowercase skill name.
    pub levels: HashMap<String, u32>,
    pub combat: CombatLevel,
    /// Quest progress, when the player shares it through WikiSync.
    pub quests: Option<HashMap<String, QuestState>>,
    /// Completed diaries as (region, tier) in lowercase, from WikiSync.
    pub diaries: Option<Vec<(String, String)>>,
    pub members: bool,
}

const COMBAT_SKILLS: [&str; 7] = [
    "attack",
    "strength",
    "defence",
    "hitpoints",
    "prayer",
    "ranged",
    "magic",
];

impl Account {
    /// Build from hiscores, plus WikiSync if the player shares it. The live
    /// hiscores win for every skill they rank; WikiSync only fills in skills
    /// too low to be ranked (its data can be out of date, or from another
    /// account that once held the name).
    pub fn new(player: &Player, sync: Option<&SyncData>, members: bool) -> Self {
        let mut levels: HashMap<String, u32> = player
            .skills
            .iter()
            .filter(|s| s.name != "Overall")
            .filter_map(|s| Some((s.name.to_lowercase(), s.level?)))
            .collect();
        if let Some(sync) = sync {
            for (skill, level) in &sync.levels {
                levels.entry(skill.to_lowercase()).or_insert(*level);
            }
        }

        let combat = if COMBAT_SKILLS.iter().all(|s| levels.contains_key(*s)) {
            let l = |s: &str| levels[s];
            CombatLevel {
                value: combat_from_levels(
                    l("attack"),
                    l("strength"),
                    l("defence"),
                    l("hitpoints"),
                    l("prayer"),
                    l("ranged"),
                    l("magic"),
                ),
                exact: true,
            }
        } else {
            crate::combat_level(player)
        };

        Account {
            name: player.name.clone(),
            levels,
            combat,
            quests: sync.map(|s| {
                s.quests
                    .iter()
                    .map(|(q, state)| (quest_key(q), *state))
                    .collect()
            }),
            diaries: sync.map(|s| {
                s.diaries
                    .iter()
                    .flat_map(|(region, tiers)| {
                        tiers
                            .iter()
                            .filter(|(_, done)| **done)
                            .map(move |(tier, _)| (region.to_lowercase(), tier.to_lowercase()))
                    })
                    .collect()
            }),
            members,
        }
    }

    /// Fill in levels the hiscores and WikiSync don't have, from what the
    /// player entered. Known levels are never overwritten.
    pub fn with_entered(mut self, entered: &std::collections::BTreeMap<String, u32>) -> Self {
        for (skill, level) in entered {
            self.levels.entry(skill.to_lowercase()).or_insert(*level);
        }
        self
    }

    pub fn level(&self, skill: &str) -> Option<u32> {
        self.levels.get(&skill.to_lowercase()).copied()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum Check {
    Met,
    Unmet {
        /// e.g. "4 more Fishing levels", "Lunar Diplomacy".
        missing: String,
        /// Skill levels still needed, when that's what is missing.
        #[serde(skip_serializing_if = "Option::is_none")]
        levels_short: Option<u32>,
        /// The gap is one quest.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        quest: bool,
    },
    Unknown {
        reason: String,
    },
}

impl Check {
    pub fn is_met(&self) -> bool {
        matches!(self, Check::Met)
    }
}

/// A requirement with its result, ready to show.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Checked {
    pub label: String,
    #[serde(flatten)]
    pub check: Check,
}

/// Quest names compared loosely: "Heroes quest" matches "Heroes' Quest".
fn quest_key(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_lowercase()
}

/// The lowest a skill can be: 10 Hitpoints, 1 for everything else.
fn minimum_level(skill: &str) -> u32 {
    if skill.eq_ignore_ascii_case("hitpoints") {
        10
    } else {
        1
    }
}

pub fn check(req: &Requirement, account: &Account) -> Check {
    match req {
        Requirement::Skill { skill, level, .. } => match account.level(skill) {
            Some(have) if have >= *level => Check::Met,
            Some(have) => {
                let short = level - have;
                Check::Unmet {
                    missing: format!(
                        "{short} more {skill} level{}",
                        if short == 1 { "" } else { "s" }
                    ),
                    levels_short: Some(short),
                    quest: false,
                }
            }
            None if *level <= minimum_level(skill) => Check::Met,
            None => Check::Unknown {
                reason: format!("the hiscores don't show your {skill} level yet"),
            },
        },
        Requirement::Quest { quest, started, .. } => match &account.quests {
            None => Check::Unknown {
                reason: "turn on WikiSync to check quests".into(),
            },
            Some(quests) => {
                // Guides sometimes link places or items in the quest field, or
                // spell a quest differently. A name WikiSync doesn't know is
                // unknown, not unmet.
                let Some(state) = quests.get(&quest_key(quest)).copied() else {
                    return Check::Unknown {
                        reason: format!("couldn't match \"{quest}\" to a quest"),
                    };
                };
                match state {
                    QuestState::Done => Check::Met,
                    QuestState::Started if *started => Check::Met,
                    _ => Check::Unmet {
                        missing: if *started {
                            format!("start {quest}")
                        } else {
                            format!("finish {quest}")
                        },
                        levels_short: None,
                        quest: true,
                    },
                }
            }
        },
        Requirement::Diary { diary, tier } => match &account.diaries {
            None => Check::Unknown {
                reason: "turn on WikiSync to check diaries".into(),
            },
            Some(done) => {
                let key = (diary.to_lowercase(), tier.to_lowercase());
                if done.contains(&key) {
                    Check::Met
                } else {
                    Check::Unmet {
                        missing: format!("{diary} {tier} diary"),
                        levels_short: None,
                        quest: false,
                    }
                }
            }
        },
        Requirement::Combat { combat } => {
            let have = account.combat;
            if have.value >= *combat {
                Check::Met
            } else if have.exact {
                Check::Unmet {
                    missing: format!("combat level {combat} (you're {})", have.value),
                    levels_short: None,
                    quest: false,
                }
            } else {
                Check::Unknown {
                    reason: "some combat skills aren't on the hiscores yet".into(),
                }
            }
        }
        Requirement::Note { note } => Check::Unknown {
            reason: note.clone(),
        },
        Requirement::AnyOf { any_of } => {
            let checks: Vec<Check> = any_of.iter().map(|r| check(r, account)).collect();
            if checks.iter().any(Check::is_met) {
                return Check::Met;
            }
            if let Some(unknown) = checks.iter().find(|c| matches!(c, Check::Unknown { .. })) {
                return unknown.clone();
            }
            // All unmet: report the closest option.
            checks
                .into_iter()
                .min_by_key(|c| match c {
                    Check::Unmet {
                        levels_short: Some(n),
                        ..
                    } => *n,
                    _ => u32::MAX,
                })
                .unwrap_or(Check::Unknown {
                    reason: "no options listed".into(),
                })
        }
    }
}

pub fn check_all(reqs: &[Requirement], account: &Account) -> Vec<Checked> {
    reqs.iter()
        .map(|r| {
            let check = check(r, account);
            // For a met "any of", name the option the player actually has.
            let label = match r {
                Requirement::AnyOf { any_of } if check.is_met() => any_of
                    .iter()
                    .find(|alt| self::check(alt, account).is_met())
                    .map(Requirement::label)
                    .unwrap_or_else(|| r.label()),
                _ => r.label(),
            };
            Checked { label, check }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_data::SkillEntry;

    fn player(levels: &[(&str, Option<u32>)]) -> Player {
        Player {
            name: "Test".into(),
            skills: levels
                .iter()
                .map(|(n, l)| SkillEntry {
                    name: (*n).into(),
                    rank: l.map(|_| 1),
                    level: *l,
                    xp: l.map(|_| 1),
                })
                .collect(),
            activities: vec![],
        }
    }

    #[test]
    fn hiscores_win_and_wikisync_fills_gaps() {
        let p = player(&[("Thieving", Some(53)), ("Mining", None)]);
        let sync = SyncData {
            username: "Test".into(),
            synced_at: String::new(),
            quests: HashMap::new(),
            diaries: HashMap::new(),
            levels: [("Thieving".to_string(), 99), ("Mining".to_string(), 40)].into(),
        };
        let a = Account::new(&p, Some(&sync), true);
        assert_eq!(a.level("thieving"), Some(53));
        assert_eq!(a.level("Mining"), Some(40));
    }

    #[test]
    fn unknown_is_never_met() {
        let a = Account::new(&player(&[("Fishing", None)]), None, true);
        let req = Requirement::Skill {
            skill: "Fishing".into(),
            level: 50,
            why: None,
        };
        assert!(matches!(check(&req, &a), Check::Unknown { .. }));
        let quest = Requirement::Quest {
            quest: "Regicide".into(),
            started: false,
            why: None,
        };
        assert!(matches!(check(&quest, &a), Check::Unknown { .. }));
        // Level 1 is the floor, so it's always met even when unranked.
        let floor = Requirement::Skill {
            skill: "Fishing".into(),
            level: 1,
            why: None,
        };
        assert!(check(&floor, &a).is_met());
    }
}
