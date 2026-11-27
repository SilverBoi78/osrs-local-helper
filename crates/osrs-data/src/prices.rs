//! OSRS Wiki real-time prices API.
//!
//! Always use the bulk endpoints: one `/latest` call returns every item, so
//! never loop over item ids.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{Result, http::get_json};

pub const DEFAULT_BASE: &str = "https://prices.runescape.wiki/api/v2/osrs";

/// Item metadata from `/mapping`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemMapping {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub examine: Option<String>,
    #[serde(default)]
    pub members: bool,
    #[serde(default)]
    pub lowalch: Option<u64>,
    #[serde(default)]
    pub highalch: Option<u64>,
    /// GE buy limit per 4 hours.
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub value: Option<u64>,
    #[serde(default)]
    pub icon: Option<String>,
}

impl ItemMapping {
    /// Link to the item's wiki page.
    pub fn wiki_url(&self) -> String {
        format!(
            "https://oldschool.runescape.wiki/w/Special:Lookup?type=item&id={}",
            self.id
        )
    }
}

/// Most recent instant-buy (`high`) and instant-sell (`low`) trade, from `/latest`.
/// Times are unix seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestPrice {
    pub high: Option<u64>,
    pub high_time: Option<i64>,
    pub low: Option<u64>,
    pub low_time: Option<i64>,
}

/// Average price and traded volume over a window, from `/5m` or `/1h`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AveragePrice {
    /// Average instant-buy price. Fractional in the v2 API.
    pub avg_high_price: Option<f64>,
    #[serde(default)]
    pub high_price_volume: u64,
    pub avg_low_price: Option<f64>,
    #[serde(default)]
    pub low_price_volume: u64,
}

impl AveragePrice {
    pub fn total_volume(&self) -> u64 {
        self.high_price_volume + self.low_price_volume
    }
}

/// A full `/5m` or `/1h` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AverageSnapshot {
    /// Start of the averaging window, unix seconds.
    pub timestamp: Option<i64>,
    pub data: HashMap<u32, AveragePrice>,
}

#[derive(Deserialize)]
struct DataWrapper<T> {
    data: T,
}

#[derive(Debug, Clone)]
pub struct PricesClient {
    http: reqwest::Client,
    base: String,
}

impl PricesClient {
    pub fn new(http: reqwest::Client) -> Self {
        Self::with_base(http, DEFAULT_BASE)
    }

    pub fn with_base(http: reqwest::Client, base: impl Into<String>) -> Self {
        Self {
            http,
            base: base.into().trim_end_matches('/').to_string(),
        }
    }

    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.get(format!("{}/{path}", self.base))
    }

    /// Metadata for every tradeable item. Changes rarely; cache for a day.
    pub async fn mapping(&self) -> Result<Vec<ItemMapping>> {
        get_json(self.get("mapping")).await
    }

    /// Latest trade for every item.
    pub async fn latest(&self) -> Result<HashMap<u32, LatestPrice>> {
        Ok(get_json::<DataWrapper<_>>(self.get("latest")).await?.data)
    }

    /// 5-minute averages and volume for every item.
    pub async fn five_minute(&self) -> Result<AverageSnapshot> {
        get_json(self.get("5m")).await
    }

    /// 1-hour averages and volume for every item.
    pub async fn one_hour(&self) -> Result<AverageSnapshot> {
        get_json(self.get("1h")).await
    }
}

/// Rank items by how well their name matches `query`: exact match first,
/// then prefix, then word prefix, then substring; shorter names win ties.
pub fn search_items<'a>(
    items: &'a [ItemMapping],
    query: &str,
    limit: usize,
) -> Vec<&'a ItemMapping> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u8, &ItemMapping)> = items
        .iter()
        .filter_map(|item| {
            let name = item.name.to_lowercase();
            let score = if name == q {
                0
            } else if name.starts_with(&q) {
                1
            } else if name.split([' ', '(', '-']).any(|w| w.starts_with(&q)) {
                2
            } else if name.contains(&q) {
                3
            } else {
                return None;
            };
            Some((score, item))
        })
        .collect();
    scored.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.name.len().cmp(&b.1.name.len()))
            .then_with(|| a.1.name.cmp(&b.1.name))
    });
    scored.into_iter().take(limit).map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32, name: &str) -> ItemMapping {
        ItemMapping {
            id,
            name: name.into(),
            examine: None,
            members: true,
            lowalch: None,
            highalch: None,
            limit: None,
            value: None,
            icon: None,
        }
    }

    #[test]
    fn search_prefers_exact_then_prefix() {
        let items = vec![
            item(1, "Abyssal whip (or)"),
            item(2, "Volcanic abyssal whip"),
            item(3, "Abyssal whip"),
            item(4, "Abyssal dagger"),
        ];
        let names: Vec<_> = search_items(&items, "abyssal whip", 10)
            .into_iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(names, vec![3, 1, 2]);
        assert_eq!(search_items(&items, "whip", 1)[0].id, 3);
        assert!(search_items(&items, "   ", 10).is_empty());
    }
}
