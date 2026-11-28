//! Money making: which methods this account can do, and what they earn now.
//!
//! - [`model`]: what a method is, and loading the curated ones.
//! - [`import`]: turning the wiki's guide data into methods.
//! - [`requirements`]: checking an account against requirements.
//! - [`prices`]: the prices a method is valued at.
//! - [`rank`]: profit per hour, warnings and the ranked report.

pub mod import;
pub mod model;
pub mod prices;
pub mod rank;
pub mod requirements;

pub use model::{Flow, Intensity, Method, Requirement, Source, curated};
pub use prices::{ItemPrice, PriceBook};
pub use rank::{Evaluation, Filter, Line, LineKind, Profit, Report, Status, evaluate, rank};
pub use requirements::{Account, Check, Checked};
