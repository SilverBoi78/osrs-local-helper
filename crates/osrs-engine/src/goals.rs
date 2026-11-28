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
    /// `done` is the player's own tick, used when WikiSync can't tell.
    Quest {
        quest: String,
        #[serde(default, skip_serializing_if = "is_false")]
        done: bool,
    },
    /// Anything else, ticked off by hand.
    Custom {
        text: String,
        #[serde(default, skip_serializing_if = "is_false")]
        done: bool,
    },
}

fn is_false(b: &bool) -> bool {
    !*b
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
            Goal::Quest { quest, .. } if quest.eq_ignore_ascii_case("Recipe for Disaster") => {
                "Barrows gloves (Recipe for Disaster)".into()
            }
            Goal::Quest { quest, .. } => format!("Finish {quest}"),
            Goal::Custom { text, .. } => text.clone(),
        }
    }

    /// Tick a goal off by hand (or untick it). Only quests and custom goals
    /// take a tick; returns false for the rest, whose progress is measured.
    pub fn set_done(&mut self, value: bool) -> bool {
        match self {
            Goal::Quest { done, .. } | Goal::Custom { done, .. } => {
                *done = value;
                true
            }
            _ => false,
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
    /// The one thing to do next, in a sentence; `None` when done.
    pub next: Option<String>,
    /// A skill and level worth planning toward for this goal.
    pub train: Option<TrainTarget>,
    /// The curated boss behind a boss goal.
    pub boss: Option<BossLink>,
    /// The wiki page to read for it.
    pub wiki: Option<String>,
    /// The app can't check it, so the player ticks it off.
    pub manual: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainTarget {
    pub skill: String,
    pub level: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BossLink {
    pub id: String,
    pub name: String,
    /// The monster to look up DPS against, when there is one.
    pub monster: Option<String>,
    pub verdict: Verdict,
}

const WIKI: &str = "https://oldschool.runescape.wiki/w/";

fn wiki_page(title: &str) -> String {
    format!("{WIKI}{}", title.trim().replace(' ', "_"))
}

/// Progress toward one goal, and the next step toward it.
pub fn progress(
    goal: &Goal,
    player: &Player,
    account: &Account,
    all_bosses: &[Boss],
) -> GoalProgress {
    let mut out = GoalProgress {
        label: goal.label(),
        goal: goal.clone(),
        done: None,
        fraction: None,
        detail: String::new(),
        next: None,
        train: None,
        boss: None,
        wiki: None,
        manual: false,
    };
    match goal {
        Goal::Level { skill, level } => {
            let target = xp_for_level(*level);
            match player.skill(skill).and_then(|s| s.xp) {
                Some(xp) => {
                    let have = account.level(skill).unwrap_or(1);
                    let left = target.saturating_sub(xp);
                    out.done = Some(xp >= target);
                    out.fraction = Some((xp as f64 / target as f64).min(1.0));
                    out.detail = if left == 0 {
                        format!("Level {have}")
                    } else {
                        format!("Level {have} · {} XP to go", thousands(left))
                    };
                }
                None => match account.level(skill) {
                    Some(l) => {
                        out.done = Some(l >= *level);
                        out.fraction = Some((xp_for_level(l) as f64 / target as f64).min(1.0));
                        out.detail = format!("Level {l}");
                    }
                    None => out.detail = format!("Your {skill} level isn't known"),
                },
            }
            if out.done != Some(true) {
                out.train = Some(TrainTarget {
                    skill: skill.clone(),
                    level: *level,
                });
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
            out.done = Some(at == skills.len());
            out.fraction = Some(at as f64 / skills.len().max(1) as f64);
            out.detail = format!("{at} of {} skills there", skills.len());
            if let Some((l, name)) = lowest
                && l < *level
            {
                out.detail.push_str(&format!(" · lowest: {name} {l}"));
                out.next = Some(format!("Start with {name}: {l} → {level}."));
                out.train = Some(TrainTarget {
                    skill: name,
                    level: *level,
                });
            }
        }
        Goal::Boss { boss } => {
            let known = bosses::find(all_bosses, boss);
            let activity = known.map(|b| b.kill_count.as_str()).unwrap_or(boss);
            let kills = player
                .activities
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(activity))
                .and_then(|a| a.score);
            out.wiki = Some(match known {
                Some(b) => b.wiki.clone(),
                // The fire cape comes from the Fight Caves, which have their own guide.
                None if boss.eq_ignore_ascii_case("TzTok-Jad") => {
                    format!("{WIKI}TzHaar_Fight_Cave/Strategies")
                }
                None => wiki_page(boss),
            });
            let readiness = known.map(|b| bosses::readiness(b, account, kills, None));
            out.boss = known.zip(readiness.as_ref()).map(|(b, r)| BossLink {
                id: b.id.clone(),
                name: b.name.clone(),
                monster: b.monster.clone(),
                verdict: r.verdict,
            });
            match (kills, readiness) {
                (Some(k), _) if k > 0 => {
                    out.done = Some(true);
                    out.fraction = Some(1.0);
                    out.detail = format!("{k} kills");
                }
                (_, Some(r)) => {
                    out.done = Some(false);
                    out.detail = "No kills on the hiscores yet".into();
                    let known_gap = r.level_gaps.iter().find(|g| g.have.is_some());
                    out.train = known_gap.map(|g| TrainTarget {
                        skill: g.skill.clone(),
                        level: g.recommended,
                    });
                    let more = |n: usize| match n {
                        0 => String::new(),
                        n => format!(" (and {n} more)"),
                    };
                    out.next = Some(if let Some(m) = r.missing.first() {
                        format!("Still needed: {m}{}.", more(r.missing.len() - 1))
                    } else if let Some(g) = known_gap {
                        format!(
                            "Train {} to {} (you're {}){}.",
                            g.skill,
                            g.recommended,
                            g.have.unwrap_or(1),
                            more(r.level_gaps.len() - 1)
                        )
                    } else if let Some(g) = r.level_gaps.first() {
                        format!(
                            "The guide recommends {} {}; the app doesn't know yours.",
                            g.recommended, g.skill
                        )
                    } else if let Some(u) = r.unconfirmed.first() {
                        format!("Can't confirm: {u}.")
                    } else {
                        "You meet the guide's requirements and levels. Read it and give it a go."
                            .into()
                    });
                }
                (_, None) => {
                    out.done = Some(false);
                    out.detail = "No kills on the hiscores yet".into();
                    out.next = Some("Read the guide before you go.".into());
                }
            }
        }
        Goal::Quest { quest, done } => {
            out.wiki = Some(wiki_page(quest));
            let check = check_all(
                &[Requirement::Quest {
                    quest: quest.clone(),
                    started: false,
                    why: None,
                }],
                account,
            );
            match check.first().map(|c| &c.check) {
                Some(Check::Met) => {
                    out.done = Some(true);
                    out.fraction = Some(1.0);
                    out.detail = "Done".into();
                }
                Some(Check::Unmet { .. }) => {
                    out.done = Some(false);
                    out.detail = "Not finished yet".into();
                    out.next = Some("The quest guide lists what you need first.".into());
                }
                _ => {
                    // WikiSync can't tell, so it's the player's tick.
                    out.manual = true;
                    out.done = Some(*done);
                    if !done {
                        out.detail =
                            "Turn on WikiSync in RuneLite and the app checks it for you".into();
                    }
                }
            }
        }
        Goal::Custom { done, .. } => {
            out.manual = true;
            out.done = Some(*done);
        }
    }
    out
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
                done: false,
            },
            &p,
            &a,
            &[],
        );
        // Without WikiSync the player ticks it off.
        assert!(pr.manual);
        assert_eq!(pr.done, Some(false));
        assert_eq!(pr.label, "Barrows gloves (Recipe for Disaster)");
        assert_eq!(
            pr.wiki.as_deref(),
            Some("https://oldschool.runescape.wiki/w/Recipe_for_Disaster")
        );
    }

    #[test]
    fn ticks_only_take_on_quests_and_custom_goals() {
        let mut g = Goal::Custom {
            text: "Dragon pickaxe".into(),
            done: false,
        };
        assert!(g.set_done(true));
        let json = serde_json::to_string(&g).unwrap();
        assert_eq!(
            json,
            r#"{"kind":"custom","text":"Dragon pickaxe","done":true}"#
        );
        // Goals saved before ticks existed still load.
        let old: Goal = serde_json::from_str(r#"{"kind":"custom","text":"x"}"#).unwrap();
        assert_eq!(
            old,
            Goal::Custom {
                text: "x".into(),
                done: false
            }
        );
        assert!(!Goal::Base { level: 70 }.set_done(true));
    }

    #[test]
    fn base_goal_plans_the_lowest_skill() {
        let p = player(&[("Attack", xp_for_level(75)), ("Agility", xp_for_level(52))]);
        let a = Account::new(&p, None, true);
        let pr = progress(&Goal::Base { level: 70 }, &p, &a, &[]);
        assert_eq!(
            pr.train,
            Some(TrainTarget {
                skill: "Agility".into(),
                level: 70
            })
        );
    }

    #[test]
    fn boss_goal_names_the_next_step() {
        let all = bosses::bosses().unwrap();
        let p = player(&[("Attack", xp_for_level(40)), ("Ranged", xp_for_level(40))]);
        let a = Account::new(&p, None, true);
        let pr = progress(
            &Goal::Boss {
                boss: "Vorkath".into(),
            },
            &p,
            &a,
            &all,
        );
        let boss = pr.boss.expect("Vorkath is curated");
        assert_eq!(boss.verdict, Verdict::NotYet);
        assert!(pr.next.is_some());
        assert!(pr.wiki.is_some());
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
