//! Profit per hour, warnings, and the ranked report.
//!
//! GP/hr = (outputs x sell price - GE tax on them - inputs x buy price) per hour.

use serde::Serialize;

use super::model::{Flow, Intensity, Method};
use super::prices::PriceBook;
use super::requirements::{Account, Check, Checked, check_all};
use crate::ge::GeTax;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Every requirement is met.
    Available,
    /// Nothing is unmet, but some requirements can't be checked.
    Unconfirmed,
    /// At least one requirement is unmet.
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct Profit {
    pub gp_per_hour: i64,
    /// Outputs at sell price, before tax.
    pub revenue_per_hour: i64,
    pub tax_per_hour: i64,
    pub cost_per_hour: i64,
    /// Actions per hour the hourly figures use: the guide's rate, or less
    /// when the GE can't keep up.
    pub actions_per_hour: f64,
    /// Why the rate is below the guide's: "GE buy limit" or "market".
    pub limited_by: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct Evaluation {
    pub method: Method,
    pub status: Status,
    pub requirements: Vec<Checked>,
    pub recommended: Vec<Checked>,
    /// `None` when an input has no price, so the result can't be trusted.
    pub profit: Option<Profit>,
    /// Items with no price. Missing outputs are left out of the total.
    pub missing_prices: Vec<String>,
    /// Market problems: thin volume, GE buy limits.
    pub warnings: Vec<String>,
    /// For locked methods that are close: what's left, e.g. "3 more Fishing levels".
    pub nearly: Option<String>,
    /// One line on why this fits the account, e.g. "you have 85 Fishing".
    pub why: String,
    /// What one action costs and earns, item by item ("each hide: buy a
    /// hide for 2,097, pay 20 to tan it, sell the leather for 2,400").
    pub each: Vec<Line>,
}

/// One item's part in one action.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct Line {
    pub item: String,
    pub kind: LineKind,
    /// How many per action (can be a fraction: one potion per 26 hides).
    pub quantity: f64,
    /// Price each, before tax.
    pub price: f64,
    /// GE tax each, for things you sell.
    pub tax: f64,
    /// Effect on profit per action: negative for costs.
    pub total: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LineKind {
    /// Bought on the GE.
    Buy,
    /// Paid in coins (a tanner, a furnace).
    Fee,
    /// Sold on the GE.
    Sell,
    /// Counted at a fixed value rather than a GE price.
    Value,
}

impl Evaluation {
    pub fn gp_per_hour(&self) -> Option<i64> {
        self.profit.map(|p| p.gp_per_hour)
    }

    pub fn why(&self) -> String {
        self.why.clone()
    }
}

/// One line on why a method fits, e.g. "you have 85 Fishing · Lunar Diplomacy?".
fn why_line(method: &Method, requirements: &[Checked]) -> String {
    let met: Vec<&str> = requirements
        .iter()
        .filter(|c| c.check.is_met())
        .map(|c| c.label.as_str())
        .collect();
    let open: Vec<String> = requirements
        .iter()
        .filter_map(|c| match &c.check {
            Check::Unknown { .. } => Some(format!("{}?", c.label)),
            Check::Unmet { missing, .. } => Some(format!("needs {missing}")),
            Check::Met => None,
        })
        .collect();
    let mut parts: Vec<String> = Vec::new();
    if method.requires.is_empty() {
        parts.push("no requirements".into());
    } else if !met.is_empty() {
        // Keep it to one readable line: the first few, then a count.
        let shown = met.len().min(3);
        let mut text = format!("you have {}", met[..shown].join(", "));
        if met.len() > shown {
            text.push_str(&format!(" +{} more", met.len() - shown));
        }
        parts.push(text);
    }
    parts.extend(open);
    parts.join(" · ")
}

/// How large a share of last hour's trading a method may need before we warn.
const VOLUME_SHARE: f64 = 0.5;

#[allow(clippy::too_many_arguments)]
fn price_flows(
    flows: &[Flow],
    method: &Method,
    prices: &PriceBook,
    selling: bool,
    tax: &GeTax,
    missing: &mut Vec<String>,
    warnings: &mut Vec<String>,
    lines: &mut Vec<Line>,
) -> (f64, f64) {
    let mut total = 0.0;
    let mut taxes = 0.0;
    let per_action = |qty: f64| {
        if method.actions_per_hour > 0.0 {
            qty / method.actions_per_hour
        } else {
            0.0
        }
    };
    let sign = if selling { 1.0 } else { -1.0 };
    for flow in flows {
        let qty = flow.quantity_per_hour(method.actions_per_hour);
        if qty <= 0.0 {
            continue;
        }
        let coins = flow.item.eq_ignore_ascii_case("coins");
        if let Some(value) = flow.value.or(coins.then_some(1.0)) {
            total += qty * value;
            let q = per_action(qty);
            lines.push(Line {
                item: flow.item.clone(),
                kind: if coins && !selling {
                    LineKind::Fee
                } else {
                    LineKind::Value
                },
                quantity: q,
                price: value,
                tax: 0.0,
                total: sign * q * value,
            });
            continue;
        }
        let Some(item) = prices.get(&flow.item) else {
            missing.push(flow.item.clone());
            continue;
        };
        let price = if selling { item.sell } else { item.buy };
        let Some(price) = price else {
            missing.push(flow.item.clone());
            continue;
        };
        total += qty * price;
        let tax_each = if selling {
            tax.tax_on(price.round() as u64) as f64
        } else {
            0.0
        };
        let q = per_action(qty);
        lines.push(Line {
            item: item.name.clone(),
            kind: if selling {
                LineKind::Sell
            } else {
                LineKind::Buy
            },
            quantity: q,
            price,
            tax: tax_each,
            total: sign * q * (price - tax_each),
        });
        if selling {
            taxes += qty * tax.tax_on(price.round() as u64) as f64;
            if let Some(volume) = item.hour_volume
                && qty >= 1.0
                && qty > volume as f64 * VOLUME_SHARE
            {
                warnings.push(format!(
                    "Sells about {} {} an hour, but only {} traded last hour",
                    qty.round(),
                    item.name,
                    volume
                ));
            }
        } else if let Some(limit) = item.limit
            && qty * 4.0 > limit as f64
        {
            let hours = limit as f64 / qty;
            warnings.push(if hours >= 1.0 {
                format!(
                    "Uses about {} {} an hour; the GE buy limit ({} per 4 hours) covers about {:.1} hours, then you wait for it to reset",
                    qty.round(),
                    item.name,
                    limit,
                    hours
                )
            } else {
                format!(
                    "Uses about {} {} an hour, more than the GE buy limit ({} per 4 hours), so the hourly profit is lower",
                    qty.round(),
                    item.name,
                    limit
                )
            });
        }
    }
    (total, taxes)
}

/// Check requirements and work out profit for one method.
pub fn evaluate(method: &Method, account: &Account, prices: &PriceBook, tax: &GeTax) -> Evaluation {
    let requirements = check_all(&method.requires, account);
    let recommended = check_all(&method.recommended, account);

    let status = if requirements.iter().all(|c| c.check.is_met()) {
        Status::Available
    } else if requirements
        .iter()
        .any(|c| matches!(c.check, Check::Unmet { .. }))
    {
        Status::Locked
    } else {
        Status::Unconfirmed
    };

    let mut missing_in = Vec::new();
    let mut missing_out = Vec::new();
    let mut warnings = Vec::new();
    let mut each = Vec::new();
    let (cost, _) = price_flows(
        &method.inputs,
        method,
        prices,
        false,
        tax,
        &mut missing_in,
        &mut warnings,
        &mut each,
    );
    let (revenue, taxes) = price_flows(
        &method.outputs,
        method,
        prices,
        true,
        tax,
        &mut missing_out,
        &mut warnings,
        &mut each,
    );
    // You can only do as many actions as the GE lets you buy supplies for
    // and sell the results into. A buy limit (per 4 hours) can all be used
    // in the first hour, so it only lowers the hourly rate when it can't
    // cover one hour; selling more than about half of an hour's trading
    // would crash the price. Scale the hour down to what's doable.
    let mut rate = method.actions_per_hour;
    let mut limited_by = None;
    for line in &each {
        let Some(item) = prices.get(&line.item) else {
            continue;
        };
        if line.quantity <= 0.0 {
            continue;
        }
        let cap = match line.kind {
            LineKind::Buy => item
                .limit
                .map(|l| (l as f64 / line.quantity, "GE buy limit")),
            LineKind::Sell => item
                .hour_volume
                .filter(|_| line.quantity >= 1.0)
                .map(|v| (v as f64 * VOLUME_SHARE / line.quantity, "market")),
            _ => None,
        };
        if let Some((cap, why)) = cap
            && cap < rate
        {
            rate = cap;
            limited_by = Some(why);
        }
    }
    let scale = if method.actions_per_hour > 0.0 {
        rate / method.actions_per_hour
    } else {
        1.0
    };
    let profit = missing_in.is_empty().then(|| Profit {
        gp_per_hour: ((revenue - taxes - cost) * scale).round() as i64,
        revenue_per_hour: (revenue * scale).round() as i64,
        tax_per_hour: (taxes * scale).round() as i64,
        cost_per_hour: (cost * scale).round() as i64,
        actions_per_hour: rate,
        limited_by,
    });

    let nearly = (status == Status::Locked)
        .then(|| nearly_unlocked(&requirements))
        .flatten();
    let why = why_line(method, &requirements);

    Evaluation {
        why,
        method: method.clone(),
        status,
        requirements,
        recommended,
        profit,
        missing_prices: missing_in.into_iter().chain(missing_out).collect(),
        warnings,
        nearly,
        each,
    }
}

/// Close enough to list: at most 5 skill levels short in total, or exactly
/// one quest away, and nothing unknown.
fn nearly_unlocked(checks: &[Checked]) -> Option<String> {
    if checks
        .iter()
        .any(|c| matches!(c.check, Check::Unknown { .. }))
    {
        return None;
    }
    let unmet: Vec<&Check> = checks
        .iter()
        .map(|c| &c.check)
        .filter(|c| !c.is_met())
        .collect();
    let levels: Option<u32> = unmet
        .iter()
        .map(|c| match c {
            Check::Unmet {
                levels_short: Some(n),
                ..
            } => Some(*n),
            _ => None,
        })
        .sum();
    let quests = unmet
        .iter()
        .filter(|c| matches!(c, Check::Unmet { quest: true, .. }))
        .count();
    let close = matches!(levels, Some(n) if n <= 5) || (quests == 1 && unmet.len() == 1);
    close.then(|| {
        unmet
            .iter()
            .filter_map(|c| match c {
                Check::Unmet { missing, .. } => Some(missing.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" and ")
    })
}

/// Which methods to consider.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Only methods at or below this intensity (e.g. Low for AFK only).
    pub max_intensity: Option<Intensity>,
    /// Only methods earning at least this much.
    pub min_gp_per_hour: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct Report {
    /// Can do right now, best first.
    pub available: Vec<Evaluation>,
    /// Probably can do, but some requirements couldn't be checked.
    pub unconfirmed: Vec<Evaluation>,
    /// Locked, but close.
    pub nearly: Vec<Evaluation>,
    /// Methods considered (after the members and intensity filters).
    pub considered: usize,
    /// Doable but losing money at today's prices.
    pub unprofitable: usize,
    /// Left out because an input has no price.
    pub no_price: usize,
}

pub fn rank(
    methods: &[Method],
    account: &Account,
    prices: &PriceBook,
    tax: &GeTax,
    filter: &Filter,
) -> Report {
    let mut report = Report {
        available: Vec::new(),
        unconfirmed: Vec::new(),
        nearly: Vec::new(),
        considered: 0,
        unprofitable: 0,
        no_price: 0,
    };
    for method in methods {
        if method.members && !account.members {
            continue;
        }
        if filter
            .max_intensity
            .is_some_and(|max| method.intensity > max)
        {
            continue;
        }
        report.considered += 1;
        let eval = evaluate(method, account, prices, tax);
        let Some(gp) = eval.gp_per_hour() else {
            report.no_price += 1;
            continue;
        };
        if filter.min_gp_per_hour.is_some_and(|min| gp < min) && gp > 0 {
            continue;
        }
        match eval.status {
            Status::Available | Status::Unconfirmed if gp <= 0 => report.unprofitable += 1,
            Status::Available => report.available.push(eval),
            Status::Unconfirmed => report.unconfirmed.push(eval),
            Status::Locked if eval.nearly.is_some() && gp > 0 => report.nearly.push(eval),
            Status::Locked => {}
        }
    }
    let by_gp = |a: &Evaluation, b: &Evaluation| {
        b.gp_per_hour()
            .cmp(&a.gp_per_hour())
            .then_with(|| a.method.name.cmp(&b.method.name))
    };
    report.available.sort_by(by_gp);
    report.unconfirmed.sort_by(by_gp);
    report.nearly.sort_by(by_gp);
    report
}
