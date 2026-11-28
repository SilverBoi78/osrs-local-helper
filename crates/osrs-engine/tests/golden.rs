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

// ---- Training that pays for itself ----

fn recipes() -> Vec<osrs_engine::training::Recipe> {
    #[derive(serde::Deserialize)]
    struct Bucket {
        bucket: Vec<Row>,
    }
    #[derive(serde::Deserialize)]
    struct Row {
        page_name: String,
        production_json: String,
    }
    // A hand-written stand-in for the wiki's recipe table (which is
    // downloaded on the player's computer, never stored here).
    let rows: Bucket = serde_json::from_str(&read("tests/fixtures/recipes_bucket.json")).unwrap();
    rows.bucket
        .into_iter()
        .filter_map(|r| {
            osrs_engine::training::Recipe::from_wiki(&osrs_data::WikiRecipe {
                page: r.page_name,
                data: serde_json::from_str(&r.production_json).unwrap(),
            })
        })
        .collect()
}

fn training(
    account: &Account,
    skill: Option<&str>,
    goal: osrs_engine::training::Goal,
    loss: f64,
) -> String {
    use osrs_engine::training::{Query, TrainingOption, rank};
    let report = rank(
        &recipes(),
        account,
        &prices(),
        &GeTax::default(),
        &Query {
            skill: skill.map(str::to_string),
            goal,
            max_loss_per_xp: loss,
            lookahead_levels: 5,
        },
    );
    let row = |o: &TrainingOption| {
        format!(
            "  {:<18} {:<9} lvl {:>2}  {:>+6.1} gp/xp  {:>8} gp/h  {:>7} xp/h{}{}\n",
            o.name,
            o.skill,
            o.level,
            o.gp_per_xp,
            o.gp_per_hour
                .map(|g| gp(g.round() as i64))
                .unwrap_or("?".into()),
            o.xp_per_hour
                .map(|x| gp(x.round() as i64))
                .unwrap_or("?".into()),
            o.limited_by
                .as_ref()
                .map(|l| format!("  [{l}]"))
                .unwrap_or_default(),
            o.missing
                .as_ref()
                .map(|m| format!("  needs {m}"))
                .unwrap_or_default(),
        )
    };
    let mut out = format!("OPTIONS ({})\n", report.options.len());
    report.options.iter().for_each(|o| out.push_str(&row(o)));
    out.push_str(&format!("UNLOCKS SOON ({})\n", report.unlocks_soon.len()));
    report
        .unlocks_soon
        .iter()
        .for_each(|o| out.push_str(&row(o)));
    out.push_str(&format!(
        "considered {} · not tradeable {} · no market {} · too costly {}\n",
        report.considered, report.not_tradeable, report.no_market, report.too_costly
    ));
    out
}

#[test]
fn mid_level_main_training() {
    use osrs_engine::training::Goal;
    let p = player("tests/fixtures/hiscores_mid_main.json");
    let account = Account::new(&p, None, true);
    let mut out = String::new();
    out.push_str("== every skill, break even, by profit\n");
    out.push_str(&training(&account, None, Goal::Profit, 0.0));
    out.push_str("== every skill, up to 5 gp/xp loss, by xp\n");
    out.push_str(&training(&account, None, Goal::Xp, 5.0));
    out.push_str("== fletching only\n");
    out.push_str(&training(&account, Some("Fletching"), Goal::Profit, 0.0));
    insta::assert_snapshot!("mid_main_training", out);
}

// ---- Boss readiness ----

fn readiness_report(account: &Account, kills: &dyn Fn(&str) -> Option<u64>) -> String {
    use osrs_engine::bosses::{bosses, readiness};
    let mut out = String::new();
    for b in bosses().unwrap() {
        let r = readiness(&b, account, kills(&b.kill_count), None);
        let gaps: Vec<String> = r
            .level_gaps
            .iter()
            .map(|g| match g.have {
                Some(h) => format!("+{} {}", g.recommended - h, g.skill),
                None => format!("{} unknown", g.skill),
            })
            .collect();
        out.push_str(&format!(
            "{:<20} {:<8} {:<7} kc {:<5} missing [{}] unconfirmed [{}] gaps [{}]\n",
            b.name,
            format!("{:?}", r.verdict),
            r.style
                .map(|s| format!("{s:?}"))
                .unwrap_or_else(|| "-".into()),
            r.kills.map(|k| k.to_string()).unwrap_or_else(|| "-".into()),
            r.missing.join("; "),
            r.unconfirmed.join("; "),
            gaps.join(", ")
        ));
    }
    out
}

#[test]
fn boss_readiness_for_each_fixture_account() {
    let kc = |p: &osrs_data::Player| {
        let p = p.clone();
        move |name: &str| {
            p.activities
                .iter()
                .find(|a| a.name == name)
                .and_then(|a| a.score)
        }
    };
    let maxed = player("../osrs-data/tests/fixtures/hiscores_lynx_titan.json");
    let mid = player("tests/fixtures/hiscores_mid_main.json");
    let fresh = player("../osrs-data/tests/fixtures/hiscores_fresh.json");
    let mut out = String::new();
    out.push_str("== maxed, WikiSync\n");
    out.push_str(&readiness_report(
        &Account::new(
            &maxed,
            Some(&sync("tests/fixtures/wikisync_maxed.json")),
            true,
        ),
        &kc(&maxed),
    ));
    out.push_str("== mid-level main, WikiSync\n");
    out.push_str(&readiness_report(
        &Account::new(
            &mid,
            Some(&sync("../osrs-data/tests/fixtures/wikisync_mid_main.json")),
            true,
        ),
        &kc(&mid),
    ));
    out.push_str("== mid-level main, no WikiSync\n");
    out.push_str(&readiness_report(
        &Account::new(&mid, None, true),
        &kc(&mid),
    ));
    out.push_str("== fresh free-to-play\n");
    out.push_str(&readiness_report(
        &Account::new(&fresh, None, false),
        &kc(&fresh),
    ));
    insta::assert_snapshot!("boss_readiness", out);
}
