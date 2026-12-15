//! Commands the web UI calls. They only shape data for display; every
//! calculation lives in the shared crates.

use osrs_data::{Player, hiscores::normalize_name};
use osrs_engine::{CombatLevel, GeTax, SkillCategory, combat_level, skill_category, xp};
use osrs_llm::catalog::Recommendation;
use osrs_llm::download::Progress;
use osrs_llm::{ModelServer, ServerKind};
use osrs_store::{Fresh, Origin, Refresh};
use serde::Serialize;
use tauri::State;
use tauri::ipc::Channel;

use crate::state::AppState;

type CmdResult<T> = Result<T, String>;

/// Turn an error and its causes into one readable line.
fn message(err: &dyn std::error::Error) -> String {
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        // Below this point it's transport detail players can't act on.
        if cause.is::<osrs_data::reqwest::Error>() {
            break;
        }
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        source = cause.source();
    }
    text
}

fn refresh(force: bool) -> Refresh {
    if force {
        Refresh::Force
    } else {
        Refresh::IfStale
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: &'static str,
    player_name: Option<String>,
    members: bool,
    model_endpoint: Option<String>,
    model: Option<String>,
    start_runner: bool,
    /// Which model answers the chat: `"chatgpt"` (the default) or `"local"`.
    chat_provider: &'static str,
    chatgpt_model: Option<String>,
    chatgpt_signed_in: bool,
    config_path: String,
    data_dir: String,
}

#[tauri::command]
pub async fn app_info(state: State<'_, AppState>) -> CmdResult<AppInfo> {
    let chatgpt_signed_in = state.chatgpt.status().await.signed_in;
    let config = state.config();
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        player_name: config.player.name.clone(),
        members: config.player.is_member(),
        model_endpoint: config.model.endpoint.clone(),
        model: config.model.model.clone(),
        start_runner: config.model.start_runner,
        chat_provider: if config.model.local_chat() {
            "local"
        } else {
            "chatgpt"
        },
        chatgpt_model: config.model.chatgpt_model.clone(),
        chatgpt_signed_in,
        config_path: state.config_path.display().to_string(),
        data_dir: config
            .data_dir()
            .map(|d| d.display().to_string())
            .unwrap_or_default(),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillView {
    name: String,
    level: Option<u32>,
    xp: Option<u64>,
    rank: Option<u64>,
    category: Option<SkillCategory>,
    /// 0..1 through the current level.
    progress: Option<f64>,
    xp_to_next: Option<u64>,
    /// The hiscores don't rank this skill; the level comes from WikiSync.
    from_wiki_sync: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityView {
    name: String,
    score: u64,
    rank: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerView {
    name: String,
    combat: CombatLevel,
    total_level: Option<u32>,
    total_xp: Option<u64>,
    skills: Vec<SkillView>,
    activities: Vec<ActivityView>,
    fetched_at: i64,
    origin: Origin,
}

impl From<Fresh<Player>> for PlayerView {
    fn from(fresh: Fresh<Player>) -> Self {
        PlayerView::new(fresh, None)
    }
}

impl PlayerView {
    /// Hiscores first; WikiSync only fills in skills the hiscores don't
    /// rank, the same rule the money engine uses.
    fn new(fresh: Fresh<Player>, sync: Option<&osrs_data::SyncData>) -> Self {
        let p = fresh.value;
        let account = osrs_engine::money::Account::new(&p, sync, true);
        let combat = if account.combat.exact {
            account.combat
        } else {
            combat_level(&p)
        };
        let overall = p.overall().cloned();
        let skills = p
            .skills
            .iter()
            .filter(|s| s.name != "Overall")
            .map(|s| {
                let progress = s.xp.map(xp::progress);
                let from_wiki_sync = s.level.is_none() && account.level(&s.name).is_some();
                SkillView {
                    name: s.name.clone(),
                    level: s.level.or_else(|| account.level(&s.name)),
                    xp: s.xp,
                    rank: s.rank,
                    category: skill_category(&s.name),
                    progress: progress.map(|p| p.fraction),
                    xp_to_next: progress.and_then(|p| p.xp_remaining),
                    from_wiki_sync,
                }
            })
            .collect();
        let activities = p
            .ranked_activities()
            .filter_map(|a| {
                Some(ActivityView {
                    name: a.name.clone(),
                    score: a.score?,
                    rank: a.rank,
                })
            })
            .collect();
        PlayerView {
            name: p.name,
            combat,
            total_level: overall.as_ref().and_then(|o| o.level),
            total_xp: overall.and_then(|o| o.xp),
            skills,
            activities,
            fetched_at: fresh.fetched_at,
            origin: fresh.origin,
        }
    }
}

/// Look the player up first, so a typo is caught before it is saved.
#[tauri::command]
pub async fn set_player(state: State<'_, AppState>, name: String) -> CmdResult<PlayerView> {
    let name = normalize_name(&name).map_err(|e| message(&e))?;
    let fresh = state
        .hub
        .player(&name, Refresh::IfStale)
        .await
        .map_err(|e| message(&e))?;
    let display = fresh.value.name.clone();
    state.update_config(|c| c.player.name = Some(display))?;
    Ok(fresh.into())
}

#[tauri::command]
pub async fn get_player(state: State<'_, AppState>, force: bool) -> CmdResult<Option<PlayerView>> {
    let Some(name) = state.config().player.name.clone() else {
        return Ok(None);
    };
    let fresh = state
        .hub
        .player(&name, refresh(force))
        .await
        .map_err(|e| message(&e))?;
    // WikiSync is optional; without it, unranked skills stay unknown.
    let sync = state
        .hub
        .wikisync(&name, refresh(force))
        .await
        .ok()
        .and_then(|f| f.value);
    Ok(Some(PlayerView::new(fresh, sync.as_ref())))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemHit {
    id: u32,
    name: String,
    members: bool,
}

#[tauri::command]
pub async fn search_items(state: State<'_, AppState>, query: String) -> CmdResult<Vec<ItemHit>> {
    let hits = state
        .hub
        .search_items(&query, 8)
        .await
        .map_err(|e| message(&e))?;
    Ok(hits
        .into_iter()
        .map(|i| ItemHit {
            id: i.id,
            name: i.name,
            members: i.members,
        })
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceDetails {
    id: u32,
    name: String,
    examine: Option<String>,
    members: bool,
    wiki_url: String,
    buy: Option<u64>,
    buy_time: Option<i64>,
    sell: Option<u64>,
    sell_time: Option<i64>,
    /// Instant buy minus instant sell minus GE tax.
    margin: Option<i64>,
    tax: Option<u64>,
    hour_volume: Option<u64>,
    /// Last hour's average instant-buy and instant-sell prices.
    hour_avg_buy: Option<f64>,
    hour_avg_sell: Option<f64>,
    buy_limit: Option<u32>,
    high_alch: Option<u64>,
    fetched_at: i64,
    origin: Origin,
}

#[tauri::command]
pub async fn item_price(
    state: State<'_, AppState>,
    id: u32,
    force: bool,
) -> CmdResult<PriceDetails> {
    let view = state
        .hub
        .price(id, refresh(force))
        .await
        .map_err(|e| message(&e))?;
    let latest = view.latest;
    let (buy, sell) = (latest.and_then(|l| l.high), latest.and_then(|l| l.low));
    let tax = GeTax::default();
    Ok(PriceDetails {
        id: view.item.id,
        wiki_url: view.item.wiki_url(),
        name: view.item.name,
        examine: view.item.examine,
        members: view.item.members,
        buy,
        buy_time: latest.and_then(|l| l.high_time),
        sell,
        sell_time: latest.and_then(|l| l.low_time),
        margin: buy.zip(sell).map(|(b, s)| tax.margin(s, b)),
        tax: buy.map(|b| tax.tax_on(b)),
        hour_volume: view.hour.map(|h| h.total_volume()),
        hour_avg_buy: view.hour.and_then(|h| h.avg_high_price),
        hour_avg_sell: view.hour.and_then(|h| h.avg_low_price),
        buy_limit: view.item.limit,
        high_alch: view.item.highalch,
        fetched_at: view.latest_fetched_at,
        origin: view.latest_origin,
    })
}

#[tauri::command]
pub async fn detect_models(state: State<'_, AppState>) -> CmdResult<Vec<ModelServer>> {
    let extra: Vec<String> = state.config().model.endpoint.clone().into_iter().collect();
    Ok(osrs_llm::detect(&state.http, &extra).await)
}

#[tauri::command]
pub fn set_model(
    state: State<'_, AppState>,
    endpoint: Option<String>,
    model: Option<String>,
) -> CmdResult<()> {
    let clean = |s: Option<String>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    state.update_config(|c| {
        c.model.endpoint = clean(endpoint).map(|e| e.trim_end_matches('/').to_string());
        c.model.model = clean(model);
        // Picking a local model means trying it in the chat.
        c.model.provider = Some("local".into());
    })
}

/// Model runners installed on this computer, running or not.
#[tauri::command]
pub fn find_runners() -> Vec<osrs_llm::runner::Runner> {
    osrs_llm::runner::find_installed()
}

/// Start an installed runner and wait until it answers. Starting one that's
/// already running does nothing.
#[tauri::command]
pub async fn start_runner(state: State<'_, AppState>, kind: ServerKind) -> CmdResult<()> {
    let runner =
        osrs_llm::runner::find(kind).ok_or_else(|| format!("{} isn't installed", kind.label()))?;
    let model = {
        let c = state.config();
        let same = c.model.endpoint.as_deref() == Some(runner.base_url.as_str());
        c.model.model.clone().filter(|_| same)
    };
    let mut started = state.runners.lock().await;
    if let Some(new) = osrs_llm::runner::start(&state.http, &runner, model.as_deref())
        .await
        .map_err(|e| message(&e))?
    {
        started.push(new);
    }
    Ok(())
}

/// The ChatGPT sign-in, and whether the chat uses it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatGptView {
    #[serde(flatten)]
    status: osrs_llm::chatgpt::Status,
    active: bool,
    model: Option<String>,
}

async fn chatgpt_view(state: &AppState) -> ChatGptView {
    let status = state.chatgpt.status().await;
    let (active, model) = {
        let c = state.config();
        (!c.model.local_chat(), c.model.chatgpt_model.clone())
    };
    ChatGptView {
        active: active && status.signed_in,
        model,
        status,
    }
}

#[tauri::command]
pub async fn chatgpt_status(state: State<'_, AppState>) -> CmdResult<ChatGptView> {
    Ok(chatgpt_view(&state).await)
}

/// Sign in with ChatGPT in the browser, then use the plan for the chat.
#[tauri::command]
pub async fn chatgpt_sign_in(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<ChatGptView> {
    use tauri_plugin_opener::OpenerExt;
    let status = state
        .chatgpt
        .sign_in(|url| {
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|e| format!("couldn't open the browser: {e}"))
        })
        .await
        .map_err(|e| capitalise(&e.to_string()))?;
    if status.signed_in && status.plan_usage {
        let model = state.config().model.chatgpt_model.clone();
        let model = match model {
            Some(m) => Some(m),
            None => state
                .chatgpt
                .models()
                .await
                .ok()
                .and_then(|list| list.into_iter().next().map(|m| m.slug)),
        };
        state.update_config(|c| {
            c.model.provider = Some("chatgpt".into());
            c.model.chatgpt_model = model;
        })?;
    }
    Ok(chatgpt_view(&state).await)
}

#[tauri::command]
pub async fn chatgpt_models(
    state: State<'_, AppState>,
) -> CmdResult<Vec<osrs_llm::chatgpt::RemoteModel>> {
    state
        .chatgpt
        .models()
        .await
        .map_err(|e| capitalise(&e.to_string()))
}

/// Sign out. The chat then asks to sign in again.
#[tauri::command]
pub async fn chatgpt_sign_out(
    state: State<'_, AppState>,
) -> CmdResult<osrs_llm::chatgpt::SignedOut> {
    let out = state
        .chatgpt
        .sign_out()
        .await
        .map_err(|e| capitalise(&e.to_string()))?;
    Ok(out)
}

/// Which model answers the chat: `"chatgpt"` or `"local"`.
#[tauri::command]
pub fn set_chat_provider(
    state: State<'_, AppState>,
    provider: String,
    model: Option<String>,
) -> CmdResult<()> {
    state.update_config(|c| {
        c.model.provider = Some(if provider == "chatgpt" {
            provider
        } else {
            "local".into()
        });
        if let Some(m) = model.filter(|m| !m.trim().is_empty()) {
            c.model.chatgpt_model = Some(m);
        }
    })
}

#[tauri::command]
pub fn set_start_runner(state: State<'_, AppState>, on: bool) -> CmdResult<()> {
    state.update_config(|c| c.model.start_runner = on)
}

#[tauri::command]
pub fn clear_cache(state: State<'_, AppState>) -> CmdResult<()> {
    state.hub.clear_cache().map_err(|e| message(&e))
}

/// What this computer can run, and the model we suggest for it.
#[tauri::command]
pub async fn ai_recommendation() -> CmdResult<Recommendation> {
    // Reading GPU info can touch drivers; keep it off the async threads.
    let hardware = tauri::async_runtime::spawn_blocking(osrs_llm::hardware::detect)
        .await
        .map_err(|e| e.to_string())?;
    Ok(osrs_llm::catalog::recommend(hardware))
}

/// Download a model into the given server, streaming progress to the UI,
/// then make it the model the app uses.
#[tauri::command]
pub async fn download_model(
    state: State<'_, AppState>,
    base_url: String,
    kind: ServerKind,
    model: String,
    on_progress: Channel<Progress>,
) -> CmdResult<()> {
    osrs_llm::download::pull(&state.http, kind, &base_url, &model, |p| {
        let _ = on_progress.send(p);
    })
    .await
    .map_err(|e| message(&e))?;
    state.update_config(|c| {
        c.model.endpoint = Some(base_url.trim_end_matches('/').to_string());
        c.model.model = Some(model);
        c.model.provider = Some("local".into());
    })
}

/// The ranked money report for the configured player.
#[tauri::command]
pub async fn money_report(
    state: State<'_, AppState>,
    force: bool,
    low_effort: bool,
) -> CmdResult<Option<osrs_tools::money::MoneyView>> {
    let (name, members) = {
        let c = state.config();
        (c.player.name.clone(), c.player.is_member())
    };
    let Some(name) = name else { return Ok(None) };
    let options = osrs_tools::money::MoneyOptions {
        refresh: refresh(force),
        filter: osrs_engine::money::Filter {
            max_intensity: low_effort.then_some(osrs_engine::money::Intensity::Low),
            min_gp_per_hour: None,
        },
        include_wiki: true,
    };
    let mut view = osrs_tools::money::money_report(&state.hub, &name, members, &options)
        .await
        .map_err(|e| message(&e))?;
    // Mark methods that train a goal skill.
    let goal_skills = {
        let levels = state.config().levels.clone();
        osrs_tools::journal::goal_skills(&state.hub, &name, members, &levels).await
    };
    if !goal_skills.is_empty() {
        let r = &view.report;
        for e in r.available.iter().chain(&r.unconfirmed).chain(&r.nearly) {
            if let Some(skill) = osrs_tools::assistant::trains_goal(&e.method, &goal_skills) {
                view.goal_methods.insert(e.method.id.clone(), skill);
            }
        }
    }
    // The screen shows the top of each list; don't ship hundreds of methods.
    let report = &mut view.report;
    report.available.truncate(40);
    report.unconfirmed.truncate(15);
    report.nearly.truncate(10);
    Ok(Some(view))
}

/// How many wiki guides are downloaded on this computer, and when.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuidesInfo {
    count: usize,
    fetched_at: Option<i64>,
    /// Production recipes, for "Train and earn".
    recipes: usize,
}

#[tauri::command]
pub fn wiki_guides_info(state: State<'_, AppState>) -> CmdResult<GuidesInfo> {
    let local = state.hub.money_guides_local().map_err(|e| message(&e))?;
    let recipes = state.hub.recipes_local().map_err(|e| message(&e))?;
    Ok(GuidesInfo {
        count: local.as_ref().map(|g| g.value.len()).unwrap_or(0),
        fetched_at: local.map(|g| g.fetched_at),
        recipes: recipes.map(|r| r.value.len()).unwrap_or(0),
    })
}

#[tauri::command]
pub async fn update_wiki_guides(state: State<'_, AppState>) -> CmdResult<GuidesInfo> {
    let fresh = state
        .hub
        .update_money_guides()
        .await
        .map_err(|e| message(&e))?;
    let recipes = state.hub.update_recipes().await.map_err(|e| message(&e))?;
    Ok(GuidesInfo {
        count: fresh.value.len(),
        fetched_at: Some(fresh.fetched_at),
        recipes: recipes.value.len(),
    })
}

#[tauri::command]
pub fn set_members(state: State<'_, AppState>, members: bool) -> CmdResult<()> {
    state.update_config(|c| c.player.members = Some(members))
}

/// Whether chat can use a model right now, and which one.
/// Where the chat's answers come from, when it's the ChatGPT plan.
const CHATGPT_LABEL: &str = "ChatGPT plan";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatStatus {
    ready: bool,
    model: Option<String>,
    server: Option<String>,
    /// Why there's no model, in words for the player.
    problem: Option<String>,
    /// `"chatgpt"` or `"local"`, so the UI offers the right fix.
    provider: &'static str,
}

#[tauri::command]
pub async fn chat_status(state: State<'_, AppState>) -> CmdResult<ChatStatus> {
    let (endpoint, model, chatgpt) = {
        let c = state.config();
        (
            c.model.endpoint.clone(),
            c.model.model.clone(),
            (!c.model.local_chat()).then(|| c.model.chatgpt_model.clone()),
        )
    };
    if let Some(chatgpt_model) = chatgpt {
        let signed_in = state.chatgpt.status().await.signed_in;
        return Ok(match (signed_in, chatgpt_model) {
            (true, Some(m)) => ChatStatus {
                ready: true,
                model: Some(m),
                server: Some(CHATGPT_LABEL.into()),
                problem: None,
                provider: "chatgpt",
            },
            (true, None) => ChatStatus {
                ready: false,
                model: None,
                server: None,
                problem: Some("Pick a ChatGPT model in Settings.".into()),
                provider: "chatgpt",
            },
            (false, _) => ChatStatus {
                ready: false,
                model: None,
                server: None,
                problem: Some("Connect your ChatGPT account to start chatting.".into()),
                provider: "chatgpt",
            },
        });
    }
    Ok(
        match osrs_llm::choose_target(&state.http, endpoint.as_deref(), model.as_deref()).await {
            Ok(t) => ChatStatus {
                ready: true,
                model: Some(t.model),
                server: Some(t.server.label),
                problem: None,
                provider: "local",
            },
            Err(e) => ChatStatus {
                ready: false,
                model: None,
                server: None,
                problem: Some(capitalise(&e.to_string())),
                provider: "local",
            },
        },
    )
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatReply {
    /// Markdown.
    answer: String,
    tools: Vec<osrs_llm::agent::ToolRecord>,
    /// Numbers in the answer that no tool backed up.
    ungrounded: Vec<String>,
    failure: Option<String>,
    model: Option<String>,
    /// Answered by a slash command, without the model.
    slash: bool,
    /// Notes the model asked to remember, waiting for approval.
    pending_notes: Vec<osrs_tools::journal::Note>,
}

/// Answer one chat message, streaming progress to the UI.
#[tauri::command]
pub async fn chat_send(
    state: State<'_, AppState>,
    text: String,
    on_event: Channel<osrs_llm::AgentEvent>,
) -> CmdResult<ChatReply> {
    use osrs_tools::assistant::{SLASH_HELP, run_slash};
    use osrs_tools::{Assistant, PromptStyle, Slash, system_prompt_for};

    let (player, members, endpoint, model, chatgpt, gear, combat, levels) = {
        let c = state.config();
        (
            c.player.name.clone(),
            c.player.is_member(),
            c.model.endpoint.clone(),
            c.model.model.clone(),
            (!c.model.local_chat()).then(|| c.model.chatgpt_model.clone()),
            c.gear.clone(),
            c.combat.clone(),
            c.levels.clone(),
        )
    };
    let style = if chatgpt.is_some() {
        PromptStyle::Hosted
    } else {
        PromptStyle::Local
    };
    let assistant = Assistant::new(&state.hub, player.clone(), members)
        .with_gear(gear, combat)
        .with_levels(levels)
        .with_style(style);
    let text = text.trim().to_string();

    if let Some(slash) = Slash::parse(&text) {
        let answer = match slash {
            Ok(Slash::Help) => Ok(SLASH_HELP.to_string()),
            Ok(cmd) => run_slash(&assistant, &cmd).await,
            Err(e) => Err(e),
        };
        return Ok(ChatReply {
            answer: answer.unwrap_or_else(|e| e),
            tools: Vec::new(),
            ungrounded: Vec::new(),
            failure: None,
            model: None,
            slash: true,
            pending_notes: Vec::new(),
        });
    }

    let system = system_prompt_for(&assistant.profile().await, style);
    let history = state.chat_history().messages();
    let mut send = |event| {
        let _ = on_event.send(event);
    };

    let (turn, model) = if let Some(chatgpt_model) = chatgpt {
        let model = chatgpt_model.ok_or("Pick a ChatGPT model in Settings first.")?;
        let client =
            osrs_llm::responses::ResponsesClient::new(state.http.clone(), state.chatgpt.clone());
        let agent = osrs_llm::AgentConfig::hosted(model.clone());
        let turn = osrs_llm::run_turn(
            &client, &assistant, &agent, &system, &history, &text, &mut send,
        )
        .await
        .map_err(|e| message(&e))?;
        (turn, model)
    } else {
        let target = osrs_llm::choose_target(&state.http, endpoint.as_deref(), model.as_deref())
            .await
            .map_err(|e| {
                format!(
                    "{}. Slash commands like /money still work.",
                    capitalise(&e.to_string())
                )
            })?;
        let client =
            osrs_llm::OpenAiClient::new(state.http.clone(), target.server.base_url.clone());
        let agent = osrs_llm::AgentConfig::new(target.model.clone());
        let turn = osrs_llm::run_turn(
            &client, &assistant, &agent, &system, &history, &text, &mut send,
        )
        .await
        .map_err(|e| message(&e))?;
        (turn, target.model)
    };

    state.chat_history().push(&turn);
    Ok(ChatReply {
        answer: turn.answer,
        tools: turn.tools,
        ungrounded: turn.ungrounded,
        failure: turn.failure,
        model: Some(model),
        slash: false,
        pending_notes: osrs_tools::journal::notes(&state.hub)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| !n.approved)
            .collect(),
    })
}

#[tauri::command]
pub fn chat_reset(state: State<'_, AppState>) {
    state.chat_history().clear();
}

/// Everything the player can make, priced live: training that pays for itself.
#[tauri::command]
pub async fn training_report(
    state: State<'_, AppState>,
    skill: Option<String>,
    goal: osrs_engine::training::Goal,
    max_loss_per_xp: f64,
    force: bool,
) -> CmdResult<Option<osrs_tools::training::TrainingView>> {
    let (name, members) = {
        let c = state.config();
        (c.player.name.clone(), c.player.is_member())
    };
    let Some(name) = name else { return Ok(None) };
    let skill = match skill.filter(|s| !s.is_empty()) {
        Some(s) => Some(
            osrs_tools::training::skill_name(&s)
                .ok_or_else(|| format!("\"{s}\" isn't a skill"))?
                .to_string(),
        ),
        None => None,
    };
    let query = osrs_engine::training::Query {
        skill,
        goal,
        max_loss_per_xp: max_loss_per_xp.max(0.0),
        lookahead_levels: 5,
    };
    let mut view =
        osrs_tools::training::training_report(&state.hub, &name, members, &query, refresh(force))
            .await
            .map_err(|e| message(&e))?;
    view.report.options.truncate(40);
    view.report.unlocks_soon.truncate(8);
    Ok(Some(view))
}

/// What onboarding shows about the account: its type, whether it looks like
/// a member, and whether WikiSync shares its quests.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountCheck {
    account_type: Option<osrs_data::AccountType>,
    account_label: Option<&'static str>,
    /// Trained a members-only skill at some point.
    likely_member: bool,
    members: bool,
    wikisync_synced_at: Option<String>,
}

/// Skills only members can train.
const MEMBERS_SKILLS: &[&str] = &[
    "Agility",
    "Herblore",
    "Thieving",
    "Fletching",
    "Slayer",
    "Farming",
    "Construction",
    "Hunter",
    "Sailing",
];

#[tauri::command]
pub async fn account_check(state: State<'_, AppState>) -> CmdResult<Option<AccountCheck>> {
    let (name, members) = {
        let c = state.config();
        (c.player.name.clone(), c.player.is_member())
    };
    let Some(name) = name else { return Ok(None) };
    let player = state
        .hub
        .player(&name, Refresh::IfStale)
        .await
        .map_err(|e| message(&e))?;
    let likely_member = player
        .value
        .skills
        .iter()
        .any(|s| MEMBERS_SKILLS.contains(&s.name.as_str()) && s.level.is_some_and(|l| l > 1));
    // Both lookups are optional: onboarding carries on without them.
    let account_type = state.hub.account_type(&name).await.ok().map(|f| f.value);
    let sync = state
        .hub
        .wikisync(&name, Refresh::Force)
        .await
        .ok()
        .and_then(|f| f.value);
    Ok(Some(AccountCheck {
        account_label: account_type.map(|t| t.label()),
        account_type,
        likely_member,
        members,
        wikisync_synced_at: sync.map(|s| s.synced_at),
    }))
}

/// Three ways from the player's current level to a target.
#[tauri::command]
pub async fn training_plan(
    state: State<'_, AppState>,
    skill: String,
    target: u32,
) -> CmdResult<Option<osrs_tools::plan::PlanView>> {
    let (name, members) = {
        let c = state.config();
        (c.player.name.clone(), c.player.is_member())
    };
    let Some(name) = name else { return Ok(None) };
    osrs_tools::plan::training_plan(&state.hub, &name, members, &skill, target)
        .await
        .map(Some)
        .map_err(|e| message(&e))
}

// ---- Gear and DPS ----

fn gear_setup(state: &AppState, on_task: bool) -> CmdResult<osrs_tools::gear::Setup> {
    let c = state.config();
    Ok(osrs_tools::gear::Setup {
        player: c
            .player
            .name
            .clone()
            .ok_or("Set your RuneScape name first.")?,
        members: c.player.is_member(),
        gear: c.gear.clone(),
        combat: c.combat.clone(),
        on_slayer_task: on_task,
        entered_levels: c.levels.clone(),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GearView {
    slots: Vec<(osrs_engine::dps::Slot, Option<osrs_engine::dps::Item>)>,
    totals: osrs_engine::dps::Bonuses,
    unknown_items: Vec<String>,
    potion: String,
    unlocked_prayers: Vec<String>,
    /// Combat skills with no known level.
    unknown_levels: Vec<String>,
    entered_levels: std::collections::BTreeMap<String, u32>,
}

#[tauri::command]
pub async fn gear_get(state: State<'_, AppState>) -> CmdResult<GearView> {
    let setup = gear_setup(&state, false)?;
    let ctx = osrs_tools::gear::load(&state.hub, &setup)
        .await
        .map_err(|e| message(&e))?;
    Ok(GearView {
        slots: osrs_engine::dps::Slot::ALL
            .iter()
            .map(|s| (*s, ctx.gear.get(*s).cloned()))
            .collect(),
        totals: ctx.gear.bonuses(),
        unknown_items: ctx.unknown_items,
        potion: setup.combat.potion.unwrap_or_else(|| "super".into()),
        unlocked_prayers: setup.combat.unlocked_prayers,
        unknown_levels: ctx.unknown_levels,
        entered_levels: setup.entered_levels,
    })
}

/// Equipment for a slot whose name matches the query.
#[tauri::command]
pub async fn gear_search(
    state: State<'_, AppState>,
    slot: osrs_engine::dps::Slot,
    query: String,
) -> CmdResult<Vec<String>> {
    let rows = state.hub.equipment().await.map_err(|e| message(&e))?;
    let q = query.trim().to_lowercase();
    let mut hits: Vec<String> = osrs_engine::gear::equipment_from_wiki(&rows.value)
        .into_iter()
        .filter(|e| e.item.slot == slot && e.item.name.to_lowercase().contains(&q))
        .map(|e| e.item.name)
        .collect();
    hits.sort_by_key(|n| (!n.to_lowercase().starts_with(&q), n.len()));
    hits.truncate(8);
    Ok(hits)
}

#[tauri::command]
pub async fn gear_set(
    state: State<'_, AppState>,
    slot: osrs_engine::dps::Slot,
    item: Option<String>,
) -> CmdResult<()> {
    use osrs_engine::dps::Slot;
    let key = |s: Slot| format!("{s:?}").to_lowercase();
    let rows = state.hub.equipment().await.map_err(|e| message(&e))?;
    let equipment = osrs_engine::gear::equipment_from_wiki(&rows.value);
    let item = item.filter(|i| !i.trim().is_empty());
    let found = match &item {
        Some(name) => Some(
            osrs_tools::gear::find_item(&equipment, name)
                .ok_or_else(|| format!("No equipment called \"{name}\""))?
                .item
                .clone(),
        ),
        None => None,
    };
    state.update_config(|c| match found {
        Some(found) => {
            // A two-hander takes the shield off; a shield takes off a two-hander.
            if found.two_handed {
                c.gear.remove(&key(Slot::Shield));
            }
            if slot == Slot::Shield
                && c.gear
                    .get(&key(Slot::Weapon))
                    .and_then(|w| osrs_tools::gear::find_item(&equipment, w))
                    .is_some_and(|w| w.item.two_handed)
            {
                c.gear.remove(&key(Slot::Weapon));
            }
            c.gear.insert(key(slot), found.name);
        }
        None => {
            c.gear.remove(&key(slot));
        }
    })
}

#[tauri::command]
pub fn combat_settings(
    state: State<'_, AppState>,
    potion: String,
    unlocked_prayers: Vec<String>,
) -> CmdResult<()> {
    state.update_config(|c| {
        c.combat.potion = Some(potion);
        c.combat.unlocked_prayers = unlocked_prayers;
    })
}

#[tauri::command]
pub async fn monster_search(state: State<'_, AppState>, query: String) -> CmdResult<Vec<String>> {
    let rows = state.hub.monsters().await.map_err(|e| message(&e))?;
    let monsters = osrs_engine::gear::monsters_from_wiki(&rows.value);
    let mut names: Vec<String> = Vec::new();
    for m in osrs_engine::gear::find_monsters(&monsters, &query) {
        if !names.contains(&m.name) {
            names.push(m.name.clone());
        }
        if names.len() >= 8 {
            break;
        }
    }
    Ok(names)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DpsView {
    monster: osrs_engine::dps::Monster,
    styles: Vec<osrs_engine::dps::Dps>,
    assuming: String,
    notes: Vec<String>,
}

#[tauri::command]
pub async fn gear_dps(
    state: State<'_, AppState>,
    monster: String,
    on_task: bool,
) -> CmdResult<DpsView> {
    let setup = gear_setup(&state, on_task)?;
    let ctx = osrs_tools::gear::load(&state.hub, &setup)
        .await
        .map_err(|e| message(&e))?;
    let m = ctx.monster(&monster).map_err(|e| message(&e))?;
    let mut styles = osrs_engine::dps::all_styles(&ctx.levels, &ctx.gear, &ctx.buffs, &m);
    styles.truncate(4);
    Ok(DpsView {
        assuming: osrs_tools::gear::buffs_summary(&ctx.buffs),
        notes: ctx.notes,
        monster: m,
        styles,
    })
}

#[tauri::command]
pub async fn gear_upgrades(
    state: State<'_, AppState>,
    monster: String,
    budget: f64,
    on_task: bool,
) -> CmdResult<osrs_tools::gear::UpgradeView> {
    let setup = gear_setup(&state, on_task)?;
    let ctx = osrs_tools::gear::load(&state.hub, &setup)
        .await
        .map_err(|e| message(&e))?;
    let m = ctx.monster(&monster).map_err(|e| message(&e))?;
    osrs_tools::gear::upgrades(&state.hub, &ctx, &m, budget.max(0.0), 12)
        .await
        .map_err(|e| message(&e))
}

/// The best whole setup for a budget in one combat style.
#[tauri::command]
pub async fn gear_best_setup(
    state: State<'_, AppState>,
    monster: String,
    budget: f64,
    on_task: bool,
    style: Option<String>,
) -> CmdResult<osrs_tools::gear::SetupView> {
    let setup = gear_setup(&state, on_task)?;
    let ctx = osrs_tools::gear::load(&state.hub, &setup)
        .await
        .map_err(|e| message(&e))?;
    let m = ctx.monster(&monster).map_err(|e| message(&e))?;
    let class = style
        .as_deref()
        .and_then(osrs_tools::gear::class_named)
        .unwrap_or_else(|| ctx.current_class());
    osrs_tools::gear::best_setup(&state.hub, &ctx, &m, budget.max(0.0), class)
        .await
        .map_err(|e| message(&e))
}

/// Save a level for a skill the hiscores don't know (or clear it).
#[tauri::command]
pub fn set_level(state: State<'_, AppState>, skill: String, level: Option<u32>) -> CmdResult<()> {
    let skill = osrs_tools::training::skill_name(&skill)
        .ok_or("not a skill")?
        .to_string();
    state.update_config(|c| match level.filter(|l| (1..=99).contains(l)) {
        Some(l) => {
            c.levels.insert(skill, l);
        }
        None => {
            c.levels.remove(&skill);
        }
    })
}

// ---- Goals, progress, notes, bosses ----

fn who(state: &AppState) -> CmdResult<(String, bool, std::collections::BTreeMap<String, u32>)> {
    let c = state.config();
    Ok((
        c.player
            .name
            .clone()
            .ok_or("Set your RuneScape name first.")?,
        c.player.is_member(),
        c.levels.clone(),
    ))
}

#[tauri::command]
pub async fn goals_list(
    state: State<'_, AppState>,
) -> CmdResult<Vec<osrs_tools::journal::GoalView>> {
    let (name, members, levels) = who(&state)?;
    osrs_tools::journal::goal_progress(&state.hub, &name, members, &levels)
        .await
        .map_err(|e| message(&e))
}

#[tauri::command]
pub fn goal_add(state: State<'_, AppState>, goal: osrs_engine::goals::Goal) -> CmdResult<i64> {
    osrs_tools::journal::add_goal(&state.hub, &goal).map_err(|e| message(&e))
}

#[tauri::command]
pub fn goal_set_done(state: State<'_, AppState>, id: i64, done: bool) -> CmdResult<()> {
    osrs_tools::journal::set_goal_done(&state.hub, id, done).map_err(|e| message(&e))
}

#[tauri::command]
pub fn goal_remove(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    osrs_tools::journal::remove_goal(&state.hub, id).map_err(|e| message(&e))
}

#[tauri::command]
pub fn progress(
    state: State<'_, AppState>,
    days: u32,
) -> CmdResult<osrs_tools::journal::ProgressView> {
    let (name, _, _) = who(&state)?;
    osrs_tools::journal::progress(&state.hub, &name, days.clamp(1, 365)).map_err(|e| message(&e))
}

#[tauri::command]
pub fn notes_list(state: State<'_, AppState>) -> CmdResult<Vec<osrs_tools::journal::Note>> {
    osrs_tools::journal::notes(&state.hub).map_err(|e| message(&e))
}

#[tauri::command]
pub fn note_add(state: State<'_, AppState>, text: String) -> CmdResult<()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    state
        .hub
        .store()
        .add_note(
            &text.chars().take(140).collect::<String>(),
            true,
            osrs_store::now(),
        )
        .map(|_| ())
        .map_err(|e| message(&e))
}

#[tauri::command]
pub fn note_approve(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    state.hub.store().approve_note(id).map_err(|e| message(&e))
}

#[tauri::command]
pub fn note_remove(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    state.hub.store().remove_note(id).map_err(|e| message(&e))
}

#[tauri::command]
pub async fn bosses_readiness(
    state: State<'_, AppState>,
    boss: Option<String>,
    style: Option<String>,
) -> CmdResult<Vec<osrs_tools::journal::BossView>> {
    let setup = gear_setup(&state, false)?;
    let style = style.as_deref().and_then(osrs_tools::gear::class_named);
    osrs_tools::journal::readiness(&state.hub, &setup, boss.as_deref(), style)
        .await
        .map_err(|e| message(&e))
}
