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
    /// What you'd pay to buy one now: the higher of the last instant buy
    /// and last hour's average.
    pub buy: Option<f64>,
    /// What you'd get selling one now (before tax).
    pub sell: Option<f64>,
    /// What a buy offer usually fills at (around the instant-sell price).
    pub offer_buy: Option<f64>,
    /// What a sell offer usually fills at (around the instant-buy price).
    pub offer_sell: Option<f64>,
    /// Items traded in the last hour, both sides.
    pub hour_volume: Option<u64>,
    /// GE buy limit per 4 hours.
    pub limit: Option<u32>,
    pub members: bool,
}

fn pick(a: Option<f64>, b: Option<f64>, f: fn(f64, f64) -> f64) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(f(a, b)),
        (a, b) => a.or(b),
    }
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
                let avg_high = h.and_then(|h| h.avg_high_price);
                let avg_low = h.and_then(|h| h.avg_low_price);
                let last_high = l.and_then(|l| l.high).map(|v| v as f64);
                let last_low = l.and_then(|l| l.low).map(|v| v as f64);
                // Cautious instant prices, so a thin margin is never
                // overstated: pay the higher of the last trade and the
                // hour's average, receive the lower.
                let buy = pick(avg_high, last_high, f64::max).or(last_low);
                let sell = pick(avg_low, last_low, f64::min).or(last_high);
                let price = ItemPrice {
                    id: item.id,
                    name: item.name.clone(),
                    buy,
                    sell,
                    // With patient GE offers you buy near the instant-sell
                    // price and sell near the instant-buy price.
                    offer_buy: avg_low.or(last_low),
                    offer_sell: avg_high.or(last_high),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instant_prices_are_cautious_and_offers_are_patient() {
        // Uncut jade, as traded on 27 Nov 2026: last trades 67 / 49,
        // last hour's averages 72.23 / 60.27.
        let mapping = vec![ItemMapping {
            id: 1627,
            name: "Uncut jade".into(),
            examine: None,
            members: false,
            lowalch: None,
            highalch: None,
            limit: Some(10_000),
            value: None,
            icon: None,
        }];
        let latest = HashMap::from([(
            1627,
            LatestPrice {
                high: Some(67),
                high_time: None,
                low: Some(49),
                low_time: None,
            },
        )]);
        let hour = HashMap::from([(
            1627,
            AveragePrice {
                avg_high_price: Some(72.23),
                high_price_volume: 4523,
                avg_low_price: Some(60.27),
                low_price_volume: 3198,
            },
        )]);
        let book = PriceBook::new(&mapping, &latest, &hour);
        let jade = book.get("uncut jade").unwrap();
        assert_eq!(jade.buy, Some(72.23), "pay the higher of 67 and 72.23");
        assert_eq!(jade.sell, Some(49.0), "receive the lower of 49 and 60.27");
        assert_eq!(jade.offer_buy, Some(60.27));
        assert_eq!(jade.offer_sell, Some(72.23));
    }
}
