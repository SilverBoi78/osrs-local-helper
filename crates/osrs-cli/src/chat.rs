//! `osrs chat`: ask questions in plain English. The local model picks a
//! tool, the engine does the work, and the model puts it into words.
//! Slash commands (`/money`, `/price`, ...) skip the model entirely.

use std::io::{BufRead, IsTerminal, Write};

use anyhow::Result;
use osrs_llm::{AgentConfig, AgentEvent, Message, OpenAiClient, choose_target, run_turn};
use osrs_store::{Config, Hub};
use osrs_tools::assistant::{SLASH_HELP, run_slash};
use osrs_tools::{Assistant, Slash, player_summary, system_prompt};

/// Keep the conversation short: small models do better with less context.
const HISTORY_MESSAGES: usize = 10;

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

pub async fn chat(
    config: &Config,
    hub: &Hub,
    question: Option<String>,
    model: Option<String>,
    endpoint: Option<String>,
) -> Result<()> {
    let st = style();
    let http = osrs_data::client()?;
    let endpoint = endpoint.or_else(|| config.model.endpoint.clone());
    let model = model.or_else(|| config.model.model.clone());
    let target = choose_target(&http, endpoint.as_deref(), model.as_deref()).await;
    let assistant = Assistant::new(hub, config.player.name.clone(), config.player.is_member());

    let client = target
        .as_ref()
        .ok()
        .map(|t| OpenAiClient::new(http.clone(), t.server.base_url.clone()));
    let one_shot = question.is_some();
    if !one_shot {
        match &target {
            Ok(t) => println!(
                "{}Chatting with {} on {}.{} Type /help for commands that skip the model, /exit to quit.",
                st.dim, t.model, t.server.label, st.reset
            ),
            Err(e) => println!(
                "{}No AI model: {e}.{} Slash commands still work; type /help.",
                st.dim, st.reset
            ),
        }
    }

    let summary = player_summary(
        hub,
        config.player.name.as_deref(),
        config.player.is_member(),
    )
    .await;
    let system = system_prompt(&summary);
    let mut history: Vec<Message> = Vec::new();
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

        let (Ok(target), Some(client)) = (&target, &client) else {
            match &target {
                Err(e) => println!("No AI model: {e}. Try a slash command such as /money."),
                Ok(_) => unreachable!(),
            }
            continue;
        };

        let agent = AgentConfig::new(target.model.clone());
        let mut thinking_shown = false;
        let mut printed_text = false;
        let mut stdout = std::io::stdout();
        let result = run_turn(
            client,
            &assistant,
            &agent,
            &system,
            &history,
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
                history.push(Message::user(line));
                history.push(Message::assistant(turn.answer));
                if history.len() > HISTORY_MESSAGES {
                    history.drain(..history.len() - HISTORY_MESSAGES);
                }
            }
            Err(e) => println!("\nThe model server had a problem: {e}"),
        }
    }
}
