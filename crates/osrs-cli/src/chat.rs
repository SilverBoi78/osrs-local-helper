//! `osrs chat`: ask questions in plain English. The local model picks a
//! tool, the engine does the work, and the model puts it into words.
//! Slash commands (`/money`, `/price`, ...) skip the model entirely.

use std::io::{BufRead, IsTerminal, Write};

use anyhow::Result;
use osrs_llm::{
    AgentConfig, AgentEvent, Backend, Conversation, OpenAiClient, choose_target, run_turn,
};
use osrs_store::{Config, Hub};
use osrs_tools::assistant::{SLASH_HELP, run_slash};
use osrs_tools::{Assistant, PromptStyle, Slash, system_prompt_for};

struct Style {
    dim: &'static str,
    gold: &'static str,
    reset: &'static str,
}

fn style() -> Style {
    if std::io::stdout().is_terminal() {
        Style {
            dim: "\x1b[2m",
            gold: "\x1b[38;5;179m",
            reset: "\x1b[0m",
        }
    } else {
        Style {
            dim: "",
            gold: "",
            reset: "",
        }
    }
}

/// What answers the chat: the backend, the model id and a label for it.
struct Session {
    backend: Backend,
    model: String,
    label: String,
    style: PromptStyle,
}

/// The ChatGPT plan, if the player signed in with ChatGPT (in the desktop
/// app's Settings).
async fn chatgpt_session(
    http: &osrs_data::reqwest::Client,
    config: &Config,
    model: Option<String>,
) -> Result<Session, String> {
    let path = osrs_store::paths::chatgpt_file().map_err(|e| e.to_string())?;
    let auth = std::sync::Arc::new(osrs_llm::chatgpt::ChatGpt::load(http.clone(), path));
    if !auth.status().await.signed_in {
        return Err("not signed in to ChatGPT. Sign in under Settings in the desktop app".into());
    }
    let model = match model.or_else(|| config.model.chatgpt_model.clone()) {
        Some(m) => m,
        None => auth
            .models()
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .next()
            .map(|m| m.slug)
            .ok_or("the ChatGPT account lists no models")?,
    };
    Ok(Session {
        backend: Backend::ChatGpt(osrs_llm::responses::ResponsesClient::new(
            http.clone(),
            auth,
        )),
        model,
        label: "your ChatGPT plan".into(),
        style: PromptStyle::Hosted,
    })
}

pub async fn chat(
    config: &Config,
    hub: &Hub,
    question: Option<String>,
    model: Option<String>,
    endpoint: Option<String>,
    chatgpt: bool,
) -> Result<()> {
    let st = style();
    let http = osrs_data::client()?;
    // `--chatgpt`, or ChatGPT chosen in Settings and no local server named.
    let use_chatgpt = chatgpt || (config.model.uses_chatgpt() && endpoint.is_none());
    let session: Result<Session, String> = if use_chatgpt {
        chatgpt_session(&http, config, model).await
    } else {
        let endpoint = endpoint.or_else(|| config.model.endpoint.clone());
        let model = model.or_else(|| config.model.model.clone());
        choose_target(&http, endpoint.as_deref(), model.as_deref())
            .await
            .map(|t| Session {
                backend: Backend::Local(OpenAiClient::new(http.clone(), t.server.base_url.clone())),
                model: t.model,
                label: t.server.label,
                style: PromptStyle::Local,
            })
            .map_err(|e| e.to_string())
    };
    let style = session
        .as_ref()
        .map(|s| s.style)
        .unwrap_or(PromptStyle::Local);
    let assistant = Assistant::new(hub, config.player.name.clone(), config.player.is_member())
        .with_gear(config.gear.clone(), config.combat.clone())
        .with_levels(config.levels.clone())
        .with_style(style);

    let one_shot = question.is_some();
    if !one_shot {
        match &session {
            Ok(s) => println!(
                "{}Chatting with {} on {}.{} Type /help for commands that skip the model, /exit to quit.",
                st.dim, s.model, s.label, st.reset
            ),
            Err(e) => println!(
                "{}No AI model: {e}.{} Slash commands still work; type /help.",
                st.dim, st.reset
            ),
        }
    }

    let system = system_prompt_for(&assistant.profile().await, style);
    let mut history = Conversation::default();
    let stdin = std::io::stdin();
    let mut pending = question;

    loop {
        let line = match pending.take() {
            Some(q) => q,
            None if one_shot => return Ok(()),
            None => {
                print!("\n{}>{} ", st.gold, st.reset);
                std::io::stdout().flush()?;
                let mut line = String::new();
                if stdin.lock().read_line(&mut line)? == 0 {
                    println!();
                    return Ok(());
                }
                line
            }
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if matches!(line, "/exit" | "/quit" | "exit" | "quit") {
            return Ok(());
        }
        if line == "/clear" {
            history.clear();
            println!("{}Started a new conversation.{}", st.dim, st.reset);
            continue;
        }

        if let Some(slash) = Slash::parse(line) {
            match slash {
                Ok(Slash::Help) => println!("{SLASH_HELP}\n- `/clear` start over\n- `/exit` quit"),
                Ok(cmd) => match run_slash(&assistant, &cmd).await {
                    Ok(text) => println!("{text}"),
                    Err(e) => println!("{e}"),
                },
                Err(e) => println!("{e}"),
            }
            continue;
        }

        let session = match &session {
            Ok(s) => s,
            Err(e) => {
                println!("No AI model: {e}. Try a slash command such as /money.");
                continue;
            }
        };

        let agent = match session.style {
            PromptStyle::Hosted => AgentConfig::hosted(session.model.clone()),
            PromptStyle::Local => AgentConfig::new(session.model.clone()),
        };
        let mut thinking_shown = false;
        let mut printed_text = false;
        let mut stdout = std::io::stdout();
        let result = run_turn(
            &session.backend,
            &assistant,
            &agent,
            &system,
            &history.messages(),
            line,
            &mut |event| match event {
                AgentEvent::Thinking => {
                    if !thinking_shown && !printed_text && !st.dim.is_empty() {
                        print!("{}thinking…{}\r", st.dim, st.reset);
                        let _ = stdout.flush();
                        thinking_shown = true;
                    }
                }
                AgentEvent::Text { text } => {
                    if thinking_shown {
                        if !st.dim.is_empty() {
                            print!("\x1b[2K\r");
                        }
                        thinking_shown = false;
                    }
                    printed_text = true;
                    print!("{text}");
                    let _ = stdout.flush();
                }
                AgentEvent::ClearText => {
                    if printed_text {
                        println!();
                        printed_text = false;
                    }
                }
                AgentEvent::ToolStart {
                    name, arguments, ..
                } => {
                    if thinking_shown {
                        if !st.dim.is_empty() {
                            print!("\x1b[2K\r");
                        }
                        thinking_shown = false;
                    }
                    let args = arguments
                        .as_object()
                        .map(|a| {
                            a.iter()
                                .map(|(k, v)| {
                                    format!(
                                        "{k}={}",
                                        v.as_str().map(str::to_string).unwrap_or(v.to_string())
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default();
                    println!("{}  ↳ {name} {args}{}", st.dim, st.reset);
                }
                AgentEvent::ToolEnd { ok, summary, .. } => {
                    let mark = if ok { "✓" } else { "✗" };
                    println!("{}    {mark} {summary}{}", st.dim, st.reset);
                }
            },
        )
        .await;
        match result {
            Ok(turn) => {
                println!();
                if !turn.ungrounded.is_empty() {
                    println!(
                        "{}  ⚠ Double-check {}: no tool gave that number.{}",
                        st.dim,
                        turn.ungrounded.join(", "),
                        st.reset
                    );
                }
                history.push(&turn);
                // Notes the model asked to remember: ask before keeping them.
                for note in osrs_tools::journal::notes(hub)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|n| !n.approved)
                {
                    if one_shot || !std::io::stdin().is_terminal() {
                        println!(
                            "{}  (Asked to remember \"{}\": approve it in Settings.){}",
                            st.dim, note.text, st.reset
                        );
                        continue;
                    }
                    print!(
                        "{}  Remember \"{}\"? [y/N] {}",
                        st.gold, note.text, st.reset
                    );
                    std::io::stdout().flush()?;
                    let mut answer = String::new();
                    stdin.lock().read_line(&mut answer)?;
                    if matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
                        hub.store().approve_note(note.id)?;
                    } else {
                        hub.store().remove_note(note.id)?;
                    }
                }
            }
            Err(e) => println!("\nThe model server had a problem: {e}"),
        }
    }
}
