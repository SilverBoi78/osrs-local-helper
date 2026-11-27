//! Downloading a model into the player's runner, with progress.
//!
//! - Ollama: `POST /api/pull` streams one JSON object per line.
//! - LM Studio: `POST /api/v1/models/download` starts a job, and
//!   `GET /api/v1/models/download/status/:job_id` reports on it.

use std::collections::HashMap;
use std::time::Duration;

use futures::StreamExt;
use serde::{Deserialize, Serialize};

use crate::{LlmError, ServerKind};

/// Big models take a while; allow for slow connections.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// Short description of the current step.
    pub status: String,
    pub completed: u64,
    pub total: u64,
    pub done: bool,
}

/// The server root, without the OpenAI-compatible `/v1` suffix.
pub fn api_root(base_url: &str) -> &str {
    let base = base_url.trim_end_matches('/');
    base.strip_suffix("/v1").unwrap_or(base)
}

/// Download `model` into the server at `base_url`, reporting progress as it goes.
pub async fn pull(
    http: &reqwest::Client,
    kind: ServerKind,
    base_url: &str,
    model: &str,
    on_progress: impl FnMut(Progress),
) -> Result<(), LlmError> {
    match kind {
        ServerKind::LmStudio => {
            lmstudio_download(http, api_root(base_url), model, on_progress).await
        }
        _ => ollama_pull(http, api_root(base_url), model, on_progress).await,
    }
}

#[derive(Deserialize)]
struct OllamaLine {
    #[serde(default)]
    status: String,
    digest: Option<String>,
    total: Option<u64>,
    completed: Option<u64>,
    error: Option<String>,
}

async fn ollama_pull(
    http: &reqwest::Client,
    root: &str,
    model: &str,
    mut on_progress: impl FnMut(Progress),
) -> Result<(), LlmError> {
    let url = format!("{root}/api/pull");
    let resp = http
        .post(&url)
        .timeout(DOWNLOAD_TIMEOUT)
        .json(&serde_json::json!({ "model": model, "stream": true }))
        .send()
        .await
        .map_err(|e| LlmError::Unreachable(root.to_string(), e))?;
    if !resp.status().is_success() {
        return Err(LlmError::Status {
            url,
            status: resp.status().as_u16(),
        });
    }

    // A model is several layers, each reported separately; add them up.
    let mut layers: HashMap<String, (u64, u64)> = HashMap::new();
    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| LlmError::Unreachable(root.to_string(), e))?;
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            let Ok(msg) = serde_json::from_slice::<OllamaLine>(&line) else {
                continue;
            };
            if let Some(err) = msg.error {
                return Err(LlmError::Download(err));
            }
            if let (Some(digest), Some(total)) = (msg.digest, msg.total) {
                layers.insert(digest, (msg.completed.unwrap_or(0), total));
            }
            let (completed, total) = layers
                .values()
                .fold((0, 0), |(c, t), (lc, lt)| (c + lc, t + lt));
            let done = msg.status == "success";
            on_progress(Progress {
                status: friendly_ollama_status(&msg.status),
                completed: if done { total } else { completed },
                total,
                done,
            });
            if done {
                return Ok(());
            }
        }
    }
    Err(LlmError::Download(
        "the download stopped before it finished".into(),
    ))
}

fn friendly_ollama_status(status: &str) -> String {
    if status.starts_with("pulling ") && status != "pulling manifest" {
        "Downloading".into()
    } else {
        match status {
            "pulling manifest" => "Starting".into(),
            "verifying sha256 digest" => "Checking the download".into(),
            "writing manifest" | "removing any unused layers" => "Finishing up".into(),
            "success" => "Done".into(),
            other => other.to_string(),
        }
    }
}

#[derive(Deserialize)]
struct LmJob {
    job_id: Option<String>,
    status: String,
    total_size_bytes: Option<u64>,
    downloaded_bytes: Option<u64>,
}

async fn lmstudio_download(
    http: &reqwest::Client,
    root: &str,
    model: &str,
    mut on_progress: impl FnMut(Progress),
) -> Result<(), LlmError> {
    let start_url = format!("{root}/api/v1/models/download");
    let job: LmJob = send_json(
        http.post(&start_url)
            .json(&serde_json::json!({ "model": model })),
        root,
        &start_url,
    )
    .await?;
    if job.status == "already_downloaded" {
        on_progress(Progress {
            status: "Already downloaded".into(),
            completed: 1,
            total: 1,
            done: true,
        });
        return Ok(());
    }
    let job_id = job
        .job_id
        .ok_or_else(|| LlmError::Download("LM Studio didn't return a download job".into()))?;
    let status_url = format!("{root}/api/v1/models/download/status/{job_id}");
    loop {
        let job: LmJob = send_json(http.get(&status_url), root, &status_url).await?;
        let total = job.total_size_bytes.unwrap_or(0);
        let completed = job.downloaded_bytes.unwrap_or(0);
        match job.status.as_str() {
            "completed" => {
                on_progress(Progress {
                    status: "Done".into(),
                    completed: total,
                    total,
                    done: true,
                });
                return Ok(());
            }
            "failed" => {
                return Err(LlmError::Download(
                    "LM Studio reported the download failed".into(),
                ));
            }
            "paused" => on_progress(Progress {
                status: "Paused in LM Studio".into(),
                completed,
                total,
                done: false,
            }),
            _ => on_progress(Progress {
                status: "Downloading".into(),
                completed,
                total,
                done: false,
            }),
        }
        tokio::time::sleep(Duration::from_millis(750)).await;
    }
}

async fn send_json<T: serde::de::DeserializeOwned>(
    req: reqwest::RequestBuilder,
    root: &str,
    url: &str,
) -> Result<T, LlmError> {
    let resp = req
        .send()
        .await
        .map_err(|e| LlmError::Unreachable(root.to_string(), e))?;
    if !resp.status().is_success() {
        return Err(LlmError::Status {
            url: url.to_string(),
            status: resp.status().as_u16(),
        });
    }
    resp.json()
        .await
        .map_err(|e| LlmError::Decode(root.to_string(), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn root_drops_v1() {
        assert_eq!(
            api_root("http://localhost:11434/v1/"),
            "http://localhost:11434"
        );
        assert_eq!(api_root("http://localhost:1234"), "http://localhost:1234");
    }

    #[tokio::test]
    async fn ollama_pull_reports_summed_progress() {
        let server = MockServer::start().await;
        let body = [
            r#"{"status":"pulling manifest"}"#,
            r#"{"status":"pulling aaa","digest":"aaa","total":1000,"completed":500}"#,
            r#"{"status":"pulling bbb","digest":"bbb","total":100,"completed":100}"#,
            r#"{"status":"pulling aaa","digest":"aaa","total":1000,"completed":1000}"#,
            r#"{"status":"verifying sha256 digest"}"#,
            r#"{"status":"success"}"#,
        ]
        .join("\n")
            + "\n";
        Mock::given(method("POST"))
            .and(path("/api/pull"))
            .and(body_json(
                serde_json::json!({"model": "qwen3:8b", "stream": true}),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .mount(&server)
            .await;

        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        pull(
            &reqwest::Client::new(),
            ServerKind::Ollama,
            &format!("{}/v1", server.uri()),
            "qwen3:8b",
            move |p| log.lock().unwrap().push(p),
        )
        .await
        .unwrap();

        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].status, "Starting");
        assert_eq!((seen[2].completed, seen[2].total), (600, 1100));
        let last = seen.last().unwrap();
        assert!(last.done);
        assert_eq!((last.completed, last.total), (1100, 1100));
    }

    #[tokio::test]
    async fn ollama_error_line_is_an_error() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/pull"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string("{\"error\":\"pull model manifest: file does not exist\"}\n"),
            )
            .mount(&server)
            .await;
        let err = pull(
            &reqwest::Client::new(),
            ServerKind::Ollama,
            &server.uri(),
            "nope:1b",
            |_| {},
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("does not exist"));
    }

    #[tokio::test]
    async fn lmstudio_polls_the_job_until_done() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/v1/models/download"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"job_id":"job_1","status":"downloading","total_size_bytes":200,"started_at":"2026-01-01T00:00:00Z"}"#,
            ))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/models/download/status/job_1"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"job_id":"job_1","status":"downloading","total_size_bytes":200,"downloaded_bytes":50}"#,
            ))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/models/download/status/job_1"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"job_id":"job_1","status":"completed","total_size_bytes":200,"downloaded_bytes":200}"#,
            ))
            .mount(&server)
            .await;

        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        pull(
            &reqwest::Client::new(),
            ServerKind::LmStudio,
            &format!("{}/v1", server.uri()),
            "qwen/qwen3-8b",
            move |p| log.lock().unwrap().push(p),
        )
        .await
        .unwrap();
        let seen = seen.lock().unwrap();
        assert_eq!((seen[0].completed, seen[0].total), (50, 200));
        assert!(seen.last().unwrap().done);
    }
}
