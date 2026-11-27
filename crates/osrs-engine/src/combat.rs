//! Combat level.

use osrs_data::Player;
use serde::Serialize;

/// A combat level, and whether every skill behind it was known.
///
/// Skills missing from the hiscores count at their lowest possible level
/// (10 Hitpoints, 1 for the rest), so when `exact` is false the real combat
/// level is at least `value`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CombatLevel {
    pub value: u32,
    pub exact: bool,
}

/// Combat level from the seven combat skills.
pub fn combat_from_levels(
    attack: u32,
    strength: u32,
    defence: u32,
    hitpoints: u32,
    prayer: u32,
    ranged: u32,
    magic: u32,
) -> u32 {
    let f = f64::from;
    let base = 0.25 * (f(defence) + f(hitpoints) + f(prayer / 2));
    let melee = 0.325 * f(attack + strength);
    let range = 0.325 * f(ranged * 3 / 2);
    let mage = 0.325 * f(magic * 3 / 2);
    (base + melee.max(range).max(mage)).floor() as u32
}

pub fn combat_level(player: &Player) -> CombatLevel {
    let mut exact = true;
    let mut level = |name: &str, min: u32| match player.skill(name).and_then(|s| s.level) {
        Some(l) => l,
        None => {
            exact = false;
            min
        }
    };
    let value = combat_from_levels(
        level("Attack", 1),
        level("Strength", 1),
        level("Defence", 1),
        level("Hitpoints", 10),
        level("Prayer", 1),
        level("Ranged", 1),
        level("Magic", 1),
    );
    CombatLevel { value, exact }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_combat_levels() {
        assert_eq!(combat_from_levels(1, 1, 1, 10, 1, 1, 1), 3);
        assert_eq!(combat_from_levels(99, 99, 99, 99, 99, 99, 99), 126);
        assert_eq!(combat_from_levels(60, 60, 1, 60, 1, 1, 1), 54);
        // Pure ranged builds use the ranged term.
        assert_eq!(combat_from_levels(1, 1, 1, 99, 52, 99, 1), 79);
    }
}
