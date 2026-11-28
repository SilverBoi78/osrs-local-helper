//! `osrs gear`, `osrs dps` and `osrs upgrades`.

use std::path::Path;

use anyhow::{Context as _, Result, bail};
use comfy_table::{Cell, CellAlignment, Table, presets::UTF8_BORDERS_ONLY};
use osrs_engine::dps::Slot;
use osrs_store::{Config, Hub};
use osrs_tools::format::gp;
use osrs_tools::gear::{
    Setup, best_setup, buffs_summary, class_named, find_item, load, slot_named, upgrades,
};

pub fn setup(config: &Config, on_task: bool) -> Result<Setup> {
    Ok(Setup {
        player: config
            .player
            .name
            .clone()
            .context("no player name set; run `osrs config player <name>`")?,
        members: config.player.is_member(),
        gear: config.gear.clone(),
        combat: config.combat.clone(),
        on_slayer_task: on_task,
        entered_levels: config.levels.clone(),
    })
}

pub async fn show(config: &Config, hub: &Hub) -> Result<()> {
    if config.gear.is_empty() {
        println!("No gear saved yet. Add some with `osrs gear set weapon \"abyssal whip\"`.");
        return Ok(());
    }
    let ctx = load(hub, &setup(config, false)?).await?;
    for slot in Slot::ALL {
        let name = ctx.gear.get(slot).map(|i| i.name.as_str()).unwrap_or("–");
        println!("  {:<7} {name}", format!("{slot:?}").to_lowercase());
    }
    let b = ctx.gear.bonuses();
    println!(
        "\n  Attack {:+}/{:+}/{:+} (stab/slash/crush) · Strength {:+} · Ranged {:+} (str {:+}) · Magic {:+} ({}% damage)",
        b.stab, b.slash, b.crush, b.strength, b.ranged, b.ranged_strength, b.magic, b.magic_damage
    );
    for name in &ctx.unknown_items {
        println!("  ⚠ \"{name}\" isn't in the wiki's equipment list; it's ignored.");
    }
    Ok(())
}

pub async fn set(
    config: &mut Config,
    path: &Path,
    hub: &Hub,
    slot: &str,
    item: &str,
) -> Result<()> {
    let Some(slot) = slot_named(slot) else {
        bail!(
            "\"{slot}\" isn't a gear slot (head, cape, neck, ammo, weapon, body, shield, legs, hands, feet, ring)"
        );
    };
    let equipment = osrs_engine::gear::equipment_from_wiki(&hub.equipment().await?.value);
    let Some(found) = find_item(&equipment, item) else {
        bail!("No equipment called \"{item}\" on the wiki");
    };
    if found.item.slot != slot {
        bail!(
            "{} goes in the {} slot, not {}",
            found.item.name,
            format!("{:?}", found.item.slot).to_lowercase(),
            format!("{slot:?}").to_lowercase()
        );
    }
    let key = |s: Slot| format!("{s:?}").to_lowercase();
    // A two-hander takes the shield off, and a shield takes off a two-hander.
    if found.item.two_handed {
        config.gear.remove(&key(Slot::Shield));
    }
    if slot == Slot::Shield
        && let Some(w) = config.gear.get(&key(Slot::Weapon))
        && find_item(&equipment, w).is_some_and(|e| e.item.two_handed)
    {
        config.gear.remove(&key(Slot::Weapon));
    }
    config.gear.insert(key(slot), found.item.name.clone());
    config.save(path)?;
    println!("{}: {}", key(slot), found.item.name);
    Ok(())
}

pub async fn dps(
    config: &Config,
    hub: &Hub,
    monster: &str,
    task: bool,
    with: &[String],
) -> Result<()> {
    let ctx = load(hub, &setup(config, task)?).await?;
    let m = ctx.monster(monster)?;
    let gear = ctx.with_items(with)?;
    let label = match &m.version {
        Some(v) => format!("{} ({v})", m.name),
        None => m.name.clone(),
    };
    println!(
        "{label}: {} HP, Defence {}, Magic {}\n",
        m.hitpoints, m.defence_level, m.magic_level
    );
    let styles = osrs_engine::dps::all_styles(&ctx.levels, &gear, &ctx.buffs, &m);
    let mut t = Table::new();
    t.load_style(UTF8_BORDERS_ONLY).set_header(vec![
        "Style",
        "Max hit",
        "Accuracy",
        "DPS",
        "Time to kill",
    ]);
    for d in &styles {
        let name = match &d.spell {
            Some(s) => format!("{} ({s})", d.style.name),
            None => format!("{} ({:?})", d.style.name, d.style.attack_type).to_lowercase(),
        };
        t.add_row(vec![
            Cell::new(name),
            Cell::new(d.max_hit).set_alignment(CellAlignment::Right),
            Cell::new(format!("{:.1}%", d.hit_chance * 100.0)).set_alignment(CellAlignment::Right),
            Cell::new(format!("{:.2}", d.dps)).set_alignment(CellAlignment::Right),
            Cell::new(format!("{:.0} s", d.seconds_to_kill)).set_alignment(CellAlignment::Right),
        ]);
    }
    println!("{t}");
    if let Some(best) = styles.first()
        && !best.effects.is_empty()
    {
        println!("  Applied: {}", best.effects.join(", "));
    }
    println!("  Assuming {}.", buffs_summary(&ctx.buffs));
    for n in &ctx.notes {
        println!("  {n}");
    }
    for name in &ctx.unknown_items {
        println!("  ⚠ \"{name}\" isn't in the wiki's equipment list; it's ignored.");
    }
    println!(
        "\nFrom the wiki's damage formulas. Not counted yet: special attacks, set effects (Inquisitor's, Obsidian, ...), the twisted bow's scaling."
    );
    Ok(())
}

pub async fn upgrade(
    config: &Config,
    hub: &Hub,
    monster: &str,
    budget: f64,
    task: bool,
) -> Result<()> {
    let ctx = load(hub, &setup(config, task)?).await?;
    let m = ctx.monster(monster)?;
    eprintln!("Checking wear requirements on the wiki…");
    let view = upgrades(hub, &ctx, &m, budget, 12).await?;
    let now = view.current.as_ref().map(|d| d.dps).unwrap_or(0.0);
    println!(
        "Upgrades against {} within {} (now {:.2} DPS)\n",
        m.name,
        gp(budget.round() as i64),
        now
    );
    if view.upgrades.is_empty() {
        println!("Nothing in budget raises your DPS against it.");
        return Ok(());
    }
    let mut t = Table::new();
    t.load_style(UTF8_BORDERS_ONLY).set_header(vec![
        "#", "Buy", "Slot", "Net cost", "DPS", "Gain", "Per 1M", "Notes",
    ]);
    for (i, u) in view.upgrades.iter().enumerate() {
        let right = |s: String| Cell::new(s).set_alignment(CellAlignment::Right);
        let mut notes = Vec::new();
        if !u.replaces.is_empty() {
            notes.push(format!("sells {}", u.replaces.join(" + ")));
        }
        if u.requirements_unstated {
            notes.push("no requirements listed".into());
        } else if u.requirements.iter().any(|r| !r.check.is_met()) {
            notes.push("some requirements unknown".into());
        }
        t.add_row(vec![
            right((i + 1).to_string()),
            Cell::new(&u.item.name),
            Cell::new(format!("{:?}", u.item.slot).to_lowercase()),
            right(gp(u.net_cost.round() as i64)),
            right(format!("{:.2}", u.dps_after)),
            right(format!("+{:.2}", u.dps_gain)),
            right(
                u.gain_per_million
                    .map(|g| format!("{g:.2}"))
                    .unwrap_or_else(|| "free".into()),
            ),
            Cell::new(notes.join("; ")),
        ]);
    }
    println!("{t}");
    println!("  Assuming {}.", view.buffs);
    for n in &view.notes {
        println!("  {n}");
    }
    println!(
        "\nNet cost is the buy price minus what the item it replaces sells for after tax. Requirements are read from the wiki's item descriptions; check before buying."
    );
    Ok(())
}

pub async fn setup_for_budget(
    config: &Config,
    hub: &Hub,
    monster: &str,
    budget: f64,
    task: bool,
    style: Option<&str>,
) -> Result<()> {
    let ctx = load(hub, &setup(config, task)?).await?;
    let m = ctx.monster(monster)?;
    let class = match style {
        Some(s) => class_named(s).context("style is melee, ranged or magic")?,
        None => ctx.current_class(),
    };
    let class_name = format!("{class:?}").to_lowercase();
    eprintln!("Building the best {class_name} setup and checking wear requirements on the wiki…");
    let view = best_setup(hub, &ctx, &m, budget, class).await?;
    let s = &view.setup;
    println!(
        "Best {class_name} setup against {} for {} (DPS {:.2} → {:.2})\n",
        m.name,
        gp(budget.round() as i64),
        s.dps_before,
        s.dps_after
    );
    if s.changes.is_empty() {
        println!("Nothing in that budget improves on what you wear.");
    } else {
        let mut t = Table::new();
        t.load_style(UTF8_BORDERS_ONLY)
            .set_header(vec!["Slot", "Buy", "Price", "Adds", "Replaces", "Notes"]);
        for c in &s.changes {
            let mut notes = Vec::new();
            if c.slot == Slot::Ammo {
                notes.push(format!("{} of them", osrs_engine::gear::AMMO_STACK));
            }
            if c.requirements_unstated {
                notes.push("no requirements listed".into());
            } else if c.requirements.iter().any(|r| !r.check.is_met()) {
                notes.push("some requirements unknown".into());
            }
            t.add_row(vec![
                Cell::new(format!("{:?}", c.slot).to_lowercase()),
                Cell::new(&c.item.name),
                Cell::new(gp(c.buy_price.round() as i64)).set_alignment(CellAlignment::Right),
                Cell::new(format!("+{:.2} DPS", c.dps_gain)).set_alignment(CellAlignment::Right),
                Cell::new(match &c.replaces {
                    Some(r) if c.resale > 0.0 => {
                        format!("{r} (sells {})", gp(c.resale.round() as i64))
                    }
                    Some(r) => r.clone(),
                    None => "–".into(),
                }),
                Cell::new(notes.join("; ")),
            ]);
        }
        println!("{t}");
        println!(
            "  Net cost {} after selling what's replaced.",
            gp(s.net_cost.round() as i64)
        );
    }
    if let Some(b) = &s.best_style {
        println!(
            "  Best style: {}{} · max hit {} · {:.1}% accuracy{}",
            b.style.name,
            b.spell
                .as_ref()
                .map(|sp| format!(" ({sp})"))
                .unwrap_or_default(),
            b.max_hit,
            b.hit_chance * 100.0,
            if b.effects.is_empty() {
                String::new()
            } else {
                format!(" · {}", b.effects.join(", "))
            }
        );
    }
    println!("  Assuming {}.", view.buffs);
    for n in &view.notes {
        println!("  {n}");
    }
    Ok(())
}
