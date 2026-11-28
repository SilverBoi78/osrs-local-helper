//! `osrs ready`, `osrs goals` and `osrs progress`.

use anyhow::{Context, Result, bail};
use osrs_engine::bosses::Verdict;
use osrs_engine::goals::Goal;
use osrs_store::{Config, Hub};
use osrs_tools::format::gp;
use osrs_tools::journal;

fn name(config: &Config) -> Result<String> {
    config
        .player
        .name
        .clone()
        .context("no player name set; run `osrs config player <name>`")
}

pub async fn ready(
    config: &Config,
    hub: &Hub,
    boss: Option<&str>,
    style: Option<&str>,
) -> Result<()> {
    let setup = crate::gear::setup(config, false)?;
    let style = match style {
        Some(s) => {
            Some(osrs_tools::gear::class_named(s).context("style is melee, ranged or magic")?)
        }
        None => None,
    };
    let views = journal::readiness(hub, &setup, boss, style).await?;
    let verdict = |v: Verdict| match v {
        Verdict::Ready => "✓ Ready",
        Verdict::Almost => "~ Almost",
        Verdict::NotYet => "✗ Not yet",
    };
    if boss.is_none() {
        for v in &views {
            let r = &v.readiness;
            let top = r
                .missing
                .first()
                .cloned()
                .or_else(|| {
                    r.level_gaps.first().map(|g| match g.have {
                        Some(h) => format!("+{} {}", g.recommended - h, g.skill),
                        None => format!("{} unknown", g.skill),
                    })
                })
                .or_else(|| r.unconfirmed.first().cloned())
                .unwrap_or_default();
            println!("  {:<10} {:<20} {top}", verdict(r.verdict), r.boss.name);
        }
        println!("\n`osrs ready <boss>` for the details.");
        return Ok(());
    }
    let v = &views[0];
    let r = &v.readiness;
    println!("{}: {}", r.boss.name, verdict(r.verdict));
    if let Some(s) = r.style {
        println!("  judged for {}", format!("{s:?}").to_lowercase());
    }
    for m in &r.missing {
        println!("  ✗ {m}");
    }
    for g in &r.level_gaps {
        match g.have {
            Some(h) => println!(
                "  ✗ {} {} → {} recommended (+{})",
                g.skill,
                h,
                g.recommended,
                g.recommended - h
            ),
            None => println!(
                "  ? {}: level unknown ({} recommended)",
                g.skill, g.recommended
            ),
        }
    }
    for u in &r.unconfirmed {
        println!("  ? {u}");
    }
    for c in &r.check_yourself {
        println!("  · {c}");
    }
    match r.kills {
        Some(k) => println!("  Kill count: {k}"),
        None => println!("  No kills on the hiscores yet"),
    }
    if let Some(d) = &v.dps {
        println!(
            "  With your gear: {:.2} DPS, about {:.0} s a kill",
            d.dps, d.seconds_to_kill
        );
    }
    for n in &r.boss.notes {
        println!("  {n}");
    }
    println!("  Guide: {}", r.boss.wiki);
    Ok(())
}

fn parse_goal(words: &[String]) -> Result<Goal> {
    let text = words.join(" ");
    let lower = text.to_lowercase();
    // "99 woodcutting", "base 70", "fire cape", "barrows gloves", "boss vorkath", "quest regicide"
    let mut it = lower.split_whitespace();
    let first = it.next().unwrap_or_default();
    let rest: String = it.collect::<Vec<_>>().join(" ");
    Ok(match first {
        "base" => Goal::Base {
            level: rest
                .trim_end_matches('s')
                .parse()
                .context("e.g. `base 70`")?,
        },
        "boss" | "kill" => Goal::Boss {
            boss: words[1..].join(" "),
        },
        "quest" => Goal::Quest {
            quest: words[1..].join(" "),
            done: false,
        },
        _ if lower == "fire cape" => Goal::Boss {
            boss: "TzTok-Jad".into(),
        },
        _ if lower == "barrows gloves" => Goal::Quest {
            quest: "Recipe for Disaster".into(),
            done: false,
        },
        _ => match first.parse::<u32>() {
            Ok(level) => Goal::Level {
                skill: osrs_tools::training::skill_name(&rest)
                    .context("e.g. `99 woodcutting`")?
                    .to_string(),
                level,
            },
            Err(_) => Goal::Custom { text, done: false },
        },
    })
}

pub async fn goals(
    config: &Config,
    hub: &Hub,
    action: Option<(String, Vec<String>)>,
) -> Result<()> {
    match action {
        Some((cmd, words)) if cmd == "add" => {
            if words.is_empty() {
                bail!(
                    "e.g. `osrs goals add 99 woodcutting`, `add base 70`, `add fire cape`, `add boss vorkath`"
                );
            }
            let goal = parse_goal(&words)?;
            journal::add_goal(hub, &goal)?;
            println!("Added: {}", goal.label());
            return Ok(());
        }
        Some((cmd, words)) if cmd == "done" || cmd == "undo" => {
            let id: i64 = words
                .first()
                .and_then(|w| w.parse().ok())
                .context("give the goal's number")?;
            journal::set_goal_done(hub, id, cmd == "done")?;
            println!(
                "Goal {id} {}",
                if cmd == "done" {
                    "ticked off"
                } else {
                    "unticked"
                }
            );
            return Ok(());
        }
        Some((cmd, words)) if cmd == "remove" => {
            let id: i64 = words
                .first()
                .and_then(|w| w.parse().ok())
                .context("give the goal's number")?;
            journal::remove_goal(hub, id)?;
            println!("Removed goal {id}");
            return Ok(());
        }
        Some((cmd, _)) => bail!("unknown goals action \"{cmd}\" (add, done, undo or remove)"),
        None => {}
    }
    let list = journal::goal_progress(
        hub,
        &name(config)?,
        config.player.is_member(),
        &config.levels,
    )
    .await?;
    if list.is_empty() {
        println!(
            "No goals yet. Add one: `osrs goals add 99 woodcutting`, `add base 70`, `add fire cape`."
        );
        return Ok(());
    }
    for g in list {
        let p = &g.progress;
        let mark = match p.done {
            Some(true) => "✓",
            Some(false) => " ",
            None => "?",
        };
        let pct = p
            .fraction
            .map(|f| format!("{:>3.0}%", f * 100.0))
            .unwrap_or_else(|| "    ".into());
        println!("  {:>2}. [{mark}] {pct}  {}  {}", g.id, p.label, p.detail);
        if let Some(next) = &p.next {
            println!("              Next: {next}");
        }
    }
    Ok(())
}

pub fn progress(config: &Config, hub: &Hub, days: u32) -> Result<()> {
    let view = journal::progress(hub, &name(config)?, days)?;
    match view.gains {
        Some(g) if g.total == 0 => println!(
            "No XP gained in the last {days} days ({} snapshots saved).",
            view.snapshots
        ),
        Some(g) => {
            println!("Last {days} days: +{} XP", gp(g.total as i64));
            for (skill, xp) in g.skills.iter().take(10) {
                println!("  {skill:<13} +{}", gp(*xp as i64));
            }
            for (skill, n) in &g.levels {
                println!("  {skill} +{n} level{}", if *n == 1 { "" } else { "s" });
            }
        }
        None => println!(
            "Not enough history yet ({} snapshot{}). The app saves your stats each time it fetches them fresh.",
            view.snapshots,
            if view.snapshots == 1 { "" } else { "s" }
        ),
    }
    Ok(())
}
