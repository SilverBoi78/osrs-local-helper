//! Golden tests: the ranked money report for fixture accounts at fixed
//! prices. If a change moves these, review the snapshot diff by hand.
//!
//! Prices are a recorded snapshot of the wiki's prices API (2026-11-27).

use std::collections::HashMap;

use osrs_data::{AveragePrice, ItemMapping, LatestPrice, Player, SyncData};
use osrs_engine::GeTax;
use osrs_engine::money::{self, Account, Filter, PriceBook, Report};

fn read(path: &str) -> String {
    std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn prices() -> PriceBook {
    #[derive(serde::Deserialize)]
    struct Data<T> {
        data: HashMap<u32, T>,
    }
    let mapping: Vec<ItemMapping> =
        serde_json::from_str(&read("tests/fixtures/prices_mapping.json")).unwrap();
    let latest: Data<LatestPrice> =
        serde_json::from_str(&read("tests/fixtures/prices_latest.json")).unwrap();
    let hour: Data<AveragePrice> =
        serde_json::from_str(&read("tests/fixtures/prices_1h.json")).unwrap();
    PriceBook::new(&mapping, &latest.data, &hour.data)
}

fn player(path: &str) -> Player {
    Player::from_hiscores_json(&read(path), "fixture").unwrap()
}

fn sync(path: &str) -> SyncData {
    SyncData::from_json(&read(path)).unwrap()
}

fn gp(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn render(report: &Report) -> String {
    let mut out = String::new();
    let mut section =
        |title: &str, list: &[money::Evaluation], extra: &dyn Fn(&money::Evaluation) -> String| {
            out.push_str(&format!("{title} ({})\n", list.len()));
            for e in list {
                out.push_str(&format!(
                    "  {:>12} gp/h  {} [{:?}] - {}{}\n",
                    gp(e.gp_per_hour().unwrap_or(0)),
                    e.method.name,
                    e.method.intensity,
                    extra(e),
                    if e.warnings.is_empty() {
                        String::new()
                    } else {
                        format!(" ⚠ {}", e.warnings.len())
                    }
                ));
            }
        };
    section("AVAILABLE", &report.available, &|e| e.why());
    section("UNCONFIRMED", &report.unconfirmed, &|e| e.why());
    section("NEARLY", &report.nearly, &|e| {
        e.nearly.clone().unwrap_or_default()
    });
    out.push_str(&format!(
        "considered {} · unprofitable {} · no price {}\n",
        report.considered, report.unprofitable, report.no_price
    ));
    out
}

fn report(account: &Account) -> String {
    let methods = money::curated().unwrap();
    render(&money::rank(
        &methods,
        account,
        &prices(),
        &GeTax::default(),
        &Filter::default(),
    ))
}

#[test]
fn maxed_account() {
    let p = player("../osrs-data/tests/fixtures/hiscores_lynx_titan.json");
    let account = Account::new(&p, Some(&sync("tests/fixtures/wikisync_maxed.json")), true);
    insta::assert_snapshot!("maxed", report(&account));
}

#[test]
fn mid_level_main_with_wikisync() {
    let p = player("tests/fixtures/hiscores_mid_main.json");
    let account = Account::new(
        &p,
        Some(&sync("../osrs-data/tests/fixtures/wikisync_mid_main.json")),
        true,
    );
    insta::assert_snapshot!("mid_main", report(&account));
}

#[test]
fn mid_level_main_without_wikisync() {
    let p = player("tests/fixtures/hiscores_mid_main.json");
    let account = Account::new(&p, None, true);
    insta::assert_snapshot!("mid_main_no_sync", report(&account));
}

#[test]
fn fresh_free_to_play_account() {
    let p = player("../osrs-data/tests/fixtures/hiscores_fresh.json");
    let account = Account::new(&p, None, false);
    insta::assert_snapshot!("fresh_f2p", report(&account));
}

/// Every GE-priced item in data/money must be a real item name.
#[test]
fn curated_item_names_exist() {
    let names: std::collections::HashSet<String> = read("tests/fixtures/item_names.txt")
        .lines()
        .map(str::to_lowercase)
        .collect();
    for m in money::curated().unwrap() {
        for f in m.inputs.iter().chain(&m.outputs) {
            if f.value.is_none() && !f.item.eq_ignore_ascii_case("coins") {
                assert!(
                    names.contains(&f.item.to_lowercase()),
                    "{}: unknown item \"{}\"",
                    m.id,
                    f.item
                );
            }
        }
    }
}
