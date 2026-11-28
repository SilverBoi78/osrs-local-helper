//! Prices a method is valued at.
//!
//! Inputs are bought at the instant-buy price and outputs sold at the
//! instant-sell price, both as one-hour averages when available (steadier than
//! the single latest trade), falling back to the latest trade.

use std::collections::HashMap;

use osrs_data::{AveragePrice, ItemMapping, LatestPrice};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ItemPrice {
    pub id: u32,
    pub name: String,
    /// What you'd pay to buy one now.
    pub buy: Option<f64>,
    /// What you'd get selling one now (before tax).
    pub sell: Option<f64>,
    /// Items traded in the last hour, both sides.
    pub hour_volume: Option<u64>,
    /// GE buy limit per 4 hours.
    pub limit: Option<u32>,
    pub members: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PriceBook {
    by_name: HashMap<String, ItemPrice>,
}

impl PriceBook {
    pub fn new(
        mapping: &[ItemMapping],
        latest: &HashMap<u32, LatestPrice>,
        hour: &HashMap<u32, AveragePrice>,
    ) -> Self {
        let by_name = mapping
            .iter()
            .map(|item| {
                let l = latest.get(&item.id);
                let h = hour.get(&item.id);
                let buy = h
                    .and_then(|h| h.avg_high_price)
                    .or_else(|| l.and_then(|l| l.high).map(|v| v as f64))
                    .or_else(|| l.and_then(|l| l.low).map(|v| v as f64));
                let sell = h
                    .and_then(|h| h.avg_low_price)
                    .or_else(|| l.and_then(|l| l.low).map(|v| v as f64))
                    .or_else(|| l.and_then(|l| l.high).map(|v| v as f64));
                let price = ItemPrice {
                    id: item.id,
                    name: item.name.clone(),
                    buy,
                    sell,
                    hour_volume: h.map(|h| h.total_volume()),
                    limit: item.limit,
                    members: item.members,
                };
                (item.name.to_lowercase(), price)
            })
            .collect();
        PriceBook { by_name }
    }

    pub fn get(&self, name: &str) -> Option<&ItemPrice> {
        self.by_name.get(&name.to_lowercase())
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}
