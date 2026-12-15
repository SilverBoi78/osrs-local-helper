//! API clients and typed models for the public data sources the helper uses.
//!
//! Every client shares one [`reqwest::Client`] built by [`http::client`], which
//! sets the project User-Agent. The base URL of every client can be overridden
//! so tests can point them at a local mock server.

pub mod error;
pub mod hiscores;
pub mod http;
pub mod prices;
pub mod wiki;
pub mod wiki_text;
pub mod wikisync;

pub use reqwest;

pub use error::{DataError, Result};
pub use hiscores::{AccountType, ActivityEntry, HiscoresClient, Player, SkillEntry};
pub use http::{USER_AGENT, client};
pub use prices::{AveragePrice, ItemMapping, LatestPrice, PricesClient};
pub use wiki::{WikiArticle, WikiClient, WikiGuide, WikiPage, WikiRecipe};
pub use wikisync::{QuestState, SyncData, WikiSyncClient};
