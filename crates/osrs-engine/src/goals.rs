//! The player's goals and progress toward them, and XP gained over time
//! from saved hiscores snapshots.

use osrs_data::Player;
use serde::{Deserialize, Serialize};

use crate::bosses::{self, Boss, Verdict};
use crate::money::requirements::{Check, check_all};
use crate::money::{Account, Requirement};
use crate::xp::xp_for_level;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Goal {
    /// A level in one skill ("99 Woodcutting").
    Level { skill: String, level: u32 },
    /// Every skill at a level ("base 70s").
    Base { level: u32 },
    /// Kill a boss once (kill count from the hiscores), e.g. TzTok-Jad for a fire cape.
    Boss { boss: String },
    /// Finish a quest (needs WikiSync to check), e.g. Recipe for Disaster for Barrows gloves.
    Quest { quest: String },
    /// Anything else, tracked by hand.
    Custom { text: String },
}

impl Goal {
    pub fn label(&self) -> String {
        match self {
            Goal::Level { skill, level } => format!("{level} {skill}"),
            Goal::Base { level } => format!("Base {level}s"),
            Goal::Boss { boss } if boss.eq_ignore_ascii_case("TzTok-Jad") => {
                "Fire cape (TzTok-Jad)".into()
            }
            Goal::Boss { boss } => format!("Kill {boss}"),
            Goal::Quest { quest } if quest.eq_ignore_ascii_case("Recipe for Disaster") => {
                "Barrows gloves (Recipe for Disaster)".into()
            }
            Goal::Quest { quest } => format!("Finish {quest}"),
            Goal::Custom { text } => text.clone(),
        }
    }

    /// Skills this goal asks to train, for steering money and XP suggestions.
    pub fn skills(&self, account: &Account) -> Vec<String> {
        match self {
            Goal::Level { skill, level } if account.level(skill).is_none_or(|l| l < *level) => {
                vec![skill.clone()]
            }
            Goal::Base { level } => account
                .levels
                .iter()
                .filter(|(_, l)| **l < *level)
                .map(|(s, _)| capitalise(s))
                .collect(),
            _ => Vec::new(),
        }
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalProgress {
    pub goal: Goal,
    pub label: String,
    /// `None` when it can't be checked (a quest without WikiSync, a custom goal).
    pub done: Option<bool>,
    /// 0..1, when there's a measure.
    pub fraction: Option<f64>,
    pub detail: String,
}

/// Progress toward one goal.
pub fn progress(
    goal: &Goal,
    player: &Player,
    account: &Account,
    all_bosses: &[Boss],
) -> GoalProgress {
    let (done, fraction, detail) = match goal {
        Goal::Level { skill, level } => {
            let target = xp_for_level(*level);
            match player.skill(skill).and_then(|s| s.xp) {
                Some(xp) => {
                    let have = account.level(skill).unwrap_or(1);
                    let left = target.saturating_sub(xp);
                    (
                        Some(xp >= target),
                        Some((xp as f64 / target as f64).min(1.0)),
                        if left == 0 {
                            format!("Level {have}")
                        } else {
                            format!("Level {have} · {} XP to go", thousands(left))
                        },
                    )
                }
                None => match account.level(skill) {
                    Some(l) => (
                        Some(l >= *level),
                        Some((xp_for_level(l) as f64 / target as f64).min(1.0)),
                        format!("Level {l}"),
                    ),
                    None => (None, None, format!("Your {skill} level isn't known")),
                },
            }
        }
        Goal::Base { level } => {
            let skills: Vec<&osrs_data::SkillEntry> = player
                .skills
                .iter()
                .filter(|s| s.name != "Overall")
                .collect();
            let at = skills
                .iter()
                .filter(|s| account.level(&s.name).is_some_and(|l| l >= *level))
                .count();
            let lowest = skills
                .iter()
                .filter_map(|s| account.level(&s.name).map(|l| (l, s.name.clone())))
                .min();
            (
                Some(at == skills.len()),
                Some(at as f64 / skills.len().max(1) as f64),
                match lowest {
                    Some((l, name)) if l < *level => {
                        format!("{at} of {} skills there · lowest: {name} {l}", skills.len())
                    }
                    _ => format!("{at} of {} skills there", skills.len()),
                },
            )
        }
        Goal::Boss { boss } => {
            let known = bosses::find(all_bosses, boss);
            let activity = known.map(|b| b.kill_count.as_str()).unwrap_or(boss);
            let kills = player
                .activities
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(activity))
                .and_then(|a| a.score);
            match (kills, known) {
                (Some(k), _) if k > 0 => (Some(true), Some(1.0), format!("{k} kills")),
                (_, Some(b)) => {
                    let r = bosses::readiness(b, account, kills, None);
                    let verdict = match r.verdict {
                        Verdict::Ready => "ready to try",
                        Verdict::Almost => "almost ready",
                        Verdict::NotYet => "not ready yet",
                    };
                    (
                        Some(false),
                        None,
                        format!("No kills on the hiscores yet · {verdict}"),
                    )
                }
                (_, None) => (Some(false), None, "No kills on the hiscores yet".into()),
            }
        }
        Goal::Quest { quest } => {
            let check = check_all(
                &[Requirement::Quest {
                    quest: quest.clone(),
                    started: false,
                    why: None,
                }],
                account,
            );
            match check.first().map(|c| &c.check) {
                Some(Check::Met) => (Some(true), Some(1.0), "Done".into()),
                Some(Check::Unmet { .. }) => (Some(false), None, "Not finished yet".into()),
                _ => (
                    None,
                    None,
                    "Turn on WikiSync so the app can see your quests".into(),
                ),
            }
        }
        Goal::Custom { .. } => (None, None, String::new()),
    };
    GoalProgress {
        label: goal.label(),
        goal: goal.clone(),
        done,
        fraction,
        detail,
    }
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// XP gained between two snapshots, per skill, biggest first, plus the total.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gains {
    pub total: u64,
    pub skills: Vec<(String, u64)>,
    /// Levels gained per skill.
    pub levels: Vec<(String, u32)>,
}

pub fn gains(old: &Player, new: &Player) -> Gains {
    let mut skills = Vec::new();
    let mut levels = Vec::new();
    for s in new.skills.iter().filter(|s| s.name != "Overall") {
        let Some(o) = old.skill(&s.name) else {
            continue;
        };
        if let (Some(now), Some(then)) = (s.xp, o.xp)
            && now > then
        {
            skills.push((s.name.clone(), now - then));
        }
        if let (Some(now), Some(then)) = (s.level, o.level)
            && now > then
        {
            levels.push((s.name.clone(), now - then));
        }
    }
    skills.sort_by_key(|(_, x)| std::cmp::Reverse(*x));
    Gains {
        total: skills.iter().map(|(_, x)| x).sum(),
        skills,
        levels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_data::SkillEntry;

    fn player(xp: &[(&str, u64)]) -> Player {
        Player {
            name: "T".into(),
            skills: xp
                .iter()
                .map(|(n, x)| SkillEntry {
                    name: n.to_string(),
                    rank: None,
                    level: Some(crate::xp::level_for_xp(*x)),
                    xp: Some(*x),
                })
                .collect(),
            activities: Vec::new(),
        }
    }

    #[test]
    fn level_goal_progress() {
        let p = player(&[("Fishing", xp_for_level(70))]);
        let a = Account::new(&p, None, true);
        let g = Goal::Level {
            skill: "Fishing".into(),
            level: 80,
        };
        let pr = progress(&g, &p, &a, &[]);
        assert_eq!(pr.done, Some(false));
        assert!(pr.detail.contains("XP to go"));
        assert_eq!(g.skills(&a), vec!["Fishing"]);
    }

    #[test]
    fn base_goal_names_the_lowest_skill() {
        let p = player(&[("Attack", xp_for_level(75)), ("Agility", xp_for_level(52))]);
        let a = Account::new(&p, None, true);
        let pr = progress(&Goal::Base { level: 70 }, &p, &a, &[]);
        assert_eq!(pr.fraction, Some(0.5));
        assert!(pr.detail.contains("Agility 52"), "{}", pr.detail);
    }

    #[test]
    fn quest_goals_need_wikisync() {
        let p = player(&[("Attack", 0)]);
        let a = Account::new(&p, None, true);
        let pr = progress(
            &Goal::Quest {
                quest: "Recipe for Disaster".into(),
            },
            &p,
            &a,
            &[],
        );
        assert_eq!(pr.done, None);
        assert_eq!(pr.label, "Barrows gloves (Recipe for Disaster)");
    }

    #[test]
    fn gains_between_snapshots() {
        let old = player(&[("Fishing", 1_000_000), ("Mining", 500_000)]);
        let new = player(&[("Fishing", 1_300_000), ("Mining", 500_000)]);
        let g = gains(&old, &new);
        assert_eq!(g.total, 300_000);
        assert_eq!(g.skills, vec![("Fishing".to_string(), 300_000)]);
    }
}
