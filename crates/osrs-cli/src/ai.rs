//! `osrs ai ...`: set up a local model for this computer.

use std::io::{IsTerminal, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use osrs_llm::catalog::{self, CatalogModel};
use osrs_llm::{ModelServer, hardware};
use osrs_store::Config;

/// Print what the app sees: hardware, the suggested model, and runners.
pub async fn hardware_report(config: &Config) -> Result<()> {
    let hw = tokio::task::spawn_blocking(hardware::detect).await?;
    let rec = catalog::recommend(hw);
    println!("Computer:    {}", rec.hardware.summary);
    println!(
        "Suggested:   {} ({} GB download): {}",
        rec.model.name, rec.model.download_gb, rec.model.note
    );
    let servers = osrs_llm::detect(&osrs_data::client()?, &configured(config)).await;
    match servers.first() {
        Some(s) => println!("AI runner:   {} at {}", s.label, s.base_url),
        None => println!("AI runner:   none running (install Ollama, or start LM Studio's server)"),
    }
    Ok(())
}

/// Pick a model for this computer, download it into the running runner and
/// make it the model the app uses.
pub async fn setup(
    config: &mut Config,
    config_path: &Path,
    model: Option<String>,
    yes: bool,
) -> Result<()> {
    let http = osrs_data::client()?;
    let servers = osrs_llm::detect(&http, &configured(config)).await;
    let Some(server) = pick_server(&servers, config.model.endpoint.as_deref()) else {
        bail!(
            "no AI runner is running.\n\
             Install Ollama (https://ollama.com/download, or scripts/install-ai.sh in this repo),\n\
             or start LM Studio's server, then run this again."
        );
    };

    let hw = tokio::task::spawn_blocking(hardware::detect).await?;
    println!("Computer:  {}", hw.summary);
    println!("AI runner: {} at {}", server.label, server.base_url);

    let chosen = match model {
        Some(wanted) => find_model(&wanted).unwrap_or_else(|| custom_model(&wanted)),
        None => catalog::pick(hw.budget_gb),
    };
    let id = chosen.id_for(server.kind).to_string();

    if server.models.contains(&id) {
        println!("{} is already installed.", chosen.name);
    } else {
        println!(
            "Model:     {} ({} GB download)",
            chosen.name, chosen.download_gb
        );
        if !yes && !confirm(&format!("Download {} into {}?", chosen.name, server.label))? {
            println!("Nothing downloaded.");
            return Ok(());
        }
        download(&http, server, &id).await?;
    }

    config.model.endpoint = Some(server.base_url.clone());
    config.model.model = Some(id.clone());
    config
        .save(config_path)
        .with_context(|| format!("saving {}", config_path.display()))?;
    println!("Ready: the app will use {id}.");
    Ok(())
}

fn configured(config: &Config) -> Vec<String> {
    config.model.endpoint.clone().into_iter().collect()
}

/// The configured server if it's running, otherwise the first one found
/// (Ollama, then LM Studio, then llama.cpp).
fn pick_server<'a>(
    servers: &'a [ModelServer],
    configured: Option<&str>,
) -> Option<&'a ModelServer> {
    configured
        .and_then(|url| {
            servers
                .iter()
                .find(|s| s.base_url == url.trim_end_matches('/'))
        })
        .or_else(|| servers.first())
}

fn find_model(wanted: &str) -> Option<CatalogModel> {
    let w = wanted.to_lowercase();
    catalog::models()
        .into_iter()
        .find(|m| m.ollama == w || m.lmstudio == w || m.name.to_lowercase() == w)
}

/// A model that isn't in the catalog, passed through as-is.
fn custom_model(id: &str) -> CatalogModel {
    CatalogModel {
        name: id.to_string(),
        ollama: id.to_string(),
        lmstudio: id.to_string(),
        download_gb: 0.0,
        min_memory_gb: 0.0,
        note: String::new(),
        tested: None,
    }
}

fn confirm(question: &str) -> Result<bool> {
    if !std::io::stdin().is_terminal() {
        bail!("not running in a terminal; pass --yes to confirm the download");
    }
    print!("{question} [Y/n] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_lowercase().as_str(),
        "" | "y" | "yes"
    ))
}

async fn download(http: &osrs_data::reqwest::Client, server: &ModelServer, id: &str) -> Result<()> {
    let gib = |b: u64| b as f64 / 1024f64.powi(3);
    let mut last = String::new();
    osrs_llm::download::pull(http, server.kind, &server.base_url, id, |p| {
        let line = if p.total > 0 {
            let pct = p.completed * 100 / p.total.max(1);
            format!(
                "{}: {pct:>3}%  {:.1} / {:.1} GB",
                p.status,
                gib(p.completed),
                gib(p.total)
            )
        } else {
            p.status.clone()
        };
        if line != last {
            print!("\r\x1b[2K{line}");
            let _ = std::io::stdout().flush();
            last = line;
        }
    })
    .await?;
    println!();
    Ok(())
}
