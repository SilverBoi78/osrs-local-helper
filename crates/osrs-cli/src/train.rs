//! `osrs train`: train a skill without losing money.

use anyhow::{Result, bail};
use comfy_table::{Cell, CellAlignment, Table, presets::UTF8_BORDERS_ONLY};
use osrs_engine::training::{Goal, Query, TrainingOption};
use osrs_store::{Hub, Refresh, describe_age, now};
use osrs_tools::format::gp;
use osrs_tools::training::{skill_name, training_report};

pub struct Args {
    pub skill: Option<String>,
    pub xp: bool,
    pub loss: f64,
    pub all: bool,
    pub refresh: bool,
}

fn per_hour(v: Option<f64>) -> String {
    v.map(|v| gp(v.round() as i64))
        .unwrap_or_else(|| "varies".into())
}

fn table(rows: &[TrainingOption], show_skill: bool, last: &str) -> Table {
    let mut t = Table::new();
    let mut header = vec![
        "#",
        "Make",
        "Lvl",
        "GP/XP",
        "Profit each",
        "XP/hr",
        "GP/hr",
        last,
    ];
    if show_skill {
        header.insert(2, "Skill");
    }
    t.load_style(UTF8_BORDERS_ONLY).set_header(header);
    for (i, o) in rows.iter().enumerate() {
        let right = |s: String| Cell::new(s).set_alignment(CellAlignment::Right);
        let mut note = o.missing.clone().unwrap_or_else(|| {
            let mut parts: Vec<String> = Vec::new();
            if let Some(f) = &o.facility {
                parts.push(f.clone());
            }
            parts.extend(o.also_needs.iter().cloned());
            parts.join(", ")
        });
        if !o.warnings.is_empty() {
            note.push_str(" ⚠");
        }
        let mut row = vec![
            right((i + 1).to_string()),
            Cell::new(&o.name),
            right(o.level.to_string()),
            right(format!("{:+.1}", o.gp_per_xp)),
            right(gp(o.profit_per_action.round() as i64)),
            right(per_hour(o.xp_per_hour)),
            right(per_hour(o.gp_per_hour)),
            Cell::new(note),
        ];
        if show_skill {
            row.insert(2, Cell::new(&o.skill));
        }
        t.add_row(row);
    }
    t
}

pub async fn train(hub: &Hub, name: &str, members: bool, args: Args) -> Result<()> {
    let skill = match &args.skill {
        Some(s) => match skill_name(s) {
            Some(skill) => Some(skill.to_string()),
            None => bail!("\"{s}\" isn't a skill"),
        },
        None => None,
    };
    let query = Query {
        skill: skill.clone(),
        goal: if args.xp { Goal::Xp } else { Goal::Profit },
        max_loss_per_xp: args.loss.max(0.0),
        lookahead_levels: 5,
    };
    if hub.recipes_local()?.is_none() {
        eprintln!("Downloading recipes from the wiki (first time only)…");
    }
    let refresh = if args.refresh {
        Refresh::Force
    } else {
        Refresh::IfStale
    };
    let view = training_report(hub, name, members, &query, refresh).await?;
    let r = &view.report;

    let what = match (&view.skill, view.level) {
        (Some(s), Some(l)) => format!("{s} (you're level {l})"),
        (Some(s), None) => format!("{s} (level unknown)"),
        (None, _) => "every skill".into(),
    };
    let rule = if query.max_loss_per_xp > 0.0 {
        format!("losing at most {} gp per XP", query.max_loss_per_xp)
    } else {
        "without losing money".into()
    };
    println!("Training {what} {rule}, for {}\n", view.player);

    let show = if args.all { r.options.len() } else { 12 };
    if r.options.is_empty() {
        println!("Nothing you can make right now pays for itself at today's prices.");
        if query.max_loss_per_xp == 0.0 {
            println!("Try allowing a small loss, e.g. `--loss 2` (2 gp per XP).");
        }
    } else {
        println!(
            "{}",
            table(
                &r.options[..show.min(r.options.len())],
                view.skill.is_none(),
                "Needs"
            )
        );
        if r.options.len() > show {
            println!("  …and {} more (--all to see them)", r.options.len() - show);
        }
    }
    if !r.unlocks_soon.is_empty() {
        println!("\nUnlocks soon");
        println!(
            "{}",
            table(
                &r.unlocks_soon[..r.unlocks_soon.len().min(5)],
                view.skill.is_none(),
                "Still needs"
            )
        );
    }
    println!(
        "\nGP/XP of 0 or more means the training pays for itself. Materials bought and products sold \
         on the GE (after tax); XP and GP per hour are estimates including bank trips."
    );
    println!(
        "Prices {}, {} recipes from the wiki ({}).{}",
        describe_age(view.prices_fetched_at, now()),
        view.recipes,
        describe_age(view.recipes_fetched_at, now()),
        if r.unknown_levels.is_empty() {
            String::new()
        } else {
            format!(
                " Skipped recipes needing {}: level unknown.",
                r.unknown_levels.join(", ")
            )
        }
    );
    Ok(())
}
