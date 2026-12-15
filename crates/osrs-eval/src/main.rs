//! `osrs-eval`: ask a local model the questions in `data/eval/questions.toml`
//! and score how it uses the tools.
//!
//! Runs offline: a local mock server serves fixture hiscores, WikiSync,
//! prices and wiki search, so every model sees the same data and the eval
//! never hits the public APIs. Only the model server is real.
//!
//! Scores per model:
//! - tool accuracy: the expected tool was called during the turn (or no
//!   tool at all, when none is expected)
//! - argument accuracy: of those, the first call to that tool had the
//!   expected arguments
//! - made-up numbers: answers with a number no tool returned
//! - speed: seconds per question

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;
use osrs_data::{HiscoresClient, PricesClient, WikiClient, WikiSyncClient};
use osrs_llm::{AgentConfig, OpenAiClient, choose_target, run_turn};
use osrs_store::{Hub, Store};
use osrs_tools::{Assistant, system_prompt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const PLAYER: &str = "Mid Main";

#[derive(Parser)]
#[command(about = "Score how well a local model calls the helper's tools")]
struct Args {
    /// Model id, as the server lists it. Defaults to the server's first model.
    #[arg(long)]
    model: Option<String>,
    /// OpenAI-compatible base URL. Defaults to the first server found.
    #[arg(long)]
    endpoint: Option<String>,
    /// Question file.
    #[arg(long)]
    questions: Option<PathBuf>,
    /// Only run cases whose question contains this text (repeatable).
    #[arg(long)]
    only: Vec<String>,
    /// Write full results as JSON here.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Print each answer.
    #[arg(long, short)]
    verbose: bool,
    /// Print the system prompt the model gets for the eval player, then stop.
    /// No model is needed.
    #[arg(long)]
    show_prompt: bool,
}

#[derive(Deserialize)]
struct Questions {
    case: Vec<Case>,
}

#[derive(Deserialize, Clone)]
struct Case {
    ask: String,
    tool: OneOrMany,
    #[serde(default)]
    args: toml::Table,
}

#[derive(Deserialize, Clone)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn names(&self) -> Vec<&str> {
        match self {
            OneOrMany::One(t) => vec![t.as_str()],
            OneOrMany::Many(ts) => ts.iter().map(String::as_str).collect(),
        }
    }

    /// The first call that satisfies the case, if any. `Some(None)` means
    /// "correctly called nothing".
    fn find<'t>(
        &self,
        calls: &'t [osrs_llm::agent::ToolRecord],
    ) -> Option<Option<&'t osrs_llm::agent::ToolRecord>> {
        let names = self.names();
        // "none" in a list: answering without a tool is one of the right
        // answers (the question is about the account the prompt describes).
        if calls.is_empty() {
            return names.contains(&"none").then_some(None);
        }
        calls
            .iter()
            .find(|c| names.contains(&c.name.as_str()))
            .map(Some)
    }

    fn label(&self) -> String {
        match self {
            OneOrMany::One(t) => t.clone(),
            OneOrMany::Many(ts) => ts.join("|"),
        }
    }
}

#[derive(Serialize)]
struct CaseResult {
    ask: String,
    expected: String,
    called: Vec<String>,
    first_args: Option<Value>,
    tool_ok: bool,
    args_ok: Option<bool>,
    ungrounded: Vec<String>,
    failure: Option<String>,
    error: Option<String>,
    seconds: f64,
    answer: String,
}

#[derive(Serialize)]
struct Summary {
    model: String,
    server: String,
    cases: usize,
    tool_accuracy: f64,
    arg_accuracy: f64,
    made_up_numbers: usize,
    fallbacks: usize,
    errors: usize,
    mean_seconds: f64,
    median_seconds: f64,
    results: Vec<CaseResult>,
}

fn simplify(text: &str) -> String {
    text.to_lowercase()
        .chars()
        // "Zul-Andra" and "Zul'Andra" are the same place.
        .filter(|c| c.is_alphanumeric() || *c == ' ')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Do the model's arguments match the expected ones?
fn args_match(expected: &toml::Table, got: &Value) -> bool {
    expected.iter().all(|(key, want)| {
        let have = got.get(key);
        match want {
            toml::Value::String(w) => have.and_then(Value::as_str).is_some_and(|h| {
                let (h, w) = (simplify(h), simplify(w));
                // Every word of the shorter one starts a word of the longer
                // one, ignoring plurals: "zulrah scale" ~ "zulrah's scales".
                let stem = |s: &str| s.trim_end_matches('s').to_string();
                let words = |s: &str| s.split(' ').map(stem).collect::<Vec<_>>();
                let (short, long) = if h.len() <= w.len() {
                    (words(&h), words(&w))
                } else {
                    (words(&w), words(&h))
                };
                h.contains(&w)
                    || w.contains(&h)
                    || short
                        .iter()
                        .all(|s| long.iter().any(|l| l.starts_with(s.as_str())))
            }),
            toml::Value::Boolean(w) => have.and_then(Value::as_bool).unwrap_or(false) == *w,
            toml::Value::Integer(w) => have
                .and_then(Value::as_f64)
                .is_some_and(|h| (h - *w as f64).abs() <= (*w as f64 * 0.01).max(0.5)),
            _ => true,
        }
    })
}

fn fixture(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

struct Hiscores;
impl Respond for Hiscores {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let player = req
            .url
            .query_pairs()
            .find(|(k, _)| k == "player")
            .map(|(_, v)| v.to_lowercase())
            .unwrap_or_default();
        match player.replace(['_', '-'], " ").as_str() {
            "mid main" => ResponseTemplate::new(200).set_body_string(fixture(
                "crates/osrs-engine/tests/fixtures/hiscores_mid_main.json",
            )),
            "lynx titan" => ResponseTemplate::new(200).set_body_string(fixture(
                "crates/osrs-data/tests/fixtures/hiscores_lynx_titan.json",
            )),
            _ => ResponseTemplate::new(404),
        }
    }
}

/// A made-up search result or page named after the query. Real wiki text isn't
/// stored in the repo (it's CC BY-NC-SA), and the eval only scores the tool
/// call, not the page.
struct WikiSearch;
impl Respond for WikiSearch {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let param = |name: &str| {
            req.url
                .query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.to_string())
                .unwrap_or_default()
        };
        // Bucket queries: the recipe table (a hand-written stand-in), and no
        // money-making guides.
        if param("action") == "bucket" {
            let q = param("query");
            let body = if q.contains("'recipe'") {
                fixture("crates/osrs-engine/tests/fixtures/recipes_bucket.json")
            } else if q.contains("'infobox_bonuses'") {
                fixture("crates/osrs-engine/tests/fixtures/equipment_bucket.json")
            } else if q.contains("'infobox_monster'") {
                fixture("crates/osrs-engine/tests/fixtures/monsters_bucket.json")
            } else {
                r#"{"bucket":[]}"#.to_string()
            };
            return ResponseTemplate::new(200).set_body_string(body);
        }
        // A page: stand-in text with one section, named after the title.
        if param("action") == "parse" {
            let title = param("page");
            let html = format!(
                "<p>{title} is described on this wiki page. (Stand-in text for the offline eval: \
                 tell the user to open the link for details.)</p>\
                 <div class=\"mw-heading mw-heading2\"><h2>Strategy</h2></div><p>Stand-in strategy.</p>"
            );
            return ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"parse": {"title": title, "text": html}}));
        }
        // Item descriptions (for wear requirements): none in the fixtures.
        if param("prop") == "revisions" {
            return ResponseTemplate::new(200).set_body_string(r#"{"query":{"pages":[]}}"#);
        }
        let query = req
            .url
            .query_pairs()
            .find(|(k, _)| k == "gsrsearch")
            .map(|(_, v)| v.to_string())
            .unwrap_or_default();
        let body = serde_json::json!({
            "query": {"pages": {
                "1": {"pageid": 1, "title": query, "index": 1,
                      "extract": format!("{query} is described on this wiki page. (Stand-in text for the offline eval: \
                                          tell the user to open the link for details.)")}
            }}
        });
        ResponseTemplate::new(200).set_body_json(body)
    }
}

async fn mock_sources() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/hiscores/index_lite.json"))
        .respond_with(Hiscores)
        .mount(&server)
        .await;
    for (route, file) in [
        ("/prices/mapping", "prices_mapping.json"),
        ("/prices/latest", "prices_latest.json"),
        ("/prices/1h", "prices_1h.json"),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_string(fixture(&format!(
                "crates/osrs-engine/tests/fixtures/{file}"
            ))))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path_regex(
            r"(?i)^/sync/runelite/player/mid(%20| )main/STANDARD$",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture(
            "crates/osrs-data/tests/fixtures/wikisync_mid_main.json",
        )))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex("^/sync/"))
        .respond_with(ResponseTemplate::new(400))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/wiki/api.php"))
        .respond_with(WikiSearch)
        .mount(&server)
        .await;
    server
}

/// What "Mid Main" wears in the eval.
fn fixture_gear() -> std::collections::BTreeMap<String, String> {
    [
        ("weapon", "Abyssal whip"),
        ("shield", "Rune kiteshield"),
        ("head", "Helm of Neitiznot"),
        ("neck", "Amulet of glory"),
        ("legs", "Dragon platelegs"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let questions_path = args.questions.clone().unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/eval/questions.toml")
    });
    let text = std::fs::read_to_string(&questions_path)
        .with_context(|| format!("reading {}", questions_path.display()))?;
    let mut cases = toml::from_str::<Questions>(&text)?.case;
    if !args.only.is_empty() {
        cases.retain(|c| {
            args.only
                .iter()
                .any(|o| c.ask.to_lowercase().contains(&o.to_lowercase()))
        });
    }
    if cases.is_empty() {
        bail!("no cases to run");
    }

    let http = osrs_data::client()?;
    let sources = mock_sources().await;
    let dir = tempfile::tempdir()?;
    let store = Arc::new(Store::open(&dir.path().join("eval.sqlite"))?);
    let base = sources.uri();
    let hub = Hub::new(
        store,
        HiscoresClient::with_base(http.clone(), format!("{base}/hiscores")),
        PricesClient::with_base(http.clone(), format!("{base}/prices")),
    )
    .with_wikisync(WikiSyncClient::with_base(
        http.clone(),
        format!("{base}/sync"),
    ))
    .with_wiki(WikiClient::with_api(
        http.clone(),
        format!("{base}/wiki/api.php"),
    ));

    let assistant = Assistant::new(&hub, Some(PLAYER.into()), true)
        .with_gear(fixture_gear(), Default::default());
    let system = system_prompt(&assistant.profile().await);
    if args.show_prompt {
        println!("{system}");
        return Ok(());
    }

    let target = choose_target(&http, args.endpoint.as_deref(), args.model.as_deref())
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let model_http = osrs_data::reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()?;
    let client = OpenAiClient::new(model_http, target.server.base_url.clone());
    let mut agent = AgentConfig::new(target.model.clone());
    agent.stream = false;
    agent.temperature = 0.0;

    eprintln!(
        "Evaluating {} on {} with {} questions\n",
        target.model,
        target.server.label,
        cases.len()
    );
    let mut results = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        let turn = run_turn(
            &client,
            &assistant,
            &agent,
            &system,
            &[],
            &case.ask,
            &mut |_| {},
        )
        .await;
        let result = match turn {
            Ok(turn) => {
                let hit = case.tool.find(&turn.tools);
                let tool_ok = hit.is_some();
                let first = hit.flatten().or(turn.tools.first());
                let args_ok = (tool_ok && !case.args.is_empty())
                    .then(|| first.is_some_and(|t| args_match(&case.args, &t.arguments)));
                CaseResult {
                    ask: case.ask.clone(),
                    expected: case.tool.label(),
                    called: turn.tools.iter().map(|t| t.name.clone()).collect(),
                    first_args: first.map(|t| t.arguments.clone()),
                    tool_ok,
                    args_ok,
                    ungrounded: turn.ungrounded,
                    failure: turn.failure,
                    error: None,
                    seconds: turn.seconds,
                    answer: turn.answer,
                }
            }
            Err(e) => CaseResult {
                ask: case.ask.clone(),
                expected: case.tool.label(),
                called: Vec::new(),
                first_args: None,
                tool_ok: false,
                args_ok: None,
                ungrounded: Vec::new(),
                failure: None,
                error: Some(e.to_string()),
                seconds: 0.0,
                answer: String::new(),
            },
        };
        let mark = match (result.tool_ok, result.args_ok) {
            (true, None | Some(true)) => "ok  ",
            (true, Some(false)) => "args",
            (false, _) => "MISS",
        };
        let numbers = if result.ungrounded.is_empty() {
            String::new()
        } else {
            format!("  made-up: {}", result.ungrounded.join(", "))
        };
        eprintln!(
            "{:>2}/{} {mark} {:>5.1}s  {}  -> {}{}{numbers}",
            i + 1,
            cases.len(),
            result.seconds,
            result.ask,
            if result.called.is_empty() {
                "none".to_string()
            } else {
                result.called.join(", ")
            },
            result
                .first_args
                .as_ref()
                .filter(|_| mark != "ok  ")
                .map(|a| format!(" {a}"))
                .unwrap_or_default(),
        );
        if let Some(e) = &result.error {
            eprintln!("       error: {e}");
        }
        if args.verbose {
            eprintln!("       {}", result.answer.replace('\n', "\n       "));
        }
        results.push(result);
    }

    let n = results.len();
    let tool_hits = results.iter().filter(|r| r.tool_ok).count();
    let with_args: Vec<_> = results.iter().filter_map(|r| r.args_ok).collect();
    let summary = Summary {
        model: target.model.clone(),
        server: target.server.label.clone(),
        cases: n,
        tool_accuracy: tool_hits as f64 / n as f64,
        arg_accuracy: if with_args.is_empty() {
            1.0
        } else {
            with_args.iter().filter(|ok| **ok).count() as f64 / with_args.len() as f64
        },
        made_up_numbers: results.iter().filter(|r| !r.ungrounded.is_empty()).count(),
        fallbacks: results.iter().filter(|r| r.failure.is_some()).count(),
        errors: results.iter().filter(|r| r.error.is_some()).count(),
        mean_seconds: results.iter().map(|r| r.seconds).sum::<f64>() / n as f64,
        median_seconds: median(results.iter().map(|r| r.seconds).collect()),
        results,
    };

    println!();
    println!(
        "| Model | Tool accuracy | Argument accuracy | Answers with made-up numbers | Median time |"
    );
    println!("| --- | --- | --- | --- | --- |");
    println!(
        "| {} ({}) | {:.0}% ({}/{}) | {:.0}% | {} of {} | {:.1} s |",
        summary.model,
        summary.server,
        summary.tool_accuracy * 100.0,
        tool_hits,
        n,
        summary.arg_accuracy * 100.0,
        summary.made_up_numbers,
        n,
        summary.median_seconds
    );
    if summary.errors > 0 || summary.fallbacks > 0 {
        println!(
            "\n{} errors, {} fallback answers",
            summary.errors, summary.fallbacks
        );
    }
    if let Some(out) = &args.out {
        std::fs::write(out, serde_json::to_string_pretty(&summary)?)?;
        eprintln!("\nFull results written to {}", out.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_file_parses() {
        let text = fixture("data/eval/questions.toml");
        let q: Questions = toml::from_str(&text).unwrap();
        assert!(q.case.len() >= 40, "only {} cases", q.case.len());
        let tools: Vec<String> = osrs_tools::assistant::specs()
            .into_iter()
            .map(|s| s.function.name)
            .collect();
        for case in &q.case {
            let names = match &case.tool {
                OneOrMany::One(t) => vec![t.clone()],
                OneOrMany::Many(ts) => ts.clone(),
            };
            for t in names {
                assert!(
                    t == "none" || tools.contains(&t),
                    "unknown tool {t} in {:?}",
                    case.ask
                );
            }
        }
    }

    #[test]
    fn argument_matching() {
        let want: toml::Table = toml::from_str("item = \"nature rune\"\nafk = true").unwrap();
        assert!(args_match(
            &want,
            &serde_json::json!({"item": "Nature runes", "afk": true})
        ));
        assert!(!args_match(
            &want,
            &serde_json::json!({"item": "Nature runes"})
        ));
        let want: toml::Table = toml::from_str("item = \"zulrah's scales\"").unwrap();
        assert!(args_match(
            &want,
            &serde_json::json!({"item": "zulrah scale"})
        ));
        let want: toml::Table = toml::from_str("item = \"shark\"").unwrap();
        assert!(!args_match(
            &want,
            &serde_json::json!({"item": "raw lobster"})
        ));
        let want: toml::Table = toml::from_str("f2p = false").unwrap();
        assert!(args_match(&want, &serde_json::json!({})));
        let want: toml::Table = toml::from_str("min_gp_per_hour = 1000000").unwrap();
        assert!(args_match(
            &want,
            &serde_json::json!({"min_gp_per_hour": 1_000_000})
        ));
        assert!(!args_match(
            &want,
            &serde_json::json!({"min_gp_per_hour": 100_000})
        ));
    }

    #[tokio::test]
    async fn fixtures_serve_the_tools() {
        let sources = mock_sources().await;
        let http = osrs_data::client().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let base = sources.uri();
        let hub = Hub::new(
            Arc::new(Store::open(&dir.path().join("t.sqlite")).unwrap()),
            HiscoresClient::with_base(http.clone(), format!("{base}/hiscores")),
            PricesClient::with_base(http.clone(), format!("{base}/prices")),
        )
        .with_wikisync(WikiSyncClient::with_base(
            http.clone(),
            format!("{base}/sync"),
        ))
        .with_wiki(WikiClient::with_api(
            http.clone(),
            format!("{base}/wiki/api.php"),
        ));
        let a = Assistant::new(&hub, Some(PLAYER.into()), true)
            .with_gear(fixture_gear(), Default::default());
        use osrs_llm::Toolbox;
        let me = a.call("get_player", serde_json::json!({})).await.unwrap();
        assert_eq!(me.content["name"], "Mid Main");
        assert!(me.content["quests"].is_object(), "WikiSync should load");
        let other = a
            .call("get_player", serde_json::json!({"name": "Lynx Titan"}))
            .await
            .unwrap();
        assert_eq!(other.content["combat_level"], 126);
        assert!(
            a.call("get_player", serde_json::json!({"name": "Nobody"}))
                .await
                .is_err()
        );
        let money = a
            .call("money_methods", serde_json::json!({}))
            .await
            .unwrap();
        assert!(
            !money.content["available_now"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let price = a
            .call("price_lookup", serde_json::json!({"item": "shark"}))
            .await
            .unwrap();
        assert_eq!(price.content["item"], "Shark");
        let item = a
            .call("item_info", serde_json::json!({"item": "rune kiteshield"}))
            .await
            .unwrap();
        assert!(item.content["buying_to_alch"]["profit_each"].is_i64());
        assert!(item.content["if_you_already_have_it"]["better_option"].is_string());
        let req = a
            .call(
                "check_requirements",
                serde_json::json!({"method": "vorkath"}),
            )
            .await
            .unwrap();
        assert!(req.content["requirements"].is_array());
        let train = a
            .call(
                "training_methods",
                serde_json::json!({"skill": "fletching"}),
            )
            .await
            .unwrap();
        assert_eq!(train.content["skill"], "Fletching");
        assert_eq!(train.content["options"][0]["make"], "Yew longbow");
        assert_eq!(train.content["options"][0]["result"], "makes money");
        let dps = a
            .call("dps", serde_json::json!({"monster": "vorkath"}))
            .await
            .unwrap();
        assert!(dps.content["styles"][0]["dps"].as_f64().unwrap() > 0.0);
        let up = a
            .call(
                "gear_upgrades",
                serde_json::json!({"monster": "abyssal demon", "budget": 20_000_000}),
            )
            .await
            .unwrap();
        assert!(up.content["buy"].is_array());
        let wiki = a
            .call("wiki_search", serde_json::json!({"query": "wintertodt"}))
            .await
            .unwrap();
        assert_eq!(wiki.content["page"], "wintertodt");
        assert_eq!(wiki.content["sections"][0], "Strategy");
        let section = a
            .call(
                "wiki_search",
                serde_json::json!({"query": "wintertodt", "section": "strategy"}),
            )
            .await
            .unwrap();
        assert_eq!(section.content["text"], "## Strategy\n\nStand-in strategy.");
    }
}
