use serde::{Deserialize, Serialize};

pub(crate) mod embedded {
    include!(concat!(env!("OUT_DIR"), "/curated.rs"));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Intensity {
    Low,
    Moderate,
    High,
}

/// Where a method's data came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Hand-written in `data/money`, requirements checked by a person.
    #[default]
    Curated,
    /// Imported from the wiki on this computer; requirements parsed automatically.
    Wiki,
}

/// One requirement. In TOML each is a small inline table, for example
/// `{ skill = "Herblore", level = 25 }` or `{ quest = "Regicide", started = true }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Requirement {
    AnyOf {
        any_of: Vec<Requirement>,
    },
    Skill {
        skill: String,
        level: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    Quest {
        quest: String,
        /// Having started the quest is enough.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        started: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    Diary {
        diary: String,
        tier: String,
    },
    Combat {
        combat: u32,
    },
    /// Something the app can't check, shown so the player checks it
    /// themselves. Always "unknown", so it never counts as met.
    Note {
        note: String,
    },
}

impl Requirement {
    /// Short label, e.g. "85 Fishing", "Lunar Diplomacy", "combat 80 or 60 Ranged".
    pub fn label(&self) -> String {
        match self {
            Requirement::Skill { skill, level, .. } => format!("{level} {skill}"),
            Requirement::Quest { quest, started, .. } => {
                if *started {
                    format!("{quest} (started)")
                } else {
                    quest.clone()
                }
            }
            Requirement::Diary { diary, tier } => format!("{diary} {tier} diary"),
            Requirement::Combat { combat } => format!("combat level {combat}"),
            Requirement::Note { note } => note.clone(),
            Requirement::AnyOf { any_of } => any_of
                .iter()
                .map(Requirement::label)
                .collect::<Vec<_>>()
                .join(" or "),
        }
    }
}

/// An item going in or out, per action and/or per hour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct Flow {
    pub item: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_action: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_hour: Option<f64>,
    /// A fixed value in gp per item, used instead of a GE price (coins,
    /// untradeables, rune costs folded into one number).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
}

impl Flow {
    pub fn quantity_per_hour(&self, actions_per_hour: f64) -> f64 {
        self.per_hour.unwrap_or(0.0) + self.per_action.unwrap_or(0.0) * actions_per_hour
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct Method {
    /// The file name for curated methods, a slug of the page for imports.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub wiki: String,
    pub category: String,
    pub members: bool,
    pub intensity: Intensity,
    pub actions_per_hour: f64,
    /// What one action is ("kills", "hides"), for display.
    pub action: String,
    /// One or two plain sentences on what you actually do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub how: Option<String>,
    #[serde(default)]
    pub requires: Vec<Requirement>,
    #[serde(default)]
    pub recommended: Vec<Requirement>,
    #[serde(default, rename = "input")]
    pub inputs: Vec<Flow>,
    #[serde(default, rename = "output")]
    pub outputs: Vec<Flow>,
    #[serde(default)]
    pub source: Source,
}

impl Method {
    pub fn parse(id: &str, toml_text: &str) -> Result<Method, String> {
        let mut method: Method =
            toml::from_str(toml_text).map_err(|e| format!("{id}.toml: {e}"))?;
        method.id = id.to_string();
        method.source = Source::Curated;
        method.validate().map_err(|e| format!("{id}.toml: {e}"))?;
        Ok(method)
    }

    fn validate(&self) -> Result<(), String> {
        if !self.wiki.starts_with("https://oldschool.runescape.wiki/w/") {
            return Err("wiki must link to an oldschool.runescape.wiki page".into());
        }
        if self.actions_per_hour <= 0.0 {
            return Err("actions_per_hour must be more than 0".into());
        }
        if self.outputs.is_empty() {
            return Err("a method needs at least one [[output]]".into());
        }
        for flow in self.inputs.iter().chain(&self.outputs) {
            if flow.per_action.is_none() && flow.per_hour.is_none() {
                return Err(format!("{} needs per_action or per_hour", flow.item));
            }
        }
        Ok(())
    }

    /// Key used to match a curated method with the wiki guide it came from.
    pub fn wiki_key(&self) -> String {
        self.wiki
            .rsplit("/w/")
            .next()
            .unwrap_or(&self.wiki)
            .replace(' ', "_")
            .to_lowercase()
    }
}

/// Every hand-written method in `data/money`, compiled into the binary.
pub fn curated() -> Result<Vec<Method>, String> {
    embedded::CURATED
        .iter()
        .map(|(id, text)| Method::parse(id, text))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_curated_file_parses() {
        let all = curated().unwrap();
        assert!(all.len() >= 30, "only {} curated methods", all.len());
        let mut ids: Vec<_> = all.iter().map(|m| &m.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), all.len(), "duplicate ids");
    }

    #[test]
    fn requirements_parse_in_every_shape() {
        let text = r#"
            name = "Test"
            wiki = "https://oldschool.runescape.wiki/w/Test"
            category = "Skilling"
            members = true
            intensity = "low"
            actions_per_hour = 10
            action = "things"
            requires = [
              { skill = "Herblore", level = 25 },
              { quest = "Regicide", started = true },
              { diary = "Varrock", tier = "Elite" },
              { combat = 40 },
              { any_of = [{ combat = 80 }, { skill = "Ranged", level = 60 }] },
            ]
            [[output]]
            item = "Coins"
            per_action = 1
            value = 1
        "#;
        let m = Method::parse("test", text).unwrap();
        let labels: Vec<_> = m.requires.iter().map(Requirement::label).collect();
        assert_eq!(
            labels,
            [
                "25 Herblore",
                "Regicide (started)",
                "Varrock Elite diary",
                "combat level 40",
                "combat level 80 or 60 Ranged"
            ]
        );
    }

    #[test]
    fn typos_are_rejected() {
        let bad = r#"
            name = "Test"
            wiki = "https://oldschool.runescape.wiki/w/Test"
            category = "Skilling"
            members = true
            intensity = "low"
            actions_per_hour = 10
            action = "things"
            requires = [{ skil = "Herblore", level = 25 }]
            [[output]]
            item = "Coins"
            per_action = 1
        "#;
        assert!(Method::parse("bad", bad).is_err());
    }
}
