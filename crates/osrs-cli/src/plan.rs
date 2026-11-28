//! `osrs plan`: three ways from your current level to a target.

use anyhow::Result;
use comfy_table::{Cell, CellAlignment, Table, presets::UTF8_BORDERS_ONLY};
use osrs_engine::planner::Plan;
use osrs_store::Hub;
use osrs_tools::format::{gp, thousands};
use osrs_tools::plan::training_plan;

fn route(plan: &Plan) -> String {
    plan.segments
        .iter()
        .map(|s| {
            let name = s
                .method
                .as_ref()
                .map(|m| m.name.as_str())
                .unwrap_or("no method in the data");
            format!("{name} ({}–{})", s.from_level, s.to_level)
        })
        .collect::<Vec<_>>()
        .join(" → ")
}

fn hours(h: f64) -> String {
    if h < 1.0 {
        format!("{:.0} min", h * 60.0)
    } else {
        format!("{h:.1} h")
    }
}

pub async fn plan(hub: &Hub, name: &str, members: bool, skill: &str, target: u32) -> Result<()> {
    let view = training_plan(hub, name, members, skill, target).await?;
    println!(
        "{} {}: level {} → {} ({} XP to go{})\n",
        view.player,
        view.skill,
        view.current_level,
        view.target_level,
        thousands(view.xp_needed),
        if view.xp_estimated {
            ", estimated from WikiSync"
        } else {
            ""
        }
    );
    if view.methods == 0 {
        println!("No training methods for {} in the data yet.", view.skill);
        println!("Contributions welcome: see data/training/README.md.");
        return Ok(());
    }
    let mut t = Table::new();
    t.load_style(UTF8_BORDERS_ONLY)
        .set_header(vec!["Plan", "Time", "GP", "Route"]);
    for (label, p) in [
        ("Fastest", &view.fastest),
        ("Cheapest", &view.cheapest),
        ("Most AFK", &view.afk),
    ] {
        let time = if p.incomplete {
            format!("{} + gaps", hours(p.hours))
        } else {
            hours(p.hours)
        };
        t.add_row(vec![
            Cell::new(label),
            Cell::new(time).set_alignment(CellAlignment::Right),
            Cell::new(gp(p.gp.round() as i64)).set_alignment(CellAlignment::Right),
            Cell::new(route(p)),
        ]);
    }
    println!("{t}");
    for u in &view.unlocks {
        println!(
            "  {} more level{} unlocks {} ({} XP/h, vs {} now)",
            u.levels_away,
            if u.levels_away == 1 { "" } else { "s" },
            u.method.name,
            gp(u.xp_per_hour.round() as i64),
            gp(u.best_now_xp_per_hour.round() as i64)
        );
    }
    if !view.excluded.is_empty() {
        let list: Vec<String> = view
            .excluded
            .iter()
            .map(|e| format!("{} ({})", e.name, e.reason))
            .collect();
        println!("  Left out: {}", list.join("; "));
    }
    println!(
        "\nRates from the wiki's training guides (with the gear they assume) and live-priced recipes. \
         GP is profit (+) or cost (−) at today's prices."
    );
    Ok(())
}
