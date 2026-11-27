//! The OpenAI-compatible chat API (`POST /chat/completions`), with tool
//! calling and streaming. Ollama, LM Studio and the llama.cpp server all
//! implement it, so [`OpenAiClient`] covers all three.

use std::future::Future;
use std::time::Duration;

use futures::StreamExt;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::{LlmError, OpenAiClient};

/// One message in a conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Message {
    System {
        content: String,
    },
    User {
        content: String,
    },
    Assistant {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tool_calls: Vec<ToolCall>,
    },
    Tool {
        tool_call_id: String,
        content: String,
    },
}

impl Message {
    pub fn system(text: impl Into<String>) -> Self {
        Message::System {
            content: text.into(),
        }
    }

    pub fn user(text: impl Into<String>) -> Self {
        Message::User {
            content: text.into(),
        }
    }

    pub fn assistant(text: impl Into<String>) -> Self {
        Message::Assistant {
            content: Some(text.into()),
            tool_calls: Vec::new(),
        }
    }
}

/// A tool call the model asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default = "function_type")]
    pub kind: String,
    pub function: FunctionCall,
}

fn function_type() -> String {
    "function".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    /// The arguments as a JSON string, the way the API sends them. Some
    /// servers send an object instead; both are accepted.
    #[serde(default, deserialize_with = "arguments_text")]
    pub arguments: String,
}

fn arguments_text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

/// A tool the model may call, described with a JSON schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    #[serde(rename = "type")]
    pub kind: String,
    pub function: FunctionSpec,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

impl ToolSpec {
    pub fn new(name: &str, description: &str, parameters: Value) -> Self {
        Self {
            kind: "function".into(),
            function: FunctionSpec {
                name: name.into(),
                description: description.into(),
                parameters,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Message>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    pub stream: bool,
}

impl ChatRequest {
    pub fn new(model: impl Into<String>, messages: Vec<Message>) -> Self {
        Self {
            model: model.into(),
            messages,
            tools: Vec::new(),
            temperature: None,
            max_tokens: None,
            stream: false,
        }
    }
}

/// What the model sent back for one request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reply {
    /// The visible text, with any `<think>` block removed.
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: Option<String>,
    pub usage: Option<Usage>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Usage {
    #[serde(default)]
    pub prompt_tokens: u32,
    #[serde(default)]
    pub completion_tokens: u32,
}

/// A piece of a streamed reply.
#[derive(Debug, Clone, PartialEq)]
pub enum Delta {
    /// Visible answer text.
    Text(String),
    /// The model is reasoning before it answers (the text isn't shown).
    Thinking,
}

/// A chat backend. [`OpenAiClient`] is the one implementation; the trait
/// exists so tests and later hosted providers can slot in.
pub trait Provider: Send + Sync {
    /// Whether to offer tools at all. Servers that can't call tools still
    /// chat, and slash commands still work.
    fn supports_tools(&self) -> bool {
        true
    }

    fn chat(&self, req: &ChatRequest) -> impl Future<Output = Result<Reply, LlmError>> + Send;

    /// Like [`Provider::chat`], but calls `on_delta` as text arrives.
    fn chat_stream(
        &self,
        req: &ChatRequest,
        on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> impl Future<Output = Result<Reply, LlmError>> + Send;
}

/// Answers can take a while on slow hardware; this only bounds a server
/// that has stopped responding.
const CHAT_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Deserialize)]
struct Completion {
    #[serde(default)]
    choices: Vec<Choice>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Choice {
    message: ReplyMessage,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct ReplyMessage {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ToolCall>>,
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<ChunkChoice>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct ChunkChoice {
    #[serde(default)]
    delta: ChunkDelta,
    finish_reason: Option<String>,
}

#[derive(Deserialize, Default)]
struct ChunkDelta {
    #[serde(default)]
    content: Option<String>,
    /// LM Studio and some others stream reasoning in its own field.
    #[serde(default, alias = "reasoning")]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ToolCallDelta>>,
}

#[derive(Deserialize)]
struct ToolCallDelta {
    #[serde(default)]
    index: Option<usize>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    function: Option<FunctionDelta>,
}

#[derive(Deserialize)]
struct FunctionDelta {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "optional_arguments")]
    arguments: Option<String>,
}

fn optional_arguments<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Null => None,
        Value::String(s) => Some(s),
        other => Some(other.to_string()),
    })
}

impl OpenAiClient {
    async fn post_chat(&self, req: &ChatRequest) -> Result<reqwest::Response, LlmError> {
        let url = format!("{}/chat/completions", self.base_url);
        let resp = self
            .http
            .post(&url)
            .timeout(CHAT_TIMEOUT)
            .json(req)
            .send()
            .await
            .map_err(|e| LlmError::Unreachable(self.base_url.clone(), e))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(LlmError::Rejected {
                status: status.as_u16(),
                message: server_message(&body),
            });
        }
        Ok(resp)
    }
}

/// Pull a readable message out of an error body (`{"error": {"message"}}`,
/// `{"error": "..."}` or plain text).
fn server_message(body: &str) -> String {
    let text = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            let err = v.get("error")?;
            err.get("message")
                .and_then(Value::as_str)
                .or_else(|| err.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.trim().to_string());
    text.chars().take(300).collect()
}

impl Provider for OpenAiClient {
    async fn chat(&self, req: &ChatRequest) -> Result<Reply, LlmError> {
        let mut req = req.clone();
        req.stream = false;
        let resp = self.post_chat(&req).await?;
        let completion: Completion = resp
            .json()
            .await
            .map_err(|e| LlmError::Decode(self.base_url.clone(), e))?;
        let Some(choice) = completion.choices.into_iter().next() else {
            return Ok(Reply {
                usage: completion.usage,
                ..Reply::default()
            });
        };
        let mut calls = choice.message.tool_calls.unwrap_or_default();
        number_calls(&mut calls);
        Ok(Reply {
            content: strip_thinking(choice.message.content.as_deref().unwrap_or_default()),
            tool_calls: calls,
            finish_reason: choice.finish_reason,
            usage: completion.usage,
        })
    }

    async fn chat_stream(
        &self,
        req: &ChatRequest,
        on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> Result<Reply, LlmError> {
        let mut req = req.clone();
        req.stream = true;
        let resp = self.post_chat(&req).await?;
        let mut stream = resp.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        let mut acc = StreamAccumulator::default();
        while let Some(bytes) = stream.next().await {
            let bytes = bytes.map_err(|e| LlmError::Decode(self.base_url.clone(), e))?;
            buffer.extend_from_slice(&bytes);
            while let Some(pos) = buffer.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = buffer.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&line);
                if acc.feed_line(line.trim(), on_delta) {
                    return Ok(acc.finish());
                }
            }
        }
        let rest = String::from_utf8_lossy(&buffer).to_string();
        acc.feed_line(rest.trim(), on_delta);
        Ok(acc.finish())
    }
}

/// Builds a [`Reply`] from server-sent events.
#[derive(Default)]
pub(crate) struct StreamAccumulator {
    raw: String,
    think: ThinkFilter,
    calls: Vec<ToolCall>,
    finish_reason: Option<String>,
    usage: Option<Usage>,
}

impl StreamAccumulator {
    /// Feed one SSE line. Returns true at the end of the stream.
    pub(crate) fn feed_line(
        &mut self,
        line: &str,
        on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> bool {
        let Some(data) = line.strip_prefix("data:") else {
            return false;
        };
        let data = data.trim();
        if data == "[DONE]" {
            return true;
        }
        let Ok(chunk) = serde_json::from_str::<Chunk>(data) else {
            return false;
        };
        if chunk.usage.is_some() {
            self.usage = chunk.usage;
        }
        for choice in chunk.choices {
            if let Some(reason) = choice.finish_reason {
                self.finish_reason = Some(reason);
            }
            let delta = choice.delta;
            if delta.reasoning_content.is_some_and(|r| !r.is_empty()) {
                on_delta(Delta::Thinking);
            }
            if let Some(text) = delta.content {
                self.raw.push_str(&text);
                let (visible, thinking) = self.think.push(&text);
                if thinking {
                    on_delta(Delta::Thinking);
                }
                if !visible.is_empty() {
                    on_delta(Delta::Text(visible));
                }
            }
            for part in delta.tool_calls.unwrap_or_default() {
                let index = part.index.unwrap_or(self.calls.len().saturating_sub(1));
                while self.calls.len() <= index {
                    self.calls.push(ToolCall {
                        id: String::new(),
                        kind: function_type(),
                        function: FunctionCall {
                            name: String::new(),
                            arguments: String::new(),
                        },
                    });
                }
                let call = &mut self.calls[index];
                if let Some(id) = part.id.filter(|id| !id.is_empty()) {
                    call.id = id;
                }
                if let Some(f) = part.function {
                    if let Some(name) = f.name {
                        call.function.name.push_str(&name);
                    }
                    if let Some(args) = f.arguments {
                        call.function.arguments.push_str(&args);
                    }
                }
            }
        }
        false
    }

    pub(crate) fn finish(self) -> Reply {
        let mut calls: Vec<ToolCall> = self
            .calls
            .into_iter()
            .filter(|c| !c.function.name.is_empty())
            .collect();
        number_calls(&mut calls);
        Reply {
            content: strip_thinking(&self.raw),
            tool_calls: calls,
            finish_reason: self.finish_reason,
            usage: self.usage,
        }
    }
}

/// Some servers leave tool call ids empty; the API needs them to pair
/// results with calls.
fn number_calls(calls: &mut [ToolCall]) {
    for (i, call) in calls.iter_mut().enumerate() {
        if call.id.is_empty() {
            call.id = format!("call_{i}");
        }
    }
}

/// Remove `<think>...</think>` reasoning that some models put in the answer.
pub fn strip_thinking(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    loop {
        match rest.find("<think>") {
            Some(start) => {
                out.push_str(&rest[..start]);
                match rest[start..].find("</think>") {
                    Some(end) => rest = &rest[start + end + "</think>".len()..],
                    None => break,
                }
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    // A reply that is only a closing tag (the opening one was in the prompt
    // template) keeps just what follows it.
    if let Some(end) = out.find("</think>") {
        out = out[end + "</think>".len()..].to_string();
    }
    out.trim().to_string()
}

/// Hides `<think>` blocks from streamed text as it arrives.
#[derive(Default)]
struct ThinkFilter {
    inside: bool,
    pending: String,
    /// Whether any visible text has been shown yet.
    started: bool,
}

impl ThinkFilter {
    /// Returns the text that can be shown now, and whether any of the input
    /// was hidden reasoning.
    fn push(&mut self, text: &str) -> (String, bool) {
        self.pending.push_str(text);
        let mut visible = String::new();
        let mut thinking = false;
        loop {
            if self.inside {
                thinking = true;
                match self.pending.find("</think>") {
                    Some(end) => {
                        self.pending.drain(..end + "</think>".len());
                        self.inside = false;
                    }
                    None => {
                        // Keep a tail in case the closing tag is split.
                        let keep = self.pending.len().min("</think>".len());
                        let cut = floor_char(&self.pending, self.pending.len() - keep);
                        self.pending.drain(..cut);
                        return (visible, thinking);
                    }
                }
            } else {
                match self.pending.find("<think>") {
                    Some(start) => {
                        visible.push_str(&self.pending[..start]);
                        self.pending.drain(..start + "<think>".len());
                        self.inside = true;
                    }
                    None => {
                        // Hold back anything that could be the start of a tag.
                        let hold = partial_tag_suffix(&self.pending, "<think>");
                        let cut = self.pending.len() - hold;
                        visible.push_str(&self.pending[..cut]);
                        self.pending.drain(..cut);
                        // Whitespace before the answer starts isn't worth showing.
                        if !self.started {
                            visible = visible.trim_start().to_string();
                            self.started = !visible.is_empty();
                        }
                        return (visible, thinking);
                    }
                }
            }
        }
    }
}

fn floor_char(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Length of the longest suffix of `s` that is a prefix of `tag`.
fn partial_tag_suffix(s: &str, tag: &str) -> usize {
    (1..tag.len().min(s.len() + 1))
        .rev()
        .find(|&n| s.is_char_boundary(s.len() - n) && tag.starts_with(&s[s.len() - n..]))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn collect(lines: &[&str]) -> (Reply, Vec<Delta>) {
        let mut acc = StreamAccumulator::default();
        let mut deltas = Vec::new();
        for line in lines {
            if acc.feed_line(line, &mut |d| deltas.push(d)) {
                break;
            }
        }
        (acc.finish(), deltas)
    }

    #[test]
    fn stream_assembles_tool_calls() {
        let (reply, _) = collect(&[
            r#"data: {"choices":[{"delta":{"role":"assistant","tool_calls":[{"index":0,"id":"abc","type":"function","function":{"name":"price_","arguments":""}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"lookup","arguments":"{\"item\":"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"whip\"}"}}]},"finish_reason":"tool_calls"}]}"#,
            "data: [DONE]",
        ]);
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].id, "abc");
        assert_eq!(reply.tool_calls[0].function.name, "price_lookup");
        assert_eq!(reply.tool_calls[0].function.arguments, r#"{"item":"whip"}"#);
        assert_eq!(reply.finish_reason.as_deref(), Some("tool_calls"));
    }

    #[test]
    fn stream_hides_think_blocks() {
        let (reply, deltas) = collect(&[
            r#"data: {"choices":[{"delta":{"content":"<thi"}}]}"#,
            r#"data: {"choices":[{"delta":{"content":"nk>hmm</th"}}]}"#,
            r#"data: {"choices":[{"delta":{"content":"ink>\n\nHello"}}]}"#,
            r#"data: {"choices":[{"delta":{"content":" there"}}]}"#,
            "data: [DONE]",
        ]);
        assert_eq!(reply.content, "Hello there");
        let text: String = deltas
            .iter()
            .filter_map(|d| match d {
                Delta::Text(t) => Some(t.as_str()),
                Delta::Thinking => None,
            })
            .collect();
        assert_eq!(text.trim(), "Hello there");
        assert!(deltas.contains(&Delta::Thinking));
    }

    #[test]
    fn strip_thinking_variants() {
        assert_eq!(strip_thinking("<think>x</think>\nHi"), "Hi");
        assert_eq!(strip_thinking("reasoning</think>Hi"), "Hi");
        assert_eq!(strip_thinking("Hi"), "Hi");
    }

    #[test]
    fn arguments_may_be_an_object() {
        let call: ToolCall = serde_json::from_str(
            r#"{"id":"1","type":"function","function":{"name":"x","arguments":{"a":1}}}"#,
        )
        .unwrap();
        assert_eq!(call.function.arguments, r#"{"a":1}"#);
    }

    #[test]
    fn messages_serialize_like_the_api() {
        let msg = Message::Tool {
            tool_call_id: "1".into(),
            content: "{}".into(),
        };
        assert_eq!(
            serde_json::to_string(&msg).unwrap(),
            r#"{"role":"tool","tool_call_id":"1","content":"{}"}"#
        );
        let msg = Message::assistant("hi");
        assert_eq!(
            serde_json::to_string(&msg).unwrap(),
            r#"{"role":"assistant","content":"hi"}"#
        );
    }

    #[tokio::test]
    async fn chat_round_trip_and_errors() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"choices":[{"message":{"role":"assistant","content":"","tool_calls":[{"id":"","type":"function","function":{"name":"get_player","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}"#,
            ))
            .mount(&server)
            .await;
        let client = OpenAiClient::new(reqwest::Client::new(), format!("{}/v1", server.uri()));
        let reply = client
            .chat(&ChatRequest::new("m", vec![Message::user("hi")]))
            .await
            .unwrap();
        assert_eq!(reply.tool_calls[0].function.name, "get_player");
        assert_eq!(reply.tool_calls[0].id, "call_0");

        let bad = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(400)
                    .set_body_string(r#"{"error":{"message":"model not loaded"}}"#),
            )
            .mount(&bad)
            .await;
        let client = OpenAiClient::new(reqwest::Client::new(), bad.uri());
        let err = client
            .chat(&ChatRequest::new("m", vec![Message::user("hi")]))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("model not loaded"), "{err}");
    }
}
