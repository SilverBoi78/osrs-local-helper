//! Damage per second against a monster, from the formulas documented on the
//! OSRS Wiki ("Damage per second/Melee", "/Ranged", "/Magic", "Maximum
//! ranged hit", "Maximum magic hit"). Written from those pages, not ported
//! from any calculator.
//!
//! Covered: melee, ranged and magic (standard spells and powered staves),
//! attack styles, potions, prayers, void sets, slayer helm / black mask on
//! task, salve amulets on undead, and dragonbane weapons against dragons.
//! Not yet: special attacks, set effects such as Inquisitor's or Obsidian,
//! the twisted bow's scaling, and ammo restrictions by bow tier.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const TICK_SECONDS: f64 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    Head,
    Cape,
    Neck,
    Ammo,
    Weapon,
    Body,
    Shield,
    Legs,
    Hands,
    Feet,
    Ring,
}

impl Slot {
    pub const ALL: [Slot; 11] = [
        Slot::Head,
        Slot::Cape,
        Slot::Neck,
        Slot::Ammo,
        Slot::Weapon,
        Slot::Body,
        Slot::Shield,
        Slot::Legs,
        Slot::Hands,
        Slot::Feet,
        Slot::Ring,
    ];

    /// The wiki's slot names ("2h" is a two-handed weapon).
    pub fn from_wiki(slot: &str) -> Option<(Slot, bool)> {
        Some(match slot.to_ascii_lowercase().as_str() {
            "head" => (Slot::Head, false),
            "cape" => (Slot::Cape, false),
            "neck" => (Slot::Neck, false),
            "ammo" => (Slot::Ammo, false),
            "weapon" => (Slot::Weapon, false),
            "2h" => (Slot::Weapon, true),
            "body" => (Slot::Body, false),
            "shield" => (Slot::Shield, false),
            "legs" => (Slot::Legs, false),
            "hands" => (Slot::Hands, false),
            "feet" => (Slot::Feet, false),
            "ring" => (Slot::Ring, false),
            _ => return None,
        })
    }
}

/// An item's offensive bonuses (defensive ones don't affect DPS).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Bonuses {
    pub stab: i32,
    pub slash: i32,
    pub crush: i32,
    pub magic: i32,
    pub ranged: i32,
    pub strength: i32,
    pub ranged_strength: i32,
    /// Percent, as the equipment screen shows it (15.0 = 15%).
    pub magic_damage: f64,
    pub prayer: i32,
}

impl std::ops::AddAssign for Bonuses {
    fn add_assign(&mut self, o: Bonuses) {
        self.stab += o.stab;
        self.slash += o.slash;
        self.crush += o.crush;
        self.magic += o.magic;
        self.ranged += o.ranged;
        self.strength += o.strength;
        self.ranged_strength += o.ranged_strength;
        self.magic_damage += o.magic_damage;
        self.prayer += o.prayer;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub name: String,
    pub slot: Slot,
    #[serde(default)]
    pub two_handed: bool,
    pub bonuses: Bonuses,
    /// Weapons only: ticks between attacks.
    #[serde(default)]
    pub speed: Option<u32>,
    /// Weapons only: the wiki's weapon category ("Slash Sword", "Bow").
    #[serde(default)]
    pub category: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Defences {
    pub stab: i32,
    pub slash: i32,
    pub crush: i32,
    pub ranged: i32,
    pub magic: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Monster {
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    pub hitpoints: u32,
    pub defence_level: u32,
    pub magic_level: u32,
    pub defences: Defences,
    /// "undead", "dragon", "demon", ...
    #[serde(default)]
    pub attributes: Vec<String>,
    /// Magic attack bonus (the twisted bow scales with it).
    #[serde(default)]
    pub magic_attack: i32,
}

impl Monster {
    pub fn is(&self, attribute: &str) -> bool {
        self.attributes
            .iter()
            .any(|a| a.eq_ignore_ascii_case(attribute))
    }
}

/// What's worn, by slot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Gear {
    pub items: BTreeMap<Slot, Item>,
}

impl Gear {
    pub fn get(&self, slot: Slot) -> Option<&Item> {
        self.items.get(&slot)
    }

    pub fn wearing(&self, name: &str) -> bool {
        self.items
            .values()
            .any(|i| i.name.eq_ignore_ascii_case(name))
    }

    fn wearing_any(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.wearing(n))
    }

    fn name_starts(&self, slot: Slot, prefix: &str) -> bool {
        self.get(slot)
            .is_some_and(|i| i.name.to_lowercase().starts_with(&prefix.to_lowercase()))
    }

    /// Put an item on, taking off whatever it replaces (a two-handed weapon
    /// also takes off the shield, and a shield takes off a two-hander).
    pub fn with(&self, item: Item) -> Gear {
        let mut g = self.clone();
        if item.slot == Slot::Weapon && item.two_handed {
            g.items.remove(&Slot::Shield);
        }
        if item.slot == Slot::Shield && g.get(Slot::Weapon).is_some_and(|w| w.two_handed) {
            g.items.remove(&Slot::Weapon);
        }
        g.items.insert(item.slot, item);
        g
    }

    pub fn bonuses(&self) -> Bonuses {
        let mut total = Bonuses::default();
        for (slot, item) in &self.items {
            // Ammo only counts for the weapon that fires it.
            if *slot == Slot::Ammo && !self.uses_ammo() {
                let mut b = item.bonuses;
                b.ranged_strength = 0;
                b.ranged = 0;
                total += b;
                continue;
            }
            total += item.bonuses;
        }
        total
    }

    fn uses_ammo(&self) -> bool {
        let (Some(weapon), Some(ammo)) = (self.get(Slot::Weapon), self.get(Slot::Ammo)) else {
            return false;
        };
        ammo_fits(weapon, &ammo.name)
    }

    /// Bows and crossbows that need ammo, and have none that fits.
    pub fn missing_ammo(&self) -> bool {
        let Some(weapon) = self.get(Slot::Weapon) else {
            return false;
        };
        needs_ammo(weapon) && !self.uses_ammo()
    }

    fn weapon_name(&self) -> String {
        self.get(Slot::Weapon)
            .map(|w| w.name.to_lowercase())
            .unwrap_or_default()
    }

    /// How many of these pieces are worn (matched by name prefix).
    fn pieces(&self, names: &[&str]) -> usize {
        names
            .iter()
            .filter(|n| {
                self.items
                    .values()
                    .any(|i| i.name.to_lowercase().starts_with(&n.to_lowercase()))
            })
            .count()
    }

    fn void(&self, helm: &str) -> Option<bool> {
        let top = self.wearing_any(&["Void knight top", "Elite void top"]);
        let robe = self.wearing_any(&["Void knight robe", "Elite void robe"]);
        let gloves = self.wearing("Void knight gloves");
        if !(top && robe && gloves && self.wearing(helm)) {
            return None;
        }
        Some(self.wearing("Elite void top") && self.wearing("Elite void robe"))
    }
}

/// Ammo tiers by name: bronze 1 ... dragon 8 (arrows) / 7 (bolts).
fn arrow_tier(name: &str) -> Option<u8> {
    let n = name.to_lowercase();
    if !n.contains("arrow") || n.contains("ogre") || n.contains("brutal") {
        return None;
    }
    Some(match () {
        _ if n.starts_with("bronze") => 1,
        _ if n.starts_with("iron") => 2,
        _ if n.starts_with("steel") => 3,
        _ if n.starts_with("mithril") => 4,
        _ if n.starts_with("adamant") => 5,
        _ if n.starts_with("rune") || n.starts_with("broad") => 6,
        _ if n.starts_with("amethyst") => 7,
        _ if n.starts_with("dragon") => 8,
        _ => return None,
    })
}

fn bolt_tier(name: &str) -> Option<u8> {
    let n = name.to_lowercase();
    if !n.contains("bolts") || n.contains("rack") || n.contains("kebbit") {
        return None;
    }
    if n.contains("dragon") {
        return Some(7);
    }
    // Gem-tipped bolts take the tier of the metal they're made from.
    Some(match () {
        _ if n.starts_with("bronze") || n.starts_with("opal") => 1,
        _ if n.starts_with("iron")
            || n.starts_with("blurite")
            || n.starts_with("jade")
            || n.starts_with("pearl") =>
        {
            2
        }
        _ if n.starts_with("steel") || n.starts_with("topaz") => 3,
        _ if n.starts_with("mithril") || n.starts_with("sapphire") || n.starts_with("emerald") => 4,
        _ if n.starts_with("adamant") || n.starts_with("ruby") || n.starts_with("diamond") => 5,
        _ if n.starts_with("runite") || n.starts_with("dragonstone") || n.starts_with("onyx") => 6,
        _ => return None,
    })
}

/// Bows that fire their own (crystal or ether) shots.
fn ammo_free_bow(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "crystal bow",
        "bow of faerdhinen",
        "craw's bow",
        "webweaver bow",
    ]
    .iter()
    .any(|b| n.starts_with(b))
}

/// Whether a weapon fires ammo from the ammo slot.
pub fn needs_ammo(weapon: &Item) -> bool {
    match weapon.category.as_deref().map(str::to_lowercase).as_deref() {
        Some("bow") => !ammo_free_bow(&weapon.name),
        Some("crossbow") => !weapon.name.to_lowercase().starts_with("karil"),
        _ => false,
    }
}

/// Whether `ammo` can be fired from `weapon`, by tier.
pub fn ammo_fits(weapon: &Item, ammo: &str) -> bool {
    let w = weapon.name.to_lowercase();
    match weapon.category.as_deref().map(str::to_lowercase).as_deref() {
        Some("bow") if !ammo_free_bow(&w) => {
            let Some(tier) = arrow_tier(ammo) else {
                return false;
            };
            let max = match () {
                _ if [
                    "twisted bow",
                    "dark bow",
                    "3rd age bow",
                    "scorching bow",
                    "venator bow",
                ]
                .iter()
                .any(|b| w.starts_with(b)) =>
                {
                    8
                }
                _ if w.starts_with("magic") => 7,
                _ if w.starts_with("yew") => 6,
                _ if w.starts_with("maple") => 5,
                _ if w.starts_with("willow") => 4,
                _ if w.starts_with("oak") => 3,
                _ if w == "shortbow" || w == "longbow" => 2,
                _ => 6,
            };
            tier <= max
        }
        Some("crossbow") => {
            let Some(tier) = bolt_tier(ammo) else {
                return false;
            };
            let max = match () {
                _ if ["dragon", "armadyl", "zaryte"]
                    .iter()
                    .any(|b| w.starts_with(b)) =>
                {
                    7
                }
                _ if w.starts_with("rune") => 6,
                _ if w.starts_with("adamant") => 5,
                _ if w.starts_with("mithril") => 4,
                _ if w.starts_with("steel") => 3,
                _ if w.starts_with("iron") || w.starts_with("blurite") => 2,
                _ if w.starts_with("bronze") => 1,
                _ => 6,
            };
            tier <= max
        }
        _ => false,
    }
}

/// The twisted bow's accuracy and damage multipliers (percent), from the
/// formula Jagex published (quoted on the wiki), with integer division.
pub fn twisted_bow(monster: &Monster) -> (i64, i64) {
    let m = (monster.magic_level as i64)
        .max(monster.magic_attack as i64)
        .min(250);
    let t = 3 * m / 10;
    let acc = (140 + (3 * m - 10) / 100 - (t - 100) * (t - 100) / 100).clamp(0, 140);
    let dmg = (250 + (3 * m - 14) / 100 - (t - 140) * (t - 140) / 100).clamp(0, 250);
    (acc, dmg)
}

/// The kind of combat, for restricting styles and gear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CombatClass {
    Melee,
    Ranged,
    Magic,
}

impl AttackType {
    pub fn class(self) -> CombatClass {
        match self {
            AttackType::Ranged => CombatClass::Ranged,
            AttackType::Magic => CombatClass::Magic,
            _ => CombatClass::Melee,
        }
    }
}

/// The class a weapon is for, by category.
pub fn weapon_class(item: &Item) -> CombatClass {
    match item.category.as_deref().map(str::to_lowercase).as_deref() {
        Some("bow" | "crossbow" | "thrown" | "chinchompas") => CombatClass::Ranged,
        Some("staff" | "bladed staff" | "powered staff" | "powered wand") => CombatClass::Magic,
        _ => CombatClass::Melee,
    }
}

/// The account's levels that matter for combat (unboosted).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Levels {
    pub attack: u32,
    pub strength: u32,
    pub ranged: u32,
    pub magic: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MeleePotion {
    #[default]
    None,
    /// Attack and strength potions: +3 + 10%.
    Regular,
    /// Super attack/strength, super combat, divine: +5 + 15%.
    Super,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MagicBoost {
    #[default]
    None,
    /// Magic potion: +4.
    Potion,
    /// Imbued heart: +1 + 10%.
    ImbuedHeart,
    /// Saturated heart: +4 + 10%.
    SaturatedHeart,
}

/// Prayers, by what they boost. The best of each kind the player has is
/// chosen by the caller.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MeleePrayer {
    #[default]
    None,
    /// Ultimate Strength with Incredible Reflexes (levels 31 and 34).
    UltimateStrength,
    Chivalry,
    Piety,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RangedPrayer {
    #[default]
    None,
    EagleEye,
    Deadeye,
    Rigour,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MagicPrayer {
    #[default]
    None,
    MysticMight,
    MysticVigour,
    Augury,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Buffs {
    pub melee_potion: MeleePotion,
    pub ranging_potion: bool,
    pub magic_boost: MagicBoost,
    pub melee_prayer: MeleePrayer,
    pub ranged_prayer: RangedPrayer,
    pub magic_prayer: MagicPrayer,
    pub on_slayer_task: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttackType {
    Stab,
    Slash,
    Crush,
    Ranged,
    Magic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stance {
    Accurate,
    Aggressive,
    Controlled,
    Defensive,
    Rapid,
    Longrange,
    /// Casting a spell (no stance bonus).
    Spell,
}

/// One way to attack with the current weapon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    pub name: String,
    pub attack_type: AttackType,
    pub stance: Stance,
}

fn style(name: &str, attack_type: AttackType, stance: Stance) -> Style {
    Style {
        name: name.into(),
        attack_type,
        stance,
    }
}

/// The attack styles a weapon category offers (from the game's combat
/// options tab).
pub fn styles_for(category: &str) -> Vec<Style> {
    use AttackType::*;
    use Stance::*;
    match category.to_lowercase().as_str() {
        "slash sword" => vec![
            style("Chop", Slash, Accurate),
            style("Slash", Slash, Aggressive),
            style("Lunge", Stab, Controlled),
            style("Block", Slash, Defensive),
        ],
        "stab sword" => vec![
            style("Stab", Stab, Accurate),
            style("Lunge", Stab, Aggressive),
            style("Slash", Slash, Aggressive),
            style("Block", Stab, Defensive),
        ],
        "2h sword" => vec![
            style("Chop", Slash, Accurate),
            style("Slash", Slash, Aggressive),
            style("Smash", Crush, Aggressive),
            style("Block", Slash, Defensive),
        ],
        "axe" => vec![
            style("Chop", Slash, Accurate),
            style("Hack", Slash, Aggressive),
            style("Smash", Crush, Aggressive),
            style("Block", Slash, Defensive),
        ],
        "blunt" => vec![
            style("Pound", Crush, Accurate),
            style("Pummel", Crush, Aggressive),
            style("Block", Crush, Defensive),
        ],
        "spiked" => vec![
            style("Pound", Crush, Accurate),
            style("Pummel", Crush, Aggressive),
            style("Spike", Stab, Controlled),
            style("Block", Crush, Defensive),
        ],
        "spear" => vec![
            style("Lunge", Stab, Controlled),
            style("Swipe", Slash, Controlled),
            style("Pound", Crush, Controlled),
            style("Block", Stab, Defensive),
        ],
        "polearm" => vec![
            style("Jab", Stab, Controlled),
            style("Swipe", Slash, Aggressive),
            style("Fend", Stab, Defensive),
        ],
        "scythe" => vec![
            style("Reap", Slash, Accurate),
            style("Chop", Slash, Aggressive),
            style("Jab", Crush, Aggressive),
            style("Block", Slash, Defensive),
        ],
        "claw" => vec![
            style("Chop", Slash, Accurate),
            style("Slash", Slash, Aggressive),
            style("Lunge", Stab, Controlled),
            style("Block", Slash, Defensive),
        ],
        "whip" => vec![
            style("Flick", Slash, Accurate),
            style("Lash", Slash, Controlled),
            style("Deflect", Slash, Defensive),
        ],
        "pickaxe" => vec![
            style("Spike", Stab, Accurate),
            style("Impale", Stab, Aggressive),
            style("Smash", Crush, Aggressive),
            style("Block", Stab, Defensive),
        ],
        "partisan" => vec![
            style("Stab", Stab, Accurate),
            style("Lunge", Stab, Aggressive),
            style("Pound", Crush, Aggressive),
            style("Block", Stab, Defensive),
        ],
        "bludgeon" => vec![
            style("Pound", Crush, Aggressive),
            style("Pummel", Crush, Aggressive),
            style("Smash", Crush, Aggressive),
        ],
        "bulwark" => vec![style("Pummel", Crush, Accurate)],
        "polestaff" => vec![
            style("Bash", Crush, Accurate),
            style("Pound", Crush, Aggressive),
            style("Block", Crush, Defensive),
        ],
        "staff" => vec![
            style("Bash", Crush, Accurate),
            style("Pound", Crush, Aggressive),
            style("Focus", Crush, Defensive),
            style("Spell", Magic, Spell),
        ],
        "bladed staff" => vec![
            style("Jab", Stab, Accurate),
            style("Swipe", Slash, Aggressive),
            style("Fend", Crush, Defensive),
            style("Spell", Magic, Spell),
        ],
        "banner" => vec![
            style("Lunge", Stab, Accurate),
            style("Swipe", Slash, Aggressive),
            style("Pound", Crush, Controlled),
            style("Block", Stab, Defensive),
        ],
        "bow" | "crossbow" | "thrown" => vec![
            style("Accurate", Ranged, Accurate),
            style("Rapid", Ranged, Rapid),
            style("Longrange", Ranged, Longrange),
        ],
        "powered staff" | "powered wand" => vec![
            style("Accurate", Magic, Accurate),
            style("Longrange", Magic, Longrange),
        ],
        _ => vec![
            style("Punch", Crush, Accurate),
            style("Kick", Crush, Aggressive),
            style("Block", Crush, Defensive),
        ],
    }
}

/// A combat spell from the standard spellbook: (name, Magic level, base max hit).
pub const SPELLS: &[(&str, u32, u32)] = &[
    ("Wind Strike", 1, 8),
    ("Fire Strike", 13, 8),
    ("Wind Bolt", 17, 12),
    ("Fire Bolt", 35, 12),
    ("Wind Blast", 41, 16),
    ("Fire Blast", 59, 16),
    ("Wind Wave", 62, 20),
    ("Fire Wave", 75, 20),
    ("Wind Surge", 81, 24),
    ("Fire Surge", 95, 24),
];

/// The best standard spell for a Magic level.
pub fn best_spell(magic: u32) -> (&'static str, u32) {
    let (name, _, base) = SPELLS
        .iter()
        .rev()
        .find(|(_, lvl, _)| *lvl <= magic)
        .copied()
        .unwrap_or(SPELLS[0]);
    (name, base)
}

/// Base max hit for staves that cast their own spell, by Magic level.
fn powered_staff_base(weapon: &str, magic: u32) -> Option<i64> {
    let m = (magic / 3) as i64;
    let w = weapon.to_lowercase();
    Some(if w.starts_with("trident of the seas") {
        m - 5
    } else if w.starts_with("trident of the swamp") {
        m - 2
    } else if w.starts_with("sanguinesti staff") {
        m - 1
    } else if w.starts_with("tumeken's shadow") {
        m + 1
    } else if w.starts_with("thammaron's sceptre") {
        m - 8
    } else if w.starts_with("accursed sceptre") {
        m - 6
    } else if w.starts_with("warped sceptre") {
        ((8 * magic as i64) + 96) / 37
    } else {
        return None;
    })
}

/// A DPS result for one style.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dps {
    pub style: Style,
    /// The spell cast, for magic.
    pub spell: Option<String>,
    pub max_hit: u32,
    pub attack_roll: u64,
    pub defence_roll: u64,
    pub hit_chance: f64,
    /// Ticks between attacks.
    pub speed: u32,
    pub dps: f64,
    /// Seconds to kill from full health, ignoring overkill.
    pub seconds_to_kill: f64,
    /// Gear effects that applied ("slayer helm", "salve amulet").
    pub effects: Vec<String>,
}

fn hit_chance(attack: u64, defence: u64) -> f64 {
    let (a, d) = (attack as f64, defence as f64);
    if attack > defence {
        1.0 - (d + 2.0) / (2.0 * (a + 1.0))
    } else {
        a / (2.0 * (d + 1.0))
    }
}

/// Average damage of a successful hit: uniform over 0..=max, with a rolled
/// 0 raised to 1.
fn average_hit(max: u32) -> f64 {
    if max == 0 {
        return 0.0;
    }
    max as f64 / 2.0 + 1.0 / (max as f64 + 1.0)
}

fn melee_boost(level: u32, potion: MeleePotion) -> u32 {
    match potion {
        MeleePotion::None => 0,
        MeleePotion::Regular => 3 + level / 10,
        MeleePotion::Super => 5 + level * 15 / 100,
    }
}

/// Target-specific bonuses: (accuracy, damage) multipliers and their names.
struct Against {
    accuracy: f64,
    damage: f64,
    effects: Vec<String>,
}

fn target_bonus(gear: &Gear, monster: &Monster, buffs: &Buffs, kind: AttackType) -> Against {
    let mut a = Against {
        accuracy: 1.0,
        damage: 1.0,
        effects: Vec::new(),
    };
    let neck = gear
        .get(Slot::Neck)
        .map(|n| n.name.to_lowercase())
        .unwrap_or_default();
    let salve = if monster.is("undead") && neck.starts_with("salve amulet") {
        let imbued = neck.contains("(i)") || neck.contains("(ei)");
        let enchanted = neck.contains("(e)") || neck.contains("(ei)");
        match kind {
            AttackType::Ranged | AttackType::Magic if !imbued => None,
            AttackType::Ranged => Some(if enchanted { 1.2 } else { 7.0 / 6.0 }),
            AttackType::Magic => Some(if enchanted { 1.2 } else { 1.15 }),
            _ => Some(if enchanted { 1.2 } else { 7.0 / 6.0 }),
        }
    } else {
        None
    };
    let helm =
        gear.name_starts(Slot::Head, "slayer helmet") || gear.name_starts(Slot::Head, "black mask");
    let helm_imbued = gear.get(Slot::Head).is_some_and(|h| h.name.contains("(i)"));
    if let Some(m) = salve {
        a.accuracy = m;
        a.damage = m;
        a.effects.push("salve amulet (undead)".into());
    } else if helm && buffs.on_slayer_task {
        let m = match kind {
            AttackType::Ranged | AttackType::Magic if !helm_imbued => None,
            AttackType::Ranged | AttackType::Magic => Some(1.15),
            _ => Some(7.0 / 6.0),
        };
        if let Some(m) = m {
            a.accuracy = m;
            a.damage = m;
            a.effects.push("slayer helm on task".into());
        }
    }
    if monster.is("dragon") {
        let weapon = gear
            .get(Slot::Weapon)
            .map(|w| w.name.to_lowercase())
            .unwrap_or_default();
        if weapon.starts_with("dragon hunter lance")
            && kind != AttackType::Ranged
            && kind != AttackType::Magic
        {
            a.accuracy *= 1.2;
            a.damage *= 1.2;
            a.effects.push("dragon hunter lance".into());
        } else if weapon.starts_with("dragon hunter crossbow") && kind == AttackType::Ranged {
            a.accuracy *= 1.3;
            a.damage *= 1.25;
            a.effects.push("dragon hunter crossbow".into());
        }
    }
    a
}

/// Melee, ranged or magic DPS with one style.
pub fn with_style(
    style: &Style,
    levels: &Levels,
    gear: &Gear,
    buffs: &Buffs,
    monster: &Monster,
) -> Option<Dps> {
    let b = gear.bonuses();
    let weapon = gear.get(Slot::Weapon);
    let weapon_speed = weapon.and_then(|w| w.speed).unwrap_or(4);
    let against = target_bonus(gear, monster, buffs, style.attack_type);
    let mut effects = against.effects.clone();
    let mut spell = None;

    let (attack_roll, max_hit, defence_roll, speed) = match style.attack_type {
        AttackType::Stab | AttackType::Slash | AttackType::Crush => {
            let (att_prayer, str_prayer) = match buffs.melee_prayer {
                MeleePrayer::None => (1.0, 1.0),
                MeleePrayer::UltimateStrength => (1.15, 1.15),
                MeleePrayer::Chivalry => (1.15, 1.18),
                MeleePrayer::Piety => (1.20, 1.23),
            };
            let (att_stance, str_stance) = match style.stance {
                Stance::Accurate => (3, 0),
                Stance::Aggressive => (0, 3),
                Stance::Controlled => (1, 1),
                _ => (0, 0),
            };
            let void = gear.void("Void melee helm").map(|_| 1.1).unwrap_or(1.0);
            if void > 1.0 {
                effects.push("void".into());
            }
            let att_level = levels.attack + melee_boost(levels.attack, buffs.melee_potion);
            let str_level = levels.strength + melee_boost(levels.strength, buffs.melee_potion);
            let eff_att = (((att_level as f64 * att_prayer).floor() + att_stance as f64 + 8.0)
                * void)
                .floor();
            let eff_str = (((str_level as f64 * str_prayer).floor() + str_stance as f64 + 8.0)
                * void)
                .floor();
            let att_bonus = match style.attack_type {
                AttackType::Stab => b.stab,
                AttackType::Slash => b.slash,
                _ => b.crush,
            };
            let def_bonus = match style.attack_type {
                AttackType::Stab => monster.defences.stab,
                AttackType::Slash => monster.defences.slash,
                _ => monster.defences.crush,
            };
            let base_max = ((eff_str * (b.strength + 64) as f64 + 320.0) / 640.0).floor();
            let base_roll = (eff_att * (att_bonus + 64) as f64).floor();
            let mut max = (base_max * against.damage).floor();
            let mut roll = (base_roll * against.accuracy).floor();
            // Obsidian: the armour set with an obsidian weapon adds 10% of
            // the base max hit and roll, after salve / slayer; a berserker
            // necklace then multiplies by 1.2 (checked against the wiki
            // calculator's Obsidian tests).
            let weapon = gear.weapon_name();
            let obsidian_weapon = [
                "toktz-xil-ak",
                "toktz-xil-ek",
                "tzhaar-ket-em",
                "tzhaar-ket-om",
            ]
            .iter()
            .any(|w| weapon.starts_with(w));
            if obsidian_weapon
                && gear.pieces(&[
                    "Obsidian helmet",
                    "Obsidian platebody",
                    "Obsidian platelegs",
                ]) == 3
            {
                max += (base_max * 0.1).floor();
                roll += (base_roll * 0.1).floor();
                effects.push("obsidian set".into());
            }
            if obsidian_weapon && gear.name_starts(Slot::Neck, "berserker necklace") {
                max = (max * 1.2).floor();
                effects.push("berserker necklace".into());
            }
            // Inquisitor's: crush only. 0.5% per piece and 1% more for the
            // full set; with the mace, 2.5% per piece instead.
            if style.attack_type == AttackType::Crush {
                let worn = gear.pieces(&[
                    "Inquisitor's great helm",
                    "Inquisitor's hauberk",
                    "Inquisitor's plateskirt",
                ]);
                if worn > 0 {
                    let bonus = if weapon.starts_with("inquisitor's mace") {
                        0.025 * worn as f64
                    } else {
                        0.005 * worn as f64 + if worn == 3 { 0.01 } else { 0.0 }
                    };
                    max = (max * (1.0 + bonus)).floor();
                    roll = (roll * (1.0 + bonus)).floor();
                    effects.push(format!(
                        "inquisitor's ({worn} piece{})",
                        if worn == 1 { "" } else { "s" }
                    ));
                }
            }
            let def = (monster.defence_level + 9) as f64 * (def_bonus + 64) as f64;
            (roll, max, def, weapon_speed)
        }
        AttackType::Ranged => {
            let (att_prayer, str_prayer) = match buffs.ranged_prayer {
                RangedPrayer::None => (1.0, 1.0),
                RangedPrayer::EagleEye => (1.15, 1.15),
                RangedPrayer::Deadeye => (1.18, 1.18),
                RangedPrayer::Rigour => (1.20, 1.23),
            };
            let stance = if style.stance == Stance::Accurate {
                3.0
            } else {
                0.0
            };
            let void = gear.void("Void ranger helm");
            let (void_att, void_str) = match void {
                Some(true) => (1.1, 1.125),
                Some(false) => (1.1, 1.1),
                None => (1.0, 1.0),
            };
            if void.is_some() {
                effects.push("void".into());
            }
            let level = levels.ranged
                + if buffs.ranging_potion {
                    4 + levels.ranged / 10
                } else {
                    0
                };
            let eff_att = (((level as f64 * att_prayer).floor() + stance + 8.0) * void_att).floor();
            let eff_str = (((level as f64 * str_prayer).floor() + stance + 8.0) * void_str).floor();
            let base_max = (0.5 + eff_str * (b.ranged_strength + 64) as f64 / 640.0).floor();
            let mut max = (base_max * against.damage).floor();
            let mut roll = (eff_att * (b.ranged + 64) as f64 * against.accuracy).floor();
            let weapon = gear.weapon_name();
            // Crystal armour with a crystal bow or Bow of faerdhinen:
            // helm 2.5% damage / 5% accuracy, body 7.5% / 15%, legs 5% / 10%.
            if weapon.starts_with("crystal bow") || weapon.starts_with("bow of faerdhinen") {
                let (mut dmg, mut acc) = (0.0, 0.0);
                for (piece, d, a) in [
                    ("crystal helm", 0.025, 0.05),
                    ("crystal body", 0.075, 0.15),
                    ("crystal legs", 0.05, 0.10),
                ] {
                    if gear.pieces(&[piece]) == 1 {
                        dmg += d;
                        acc += a;
                    }
                }
                if dmg > 0.0 {
                    max = (max * (1.0 + dmg)).floor();
                    roll = (roll * (1.0 + acc)).floor();
                    effects.push("crystal armour".into());
                }
            }
            if weapon.starts_with("twisted bow") {
                let (acc, dmg) = twisted_bow(monster);
                max = (max * dmg as f64 / 100.0).floor();
                roll = (roll * acc as f64 / 100.0).floor();
                effects.push(format!("twisted bow ({acc}% accuracy, {dmg}% damage)"));
            }
            let def = (monster.defence_level + 9) as f64 * (monster.defences.ranged + 64) as f64;
            let speed = if style.stance == Stance::Rapid {
                weapon_speed.saturating_sub(1).max(1)
            } else {
                weapon_speed
            };
            (roll, max, def, speed)
        }
        AttackType::Magic => {
            let prayer_acc = match buffs.magic_prayer {
                MagicPrayer::None => 1.0,
                MagicPrayer::MysticMight => 1.15,
                MagicPrayer::MysticVigour => 1.18,
                MagicPrayer::Augury => 1.25,
            };
            let prayer_dmg = match buffs.magic_prayer {
                MagicPrayer::None => 0.0,
                MagicPrayer::MysticMight => 0.02,
                MagicPrayer::MysticVigour => 0.03,
                MagicPrayer::Augury => 0.04,
            };
            let boost = match buffs.magic_boost {
                MagicBoost::None => 0,
                MagicBoost::Potion => 4,
                MagicBoost::ImbuedHeart => 1 + levels.magic / 10,
                MagicBoost::SaturatedHeart => 4 + levels.magic / 10,
            };
            let level = levels.magic + boost;
            let weapon_name = weapon.map(|w| w.name.as_str()).unwrap_or("");
            let (base, speed) = match powered_staff_base(weapon_name, level) {
                // Powered staves: Magic level (boosted) sets the max hit.
                Some(base) => (base.max(1), weapon_speed),
                None => {
                    let (name, base) = best_spell(levels.magic);
                    spell = Some(name.to_string());
                    (base as i64, 5)
                }
            };
            let void = gear.void("Void mage helm");
            let void_acc = if void.is_some() { 1.45 } else { 1.0 };
            let void_dmg = if void == Some(true) { 0.05 } else { 0.0 };
            if void.is_some() {
                effects.push("void".into());
            }
            let stance = if style.stance == Stance::Accurate {
                2.0
            } else {
                0.0
            };
            let shadow = if weapon_name.to_lowercase().starts_with("tumeken's shadow") {
                3.0
            } else {
                1.0
            };
            let eff = ((level as f64 * prayer_acc).floor() * void_acc + stance + 9.0).floor();
            let magic_bonus = b.magic as f64 * shadow;
            // Salve (imbued) is additive damage for magic; the slayer helm
            // multiplies after, as the wiki's step three describes.
            let salve_dmg = if effects.iter().any(|e| e.starts_with("salve")) {
                against.damage - 1.0
            } else {
                0.0
            };
            let slayer = if effects.iter().any(|e| e.starts_with("slayer")) {
                against.damage
            } else {
                1.0
            };
            let dmg_bonus = ((b.magic_damage / 100.0 - void_dmg) * shadow).min(1.0);
            let primary =
                (base as f64 * (1.0 + dmg_bonus + void_dmg + salve_dmg + prayer_dmg)).floor();
            let max = (primary * slayer).floor();
            let roll = (eff * (magic_bonus + 64.0) * against.accuracy).floor();
            let def = (monster.magic_level + 9) as f64 * (monster.defences.magic + 64) as f64;
            (roll, max, def, speed)
        }
    };

    let attack_roll = attack_roll.max(0.0) as u64;
    let defence_roll = defence_roll.max(0.0) as u64;
    let max_hit = max_hit.max(0.0) as u32;
    let chance = hit_chance(attack_roll, defence_roll);
    let per_attack = chance * average_hit(max_hit);
    let dps = per_attack / (speed as f64 * TICK_SECONDS);
    Some(Dps {
        style: style.clone(),
        spell,
        max_hit,
        attack_roll,
        defence_roll,
        hit_chance: chance,
        speed,
        dps,
        seconds_to_kill: if dps > 0.0 {
            monster.hitpoints as f64 / dps
        } else {
            f64::INFINITY
        },
        effects,
    })
}

/// Every style the weapon offers, best DPS first. Magic styles on a staff
/// that isn't powered cast the best standard spell for the Magic level.
/// The best style of one class (melee, ranged or magic) only.
pub fn best_of(
    class: CombatClass,
    levels: &Levels,
    gear: &Gear,
    buffs: &Buffs,
    monster: &Monster,
) -> Option<Dps> {
    all_styles(levels, gear, buffs, monster)
        .into_iter()
        .find(|d| d.style.attack_type.class() == class)
}

pub fn all_styles(levels: &Levels, gear: &Gear, buffs: &Buffs, monster: &Monster) -> Vec<Dps> {
    let category = gear
        .get(Slot::Weapon)
        .and_then(|w| w.category.clone())
        .unwrap_or_else(|| "Unarmed".into());
    let mut out: Vec<Dps> = styles_for(&category)
        .iter()
        .filter_map(|s| with_style(s, levels, gear, buffs, monster))
        .collect();
    out.sort_by(|a, b| {
        b.dps
            .partial_cmp(&a.dps)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// The best style's DPS.
pub fn best(levels: &Levels, gear: &Gear, buffs: &Buffs, monster: &Monster) -> Option<Dps> {
    all_styles(levels, gear, buffs, monster).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weapon(name: &str, category: &str, speed: u32, b: Bonuses) -> Item {
        Item {
            name: name.into(),
            slot: Slot::Weapon,
            two_handed: false,
            bonuses: b,
            speed: Some(speed),
            category: Some(category.into()),
        }
    }

    fn whip() -> Item {
        weapon(
            "Abyssal whip",
            "Whip",
            4,
            Bonuses {
                slash: 82,
                strength: 82,
                ..Default::default()
            },
        )
    }

    /// Abyssal demon (standard), from the wiki's infobox.
    fn abyssal_demon() -> Monster {
        Monster {
            name: "Abyssal demon".into(),
            version: None,
            hitpoints: 150,
            defence_level: 135,
            magic_level: 1,
            defences: Defences {
                stab: 20,
                slash: 20,
                crush: 20,
                ranged: 20,
                magic: 0,
            },
            attributes: vec!["demon".into()],
            magic_attack: 0,
        }
    }

    fn levels(attack: u32, strength: u32, ranged: u32, magic: u32) -> Levels {
        Levels {
            attack,
            strength,
            ranged,
            magic,
        }
    }

    fn on(items: Vec<Item>) -> Gear {
        let mut g = Gear::default();
        for i in items {
            g = g.with(i);
        }
        g
    }

    fn style_named(gear: &Gear, name: &str) -> Style {
        let cat = gear
            .get(Slot::Weapon)
            .and_then(|w| w.category.clone())
            .unwrap();
        styles_for(&cat)
            .into_iter()
            .find(|s| s.name == name)
            .unwrap()
    }

    // Reference values: the wiki DPS calculator's own tests
    // (weirdgloop/osrs-dps-calc, src/tests/calc/BasicRolls.test.ts), with
    // only the weapon equipped and the first (accurate) style.

    #[test]
    fn melee_matches_reference_rolls() {
        let g = on(vec![whip()]);
        let flick = style_named(&g, "Flick");
        let m = abyssal_demon();
        let b = Buffs::default();
        let at = |atk, str| with_style(&flick, &levels(atk, str, 1, 1), &g, &b, &m).unwrap();
        assert_eq!(at(1, 1).attack_roll, 1752);
        assert_eq!(at(99, 1).attack_roll, 16060);
        assert_eq!(at(1, 1).max_hit, 2);
        assert_eq!(at(1, 99).max_hit, 24);
    }

    #[test]
    fn ranged_matches_reference_rolls() {
        let bofa = weapon(
            "Bow of faerdhinen",
            "Bow",
            4,
            Bonuses {
                ranged: 128,
                ranged_strength: 106,
                ..Default::default()
            },
        );
        let g = on(vec![bofa]);
        let acc = style_named(&g, "Accurate");
        let m = abyssal_demon();
        let at = |r| with_style(&acc, &levels(1, 1, r, 1), &g, &Buffs::default(), &m).unwrap();
        assert_eq!(at(1).attack_roll, 2304);
        assert_eq!(at(99).attack_roll, 21120);
        assert_eq!(at(1).max_hit, 3);
        assert_eq!(at(99).max_hit, 29);
    }

    #[test]
    fn magic_matches_reference_rolls() {
        let trident = weapon(
            "Trident of the seas",
            "Powered Staff",
            4,
            Bonuses {
                magic: 15,
                ..Default::default()
            },
        );
        let g = on(vec![trident]);
        let acc = style_named(&g, "Accurate");
        let m = abyssal_demon();
        let at = |mg| with_style(&acc, &levels(1, 1, 1, mg), &g, &Buffs::default(), &m).unwrap();
        assert_eq!(at(1).attack_roll, 948);
        assert_eq!(at(99).attack_roll, 8690);
        assert_eq!(at(1).max_hit, 1);
        assert_eq!(at(99).max_hit, 28);
    }

    /// A worked example by hand (the wiki's melee steps):
    /// 99 Str with a super combat: 99 + 5 + floor(99 * 0.15) = 118.
    /// Piety: floor(118 * 1.23) = 145; aggressive +3, +8 = 156.
    /// Max hit: floor((156 * (82 + 64) + 320) / 640) = floor(36.08) = 36.
    /// Attack: floor(118 * 1.20) = 141, controlled... (lash) +1 + 8 = 150;
    /// the whip has no aggressive style, so the best is Lash (controlled):
    /// strength 145 + 1 + 8 = 154 -> floor((154 * 146 + 320) / 640) = 35.
    #[test]
    fn piety_and_super_combat_by_hand() {
        let g = on(vec![whip()]);
        let b = Buffs {
            melee_potion: MeleePotion::Super,
            melee_prayer: MeleePrayer::Piety,
            ..Default::default()
        };
        let m = abyssal_demon();
        let lash = with_style(&style_named(&g, "Lash"), &levels(99, 99, 1, 1), &g, &b, &m).unwrap();
        assert_eq!(lash.max_hit, 35);
        assert_eq!(lash.attack_roll, 150 * 146);
        // Defence roll: (135 + 9) * (20 + 64) = 12,096.
        assert_eq!(lash.defence_roll, 12_096);
        let chance = 1.0 - (12_096.0 + 2.0) / (2.0 * (21_900.0 + 1.0));
        assert!((lash.hit_chance - chance).abs() < 1e-9);
        let dps = chance * (35.0 / 2.0 + 1.0 / 36.0) / 2.4;
        assert!((lash.dps - dps).abs() < 1e-9);
    }

    #[test]
    fn salve_and_slayer_helm_do_not_stack() {
        let mut undead = abyssal_demon();
        undead.attributes = vec!["undead".into()];
        let neck = Item {
            name: "Salve amulet (e)".into(),
            slot: Slot::Neck,
            two_handed: false,
            bonuses: Bonuses::default(),
            speed: None,
            category: None,
        };
        let helm = Item {
            name: "Slayer helmet".into(),
            slot: Slot::Head,
            two_handed: false,
            bonuses: Bonuses::default(),
            speed: None,
            category: None,
        };
        let g = on(vec![whip(), neck, helm]);
        let b = Buffs {
            on_slayer_task: true,
            ..Default::default()
        };
        let d = best(&levels(99, 99, 1, 1), &g, &b, &undead).unwrap();
        assert_eq!(d.effects, vec!["salve amulet (undead)"]);
    }

    #[test]
    fn two_handers_take_the_shield_off() {
        let shield = Item {
            name: "Dragon defender".into(),
            slot: Slot::Shield,
            two_handed: false,
            bonuses: Bonuses::default(),
            speed: None,
            category: None,
        };
        let mut gs = weapon("Bandos godsword", "2h Sword", 6, Bonuses::default());
        gs.two_handed = true;
        let g = on(vec![whip(), shield]).with(gs);
        assert!(g.get(Slot::Shield).is_none());
    }

    #[test]
    fn rapid_is_one_tick_faster() {
        let bow = weapon(
            "Magic shortbow",
            "Bow",
            4,
            Bonuses {
                ranged: 69,
                ..Default::default()
            },
        );
        let g = on(vec![bow]);
        let m = abyssal_demon();
        let rapid = with_style(
            &style_named(&g, "Rapid"),
            &levels(1, 1, 99, 1),
            &g,
            &Buffs::default(),
            &m,
        )
        .unwrap();
        assert_eq!(rapid.speed, 3);
    }

    fn plain(name: &str, slot: Slot, strength: i32) -> Item {
        Item {
            name: name.into(),
            slot,
            two_handed: false,
            bonuses: Bonuses {
                strength,
                ..Default::default()
            },
            speed: None,
            category: None,
        }
    }

    /// The wiki calculator's Obsidian tests: Toktz-xil-ak, Piety, stab on
    /// accurate, 99 Strength, total strength bonus 103 or 72, against an
    /// undead target.
    #[test]
    fn obsidian_matches_reference_max_hits() {
        let mut undead = abyssal_demon();
        undead.attributes = vec!["undead".into()];
        let buffs = Buffs {
            melee_prayer: MeleePrayer::Piety,
            ..Default::default()
        };
        let lv = levels(99, 99, 1, 1);
        let set = || {
            vec![
                plain("Obsidian helmet", Slot::Head, 0),
                plain("Obsidian platebody", Slot::Body, 0),
                plain("Obsidian platelegs", Slot::Legs, 0),
            ]
        };
        for (bonus, expect) in [
            (103, [34, 37, 40, 43, 40, 44]),
            (72, [27, 29, 32, 34, 32, 34]),
        ] {
            let weapon = weapon(
                "Toktz-xil-ak",
                "Stab Sword",
                4,
                Bonuses {
                    strength: bonus,
                    ..Default::default()
                },
            );
            let salve = plain("Salve amulet(ei)", Slot::Neck, 0);
            let bers = plain("Berserker necklace", Slot::Neck, 0);
            let cases: [Vec<Item>; 6] = [
                vec![weapon.clone()],
                [vec![weapon.clone()], set()].concat(),
                vec![weapon.clone(), salve.clone()],
                [vec![weapon.clone(), salve], set()].concat(),
                vec![weapon.clone(), bers.clone()],
                [vec![weapon.clone(), bers], set()].concat(),
            ];
            for (items, want) in cases.into_iter().zip(expect) {
                let g = on(items);
                let stab = style_named(&g, "Stab");
                let d = with_style(&stab, &lv, &g, &buffs, &undead).unwrap();
                assert_eq!(d.max_hit, want, "bonus {bonus}, {:?}", d.effects);
            }
        }
    }

    /// The calculator's (currently skipped) Inquisitor's tests: base max
    /// hit 200 (strength bonus 1100 at level 1, no prayer).
    #[test]
    fn inquisitors_bonus_per_piece() {
        let m = abyssal_demon();
        let lv = levels(1, 1, 1, 1);
        let body = plain("Inquisitor's hauberk", Slot::Body, 0);
        let legs = plain("Inquisitor's plateskirt", Slot::Legs, 0);
        let helm = plain("Inquisitor's great helm", Slot::Head, 0);
        let max = |weapon_name: &str, items: Vec<Item>| {
            let w = weapon(
                weapon_name,
                "Blunt",
                4,
                Bonuses {
                    strength: 1100,
                    ..Default::default()
                },
            );
            let g = on([vec![w], items].concat());
            let pummel = style_named(&g, "Pummel");
            with_style(&pummel, &lv, &g, &Buffs::default(), &m)
                .unwrap()
                .max_hit
        };
        // floor((12 * 1164 + 320) / 640) = 22 here, not 200, so compare ratios:
        // the bonus is what matters. Use a base big enough to see 0.5%.
        let base = max("Dragon warhammer", vec![]);
        assert_eq!(
            max("Dragon warhammer", vec![body.clone(), legs.clone()]),
            (base as f64 * 1.01).floor() as u32
        );
        assert_eq!(
            max("Inquisitor's mace", vec![body.clone(), legs.clone()]),
            (base as f64 * 1.05).floor() as u32
        );
        assert_eq!(
            max("Inquisitor's mace", vec![helm, body, legs]),
            (base as f64 * 1.075).floor() as u32
        );
    }

    #[test]
    fn twisted_bow_at_the_cap() {
        let mut m = abyssal_demon();
        m.magic_level = 250;
        // 3 * 250 / 10 = 75: accuracy 140 + 7 - 6 = 141, capped to 140;
        // damage 250 + 7 - 42 = 215.
        assert_eq!(twisted_bow(&m), (140, 215));
        m.magic_level = 1;
        m.magic_attack = 0;
        let (acc, dmg) = twisted_bow(&m);
        assert!(acc < 50 && dmg < 60, "{acc} {dmg}");
    }

    #[test]
    fn ammo_tiers() {
        let msb = weapon("Magic shortbow", "Bow", 4, Bonuses::default());
        assert!(ammo_fits(&msb, "Amethyst arrow"));
        assert!(!ammo_fits(&msb, "Dragon arrow"));
        let rcb = weapon("Rune crossbow", "Crossbow", 6, Bonuses::default());
        assert!(ammo_fits(&rcb, "Diamond bolts (e)"));
        assert!(!ammo_fits(&rcb, "Dragon bolts"));
        let bofa = weapon("Bow of faerdhinen", "Bow", 4, Bonuses::default());
        assert!(!needs_ammo(&bofa));
    }

    #[test]
    fn spells_by_level() {
        assert_eq!(best_spell(1), ("Wind Strike", 8));
        assert_eq!(best_spell(75), ("Fire Wave", 20));
        assert_eq!(best_spell(99), ("Fire Surge", 24));
    }
}
