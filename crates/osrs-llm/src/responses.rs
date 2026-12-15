//! Chat through the player's ChatGPT plan: OpenAI's Responses API
//! (`POST /v1/responses`) with a Sign in with ChatGPT access token.
//!
//! The rest of the app speaks chat-completions messages; this translates.
//! System text goes in `instructions`, tool calls and results become
//! `function_call` / `function_call_output` items, and the tools are grouped
//! in one namespace, as the plan-usage preview asks. Plan usage requires
//! `store: false` and `stream: true`, and doesn't take `temperature` or
//! `max_output_tokens`, so neither is sent.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures::StreamExt;
use serde_json::{Value, json};

use crate::LlmError;
use crate::chat::{ChatRequest, Delta, FunctionCall, Message, Provider, Reply, ToolCall, ToolSpec};
use crate::chatgpt::{AuthError, ChatGpt};

/// Bounds a stream that has stopped sending; answers themselves stream.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(300);
/// The namespace the app's tools are grouped under.
const NAMESPACE: &str = "osrs";
/// How hard the model thinks before answering. Some newer models default to
/// little or no reasoning, which shows in answers that weigh options
/// against an account. Plan usage doesn't list `reasoning` among the fields
/// it rejects, but if a model or the server refuses it anyway, the request
/// is sent again without it, and it isn't sent again.
const REASONING_EFFORT: &str = "medium";

/// A [`Provider`] backed by the signed-in ChatGPT account.
#[derive(Clone)]
pub struct ResponsesClient {
    http: reqwest::Client,
    auth: Arc<ChatGpt>,
    /// Cleared when the server refuses the `reasoning` setting.
    send_reasoning: Arc<AtomicBool>,
}

impl ResponsesClient {
    pub fn new(http: reqwest::Client, auth: Arc<ChatGpt>) -> Self {
        Self {
            http,
            auth,
            send_reasoning: Arc::new(AtomicBool::new(true)),
        }
    }
}

impl Provider for ResponsesClient {
    async fn chat(&self, req: &ChatRequest) -> Result<Reply, LlmError> {
        // Plan usage only streams; collect it.
        self.chat_stream(req, &mut |_| {}).await
    }

    async fn chat_stream(
        &self,
        req: &ChatRequest,
        on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> Result<Reply, LlmError> {
        let token = self.auth.access_token().await.map_err(auth_error)?;
        let url = format!("{}/responses", self.auth.api_base());
        let resp = loop {
            let reasoning = self.send_reasoning.load(Ordering::Relaxed);
            let mut body = request_body(req);
            if reasoning {
                body["reasoning"] = json!({"effort": REASONING_EFFORT});
            }
            let resp = self
                .http
                .post(&url)
                .bearer_auth(&token)
                .json(&body)
                .timeout(RESPONSE_TIMEOUT)
                .send()
                .await
                .map_err(|e| {
                    LlmError::Hosted(format!("couldn't reach OpenAI ({})", e.without_url()))
                })?;
            let status = resp.status();
            if status.is_success() {
                break resp;
            }
            let text = resp.text().await.unwrap_or_default();
            if reasoning && status.as_u16() == 400 && text.contains("reasoning") {
                tracing::info!("the server refused the reasoning setting; sending without it");
                self.send_reasoning.store(false, Ordering::Relaxed);
                continue;
            }
            return Err(LlmError::Hosted(explain_error(status.as_u16(), &text)));
        };

        let mut stream = resp.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        let mut events = EventReader::default();
        while let Some(bytes) = stream.next().await {
            let bytes = bytes.map_err(|e| {
                LlmError::Hosted(format!("the answer was cut off ({})", e.without_url()))
            })?;
            buffer.extend_from_slice(&bytes);
            while let Some(pos) = buffer.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = buffer.drain(..=pos).collect();
                if let Some(done) =
                    events.feed_line(String::from_utf8_lossy(&line).trim(), on_delta)
                {
                    return done;
                }
            }
        }
        if let Some(done) = events.feed_line(String::from_utf8_lossy(&buffer).trim(), on_delta) {
            return done;
        }
        Err(LlmError::Hosted(
            "the answer stopped before it finished. Try again".into(),
        ))
    }
}

fn auth_error(e: AuthError) -> LlmError {
    match e {
        AuthError::SignedOut => LlmError::Hosted(
            "you're signed out of ChatGPT. Sign in again in Settings, or switch back to your local model"
                .into(),
        ),
        other => LlmError::Hosted(other.to_string()),
    }
}

/// The `POST /v1/responses` body for a chat request.
pub(crate) fn request_body(req: &ChatRequest) -> Value {
    let mut instructions = Vec::new();
    let mut input = Vec::new();
    for message in &req.messages {
        match message {
            Message::System { content } => instructions.push(content.clone()),
            Message::User { content } => input.push(json!({"role": "user", "content": content})),
            Message::Assistant {
                content,
                tool_calls,
            } => {
                if let Some(text) = content.as_ref().filter(|t| !t.trim().is_empty()) {
                    input.push(json!({"role": "assistant", "content": text}));
                }
                for call in tool_calls {
                    input.push(json!({
                        "type": "function_call",
                        "call_id": call.id,
                        "name": call.function.name,
                        "arguments": call.function.arguments,
                    }));
                }
            }
            Message::Tool {
                tool_call_id,
                content,
            } => input.push(json!({
                "type": "function_call_output",
                "call_id": tool_call_id,
                "output": content,
            })),
        }
    }
    let mut body = json!({
        "model": req.model,
        "input": input,
        "store": false,
        "stream": true,
    });
    if !instructions.is_empty() {
        body["instructions"] = instructions.join("\n\n").into();
    }
    if !req.tools.is_empty() {
        body["tools"] = json!([namespace(&req.tools)]);
    }
    body
}

fn namespace(tools: &[ToolSpec]) -> Value {
    let functions: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "name": t.function.name,
                "description": t.function.description,
                "parameters": t.function.parameters,
                // The schemas use optional fields, which strict mode rejects;
                // the agent validates arguments itself.
                "strict": false,
            })
        })
        .collect();
    json!({
        "type": "namespace",
        "name": NAMESPACE,
        "description": "Old School RuneScape Local Helper: this player's stats, live Grand Exchange prices, money making, training, gear and bosses.",
        "tools": functions,
    })
}

/// Reads the server-sent events of one response.
#[derive(Default)]
struct EventReader {
    event: Option<String>,
    streamed: String,
}

impl EventReader {
    /// Feed one line. `Some` once the response has finished or failed.
    fn feed_line(
        &mut self,
        line: &str,
        on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> Option<Result<Reply, LlmError>> {
        if let Some(name) = line.strip_prefix("event:") {
            self.event = Some(name.trim().to_string());
            return None;
        }
        let data = line.strip_prefix("data:")?.trim();
        if data == "[DONE]" {
            return None;
        }
        let value: Value = serde_json::from_str(data).ok()?;
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| self.event.take())
            .unwrap_or_default();
        match kind.as_str() {
            "response.output_text.delta" => {
                if let Some(text) = value.get("delta").and_then(Value::as_str) {
                    self.streamed.push_str(text);
                    on_delta(Delta::Text(text.to_string()));
                }
                None
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                on_delta(Delta::Thinking);
                None
            }
            "response.completed" => Some(Ok(reply_from(
                value.get("response").unwrap_or(&Value::Null),
                &self.streamed,
            ))),
            "response.incomplete" => {
                let reason = value
                    .pointer("/response/incomplete_details/reason")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown reason");
                Some(Err(LlmError::Hosted(format!(
                    "ChatGPT stopped before finishing ({reason}). Try again"
                ))))
            }
            "response.failed" | "error" => {
                let error = value
                    .pointer("/response/error")
                    .or_else(|| value.get("error"))
                    .cloned()
                    .unwrap_or(value.clone());
                Some(Err(LlmError::Hosted(explain_code(
                    error.get("code").and_then(Value::as_str),
                    error.get("message").and_then(Value::as_str),
                    error.get("param").and_then(Value::as_str),
                ))))
            }
            _ => None,
        }
    }
}

/// The text and tool calls from a finished response.
fn reply_from(response: &Value, streamed: &str) -> Reply {
    let mut text = String::new();
    let mut calls = Vec::new();
    for item in response
        .get("output")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match item.get("type").and_then(Value::as_str) {
            Some("message") => {
                for part in item
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if part.get("type").and_then(Value::as_str) == Some("output_text")
                        && let Some(t) = part.get("text").and_then(Value::as_str)
                    {
                        text.push_str(t);
                    }
                }
            }
            Some("function_call") => {
                let name = item.get("name").and_then(Value::as_str).unwrap_or_default();
                let arguments = match item.get("arguments") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Null) | None => String::new(),
                    Some(other) => other.to_string(),
                };
                let id = item
                    .get("call_id")
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                calls.push(ToolCall {
                    id,
                    kind: "function".into(),
                    function: FunctionCall {
                        name: strip_namespace(name).to_string(),
                        arguments,
                    },
                });
            }
            _ => {}
        }
    }
    if text.is_empty() {
        text = streamed.to_string();
    }
    let usage = response.get("usage").map(|u| crate::chat::Usage {
        prompt_tokens: u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0) as u32,
        completion_tokens: u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0) as u32,
    });
    Reply {
        content: text,
        finish_reason: Some(
            if calls.is_empty() {
                "stop"
            } else {
                "tool_calls"
            }
            .into(),
        ),
        tool_calls: calls,
        usage,
    }
}

/// Tool names may come back qualified by their namespace.
fn strip_namespace(name: &str) -> &str {
    for sep in [".", "__", "/", ":"] {
        if let Some(rest) = name
            .strip_prefix(NAMESPACE)
            .and_then(|n| n.strip_prefix(sep))
        {
            return rest;
        }
    }
    name
}

/// A readable message for an error reply before the stream starts.
fn explain_error(status: u16, body: &str) -> String {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    if let Some(error) = value.get("error").filter(|e| e.is_object()) {
        return explain_code(
            error.get("code").and_then(Value::as_str),
            error.get("message").and_then(Value::as_str),
            error.get("param").and_then(Value::as_str),
        );
    }
    let detail = value
        .get("detail")
        .and_then(Value::as_str)
        .map(|d| format!(" ({d})"))
        .unwrap_or_default();
    match status {
        401 => format!("ChatGPT didn't accept the sign-in{detail}. Sign in again in Settings"),
        403 => format!("ChatGPT plan usage isn't available for this account here{detail}"),
        503 => format!("ChatGPT is busy right now{detail}. Try again in a minute"),
        _ => format!("ChatGPT answered with status {status}{detail}"),
    }
}

fn explain_code(code: Option<&str>, message: Option<&str>, param: Option<&str>) -> String {
    match code {
        Some("subscription_sharing_usage_limit_exceeded") => {
            "You've used up your ChatGPT plan's allowance for now. See chatgpt.com/settings/usage, \
             or switch back to your local model in Settings."
                .into()
        }
        Some("subscription_sharing_user_not_eligible") => {
            "This ChatGPT account can't use its plan in other apps. It needs ChatGPT Plus or Pro."
                .into()
        }
        Some(
            "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable",
        ) => "ChatGPT plan usage is unavailable right now. Try again in a minute.".into(),
        Some("subscription_sharing_invalid_user") => {
            "ChatGPT didn't recognise the sign-in. Sign in again in Settings.".into()
        }
        Some("subscription_sharing_unsupported_capability") => format!(
            "ChatGPT doesn't support part of this request{}. Please report this as a bug.",
            param.map(|p| format!(" ({p})")).unwrap_or_default()
        ),
        Some(other) => format!("ChatGPT returned an error: {}", message.unwrap_or(other)),
        None => format!(
            "ChatGPT returned an error: {}",
            message.unwrap_or("unknown error")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::ToolSpec;

    #[test]
    fn body_translates_messages_and_tools() {
        let mut req = ChatRequest::new(
            "gpt-test",
            vec![
                Message::system("Be helpful."),
                Message::user("Price of a shark?"),
                Message::Assistant {
                    content: None,
                    tool_calls: vec![ToolCall {
                        id: "call_1".into(),
                        kind: "function".into(),
                        function: FunctionCall {
                            name: "price_lookup".into(),
                            arguments: r#"{"item":"shark"}"#.into(),
                        },
                    }],
                },
                Message::Tool {
                    tool_call_id: "call_1".into(),
                    content: r#"{"price":900}"#.into(),
                },
            ],
        );
        req.tools = vec![ToolSpec::new(
            "price_lookup",
            "Live price",
            json!({"type": "object", "properties": {"item": {"type": "string"}}}),
        )];
        req.temperature = Some(0.2);
        let body = request_body(&req);
        assert_eq!(body["instructions"], "Be helpful.");
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert!(body.get("temperature").is_none());
        let input = body["input"].as_array().unwrap();
        assert_eq!(input[0]["role"], "user");
        assert_eq!(input[1]["type"], "function_call");
        assert_eq!(input[1]["call_id"], "call_1");
        assert_eq!(input[2]["type"], "function_call_output");
        assert_eq!(body["tools"][0]["type"], "namespace");
        assert_eq!(body["tools"][0]["tools"][0]["name"], "price_lookup");
    }

    #[test]
    fn stream_gives_text_then_the_finished_reply() {
        let mut reader = EventReader::default();
        let mut seen = String::new();
        let mut on = |d: Delta| {
            if let Delta::Text(t) = d {
                seen.push_str(&t);
            }
        };
        let lines = [
            "event: response.output_text.delta",
            r#"data: {"type":"response.output_text.delta","delta":"Hel"}"#,
            r#"data: {"type":"response.output_text.delta","delta":"lo"}"#,
            r#"data: {"type":"response.completed","response":{"output":[
                {"type":"message","content":[{"type":"output_text","text":"Hello"}]},
                {"type":"function_call","call_id":"c9","name":"osrs.get_player","arguments":"{}"}
            ],"usage":{"input_tokens":10,"output_tokens":2}}}"#,
        ];
        let mut done = None;
        for line in lines {
            let line = line.replace('\n', "");
            if let Some(d) = reader.feed_line(&line, &mut on) {
                done = Some(d);
            }
        }
        let reply = done.unwrap().unwrap();
        assert_eq!(seen, "Hello");
        assert_eq!(reply.content, "Hello");
        assert_eq!(reply.tool_calls[0].function.name, "get_player");
        assert_eq!(reply.tool_calls[0].id, "c9");
        assert_eq!(reply.usage.unwrap().prompt_tokens, 10);
    }

    #[test]
    fn usage_limit_is_explained() {
        let mut reader = EventReader::default();
        let line = r#"data: {"type":"response.failed","response":{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"limit"}}}"#;
        let err = reader.feed_line(line, &mut |_| {}).unwrap().unwrap_err();
        assert!(err.to_string().contains("allowance"));
    }

    /// A server that refuses `reasoning` gets the request again without it,
    /// and later requests leave it out.
    #[tokio::test]
    async fn refused_reasoning_is_dropped() {
        use wiremock::matchers::{body_string_contains, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/responses"))
            .and(body_string_contains("\"reasoning\""))
            .respond_with(ResponseTemplate::new(400).set_body_json(json!({
                "error": {"message": "Unsupported parameter: 'reasoning.effort'", "param": "reasoning.effort"}
            })))
            .expect(1)
            .mount(&server)
            .await;
        let done = r#"data: {"type":"response.completed","response":{"output":[{"type":"message","content":[{"type":"output_text","text":"Hi"}]}]}}"#;
        Mock::given(method("POST"))
            .and(path("/v1/responses"))
            .respond_with(ResponseTemplate::new(200).set_body_string(format!("{done}\n")))
            .expect(2)
            .mount(&server)
            .await;

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("chatgpt.json");
        let expires = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3600;
        std::fs::write(
            &file,
            json!({"account": {"client_id": "c", "subject": "s", "access_token": "t", "expires_at": expires}})
                .to_string(),
        )
        .unwrap();
        let auth = Arc::new(ChatGpt::with_endpoints(
            reqwest::Client::new(),
            &file,
            &server.uri(),
            &format!("{}/v1", server.uri()),
        ));
        let client = ResponsesClient::new(reqwest::Client::new(), auth);
        let req = ChatRequest::new("m", vec![Message::user("hi")]);
        assert_eq!(client.chat(&req).await.unwrap().content, "Hi");
        assert_eq!(client.chat(&req).await.unwrap().content, "Hi");
    }
}
