//! Tool definitions that wrap the engine (arrives in phase 3).
//!
//! Every feature will reach the engine through this crate, so the CLI, the
//! desktop app, the local-model chat and a later MCP server all get the same
//! answers. Each tool is a name, a JSON schema for its arguments and a handler
//! that returns compact JSON a small model can read.
