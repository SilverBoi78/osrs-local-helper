//! The list of models the app recommends, from `data/models.toml`.

use serde::{Deserialize, Serialize};

use crate::ServerKind;
use crate::hardware::Hardware;

const CATALOG_TOML: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../data/models.toml"
));

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct CatalogModel {
    pub name: String,
    /// Tag for `ollama pull`.
    pub ollama: String,
    /// Identifier in the LM Studio catalog.
    pub lmstudio: String,
    pub download_gb: f64,
    pub min_memory_gb: f64,
    pub note: String,
    /// The chat eval's result for this model (`osrs-eval`), if it has been
    /// measured. Measured models are recommended ahead of unmeasured ones.
    #[serde(default)]
    pub tested: Option<String>,
}

impl CatalogModel {
    /// The identifier this model has on a given server.
    pub fn id_for(&self, kind: ServerKind) -> &str {
        match kind {
            ServerKind::LmStudio => &self.lmstudio,
            _ => &self.ollama,
        }
    }
}

#[derive(Deserialize)]
struct CatalogFile {
    model: Vec<CatalogModel>,
}

/// Every catalog model, smallest first.
pub fn models() -> Vec<CatalogModel> {
    let file: CatalogFile =
        toml::from_str(CATALOG_TOML).expect("data/models.toml is checked by the catalog tests");
    file.model
}

/// The largest measured model that fits the memory budget, or the largest
/// that fits if none of those has been measured.
pub fn pick(budget_gb: f64) -> CatalogModel {
    let all = models();
    let fits = || all.iter().rev().filter(|m| m.min_memory_gb <= budget_gb);
    fits()
        .find(|m| m.tested.is_some())
        .or_else(|| fits().next())
        .unwrap_or(&all[0])
        .clone()
}

/// A recommendation plus the hardware it was based on.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    pub hardware: Hardware,
    pub model: CatalogModel,
    /// Every model, so the player can pick a different one.
    pub alternatives: Vec<CatalogModel>,
}

pub fn recommend(hardware: Hardware) -> Recommendation {
    Recommendation {
        model: pick(hardware.budget_gb),
        alternatives: models(),
        hardware,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_parses_and_is_sorted() {
        let all = models();
        assert!(all.len() >= 3);
        assert_eq!(
            all[0].min_memory_gb, 0.0,
            "the smallest model must fit anything"
        );
        for pair in all.windows(2) {
            assert!(
                pair[0].min_memory_gb < pair[1].min_memory_gb,
                "{} out of order",
                pair[1].name
            );
            assert!(pair[0].download_gb < pair[1].download_gb);
        }
        for m in &all {
            assert!(m.ollama.contains(':'), "{} needs an ollama tag", m.name);
            assert!(m.lmstudio.contains('/'), "{} needs an lmstudio id", m.name);
        }
    }

    #[test]
    fn picks_by_budget() {
        assert_eq!(pick(0.0).ollama, "qwen3:1.7b");
        assert_eq!(pick(7.0).ollama, "qwen3:8b");
        // A measured model wins over a bigger unmeasured one.
        assert_eq!(pick(8.0).ollama, "gemma4:e4b");
        assert_eq!(pick(16.0).ollama, "gemma4:e4b");
    }
}
