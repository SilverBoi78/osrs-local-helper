//! Turning the wiki's money-making guide data into [`Method`]s.
//!
//! This runs on the player's computer (`osrs data update`); imported methods
//! are never committed. Requirement text on the wiki is free-form, so parsing
//! it is best effort: lines that say "recommended" or "optional" become
//! recommendations, not requirements. Curated methods replace imported ones
//! for the same guide.

use std::collections::HashSet;

use osrs_data::WikiGuide;
use serde_json::Value;

use super::model::{Flow, Intensity, Method, Requirement, Source};

pub fn from_wiki(guide: &WikiGuide) -> Option<Method> {
    let d = &guide.data;
    let category = d["category"].as_str().unwrap_or("Other");
    // Farm runs and dailies don't have a meaningful GP per hour.
    if category.eq_ignore_ascii_case("Recurring") || d.get("recurrence").is_some() {
        return None;
    }
    let prices = &d["prices"];
    let actions_per_hour = number(&prices["default_kph"]).filter(|k| *k > 0.0)?;
    let per_kill = d["isperkill"].as_bool().unwrap_or(false);

    let flows = |key: &str| -> Vec<Flow> {
        d[key]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|f| {
                        let item = f["name"].as_str()?.to_string();
                        let qty = number(&f["qty"])?;
                        let per_hour = f["isph"].as_bool().unwrap_or(false) || !per_kill;
                        let fixed = f["pricetype"].as_str().is_some_and(|t| t != "gemw");
                        Some(Flow {
                            item,
                            per_action: (!per_hour).then_some(qty),
                            per_hour: per_hour.then_some(qty),
                            value: if fixed { number(&f["value"]) } else { None },
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let outputs = flows("outputs");
    if outputs.is_empty() {
        return None;
    }

    let (mut requires, mut recommended) = parse_skills(d["skill"].as_str().unwrap_or(""));
    let (quests, quests_soft) = parse_quests(d["quest"].as_str().unwrap_or(""));
    requires.extend(quests);
    recommended.extend(quests_soft);

    // Boss and slayer guides call most combat stats "recommended", but
    // suggesting a boss to an account far below them is bad advice. For
    // combat methods, treat recommended combat stats as requirements, and if
    // the guide gives no stats at all, ask the player to check it.
    if category.to_lowercase().starts_with("combat") {
        let (combat, rest): (Vec<_>, Vec<_>) = recommended.into_iter().partition(is_combat_stat);
        recommended = rest;
        requires.extend(combat);
        if !requires.iter().any(is_combat_stat) {
            requires.push(Requirement::Note {
                note: "the wiki guide lists no stats; check its recommended setup".into(),
            });
        }
    }

    let page = guide.page.clone();
    Some(Method {
        id: slug(page.rsplit('/').next().unwrap_or(&page)),
        name: capitalise(&plain(d["activity"].as_str().unwrap_or(&page))),
        // The guide's own text stays on the wiki; the link is shown instead.
        how: None,
        wiki: format!(
            "https://oldschool.runescape.wiki/w/{}",
            page.replace(' ', "_")
        ),
        category: category.split('/').next().unwrap_or(category).to_string(),
        members: d["members"].as_bool().unwrap_or(true),
        intensity: match d["intensity"]
            .as_str()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("low") => Intensity::Low,
            Some("high") => Intensity::High,
            _ => Intensity::Moderate,
        },
        actions_per_hour,
        action: prices["kph_text"]
            .as_str()
            .map(|t| t.to_lowercase().trim_end_matches(" per hour").to_string())
            .unwrap_or_else(|| "actions".into()),
        requires,
        recommended,
        inputs: flows("inputs"),
        outputs,
        source: Source::Wiki,
    })
}

const COMBAT_SKILLS: [&str; 7] = [
    "attack",
    "strength",
    "defence",
    "hitpoints",
    "ranged",
    "magic",
    "prayer",
];

fn is_combat_stat(r: &Requirement) -> bool {
    match r {
        Requirement::Combat { .. } => true,
        Requirement::Skill { skill, .. } => COMBAT_SKILLS.contains(&skill.to_lowercase().as_str()),
        _ => false,
    }
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

const SOFT_WORDS: [&str; 4] = ["recommended", "optional", "boost", "helpful"];

fn is_soft(text: &str) -> bool {
    let t = text.to_lowercase();
    SOFT_WORDS.iter().any(|w| t.contains(w))
}

/// Skill lines look like `* <span class="scp" data-skill="Herblore" data-level="25">…</span> (30 recommended)`.
fn parse_skills(text: &str) -> (Vec<Requirement>, Vec<Requirement>) {
    let mut hard = Vec::new();
    let mut soft = Vec::new();
    for line in text.split('\n') {
        // "optional" anywhere covers the whole line; "(91 recommended)" after a
        // level only describes a higher level, so look outside brackets for it.
        let line_is_soft = line.to_lowercase().contains("optional") || is_soft(&strip_parens(line));
        for (skill, level) in scp_spans(line) {
            let Some(level) = level else { continue };
            let req = if skill.eq_ignore_ascii_case("combat level")
                || skill.eq_ignore_ascii_case("combat")
            {
                Requirement::Combat { combat: level }
            } else if skill.eq_ignore_ascii_case("quest points") {
                continue;
            } else {
                Requirement::Skill {
                    skill,
                    level,
                    why: None,
                }
            };
            if line_is_soft {
                soft.push(req)
            } else {
                hard.push(req)
            }
        }
    }
    (hard, soft)
}

fn scp_spans(text: &str) -> Vec<(String, Option<u32>)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find("data-skill=\"") {
        rest = &rest[pos + 12..];
        let Some(end) = rest.find('"') else { break };
        let skill = rest[..end].to_string();
        let after = &rest[end..];
        let tag_end = after.find('>').unwrap_or(after.len());
        let level = after[..tag_end].find("data-level=\"").and_then(|p| {
            let v = &after[p + 12..tag_end];
            let digits: String = v.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        });
        out.push((skill, level));
        rest = &after[tag_end..];
    }
    out
}

fn strip_parens(text: &str) -> String {
    let mut depth = 0;
    text.chars()
        .filter(|c| match c {
            '(' => {
                depth += 1;
                false
            }
            ')' => {
                depth = (depth - 1).max(0);
                false
            }
            _ => depth == 0,
        })
        .collect()
}

/// Quest text is wiki links, one per line or "A and B"; "Started" means
/// partial completion is enough.
fn parse_quests(text: &str) -> (Vec<Requirement>, Vec<Requirement>) {
    let mut hard = Vec::new();
    let mut soft = Vec::new();
    let mut seen = HashSet::new();
    for line in text.split('\n') {
        let soft_line = is_soft(line);
        let started =
            line.to_lowercase().contains("started") || line.to_lowercase().contains("partial");
        for link in links(line) {
            if link.contains(':')
                || link.to_lowercase().starts_with("list of")
                || !seen.insert(link.clone())
            {
                continue;
            }
            let req = Requirement::Quest {
                quest: link,
                started,
                why: None,
            };
            if soft_line {
                soft.push(req)
            } else {
                hard.push(req)
            }
        }
    }
    (hard, soft)
}

fn links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find("]]") else { break };
        let target = rest[..end].split(['|', '#']).next().unwrap_or("").trim();
        if !target.is_empty() {
            out.push(target.to_string());
        }
        rest = &rest[end + 2..];
    }
    out
}

/// Wiki markup to plain text: `[[a|b]]` -> b, `[[a]]` -> a, tags removed.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start]);
        rest = &rest[start + 2..];
        let Some(end) = rest.find("]]") else { break };
        let inner = &rest[..end];
        out.push_str(inner.rsplit('|').next().unwrap_or(inner));
        rest = &rest[end + 2..];
    }
    out.push_str(rest);
    let mut clean = String::new();
    let mut in_tag = false;
    for c in out.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => clean.push(c),
            _ => {}
        }
    }
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// Curated methods plus imported ones for guides that aren't curated.
pub fn merge(curated: Vec<Method>, imported: Vec<Method>) -> Vec<Method> {
    let covered: HashSet<String> = curated.iter().map(Method::wiki_key).collect();
    curated
        .into_iter()
        .chain(
            imported
                .into_iter()
                .filter(|m| !covered.contains(&m.wiki_key())),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guide(json: &str) -> WikiGuide {
        WikiGuide {
            page: "Money making guide/Crafting nature runes through the Abyss".into(),
            data: serde_json::from_str(json).unwrap(),
        }
    }

    #[test]
    fn imports_flows_and_splits_soft_requirements() {
        let g = guide(
            r#"{
            "activity": "Crafting [[nature rune]]s through the [[Abyss]]",
            "category": "Skilling", "members": true, "intensity": "High", "isperkill": true,
            "prices": {"default_kph": 55, "kph_text": "Trips per hour"},
            "skill": "* <span class=\"scp\" data-skill=\"Runecraft\" data-level=\"44\">x</span> (91 recommended)\n* <span class=\"scp\" data-skill=\"Mining\" data-level=\"21\">x</span> (70+ recommended - optional)\n* <span class=\"scp\" data-skill=\"Combat level\" data-level=\"40\">x</span> recommended",
            "quest": "[[Enter the Abyss]]\n[[Lunar Diplomacy]] (optional)",
            "inputs": [{"name": "Pure essence", "qty": 54, "isph": false, "pricetype": "gemw"},
                       {"name": "Stamina potion(4)", "qty": 7.5, "isph": true, "pricetype": "gemw"}],
            "outputs": [{"name": "Nature rune", "qty": "54", "isph": false, "pricetype": "gemw"},
                        {"name": "Coins", "qty": 10, "isph": false, "pricetype": "value", "value": 1}]
        }"#,
        );
        let m = from_wiki(&g).unwrap();
        assert_eq!(m.name, "Crafting nature runes through the Abyss");
        assert_eq!(m.action, "trips");
        assert_eq!(m.source, Source::Wiki);
        let labels: Vec<_> = m.requires.iter().map(Requirement::label).collect();
        assert_eq!(labels, ["44 Runecraft", "Enter the Abyss"]);
        let soft: Vec<_> = m.recommended.iter().map(Requirement::label).collect();
        assert_eq!(soft, ["21 Mining", "combat level 40", "Lunar Diplomacy"]);
        assert_eq!(m.inputs[1].per_hour, Some(7.5));
        assert_eq!(m.outputs[0].per_action, Some(54.0));
        assert_eq!(m.outputs[1].value, Some(1.0));
    }

    #[test]
    fn combat_guides_gate_on_recommended_stats() {
        let mut g = guide(
            r#"{
            "activity": "Killing [[Zulrah]]", "category": "Combat/High", "members": true, "isperkill": true,
            "prices": {"default_kph": 20, "kph_text": "Kills per hour"},
            "skill": "* <span class=\"scp\" data-skill=\"Ranged\" data-level=\"80\">x</span> recommended",
            "quest": "Started [[Regicide]]",
            "outputs": [{"name": "Zulrah's scales", "qty": 200, "pricetype": "gemw"}]
        }"#,
        );
        let m = from_wiki(&g).unwrap();
        let labels: Vec<_> = m.requires.iter().map(Requirement::label).collect();
        assert_eq!(labels, ["Regicide (started)", "80 Ranged"]);

        g.data["skill"] = serde_json::Value::String(String::new());
        let m = from_wiki(&g).unwrap();
        assert!(
            m.requires
                .iter()
                .any(|r| matches!(r, Requirement::Note { .. }))
        );
    }

    #[test]
    fn recurring_guides_are_skipped() {
        let g = guide(
            r#"{"category": "Recurring", "prices": {"default_kph": 1}, "outputs": [{"name":"X","qty":1}]}"#,
        );
        assert!(from_wiki(&g).is_none());
    }

    #[test]
    fn curated_replaces_imported_for_the_same_page() {
        let mut a = super::super::model::curated().unwrap()[0].clone();
        let mut b = a.clone();
        b.source = Source::Wiki;
        b.wiki = b.wiki.replace("_", " ");
        a.name = "curated".into();
        let merged = merge(vec![a], vec![b]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].name, "curated");
    }
}

/// Import a real dump of the wiki's guides and print a summary. Run with
/// `OSRS_WIKI_DUMP=guides.json cargo test -p osrs-engine import_dump -- --ignored --nocapture`.
#[cfg(test)]
#[test]
#[ignore]
fn import_dump() {
    let Ok(path) = std::env::var("OSRS_WIKI_DUMP") else {
        return;
    };
    let rows: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let guides: Vec<WikiGuide> = rows
        .into_iter()
        .map(|v| WikiGuide {
            page: v["page"].as_str().unwrap().to_string(),
            data: v,
        })
        .collect();
    let methods: Vec<Method> = guides.iter().filter_map(from_wiki).collect();
    println!("imported {} of {} guides", methods.len(), guides.len());
    for m in methods
        .iter()
        .filter(|m| m.name.contains("rune") || m.name.contains("Zulrah"))
        .take(8)
    {
        let reqs: Vec<_> = m.requires.iter().map(Requirement::label).collect();
        let soft: Vec<_> = m.recommended.iter().map(Requirement::label).collect();
        println!(
            "- {} | requires {:?} | recommended {:?}",
            m.name, reqs, soft
        );
    }
}
