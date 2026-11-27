//! Skill groupings, used to colour and order skills in the UI.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillCategory {
    Combat,
    Gathering,
    Artisan,
    Support,
}

pub fn skill_category(name: &str) -> Option<SkillCategory> {
    use SkillCategory::*;
    Some(match name.to_ascii_lowercase().as_str() {
        "attack" | "strength" | "defence" | "hitpoints" | "ranged" | "prayer" | "magic" => Combat,
        "mining" | "fishing" | "woodcutting" | "hunter" | "farming" => Gathering,
        "cooking" | "fletching" | "firemaking" | "crafting" | "smithing" | "herblore"
        | "runecraft" | "construction" => Artisan,
        "agility" | "thieving" | "slayer" | "sailing" => Support,
        _ => return None,
    })
}
