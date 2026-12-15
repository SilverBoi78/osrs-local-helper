//! `osrs`: the command-line front end. It is the first UI and stays around as
//! a power-user tool; everything it shows comes from the shared crates.

mod ai;
mod chat;
mod gear;
mod journal;
mod money;
mod plan;
mod train;

use std::path::Path;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use comfy_table::{Cell, CellAlignment, Table, presets::UTF8_BORDERS_ONLY};
use osrs_engine::{GeTax, combat_level};
use osrs_store::{Config, Fresh, Hub, Origin, Refresh, describe_age, now, paths};

#[derive(Parser)]
#[command(
    name = "osrs",
    version,
    about = "A local, open-source helper for Old School RuneScape"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show a player's stats from the hiscores.
    Player {
        /// RuneScape name. Defaults to the one in your config.
        name: Option<String>,
        /// Ignore the cache and fetch fresh data.
        #[arg(long)]
        refresh: bool,
        /// Also list boss kills, clues and minigames.
        #[arg(long, short)]
        activities: bool,
    },
    /// Look up an item's Grand Exchange price.
    Price {
        /// Item name, or part of it.
        #[arg(required = true, num_args = 1..)]
        query: Vec<String>,
        #[arg(long)]
        refresh: bool,
    },
    /// Money makers you can do right now, ranked by GP per hour at live prices.
    Money {
        /// RuneScape name. Defaults to the one in your config.
        name: Option<String>,
        /// Low-effort methods only.
        #[arg(long)]
        afk: bool,
        /// Only methods earning at least this many GP per hour.
        #[arg(long)]
        min: Option<i64>,
        /// Show every method, not just the top ones.
        #[arg(long)]
        all: bool,
        /// Ignore the cache and fetch fresh stats and prices.
        #[arg(long)]
        refresh: bool,
    },
    /// Train a skill without losing money: everything you can make, priced live.
    Train {
        /// Skill, e.g. fletching or crafting. Leave out for every skill.
        skill: Option<String>,
        /// Sort by XP per hour instead of GP per hour.
        #[arg(long)]
        xp: bool,
        /// GP you're willing to lose per XP (default 0: break even or better).
        #[arg(long, default_value_t = 0.0)]
        loss: f64,
        /// Show every option, not just the top ones.
        #[arg(long)]
        all: bool,
        /// Ignore the cache and fetch fresh stats and prices.
        #[arg(long)]
        refresh: bool,
    },
    /// Show or change the gear you wear (used for DPS and upgrades).
    Gear {
        #[command(subcommand)]
        action: Option<GearAction>,
    },
    /// Your damage per second against a monster, with each attack style.
    Dps {
        /// Monster name, e.g. vorkath.
        #[arg(required = true, num_args = 1..)]
        monster: Vec<String>,
        /// You're on a slayer task for it (slayer helm / black mask count).
        #[arg(long)]
        task: bool,
        /// Try with this item swapped in (repeatable).
        #[arg(long = "with")]
        with: Vec<String>,
    },
    /// The best gear setup against a monster for a budget.
    Upgrades {
        #[arg(required = true, num_args = 1..)]
        monster: Vec<String>,
        /// Most to spend, e.g. 20m or 500k.
        #[arg(long, default_value = "10m")]
        budget: String,
        /// melee, ranged or magic (default: your weapon's style).
        #[arg(long)]
        style: Option<String>,
        #[arg(long)]
        task: bool,
        /// List single-item swaps by DPS per GP instead of a whole setup.
        #[arg(long)]
        swaps: bool,
    },
    /// Are you ready for a boss? Without a boss, lists them all.
    Ready {
        boss: Vec<String>,
        /// Judge for melee, ranged or magic.
        #[arg(long)]
        style: Option<String>,
    },
    /// Your goals and their progress; `osrs goals add 99 woodcutting`, `osrs goals done 3`, `osrs goals remove 2`.
    Goals {
        action: Option<String>,
        rest: Vec<String>,
    },
    /// XP gained recently, from saved stat snapshots.
    Progress {
        #[arg(long, default_value_t = 7)]
        days: u32,
    },
    /// Plan training from your current level to a target: fastest, cheapest
    /// and most AFK.
    Plan {
        /// Skill, e.g. woodcutting or fletching.
        skill: String,
        /// Target level, e.g. 99.
        target: u32,
    },
    /// Ask questions in plain English, answered by your local AI model.
    ///
    /// With a question, answers it and exits; without one, starts a chat.
    /// Slash commands such as /money and /price work even without a model.
    Chat {
        /// The question, e.g. "what's the best money for me?"
        question: Vec<String>,
        /// Model id to use instead of the one in your settings.
        #[arg(long)]
        model: Option<String>,
        /// Model server base URL, e.g. http://localhost:1234/v1
        #[arg(long)]
        endpoint: Option<String>,
        /// Answer with your ChatGPT plan (sign in under Settings in the
        /// desktop app first). With --model, picks the ChatGPT model.
        #[arg(long)]
        chatgpt: bool,
    },
    /// Manage the local game-data snapshot.
    Data {
        #[command(subcommand)]
        action: DataAction,
    },
    /// Find local model servers (Ollama, LM Studio, llama.cpp).
    Models {
        /// Also probe this OpenAI-compatible base URL.
        #[arg(long)]
        endpoint: Option<String>,
    },
    /// Set up a local AI model that fits this computer.
    Ai {
        #[command(subcommand)]
        action: AiAction,
    },
    /// View or change settings.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Manage the local cache.
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Print the current settings.
    Show,
    /// Print where the config file and data live.
    Path,
    /// Set your RuneScape name.
    Player { name: String },
    /// Say whether your account has membership (yes or no).
    Members {
        #[arg(action = clap::ArgAction::Set, value_parser = clap::builder::BoolishValueParser::new())]
        members: bool,
    },
    /// Enter a level the hiscores don't show (unranked skills), e.g.
    /// `osrs config level ranged 70`. Ranked skills always use the hiscores.
    Level { skill: String, level: u32 },
    /// Set the model server and, optionally, the model.
    Model {
        /// OpenAI-compatible base URL, e.g. http://localhost:11434/v1
        endpoint: String,
        model: Option<String>,
    },
}

#[derive(Subcommand)]
enum GearAction {
    /// Show your gear and its total bonuses.
    Show,
    /// Put an item in a slot, e.g. `osrs gear set weapon abyssal whip`.
    Set {
        slot: String,
        #[arg(required = true, num_args = 1..)]
        item: Vec<String>,
    },
    /// Empty a slot.
    Clear { slot: String },
}

#[derive(Subcommand)]
enum DataAction {
    /// Download the wiki's money-making guides and recipes (for `osrs money` and `osrs train`).
    Update,
}

#[derive(Subcommand)]
enum AiAction {
    /// Show this computer's GPU and memory, and the model we'd suggest.
    Hardware,
    /// Download the suggested model (or --model) into Ollama or LM Studio.
    Setup {
        /// A model from the catalog (e.g. qwen3:8b) or any id your runner knows.
        #[arg(long)]
        model: Option<String>,
        /// Don't ask before downloading.
        #[arg(long, short)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum CacheAction {
    /// Delete cached API responses (stat history is kept).
    Clear,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "error".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let config_path = paths::config_file()?;
    let mut config = Config::load(&config_path)?;

    match cli.command {
        Command::Player {
            name,
            refresh,
            activities,
        } => {
            let name = name
                .or_else(|| config.player.name.clone())
                .context("no player name given; pass one or run `osrs config player <name>`")?;
            player(&hub(&config)?, &name, refresh, activities).await
        }
        Command::Price { query, refresh } => price(&hub(&config)?, &query.join(" "), refresh).await,
        Command::Money {
            name,
            afk,
            min,
            all,
            refresh,
        } => {
            let name = name
                .or_else(|| config.player.name.clone())
                .context("no player name given; pass one or run `osrs config player <name>`")?;
            let args = money::Args {
                afk,
                min,
                all,
                refresh,
            };
            money::money(&hub(&config)?, &name, config.player.is_member(), args).await
        }
        Command::Train {
            skill,
            xp,
            loss,
            all,
            refresh,
        } => {
            let name = config
                .player
                .name
                .clone()
                .context("no player name set; run `osrs config player <name>`")?;
            let args = train::Args {
                skill,
                xp,
                loss,
                all,
                refresh,
            };
            train::train(&hub(&config)?, &name, config.player.is_member(), args).await
        }
        Command::Gear { action } => match action.unwrap_or(GearAction::Show) {
            GearAction::Show => gear::show(&config, &hub(&config)?).await,
            GearAction::Set { slot, item } => {
                let hub = hub(&config)?;
                gear::set(&mut config, &config_path, &hub, &slot, &item.join(" ")).await
            }
            GearAction::Clear { slot } => {
                let key = osrs_tools::gear::slot_named(&slot)
                    .map(|s| format!("{s:?}").to_lowercase())
                    .context("not a gear slot")?;
                config.gear.remove(&key);
                save(&config, &config_path)?;
                println!("{key}: empty");
                Ok(())
            }
        },
        Command::Dps {
            monster,
            task,
            with,
        } => gear::dps(&config, &hub(&config)?, &monster.join(" "), task, &with).await,
        Command::Upgrades {
            monster,
            budget,
            style,
            task,
            swaps,
        } => {
            let budget = osrs_llm::parse_amount(&budget).context("budget like 20m or 500k")?;
            let hub = hub(&config)?;
            if swaps {
                gear::upgrade(&config, &hub, &monster.join(" "), budget, task).await
            } else {
                gear::setup_for_budget(
                    &config,
                    &hub,
                    &monster.join(" "),
                    budget,
                    task,
                    style.as_deref(),
                )
                .await
            }
        }
        Command::Ready { boss, style } => {
            let boss = (!boss.is_empty()).then(|| boss.join(" "));
            journal::ready(&config, &hub(&config)?, boss.as_deref(), style.as_deref()).await
        }
        Command::Goals { action, rest } => {
            journal::goals(&config, &hub(&config)?, action.map(|a| (a, rest))).await
        }
        Command::Progress { days } => journal::progress(&config, &hub(&config)?, days),
        Command::Plan { skill, target } => {
            let name = config
                .player
                .name
                .clone()
                .context("no player name set; run `osrs config player <name>`")?;
            plan::plan(
                &hub(&config)?,
                &name,
                config.player.is_member(),
                &skill,
                target,
            )
            .await
        }
        Command::Chat {
            question,
            model,
            endpoint,
            chatgpt,
        } => {
            let question = (!question.is_empty()).then(|| question.join(" "));
            chat::chat(&config, &hub(&config)?, question, model, endpoint, chatgpt).await
        }
        Command::Data {
            action: DataAction::Update,
        } => money::data_update(&hub(&config)?).await,
        Command::Models { endpoint } => models(&config, endpoint).await,
        Command::Ai { action } => match action {
            AiAction::Hardware => ai::hardware_report(&config).await,
            AiAction::Setup { model, yes } => {
                ai::setup(&mut config, &config_path, model, yes).await
            }
        },
        Command::Config { action } => match action {
            ConfigAction::Show => {
                print!("{}", toml::to_string_pretty(&config)?);
                Ok(())
            }
            ConfigAction::Path => {
                println!("config  {}", config_path.display());
                println!("data    {}", config.data_dir()?.display());
                Ok(())
            }
            ConfigAction::Player { name } => {
                let name = osrs_data::hiscores::normalize_name(&name)?;
                println!("Player set to {name}");
                config.player.name = Some(name);
                save(&config, &config_path)
            }
            ConfigAction::Members { members } => {
                config.player.members = Some(members);
                println!(
                    "Membership set to {}",
                    if members { "yes" } else { "no (free-to-play)" }
                );
                save(&config, &config_path)
            }
            ConfigAction::Level { skill, level } => {
                let skill = osrs_tools::training::skill_name(&skill).context("not a skill name")?;
                if !(1..=99).contains(&level) {
                    bail!("levels go from 1 to 99");
                }
                config.levels.insert(skill.to_string(), level);
                println!("{skill} set to {level} (used only while the hiscores don't rank it)");
                save(&config, &config_path)
            }
            ConfigAction::Model { endpoint, model } => {
                config.model.endpoint = Some(endpoint.trim_end_matches('/').to_string());
                config.model.model = model;
                println!("Model server saved");
                save(&config, &config_path)
            }
        },
        Command::Cache {
            action: CacheAction::Clear,
        } => {
            hub(&config)?.clear_cache()?;
            println!("Cache cleared");
            Ok(())
        }
    }
}

fn save(config: &Config, path: &Path) -> Result<()> {
    config
        .save(path)
        .with_context(|| format!("saving {}", path.display()))
}

fn hub(config: &Config) -> Result<Hub> {
    Ok(Hub::from_config(config, osrs_data::client()?)?)
}

fn refresh_mode(force: bool) -> Refresh {
    if force {
        Refresh::Force
    } else {
        Refresh::IfStale
    }
}

fn freshness<T>(f: &Fresh<T>) -> String {
    let age = describe_age(f.fetched_at, now());
    match f.origin {
        Origin::Stale => format!("offline, showing data from {age}"),
        _ => format!("updated {age}"),
    }
}

fn table(header: &[&str]) -> Table {
    let mut t = Table::new();
    t.load_style(UTF8_BORDERS_ONLY).set_header(header.to_vec());
    t
}

fn right(text: impl ToString) -> Cell {
    Cell::new(text.to_string()).set_alignment(CellAlignment::Right)
}

/// 1234567 -> "1,234,567"
fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn opt(n: Option<u64>) -> String {
    n.map(thousands).unwrap_or_else(|| "–".into())
}

async fn player(hub: &Hub, name: &str, refresh: bool, activities: bool) -> Result<()> {
    let fresh = hub.player(name, refresh_mode(refresh)).await?;
    let p = &fresh.value;
    let combat = combat_level(p);
    let total = p.overall().and_then(|o| o.level).map(u64::from);

    println!(
        "\n{}  ·  Combat {}{}  ·  Total {}  ·  {}\n",
        p.name,
        if combat.exact { "" } else { "≥" },
        combat.value,
        opt(total),
        freshness(&fresh)
    );

    let mut t = table(&["Skill", "Level", "XP", "Rank"]);
    for s in p.skills.iter().filter(|s| s.name != "Overall") {
        t.add_row(vec![
            Cell::new(&s.name),
            right(s.level.map(|l| l.to_string()).unwrap_or_else(|| "–".into())),
            right(opt(s.xp)),
            right(opt(s.rank)),
        ]);
    }
    println!("{t}");
    if p.skills.iter().any(|s| s.level.is_none()) {
        println!("– = not ranked on the hiscores, so the real level is unknown");
    }

    let ranked: Vec<_> = p.ranked_activities().collect();
    if activities && !ranked.is_empty() {
        let mut t = table(&["Activity", "Score", "Rank"]);
        for a in ranked {
            t.add_row(vec![
                Cell::new(&a.name),
                right(opt(a.score)),
                right(opt(a.rank)),
            ]);
        }
        println!("\n{t}");
    } else if !ranked.is_empty() {
        println!(
            "{} ranked activities (show them with --activities)",
            ranked.len()
        );
    }
    Ok(())
}

async fn price(hub: &Hub, query: &str, refresh: bool) -> Result<()> {
    let hits = hub.search_items(query, 6).await?;
    let Some(best) = hits.first() else {
        bail!("no tradeable item matches \"{query}\"");
    };
    let view = hub.price(best.id, refresh_mode(refresh)).await?;
    let item = &view.item;
    let latest = view.latest.unwrap_or(osrs_data::LatestPrice {
        high: None,
        high_time: None,
        low: None,
        low_time: None,
    });
    let t = now();

    println!(
        "\n{}{}\n{}\n",
        item.name,
        if item.members { "  (members)" } else { "" },
        item.wiki_url()
    );
    let mut table = table(&["", "Price", "Last trade"]);
    let age = |time: Option<i64>| time.map(|x| describe_age(x, t)).unwrap_or_default();
    table.add_row(vec![
        Cell::new("Instant buy"),
        right(opt(latest.high)),
        Cell::new(age(latest.high_time)),
    ]);
    table.add_row(vec![
        Cell::new("Instant sell"),
        right(opt(latest.low)),
        Cell::new(age(latest.low_time)),
    ]);
    println!("{table}");

    if let (Some(high), Some(low)) = (latest.high, latest.low) {
        let margin = GeTax::default().margin(low, high);
        println!("Margin after 2% GE tax: {margin} gp each");
    }
    if let Some(hour) = view.hour {
        println!(
            "Traded in the last hour: {}",
            thousands(hour.total_volume())
        );
    }
    println!(
        "Buy limit: {}   High alch: {}",
        item.limit
            .map(|l| thousands(l.into()))
            .unwrap_or_else(|| "unknown".into()),
        opt(item.highalch)
    );
    if view.latest_origin == Origin::Stale {
        println!(
            "Offline: prices are from {}",
            describe_age(view.latest_fetched_at, t)
        );
    }
    if hits.len() > 1 {
        let others: Vec<_> = hits[1..].iter().map(|i| i.name.as_str()).collect();
        println!("\nAlso matched: {}", others.join(", "));
    }
    Ok(())
}

async fn models(config: &Config, endpoint: Option<String>) -> Result<()> {
    let http = osrs_data::client()?;
    let extra: Vec<String> = endpoint
        .into_iter()
        .chain(config.model.endpoint.clone())
        .collect();
    let found = osrs_llm::detect(&http, &extra).await;
    if found.is_empty() {
        println!("No local model server found.");
        println!("Start Ollama, LM Studio or llama.cpp's server, or pass --endpoint <url>.");
        return Ok(());
    }
    for server in found {
        println!("{}  {}", server.label, server.base_url);
        if server.models.is_empty() {
            println!("    (no models installed)");
        }
        for m in server.models {
            let current = config.model.model.as_deref() == Some(m.as_str());
            println!("    {}{m}", if current { "* " } else { "  " });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_thousands() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(4_600_000_000), "4,600,000,000");
    }

    #[test]
    fn cli_parses() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
