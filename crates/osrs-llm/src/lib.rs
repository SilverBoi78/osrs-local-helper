//! Talking to local models.
//!
//! Ollama, LM Studio and the llama.cpp server all speak the OpenAI-compatible
//! HTTP API, so one client covers all three. GPU support (CUDA, ROCm, Vulkan,
//! Metal, or plain CPU) is handled entirely by whichever server the player
//! runs; this crate only speaks HTTP to it, so it works on any OS and any GPU
//! that server supports.
//!
//! [`responses`] adds the player's ChatGPT plan as an optional hosted
//! provider, through Sign in with ChatGPT ([`chatgpt`]).

pub mod agent;
pub mod catalog;
pub mod chat;
pub mod chatgpt;
pub mod download;
pub mod grounding;
pub mod hardware;
pub mod responses;
pub mod runner;
pub mod schema;

pub use agent::{AgentConfig, AgentEvent, Conversation, ToolOutput, Toolbox, Turn, run_turn};
pub use chat::{Message, Provider, ToolSpec};
pub use schema::parse_amount;

use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("could not reach the model server at {0}")]
    Unreachable(String, #[source] reqwest::Error),
    #[error("model server at {url} answered with status {status}")]
    Status { url: String, status: u16 },
    #[error("the model server said: {message} (status {status})")]
    Rejected { status: u16, message: String },
    #[error("model server at {0} sent a response we couldn't read")]
    Decode(String, #[source] reqwest::Error),
    #[error("download failed: {0}")]
    Download(String),
    /// From a hosted provider (ChatGPT), already worded for the player.
    #[error("{0}")]
    Hosted(String),
}

/// Known local model servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServerKind {
    Ollama,
    LmStudio,
    LlamaCpp,
    Custom,
}

impl ServerKind {
    pub fn label(self) -> &'static str {
        match self {
            ServerKind::Ollama => "Ollama",
            ServerKind::LmStudio => "LM Studio",
            ServerKind::LlamaCpp => "llama.cpp",
            ServerKind::Custom => "Custom server",
        }
    }
}

/// Default endpoints, in the order we probe them.
pub const PRESETS: &[(ServerKind, &str)] = &[
    (ServerKind::Ollama, "http://localhost:11434/v1"),
    (ServerKind::LmStudio, "http://localhost:1234/v1"),
    (ServerKind::LlamaCpp, "http://localhost:8080/v1"),
];

/// A model server that answered, with the models it offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelServer {
    pub kind: ServerKind,
    pub label: String,
    pub base_url: String,
    pub models: Vec<String>,
}

/// Minimal client for an OpenAI-compatible server.
#[derive(Debug, Clone)]
pub struct OpenAiClient {
    http: reqwest::Client,
    base_url: String,
}

#[derive(Deserialize)]
struct ModelList {
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
}

impl OpenAiClient {
    pub fn new(http: reqwest::Client, base_url: impl Into<String>) -> Self {
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// List the models the server can run (`GET /models`).
    pub async fn list_models(&self, timeout: Duration) -> Result<Vec<String>, LlmError> {
        let url = format!("{}/models", self.base_url);
        let resp = self
            .http
            .get(&url)
            .timeout(timeout)
            .send()
            .await
            .map_err(|e| LlmError::Unreachable(self.base_url.clone(), e))?;
        if !resp.status().is_success() {
            return Err(LlmError::Status {
                url,
                status: resp.status().as_u16(),
            });
        }
        let list: ModelList = resp
            .json()
            .await
            .map_err(|e| LlmError::Decode(self.base_url.clone(), e))?;
        let mut models: Vec<String> = list
            .data
            .into_iter()
            .map(|m| m.id)
            .filter(|id| !is_embedding_model(id))
            .collect();
        models.sort();
        Ok(models)
    }
}

/// Embedding and reranking models show up in `/models` too, but they can't
/// chat. The OpenAI-compatible listing doesn't say what a model is for, so
/// go by the naming conventions the runners use (`nomic-embed-text`,
/// `text-embedding-...`, `bge-...`, `...-reranker`).
pub fn is_embedding_model(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    let name = id.rsplit('/').next().unwrap_or(&id);
    id.contains("embed") || id.contains("rerank") || name.starts_with("bge-")
}

/// Guess the server kind from its URL, falling back to [`ServerKind::Custom`].
pub fn kind_for_url(url: &str) -> ServerKind {
    let url = url.trim_end_matches('/');
    PRESETS
        .iter()
        .find(|(_, base)| *base == url)
        .map(|(k, _)| *k)
        .unwrap_or(ServerKind::Custom)
}

/// Probe one endpoint. Returns `None` if nothing answers there.
pub async fn probe(
    http: &reqwest::Client,
    kind: ServerKind,
    base_url: &str,
) -> Option<ModelServer> {
    let client = OpenAiClient::new(http.clone(), base_url);
    let models = client.list_models(Duration::from_millis(1500)).await.ok()?;
    Some(ModelServer {
        kind,
        label: kind.label().to_string(),
        base_url: client.base_url().to_string(),
        models,
    })
}

/// Probe the default endpoints, plus any extra ones, at the same time.
pub async fn detect(http: &reqwest::Client, extra: &[String]) -> Vec<ModelServer> {
    let mut targets: Vec<(ServerKind, String)> = PRESETS
        .iter()
        .map(|(k, u)| (*k, (*u).to_string()))
        .collect();
    for url in extra {
        let url = url.trim_end_matches('/').to_string();
        if !targets.iter().any(|(_, u)| *u == url) {
            targets.push((ServerKind::Custom, url));
        }
    }
    let probes = targets.iter().map(|(k, u)| probe(http, *k, u));
    futures::future::join_all(probes)
        .await
        .into_iter()
        .flatten()
        .collect()
}

/// Either kind of chat backend, so callers can pick one at run time (the
/// [`Provider`] trait isn't object-safe).
#[derive(Clone)]
pub enum Backend {
    /// Ollama, LM Studio, llama.cpp or another OpenAI-compatible server.
    Local(OpenAiClient),
    /// The player's ChatGPT plan.
    ChatGpt(responses::ResponsesClient),
}

impl Provider for Backend {
    fn supports_tools(&self) -> bool {
        match self {
            Backend::Local(c) => c.supports_tools(),
            Backend::ChatGpt(c) => c.supports_tools(),
        }
    }

    async fn chat(&self, req: &chat::ChatRequest) -> Result<chat::Reply, LlmError> {
        match self {
            Backend::Local(c) => c.chat(req).await,
            Backend::ChatGpt(c) => c.chat(req).await,
        }
    }

    async fn chat_stream(
        &self,
        req: &chat::ChatRequest,
        on_delta: &mut (dyn FnMut(chat::Delta) + Send),
    ) -> Result<chat::Reply, LlmError> {
        match self {
            Backend::Local(c) => c.chat_stream(req, on_delta).await,
            Backend::ChatGpt(c) => c.chat_stream(req, on_delta).await,
        }
    }
}

/// The server and model a chat should use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTarget {
    pub server: ModelServer,
    pub model: String,
}

/// Why there's nothing to chat with, worded for the player.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NoModel {
    #[error(
        "no model server is running. Start Ollama or LM Studio (or run install-ai), then try again"
    )]
    NoServer,
    #[error(
        "{0} is running but has no chat models yet. Download one in Settings, or with `osrs ai setup`"
    )]
    NoModels(String),
    #[error("{server} doesn't have the model {model}. Pick another one in Settings")]
    Missing { server: String, model: String },
}

/// Find what to chat with: the configured server and model if they're
/// there, otherwise the first server that answers and its first chat model.
pub async fn choose_target(
    http: &reqwest::Client,
    endpoint: Option<&str>,
    model: Option<&str>,
) -> Result<ChatTarget, NoModel> {
    let extra: Vec<String> = endpoint.map(str::to_string).into_iter().collect();
    let servers = detect(http, &extra).await;
    let configured = endpoint.map(|e| e.trim_end_matches('/'));
    let server = configured
        .and_then(|url| servers.iter().find(|s| s.base_url == url))
        .or_else(|| servers.iter().find(|s| !s.models.is_empty()))
        .or_else(|| servers.first())
        .cloned()
        .ok_or(NoModel::NoServer)?;
    let same_server = configured == Some(server.base_url.as_str());
    let model = match model.filter(|_| same_server) {
        Some(m) if server.models.iter().any(|x| x == m) => m.to_string(),
        Some(m) => {
            return Err(NoModel::Missing {
                server: server.label.clone(),
                model: m.to_string(),
            });
        }
        None => server
            .models
            .first()
            .cloned()
            .ok_or_else(|| NoModel::NoModels(server.label.clone()))?,
    };
    Ok(ChatTarget { server, model })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn detects_openai_compatible_server() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"object":"list","data":[{"id":"qwen3:8b","object":"model"},{"id":"text-embedding-nomic-embed-text-v1.5","object":"model"},{"id":"llama3.2:3b","object":"model"}]}"#,
            ))
            .mount(&server)
            .await;

        let http = reqwest::Client::new();
        let base = format!("{}/v1", server.uri());
        let found = detect(&http, std::slice::from_ref(&base)).await;
        let custom = found.iter().find(|s| s.base_url == base).unwrap();
        assert_eq!(custom.kind, ServerKind::Custom);
        assert_eq!(custom.models, vec!["llama3.2:3b", "qwen3:8b"]);
    }

    #[tokio::test]
    async fn missing_server_is_none() {
        let http = reqwest::Client::new();
        assert!(
            probe(&http, ServerKind::Custom, "http://127.0.0.1:9/v1")
                .await
                .is_none()
        );
    }

    #[test]
    fn embedding_models_are_recognised() {
        for id in [
            "text-embedding-nomic-embed-text-v1.5",
            "nomic-embed-text:latest",
            "BAAI/bge-m3",
            "qwen3-reranker-4b",
        ] {
            assert!(is_embedding_model(id), "{id}");
        }
        for id in ["qwen/qwen3.8-27b", "google/gemma-4-e4b", "llama3.1:8b"] {
            assert!(!is_embedding_model(id), "{id}");
        }
    }

    #[test]
    fn kind_from_url() {
        assert_eq!(
            kind_for_url("http://localhost:11434/v1/"),
            ServerKind::Ollama
        );
        assert_eq!(kind_for_url("http://example:1/v1"), ServerKind::Custom);
    }
}
