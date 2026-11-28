//! `osrs money` and `osrs data update`.

use anyhow::Result;
use comfy_table::{Cell, CellAlignment, Table, presets::UTF8_BORDERS_ONLY};
use osrs_engine::money::{Evaluation, Filter, Intensity};
use osrs_store::{Hub, Origin, Refresh, describe_age, now};
use osrs_tools::money::{MoneyOptions, money_report};

pub struct Args {
    pub afk: bool,
    pub min: Option<i64>,
    pub all: bool,
    pub refresh: bool,
}

fn gp(n: i64) -> String {
    let neg = n < 0;
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if neg { format!("-{out}") } else { out }
}

fn table(rows: &[Evaluation], last: &str, extra: impl Fn(&Evaluation) -> String) -> Table {
    let mut t = Table::new();
    t.load_style(UTF8_BORDERS_ONLY)
        .set_header(vec!["#", "Method", "GP/hr", "Effort", last]);
    for (i, e) in rows.iter().enumerate() {
        let mut why = extra(e);
        if !e.warnings.is_empty() {
            why.push_str(" ⚠");
        }
        t.add_row(vec![
            Cell::new(i + 1).set_alignment(CellAlignment::Right),
            Cell::new(match e.method.source {
                osrs_engine::money::Source::Wiki => format!("{} *", e.method.name),
                osrs_engine::money::Source::Curated => e.method.name.clone(),
            }),
            Cell::new(gp(e.gp_per_hour().unwrap_or(0))).set_alignment(CellAlignment::Right),
            Cell::new(format!("{:?}", e.method.intensity).to_lowercase()),
            Cell::new(why),
        ]);
    }
    t
}

pub async fn money(hub: &Hub, name: &str, members: bool, args: Args) -> Result<()> {
    let options = MoneyOptions {
        refresh: if args.refresh {
            Refresh::Force
        } else {
            Refresh::IfStale
        },
        filter: Filter {
            max_intensity: args.afk.then_some(Intensity::Low),
            min_gp_per_hour: args.min,
        },
        include_wiki: true,
    };
    let view = money_report(hub, name, members, &options).await?;
    let r = &view.report;
    let t = now();
    let limit = if args.all { usize::MAX } else { 15 };

    println!(
        "\nMoney makers for {}{}  ·  prices {}{}\n",
        view.player,
        if members { "" } else { " (free-to-play)" },
        describe_age(view.prices_fetched_at, t),
        if view.prices_origin == Origin::Stale {
            " (offline)"
        } else {
            ""
        },
    );

    if r.available.is_empty() {
        println!("Nothing you can confirm right now.");
    } else {
        let rows: Vec<_> = r.available.iter().take(limit).cloned().collect();
        println!("{}", table(&rows, "Why", Evaluation::why));
        if r.available.len() > rows.len() {
            println!(
                "…and {} more (--all to see them)",
                r.available.len() - rows.len()
            );
        }
    }

    if !r.unconfirmed.is_empty() {
        let rows: Vec<_> = r
            .unconfirmed
            .iter()
            .take(if args.all { usize::MAX } else { 5 })
            .cloned()
            .collect();
        println!("\nProbably available (couldn't check everything):");
        println!("{}", table(&rows, "Can't confirm", Evaluation::why));
    }

    if !r.nearly.is_empty() {
        let rows: Vec<_> = r
            .nearly
            .iter()
            .take(if args.all { usize::MAX } else { 5 })
            .cloned()
            .collect();
        println!("\nAlmost unlocked:");
        println!(
            "{}",
            table(&rows, "Still needed", |e| e
                .nearly
                .clone()
                .unwrap_or_default())
        );
    }

    println!();
    match &view.wikisync_synced_at {
        Some(at) => println!(
            "Quests and diaries from WikiSync (synced {}).",
            at.split('T').next().unwrap_or(at)
        ),
        None => println!(
            "Quests and diaries are unknown. Install the WikiSync plugin in RuneLite to share them:\n  https://oldschool.runescape.wiki/w/RS:SYNC"
        ),
    }
    if view.wiki_methods > 0 {
        println!(
            "{} hand-checked methods plus {} imported from the wiki ({}). * = imported; requirements read automatically, so double-check them.",
            view.curated_methods,
            view.wiki_methods,
            view.wiki_fetched_at
                .map(|f| describe_age(f, t))
                .unwrap_or_default()
        );
    } else {
        println!(
            "{} hand-checked methods. Run `osrs data update` to add the wiki's full guide list.",
            view.curated_methods
        );
    }
    if r.unprofitable > 0 {
        println!(
            "{} methods you can do are losing money at today's prices.",
            r.unprofitable
        );
    }
    println!("⚠ = check the market: thin volume or a GE buy limit. Details in the app.");
    Ok(())
}

pub async fn data_update(hub: &Hub) -> Result<()> {
    println!("Downloading the OSRS Wiki's money-making guides…");
    let guides = hub.update_money_guides().await?;
    let usable = guides
        .value
        .iter()
        .filter_map(osrs_engine::money::import::from_wiki)
        .count();
    println!(
        "Saved {} guides ({} can be ranked). Wiki content is CC BY-NC-SA 3.0 and stays on this computer.",
        guides.value.len(),
        usable
    );
    println!("Downloading the wiki's recipes (for `osrs train`)…");
    let recipes = hub.update_recipes().await?;
    let priced = recipes
        .value
        .iter()
        .filter_map(osrs_engine::training::Recipe::from_wiki)
        .count();
    println!(
        "Saved {} recipes ({priced} make something that can be priced).",
        recipes.value.len()
    );
    Ok(())
}
