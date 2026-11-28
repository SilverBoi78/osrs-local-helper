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

    /// The 5-minute block starting at `timestamp` (unix seconds, a multiple
    /// of 300), for building a rolling average.
    pub async fn five_minute_at(&self, timestamp: i64) -> Result<AverageSnapshot> {
        let ts = timestamp.to_string();
        get_json(self.get("5m").query(&[("timestamp", ts.as_str())])).await
    }

    /// 1-hour averages and volume for every item. The API publishes these
    /// once an hour, so the newest block can be up to two hours old; prefer
    /// a rolling average built with [`AverageSnapshot::combine`].
    pub async fn one_hour(&self) -> Result<AverageSnapshot> {
        get_json(self.get("1h")).await
    }
}

impl AverageSnapshot {
    /// Merge consecutive blocks (say, twelve 5-minute blocks) into one
    /// volume-weighted average. The result's timestamp is the earliest
    /// block's start.
    pub fn combine(blocks: &[AverageSnapshot]) -> AverageSnapshot {
        #[derive(Default)]
        struct Sum {
            high: f64,
            high_vol: u64,
            low: f64,
            low_vol: u64,
        }
        let mut sums: HashMap<u32, Sum> = HashMap::new();
        for block in blocks {
            for (id, p) in &block.data {
                let s = sums.entry(*id).or_default();
                if let Some(h) = p.avg_high_price.filter(|_| p.high_price_volume > 0) {
                    s.high += h * p.high_price_volume as f64;
                    s.high_vol += p.high_price_volume;
                }
                if let Some(l) = p.avg_low_price.filter(|_| p.low_price_volume > 0) {
                    s.low += l * p.low_price_volume as f64;
                    s.low_vol += p.low_price_volume;
                }
            }
        }
        let data = sums
            .into_iter()
            .filter(|(_, s)| s.high_vol + s.low_vol > 0)
            .map(|(id, s)| {
                (
                    id,
                    AveragePrice {
                        avg_high_price: (s.high_vol > 0).then(|| s.high / s.high_vol as f64),
                        high_price_volume: s.high_vol,
                        avg_low_price: (s.low_vol > 0).then(|| s.low / s.low_vol as f64),
                        low_price_volume: s.low_vol,
                    },
                )
            })
            .collect();
        AverageSnapshot {
            timestamp: blocks.iter().filter_map(|b| b.timestamp).min(),
            data,
        }
    }
}

/// Rank items by how well their name matches `query`: exact match first,
/// then prefix, then every query word starting a name word in order (so
/// "nat rune" finds "Nature rune"), then substring. Shorter names win ties.
pub fn search_items<'a>(
    items: &'a [ItemMapping],
    query: &str,
    limit: usize,
) -> Vec<&'a ItemMapping> {
    let q = query.trim().to_lowercase();
    let q_words: Vec<&str> = q.split_whitespace().collect();
    if q_words.is_empty() {
        return Vec::new();
    }
    let found = rank_items(items, &q_words, limit);
    if !found.is_empty() {
        return found;
    }
    // "nature runes" -> "nature rune": try again with plurals made singular.
    let singular: Vec<&str> = q_words.iter().map(|w| singular(w)).collect();
    if singular != q_words {
        return rank_items(items, &singular, limit);
    }
    found
}

fn singular(word: &str) -> &str {
    if word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") {
        &word[..word.len() - 1]
    } else {
        word
    }
}

fn rank_items<'a>(
    items: &'a [ItemMapping],
    q_words: &[&str],
    limit: usize,
) -> Vec<&'a ItemMapping> {
    let q = q_words.join(" ");
    let mut scored: Vec<(u8, &ItemMapping)> = items
        .iter()
        .filter_map(|item| {
            let name = item.name.to_lowercase();
            let score = if name == q {
                0
            } else if name.starts_with(&q) {
                1
            } else if words_match_in_order(&name, q_words) {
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
            // Potions: "Saradomin brew(4)" before "(3)", "(2)", "(1)".
            .then_with(|| dose(&b.1.name).cmp(&dose(&a.1.name)))
            .then_with(|| a.1.name.cmp(&b.1.name))
    });
    scored.into_iter().take(limit).map(|(_, i)| i).collect()
}

/// The dose in a name like "Prayer potion(4)", if any.
fn dose(name: &str) -> Option<u8> {
    let inner = name.strip_suffix(')')?.rsplit_once('(')?.1;
    inner.parse().ok()
}

/// True when each query word is the start of a later word in `name`.
fn words_match_in_order(name: &str, query_words: &[&str]) -> bool {
    let mut name_words = name.split([' ', '(', ')', '-']).filter(|w| !w.is_empty());
    query_words
        .iter()
        .all(|q| name_words.any(|w| w.starts_with(q)))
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
    fn blocks_combine_weighted_by_volume() {
        let block = |ts, high: Option<f64>, hv, low: Option<f64>, lv| AverageSnapshot {
            timestamp: Some(ts),
            data: HashMap::from([(
                1,
                AveragePrice {
                    avg_high_price: high,
                    high_price_volume: hv,
                    avg_low_price: low,
                    low_price_volume: lv,
                },
            )]),
        };
        let hour = AverageSnapshot::combine(&[
            block(600, Some(100.0), 3, Some(90.0), 1),
            block(300, Some(120.0), 1, None, 0),
            block(900, None, 0, None, 0),
        ]);
        let p = hour.data[&1];
        assert_eq!(p.avg_high_price, Some(105.0), "(100*3 + 120*1) / 4");
        assert_eq!(p.high_price_volume, 4);
        assert_eq!(p.avg_low_price, Some(90.0));
        assert_eq!(hour.timestamp, Some(300));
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

    #[test]
    fn search_handles_shorthand_words() {
        let items = vec![
            item(561, "Nature rune"),
            item(2, "Rune platebody"),
            item(5, "Saradomin brew(1)"),
            item(3, "Saradomin brew(4)"),
            item(4, "Super restore(4)"),
        ];
        assert_eq!(search_items(&items, "nat rune", 5)[0].id, 561);
        assert_eq!(search_items(&items, "  sara   brew ", 5)[0].id, 3);
        assert_eq!(search_items(&items, "sup res", 5)[0].id, 4);
        assert_eq!(search_items(&items, "nature runes", 5)[0].id, 561);
        assert_eq!(search_items(&items, "rune platebodies", 5).len(), 0);
        // Word order matters, so this doesn't match "Nature rune".
        assert!(search_items(&items, "rune nat", 5).is_empty());
    }
}
