//! The engine: pure calculations over typed game data. No network, no AI, no UI.
//!
//! Everything a recommendation says comes from here so the numbers are the
//! same in the CLI, the desktop app and the chat.

pub mod bosses;
pub mod combat;
pub mod dps;
pub mod ge;
pub mod gear;
pub mod goals;
pub mod money;
pub mod planner;
pub mod skills;
pub mod training;
pub mod xp;

pub use combat::{CombatLevel, combat_level};
pub use ge::GeTax;
pub use skills::{SkillCategory, skill_category};
