//! The agent loop: send the conversation, run the tools the model asks for,
//! send the results back, and repeat until the model answers in words.
//!
//! Limits keep small models from going in circles: at most
//! [`AgentConfig::max_tool_calls`] tool calls per question, and one retry for
//! a tool call whose arguments don't fit the schema. When that retry also
//! fails, the answer says plainly what went wrong instead of guessing.

use std::future::Future;
use std::time::Instant;

use serde::Serialize;
use serde_json::{Value, json};

use crate::LlmError;
use crate::chat::{ChatRequest, Delta, Message, Provider, Reply, ToolSpec};
use crate::{grounding, schema};

/// What a tool sends back.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    /// Compact JSON for the model.
    pub content: Value,
    /// One line for the person watching ("Abyssal whip · 1.41M").
    pub summary: String,
}

/// The tools a model can call.
pub trait Toolbox: Send + Sync {
    fn specs(&self) -> Vec<ToolSpec>;

    /// Run one tool with arguments that already passed schema validation.
    /// An `Err` is a message for the model ("no player called X").
    fn call(
        &self,
        name: &str,
        args: Value,
    ) -> impl Future<Output = Result<ToolOutput, String>> + Send;
}

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub model: String,
    pub max_tool_calls: usize,
    pub temperature: f32,
    pub stream: bool,
    /// Which numbers in the answer must come from the data.
    pub check_numbers: grounding::NumberCheck,
}

impl AgentConfig {
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            max_tool_calls: 6,
            temperature: 0.2,
            stream: true,
            check_numbers: grounding::NumberCheck::All,
        }
    }

    /// For a frontier model (ChatGPT): more room to look things up, and
    /// only GP amounts need backing, since it knows the game's fixed numbers.
    pub fn hosted(model: impl Into<String>) -> Self {
        Self {
            max_tool_calls: 10,
            check_numbers: grounding::NumberCheck::Money,
            ..Self::new(model)
        }
    }
}

/// Progress during a turn, for live display.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentEvent {
    /// The model is reasoning.
    Thinking,
    /// Answer text as it streams in.
    Text { text: String },
    /// A tool is about to run.
    ToolStart {
        id: String,
        name: String,
        arguments: Value,
    },
    /// A tool finished (or failed).
    ToolEnd {
        id: String,
        name: String,
        ok: bool,
        summary: String,
    },
    /// The streamed text so far was a preamble to a tool call, or is being
    /// replaced by a fallback message.
    ClearText,
}

/// A tool call made during a turn.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRecord {
    pub name: String,
    pub arguments: Value,
    pub ok: bool,
    /// The error for the model, if the call failed.
    pub error: Option<String>,
    pub summary: String,
    #[serde(skip)]
    pub content: Value,
}

/// The result of one question.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub answer: String,
    pub tools: Vec<ToolRecord>,
    /// Numbers in the answer that no tool or summary backs up.
    pub ungrounded: Vec<String>,
    /// Set when the turn fell back to a canned answer.
    pub failure: Option<String>,
    pub seconds: f64,
    pub requests: u32,
    /// This turn's messages (question, tool calls and results, answer), to
    /// keep in the conversation.
    #[serde(skip)]
    pub transcript: Vec<Message>,
}

/// The conversation so far. Earlier turns are kept as question and answer
/// only; the latest turn keeps its tool results too, so a follow-up ("which
/// of those sells best?") can use the numbers without fetching them again.
#[derive(Debug, Clone, Default)]
pub struct Conversation {
    turns: Vec<Vec<Message>>,
}

/// Turns kept; small models do better with a short context.
const KEEP_TURNS: usize = 5;

impl Conversation {
    pub fn push(&mut self, turn: &Turn) {
        self.turns.push(turn.transcript.clone());
        let excess = self.turns.len().saturating_sub(KEEP_TURNS);
        self.turns.drain(..excess);
    }

    pub fn clear(&mut self) {
        self.turns.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    /// The history to send with the next question.
    pub fn messages(&self) -> Vec<Message> {
        let mut out = Vec::new();
        for (i, turn) in self.turns.iter().enumerate() {
            if i + 1 == self.turns.len() {
                out.extend(turn.iter().cloned());
            } else {
                out.extend(turn.first().cloned());
                out.extend(turn.last().cloned().filter(|_| turn.len() > 1));
            }
        }
        out
    }
}

/// Answer one user message.
///
/// `history` is the earlier conversation (user and assistant messages),
/// without the system prompt, which is passed separately.
pub async fn run_turn<P: Provider, T: Toolbox>(
    provider: &P,
    toolbox: &T,
    config: &AgentConfig,
    system: &str,
    history: &[Message],
    user: &str,
    on_event: &mut (dyn FnMut(AgentEvent) + Send),
) -> Result<Turn, LlmError> {
    let started = Instant::now();
    let specs = if provider.supports_tools() {
        toolbox.specs()
    } else {
        Vec::new()
    };
    let mut messages = Vec::with_capacity(history.len() + 4);
    messages.push(Message::system(system));
    messages.extend_from_slice(history);
    messages.push(Message::user(user));

    let mut records: Vec<ToolRecord> = Vec::new();
    let mut retried_bad_args = false;
    let mut requests = 0u32;

    loop {
        let out_of_calls = records.len() >= config.max_tool_calls;
        let mut req = ChatRequest::new(config.model.clone(), messages.clone());
        req.temperature = Some(config.temperature);
        if !out_of_calls {
            req.tools = specs.clone();
        } else {
            // Many chat templates only allow one system message, at the
            // start, so the nudge goes there rather than at the end.
            let mut nudged = messages.clone();
            if let Some(Message::System { content }) = nudged.first_mut() {
                content.push_str(
                    "\n\nYou have used all your tool calls for this question. Answer now using only the tool results above.",
                );
            }
            req.messages = nudged;
        }

        requests += 1;
        let mut streamed_text = false;
        let reply: Reply = if config.stream {
            provider
                .chat_stream(&req, &mut |delta| match delta {
                    Delta::Text(text) => {
                        streamed_text = true;
                        on_event(AgentEvent::Text { text });
                    }
                    Delta::Thinking => on_event(AgentEvent::Thinking),
                })
                .await?
        } else {
            let reply = provider.chat(&req).await?;
            if !reply.content.is_empty() && reply.tool_calls.is_empty() {
                on_event(AgentEvent::Text {
                    text: reply.content.clone(),
                });
            }
            reply
        };

        tracing::debug!(finish = ?reply.finish_reason, usage = ?reply.usage, "model reply");
        if reply.tool_calls.is_empty() || out_of_calls {
            let answer = if reply.content.trim().is_empty() {
                let text = "Sorry, I couldn't come up with an answer. Try asking another way, or use a slash command like /money.";
                on_event(AgentEvent::ClearText);
                on_event(AgentEvent::Text { text: text.into() });
                text.to_string()
            } else {
                reply.content.clone()
            };
            messages.push(Message::assistant(answer.clone()));
            return Ok(finish(
                answer,
                records,
                None,
                &messages,
                history.len() + 1,
                started,
                requests,
                config.check_numbers,
            ));
        }

        // Text before a tool call is a preamble ("Let me check..."); drop it
        // from the screen so the final answer reads cleanly.
        if streamed_text {
            on_event(AgentEvent::ClearText);
        }
        messages.push(Message::Assistant {
            content: (!reply.content.is_empty()).then(|| reply.content.clone()),
            tool_calls: reply.tool_calls.clone(),
        });

        for call in &reply.tool_calls {
            let name = call.function.name.as_str();
            let raw_args: Value = serde_json::from_str(&call.function.arguments)
                .unwrap_or(Value::String(call.function.arguments.clone()));
            let spec = specs.iter().find(|s| s.function.name == name);
            let checked = match spec {
                None => Err(format!(
                    "there is no tool called \"{name}\". Available tools: {}",
                    specs
                        .iter()
                        .map(|s| s.function.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
                Some(spec) => schema::validate(&spec.function.parameters, raw_args.clone()),
            };
            let args = match checked {
                Ok(args) => args,
                Err(problem) => {
                    let record = ToolRecord {
                        name: name.to_string(),
                        arguments: raw_args,
                        ok: false,
                        error: Some(problem.clone()),
                        summary: "Couldn't use the tool".into(),
                        content: Value::Null,
                    };
                    on_event(AgentEvent::ToolEnd {
                        id: call.id.clone(),
                        name: name.to_string(),
                        ok: false,
                        summary: record.summary.clone(),
                    });
                    records.push(record);
                    if retried_bad_args {
                        let failure = format!("the model called {name} wrongly twice ({problem})");
                        let answer = format!(
                            "Sorry, I couldn't look that up: the AI model kept sending the {name} tool \
                             arguments it can't use ({problem}). Try rephrasing, or use a slash command \
                             such as /money, /price or /player, which don't need the model."
                        );
                        on_event(AgentEvent::ClearText);
                        on_event(AgentEvent::Text {
                            text: answer.clone(),
                        });
                        messages.push(Message::assistant(answer.clone()));
                        return Ok(finish(
                            answer,
                            records,
                            Some(failure),
                            &messages,
                            history.len() + 1,
                            started,
                            requests,
                            config.check_numbers,
                        ));
                    }
                    retried_bad_args = true;
                    messages.push(Message::Tool {
                        tool_call_id: call.id.clone(),
                        content: json!({
                            "error": problem,
                            "hint": "Fix the arguments and call the tool again."
                        })
                        .to_string(),
                    });
                    continue;
                }
            };

            on_event(AgentEvent::ToolStart {
                id: call.id.clone(),
                name: name.to_string(),
                arguments: args.clone(),
            });
            let result = toolbox.call(name, args.clone()).await;
            tracing::debug!(tool = name, result = ?result.as_ref().map(|o| &o.content), "tool result");
            let (content, record) = match result {
                Ok(out) => (
                    out.content.clone(),
                    ToolRecord {
                        name: name.to_string(),
                        arguments: args,
                        ok: true,
                        error: None,
                        summary: out.summary,
                        content: out.content,
                    },
                ),
                Err(message) => (
                    json!({ "error": message }),
                    ToolRecord {
                        name: name.to_string(),
                        arguments: args,
                        ok: false,
                        error: Some(message.clone()),
                        summary: message,
                        content: Value::Null,
                    },
                ),
            };
            on_event(AgentEvent::ToolEnd {
                id: call.id.clone(),
                name: name.to_string(),
                ok: record.ok,
                summary: record.summary.clone(),
            });
            records.push(record);
            messages.push(Message::Tool {
                tool_call_id: call.id.clone(),
                content: content.to_string(),
            });
        }
    }
}

/// `messages` is everything sent this turn (system, history, question,
/// tool traffic, answer); this turn's part starts at `turn_start`.
#[allow(clippy::too_many_arguments)]
fn finish(
    answer: String,
    tools: Vec<ToolRecord>,
    failure: Option<String>,
    messages: &[Message],
    turn_start: usize,
    started: Instant,
    requests: u32,
    check_numbers: grounding::NumberCheck,
) -> Turn {
    let contents: Vec<&Value> = tools.iter().map(|t| &t.content).collect();
    let args: Vec<&Value> = tools.iter().map(|t| &t.arguments).collect();
    let all: Vec<&Value> = contents.into_iter().chain(args).collect();
    // Numbers may come from the system prompt, the question, or anything
    // earlier in the conversation (including the last turn's tool results).
    let context: Vec<&str> = messages[..messages.len() - 1]
        .iter()
        .filter_map(|m| match m {
            Message::System { content } | Message::User { content } => Some(content.as_str()),
            Message::Tool { content, .. } => Some(content.as_str()),
            Message::Assistant { .. } => None,
        })
        .collect();
    let ungrounded = if failure.is_some() {
        Vec::new()
    } else {
        grounding::ungrounded_with(&answer, &context, &all, check_numbers)
    };
    Turn {
        answer,
        tools,
        ungrounded,
        failure,
        seconds: started.elapsed().as_secs_f64(),
        requests,
        transcript: messages[turn_start.min(messages.len())..].to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{FunctionCall, ToolCall};
    use std::sync::Mutex;

    /// A scripted model: returns the replies in order, and records requests.
    struct Script {
        replies: Mutex<Vec<Reply>>,
        seen: Mutex<Vec<ChatRequest>>,
    }

    impl Script {
        fn new(replies: Vec<Reply>) -> Self {
            Self {
                replies: Mutex::new(replies.into_iter().rev().collect()),
                seen: Mutex::default(),
            }
        }
    }

    impl Provider for Script {
        async fn chat(&self, req: &ChatRequest) -> Result<Reply, LlmError> {
            self.seen.lock().unwrap().push(req.clone());
            Ok(self.replies.lock().unwrap().pop().unwrap_or_default())
        }

        async fn chat_stream(
            &self,
            req: &ChatRequest,
            on_delta: &mut (dyn FnMut(Delta) + Send),
        ) -> Result<Reply, LlmError> {
            let reply = self.chat(req).await?;
            if !reply.content.is_empty() {
                on_delta(Delta::Text(reply.content.clone()));
            }
            Ok(reply)
        }
    }

    struct Tools;

    impl Toolbox for Tools {
        fn specs(&self) -> Vec<ToolSpec> {
            vec![ToolSpec::new(
                "price_lookup",
                "Price of an item",
                json!({"type":"object","properties":{"item":{"type":"string"}},"required":["item"]}),
            )]
        }

        async fn call(&self, _name: &str, args: Value) -> Result<ToolOutput, String> {
            let item = args["item"].as_str().unwrap_or_default().to_string();
            if item == "nothing" {
                return Err("no item called nothing".into());
            }
            Ok(ToolOutput {
                content: json!({"item": item, "buy": 1_412_000}),
                summary: format!("{item} · 1.41M"),
            })
        }
    }

    fn call(args: &str) -> Reply {
        Reply {
            tool_calls: vec![ToolCall {
                id: "c1".into(),
                kind: "function".into(),
                function: FunctionCall {
                    name: "price_lookup".into(),
                    arguments: args.into(),
                },
            }],
            ..Reply::default()
        }
    }

    fn text(t: &str) -> Reply {
        Reply {
            content: t.into(),
            ..Reply::default()
        }
    }

    async fn run(script: &Script) -> (Turn, Vec<AgentEvent>) {
        let mut events = Vec::new();
        let turn = run_turn(
            script,
            &Tools,
            &AgentConfig::new("m"),
            "system",
            &[],
            "price of a whip?",
            &mut |e| events.push(e),
        )
        .await
        .unwrap();
        (turn, events)
    }

    #[tokio::test]
    async fn calls_a_tool_then_answers() {
        let script = Script::new(vec![
            call(r#"{"item":"Abyssal whip"}"#),
            text("An abyssal whip costs about 1.41M."),
        ]);
        let (turn, events) = run(&script).await;
        assert_eq!(turn.answer, "An abyssal whip costs about 1.41M.");
        assert_eq!(turn.tools.len(), 1);
        assert!(turn.ungrounded.is_empty());
        assert!(
            events
                .iter()
                .any(|e| matches!(e, AgentEvent::ToolStart { .. }))
        );
        let seen = script.seen.lock().unwrap();
        assert!(matches!(
            seen[1].messages.last(),
            Some(Message::Tool { .. })
        ));
    }

    #[tokio::test]
    async fn bad_arguments_get_one_retry() {
        let script = Script::new(vec![call("{}"), call(r#"{"item":"whip"}"#), text("1.41M.")]);
        let (turn, _) = run(&script).await;
        assert_eq!(turn.failure, None);
        assert_eq!(turn.tools.len(), 2);
        assert!(!turn.tools[0].ok);
        let seen = script.seen.lock().unwrap();
        let Some(Message::Tool { content, .. }) = seen[1].messages.last() else {
            panic!("expected the error to go back to the model");
        };
        assert!(content.contains("missing required argument"));
    }

    #[tokio::test]
    async fn second_bad_call_falls_back() {
        let script = Script::new(vec![call("{}"), call("{}")]);
        let (turn, events) = run(&script).await;
        assert!(turn.failure.is_some());
        assert!(turn.answer.contains("/price"));
        assert!(events.contains(&AgentEvent::ClearText));
    }

    #[tokio::test]
    async fn tool_errors_reach_the_model() {
        let script = Script::new(vec![
            call(r#"{"item":"nothing"}"#),
            text("I couldn't find it."),
        ]);
        let (turn, _) = run(&script).await;
        assert_eq!(turn.answer, "I couldn't find it.");
        assert_eq!(
            turn.tools[0].error.as_deref(),
            Some("no item called nothing")
        );
    }

    #[tokio::test]
    async fn tool_calls_are_capped() {
        let mut replies: Vec<Reply> = (0..10).map(|_| call(r#"{"item":"whip"}"#)).collect();
        replies.insert(6, text("Done."));
        let script = Script::new(replies);
        let (turn, _) = run(&script).await;
        assert_eq!(turn.tools.len(), 6);
        assert_eq!(turn.answer, "Done.");
        let seen = script.seen.lock().unwrap();
        let last = seen.last().unwrap();
        assert!(last.tools.is_empty());
        // Only one system message, and it comes first (templates insist).
        let systems: Vec<usize> = last
            .messages
            .iter()
            .enumerate()
            .filter(|(_, m)| matches!(m, Message::System { .. }))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(systems, vec![0]);
    }

    #[tokio::test]
    async fn conversation_keeps_the_last_tool_results() {
        let script = Script::new(vec![
            call(r#"{"item":"whip"}"#),
            text("1.41M."),
            text("Yes."),
        ]);
        let mut convo = Conversation::default();
        let first = run_turn(
            &script,
            &Tools,
            &AgentConfig::new("m"),
            "s",
            &convo.messages(),
            "whip?",
            &mut |_| {},
        )
        .await
        .unwrap();
        assert_eq!(first.transcript.len(), 4, "question, call, result, answer");
        convo.push(&first);
        assert!(matches!(convo.messages()[2], Message::Tool { .. }));
        let second = run_turn(
            &script,
            &Tools,
            &AgentConfig::new("m"),
            "s",
            &convo.messages(),
            "sure?",
            &mut |_| {},
        )
        .await
        .unwrap();
        convo.push(&second);
        // The older turn shrinks to question and answer.
        let msgs = convo.messages();
        assert_eq!(msgs.len(), 4);
        assert!(msgs.iter().all(|m| !matches!(m, Message::Tool { .. })));
    }

    #[tokio::test]
    async fn flags_made_up_numbers() {
        let script = Script::new(vec![
            call(r#"{"item":"whip"}"#),
            text("It's 2.5M right now."),
        ]);
        let (turn, _) = run(&script).await;
        assert_eq!(turn.ungrounded, vec!["2.5M"]);
    }
}
