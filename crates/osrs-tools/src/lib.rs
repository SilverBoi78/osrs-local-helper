//! Features that combine the data layer and the engine.
//!
//! Every front end calls these: the CLI, the desktop app, the local-model
//! chat (as tools), and later an MCP server. One code path means they all
//! give the same answer.

pub mod assistant;
pub mod format;
pub mod gear;
pub mod journal;
pub mod money;
pub mod plan;
pub mod training;

pub use assistant::{Assistant, PromptStyle, Slash, system_prompt, system_prompt_for};
