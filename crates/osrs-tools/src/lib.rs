//! Features that combine the data layer and the engine.
//!
//! Every front end calls these: the CLI, the desktop app, and (in phase 3) the
//! local-model chat as tools, and later an MCP server. One code path means
//! they all give the same answer.

pub mod money;
