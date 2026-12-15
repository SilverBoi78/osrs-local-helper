//! Sign in with ChatGPT: the player's own ChatGPT Plus or Pro plan pays for
//! the chat, with no API key and no model download.
//!
//! OpenAI offers this to open-source apps that run on the player's computer
//! (a preview; see developers.openai.com/siwc/token-sharing-open-source):
//!
//! 1. Open `auth.openai.com/api/accounts/authorize` in the browser with PKCE,
//!    `state` and `nonce`, and catch the redirect on a loopback port. The
//!    first sign-in registers this app (`client_id=dynamic_agent_client`) and
//!    the callback hands back the client id to use from then on.
//! 2. Swap the code for tokens. No client secret is involved.
//! 3. Access tokens last an hour; refresh tokens 30 days and rotate on every
//!    refresh, so refreshes are serialised and the newest one is saved.
//!
//! Tokens live in one file in the config folder, readable only by the user
//! (0600 on Unix), written atomically, and never logged.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

pub const AUTH_BASE: &str = "https://auth.openai.com";
pub const API_BASE: &str = "https://api.openai.com/v1";
const ISSUER: &str = "https://auth.openai.com";
/// Shown to the player on OpenAI's consent screen.
const AGENT_NAME: &str = "OSRS Local Helper";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Without this scope the sign-in works but the plan can't be used.
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
const FIRST_CLIENT: &str = "dynamic_agent_client";
const CALLBACK_PATH: &str = "/auth/callback";
/// The port OpenAI's examples use; another one is fine if it's taken.
const PREFERRED_PORT: u16 = 1455;
/// How long to wait for the player to finish in the browser.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
/// Refresh this long before the access token runs out.
const REFRESH_MARGIN_SECS: i64 = 120;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("not signed in to ChatGPT")]
    SignedOut,
    #[error("you cancelled the ChatGPT sign-in")]
    Declined,
    #[error("the ChatGPT sign-in timed out. Try again")]
    TimedOut,
    #[error("the ChatGPT sign-in didn't complete: {0}")]
    Failed(String),
    #[error("couldn't reach OpenAI: {0}")]
    Network(String),
    #[error("couldn't save the ChatGPT sign-in: {0}")]
    Storage(String),
}

/// What the file holds: this computer's host id, kept across sign-ins, and
/// the signed-in account.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Saved {
    /// Opaque and stable per computer; OpenAI ties the registration to it.
    #[serde(default)]
    ext_agent_host_id: String,
    #[serde(default)]
    account: Option<Account>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Account {
    /// Issued on the first sign-in; reused for every later one.
    client_id: String,
    subject: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    /// Unix seconds.
    #[serde(default)]
    expires_at: i64,
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    saved_at: i64,
}

impl Account {
    fn signed_in(&self) -> bool {
        self.refresh_token.is_some() || self.access_token.is_some()
    }

    fn plan_usage(&self) -> bool {
        self.scopes.iter().any(|s| s == PLAN_SCOPE)
    }

    fn clear_tokens(&mut self) {
        self.access_token = None;
        self.refresh_token = None;
        self.id_token = None;
        self.expires_at = 0;
    }
}

/// For the settings screen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub signed_in: bool,
    pub email: Option<String>,
    /// The sign-in allows using the ChatGPT plan for requests.
    pub plan_usage: bool,
}

/// A model the signed-in account can use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteModel {
    /// Pass this as `model`.
    pub slug: String,
    pub display_name: String,
}

/// What signing out managed to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedOut {
    /// OpenAI confirmed the refresh token is revoked. If not, the tokens are
    /// still deleted here, and the player can disconnect in ChatGPT settings.
    pub revoked: bool,
}

/// The ChatGPT sign-in for this computer.
pub struct ChatGpt {
    http: reqwest::Client,
    path: PathBuf,
    auth_base: String,
    api_base: String,
    saved: Mutex<Saved>,
}

impl ChatGpt {
    /// Load the saved sign-in from `path` (a missing or unreadable file means
    /// signed out).
    pub fn load(http: reqwest::Client, path: impl Into<PathBuf>) -> Self {
        Self::with_endpoints(http, path, AUTH_BASE, API_BASE)
    }

    /// For tests: other auth and API servers.
    pub fn with_endpoints(
        http: reqwest::Client,
        path: impl Into<PathBuf>,
        auth_base: &str,
        api_base: &str,
    ) -> Self {
        let path = path.into();
        let saved = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            http,
            path,
            auth_base: auth_base.trim_end_matches('/').to_string(),
            api_base: api_base.trim_end_matches('/').to_string(),
            saved: Mutex::new(saved),
        }
    }

    pub fn api_base(&self) -> &str {
        &self.api_base
    }

    pub async fn status(&self) -> Status {
        let saved = self.saved.lock().await;
        match saved.account.as_ref().filter(|a| a.signed_in()) {
            Some(a) => Status {
                signed_in: true,
                email: a.email.clone(),
                plan_usage: a.plan_usage(),
            },
            None => Status::default(),
        }
    }

    /// Run the browser sign-in. `open` opens the URL in the player's browser.
    pub async fn sign_in(
        &self,
        open: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<Status, AuthError> {
        let listener = match TcpListener::bind(("127.0.0.1", PREFERRED_PORT)).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind(("127.0.0.1", 0))
                .await
                .map_err(|e| AuthError::Failed(format!("couldn't open a local port: {e}")))?,
        };
        let port = listener
            .local_addr()
            .map_err(|e| AuthError::Failed(e.to_string()))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");

        let verifier = random_token(32)?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let state = random_token(16)?;
        let nonce = random_token(16)?;

        let (host_id, known) = {
            let mut saved = self.saved.lock().await;
            if saved.ext_agent_host_id.is_empty() {
                saved.ext_agent_host_id = format!("urn:uuid:{}", random_uuid()?);
                self.write(&saved)?;
            }
            (saved.ext_agent_host_id.clone(), saved.account.clone())
        };

        let client_id = known
            .as_ref()
            .map(|a| a.client_id.clone())
            .unwrap_or_else(|| FIRST_CLIENT.to_string());
        let mut params: Vec<(&str, String)> = vec![
            ("client_id", client_id.clone()),
            ("ext_agent_host_id", host_id),
            ("response_type", "code".into()),
            ("redirect_uri", redirect_uri.clone()),
            ("scope", SCOPES.into()),
            ("resource", API_BASE.into()),
            ("state", state.clone()),
            ("nonce", nonce.clone()),
            ("code_challenge_method", "S256".into()),
            ("code_challenge", challenge),
        ];
        match &known {
            None => params.push(("agent_name_hint", AGENT_NAME.into())),
            Some(a) => {
                if let Some(hint) = &a.id_token {
                    params.push(("id_token_hint", hint.clone()));
                }
                if let Some(email) = &a.email {
                    params.push(("login_hint", email.clone()));
                }
            }
        }
        let url = reqwest::Url::parse_with_params(
            &format!("{}/api/accounts/authorize", self.auth_base),
            &params,
        )
        .map_err(|e| AuthError::Failed(e.to_string()))?;

        open(url.as_str()).map_err(AuthError::Failed)?;

        let callback = tokio::time::timeout(SIGN_IN_TIMEOUT, wait_for_callback(&listener))
            .await
            .map_err(|_| AuthError::TimedOut)??;

        if callback.state.as_deref() != Some(state.as_str()) {
            return Err(AuthError::Failed(
                "the reply didn't match this sign-in".into(),
            ));
        }
        if let Some(error) = callback.error {
            return Err(if error == "access_denied" {
                AuthError::Declined
            } else {
                AuthError::Failed(error)
            });
        }
        let code = callback
            .code
            .ok_or_else(|| AuthError::Failed("no sign-in code came back".into()))?;
        let client_id = match (&known, callback.client_id) {
            (None, Some(issued)) => issued,
            (None, None) => {
                return Err(AuthError::Failed(
                    "OpenAI didn't register the app. Try again".into(),
                ));
            }
            (Some(a), Some(issued)) if issued != a.client_id => {
                return Err(AuthError::Failed(
                    "the reply named a different app registration".into(),
                ));
            }
            (Some(_), _) => client_id,
        };

        let tokens = self
            .token_request(&[
                ("grant_type", "authorization_code"),
                ("client_id", &client_id),
                ("code", &code),
                ("code_verifier", &verifier),
                ("redirect_uri", &redirect_uri),
                ("resource", API_BASE),
            ])
            .await
            .map_err(|e| match e {
                TokenError::Rejected(code) => {
                    AuthError::Failed(format!("OpenAI refused the sign-in ({code})"))
                }
                TokenError::Other(e) => e,
            })?;
        let id_token = tokens
            .id_token
            .clone()
            .ok_or_else(|| AuthError::Failed("no ID token came back".into()))?;
        let claims = check_id_token(&id_token, &client_id, &nonce, now())?;
        if let Some(a) = &known
            && a.subject != claims.subject
        {
            // A different person signed in on this registration; start over
            // as a new one next time rather than mixing the two.
            let mut saved = self.saved.lock().await;
            saved.account = None;
            self.write(&saved)?;
            return Err(AuthError::Failed(
                "that's a different ChatGPT account from the one this app was set up with. \
                 Sign in again to switch"
                    .into(),
            ));
        }

        let account = Account {
            client_id,
            subject: claims.subject,
            email: claims.email,
            id_token: Some(id_token),
            access_token: Some(tokens.access_token),
            refresh_token: tokens.refresh_token,
            expires_at: now() + tokens.expires_in.unwrap_or(3600),
            scopes: tokens
                .scope
                .map(|s| s.split_whitespace().map(str::to_string).collect())
                .unwrap_or_default(),
            saved_at: now(),
        };
        let mut saved = self.saved.lock().await;
        saved.account = Some(account);
        self.write(&saved)?;
        drop(saved);
        Ok(self.status().await)
    }

    /// A current access token, refreshed first if it's about to run out.
    pub async fn access_token(&self) -> Result<String, AuthError> {
        // Holding the lock across the refresh keeps two refreshes from racing
        // a rotating refresh token.
        let mut saved = self.saved.lock().await;
        let account = saved
            .account
            .as_mut()
            .filter(|a| a.signed_in())
            .ok_or(AuthError::SignedOut)?;
        if let Some(token) = &account.access_token
            && account.expires_at - REFRESH_MARGIN_SECS > now()
        {
            return Ok(token.clone());
        }
        let refresh = account.refresh_token.clone().ok_or(AuthError::SignedOut)?;
        let client_id = account.client_id.clone();
        let result = self
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("client_id", &client_id),
                ("refresh_token", &refresh),
                ("resource", API_BASE),
            ])
            .await;
        let account = saved.account.as_mut().ok_or(AuthError::SignedOut)?;
        match result {
            Ok(tokens) => {
                account.access_token = Some(tokens.access_token.clone());
                if let Some(r) = tokens.refresh_token {
                    account.refresh_token = Some(r);
                }
                if let Some(id) = tokens.id_token {
                    account.id_token = Some(id);
                }
                if let Some(scope) = tokens.scope {
                    account.scopes = scope.split_whitespace().map(str::to_string).collect();
                }
                account.expires_at = now() + tokens.expires_in.unwrap_or(3600);
                account.saved_at = now();
                let token = tokens.access_token;
                self.write(&saved)?;
                Ok(token)
            }
            Err(TokenError::Rejected(code)) if refresh_is_dead(&code) => {
                // The player disconnected the app or the token ran out: keep
                // the registration, drop the tokens, ask for a new sign-in.
                account.clear_tokens();
                self.write(&saved)?;
                Err(AuthError::SignedOut)
            }
            Err(TokenError::Rejected(code)) => Err(AuthError::Failed(code)),
            Err(TokenError::Other(e)) => Err(e),
        }
    }

    /// Sign out: revoke the refresh token at OpenAI, then delete the tokens.
    /// The app registration and host id are kept for the next sign-in.
    pub async fn sign_out(&self) -> Result<SignedOut, AuthError> {
        let mut saved = self.saved.lock().await;
        let Some(account) = saved.account.as_mut() else {
            return Ok(SignedOut { revoked: true });
        };
        let mut revoked = account.refresh_token.is_none();
        if let Some(refresh) = account.refresh_token.clone() {
            for attempt in 0..3 {
                match self.revoke(&refresh, &account.client_id).await {
                    Ok(true) => {
                        revoked = true;
                        break;
                    }
                    Ok(false) => break,
                    Err(_) if attempt < 2 => {
                        tokio::time::sleep(Duration::from_millis(500 << attempt)).await;
                    }
                    Err(_) => {}
                }
            }
        }
        account.clear_tokens();
        self.write(&saved)?;
        Ok(SignedOut { revoked })
    }

    /// The models this account can use, in OpenAI's order.
    pub async fn models(&self) -> Result<Vec<RemoteModel>, AuthError> {
        let token = self.access_token().await?;
        let resp = self
            .http
            .get(format!("{}/models", self.api_base))
            .bearer_auth(token)
            .timeout(HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| AuthError::Network(e.without_url().to_string()))?;
        let status = resp.status();
        let body: Value = resp
            .json()
            .await
            .map_err(|e| AuthError::Network(e.without_url().to_string()))?;
        if !status.is_success() {
            return Err(AuthError::Failed(format!(
                "couldn't list models (status {})",
                status.as_u16()
            )));
        }
        Ok(parse_models(&body))
    }

    async fn revoke(&self, refresh: &str, client_id: &str) -> Result<bool, AuthError> {
        let discovery: Value = self
            .http
            .get(format!(
                "{}/.well-known/openid-configuration",
                self.auth_base
            ))
            .timeout(HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| AuthError::Network(e.without_url().to_string()))?
            .json()
            .await
            .map_err(|e| AuthError::Network(e.without_url().to_string()))?;
        let Some(endpoint) = discovery.get("revocation_endpoint").and_then(Value::as_str) else {
            return Ok(false);
        };
        let resp = self
            .http
            .post(endpoint)
            .form(&[
                ("token", refresh),
                ("token_type_hint", "refresh_token"),
                ("client_id", client_id),
            ])
            .timeout(HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| AuthError::Network(e.without_url().to_string()))?;
        if resp.status().is_server_error() {
            return Err(AuthError::Network(format!("status {}", resp.status())));
        }
        Ok(resp.status().is_success())
    }

    async fn token_request(&self, form: &[(&str, &str)]) -> Result<Tokens, TokenError> {
        let resp = self
            .http
            .post(format!("{}/api/accounts/oauth/token", self.auth_base))
            .form(form)
            .timeout(HTTP_TIMEOUT)
            .send()
            .await
            .map_err(|e| TokenError::Other(AuthError::Network(e.without_url().to_string())))?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let code = body
                .get("error")
                .and_then(|e| e.as_str().or_else(|| e.get("code").and_then(Value::as_str)))
                .unwrap_or("unknown_error")
                .to_string();
            return Err(TokenError::Rejected(code));
        }
        serde_json::from_value(body).map_err(|e| {
            TokenError::Other(AuthError::Failed(format!("unexpected token reply: {e}")))
        })
    }

    /// Write the file atomically, readable only by the user.
    fn write(&self, saved: &Saved) -> Result<(), AuthError> {
        write_private(&self.path, saved).map_err(|e| AuthError::Storage(e.to_string()))
    }
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: Option<String>,
}

enum TokenError {
    /// The OAuth error code, e.g. `invalid_grant`.
    Rejected(String),
    Other(AuthError),
}

/// Refresh errors that mean the refresh token is gone for good.
fn refresh_is_dead(code: &str) -> bool {
    matches!(
        code,
        "invalid_grant"
            | "invalid_refresh_token"
            | "token_expired"
            | "refresh_token_expired"
            | "refresh_token_invalidated"
            | "refresh_token_reused"
    )
}

fn parse_models(body: &Value) -> Vec<RemoteModel> {
    if let Some(models) = body.get("models").and_then(Value::as_array) {
        return models
            .iter()
            .filter(|m| m.get("visibility").and_then(Value::as_str) == Some("list"))
            .filter_map(|m| {
                let slug = m.get("slug")?.as_str()?.to_string();
                let display_name = m
                    .get("display_name")
                    .and_then(Value::as_str)
                    .unwrap_or(&slug)
                    .to_string();
                Some(RemoteModel { slug, display_name })
            })
            .collect();
    }
    // The standard `{"data": [{"id"}]}` shape, just in case.
    body.get("data")
        .and_then(Value::as_array)
        .map(|models| {
            models
                .iter()
                .filter_map(|m| {
                    let id = m.get("id")?.as_str()?.to_string();
                    Some(RemoteModel {
                        display_name: id.clone(),
                        slug: id,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

struct Claims {
    subject: String,
    email: Option<String>,
}

/// Check the ID token's issuer, audience, expiry and nonce. It comes straight
/// from OpenAI's token endpoint over TLS, which OpenID Connect accepts in
/// place of checking the signature (Core 1.0, section 3.1.3.7).
fn check_id_token(
    token: &str,
    client_id: &str,
    nonce: &str,
    now: i64,
) -> Result<Claims, AuthError> {
    let bad = |why: &str| AuthError::Failed(format!("the sign-in token {why}"));
    let payload = token.split('.').nth(1).ok_or_else(|| bad("is malformed"))?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|_| bad("is malformed"))?;
    let claims: Value = serde_json::from_slice(&bytes).map_err(|_| bad("is malformed"))?;
    let iss = claims
        .get("iss")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if iss.trim_end_matches('/') != ISSUER {
        return Err(bad("came from the wrong issuer"));
    }
    let aud_ok = match claims.get("aud") {
        Some(Value::String(a)) => a == client_id,
        Some(Value::Array(list)) => list.iter().any(|a| a.as_str() == Some(client_id)),
        _ => false,
    };
    if !aud_ok {
        return Err(bad("is for a different app"));
    }
    if claims.get("exp").and_then(Value::as_i64).unwrap_or(0) <= now {
        return Err(bad("has expired"));
    }
    if claims.get("nonce").and_then(Value::as_str) != Some(nonce) {
        return Err(bad("doesn't match this sign-in"));
    }
    let subject = claims
        .get("sub")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("has no account id"))?
        .to_string();
    let email = claims
        .get("email")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(Claims { subject, email })
}

#[derive(Debug, Default)]
struct Callback {
    code: Option<String>,
    state: Option<String>,
    client_id: Option<String>,
    error: Option<String>,
}

/// Wait for the browser to come back to the loopback port. Other requests
/// (a favicon, say) get a 404 and we keep waiting.
async fn wait_for_callback(listener: &TcpListener) -> Result<Callback, AuthError> {
    loop {
        let (mut stream, _) = listener
            .accept()
            .await
            .map_err(|e| AuthError::Failed(e.to_string()))?;
        let mut buf = vec![0u8; 8192];
        let mut len = 0;
        while len < buf.len() {
            let n = match stream.read(&mut buf[len..]).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            len += n;
            if buf[..len].windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let request = String::from_utf8_lossy(&buf[..len]);
        let target = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or_default()
            .to_string();
        let Some(callback) = parse_callback(&target) else {
            let _ = stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
            continue;
        };
        let (title, text) = if callback.error.is_some() {
            (
                "Sign-in cancelled",
                "You can close this tab and go back to OSRS Local Helper.",
            )
        } else {
            (
                "You're signed in",
                "You can close this tab and go back to OSRS Local Helper.",
            )
        };
        let page = format!(
            "<!doctype html><meta charset=utf-8><title>{title}</title>\
             <body style=\"font-family:system-ui,sans-serif;display:grid;place-items:center;height:90vh;margin:0\">\
             <div style=\"text-align:center\"><h2>{title}</h2><p>{text}</p></div></body>"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.shutdown().await;
        return Ok(callback);
    }
}

fn parse_callback(target: &str) -> Option<Callback> {
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if url.path() != CALLBACK_PATH {
        return None;
    }
    let mut cb = Callback::default();
    for (key, value) in url.query_pairs() {
        let value = Some(value.into_owned());
        match key.as_ref() {
            "code" => cb.code = value,
            "state" => cb.state = value,
            "client_id" => cb.client_id = value,
            "error" => cb.error = value,
            _ => {}
        }
    }
    Some(cb)
}

fn random_bytes<const N: usize>() -> Result<[u8; N], AuthError> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| AuthError::Failed(format!("no randomness: {e}")))?;
    Ok(bytes)
}

fn random_token(len: usize) -> Result<String, AuthError> {
    let bytes = match len {
        16 => random_bytes::<16>()?.to_vec(),
        _ => random_bytes::<32>()?.to_vec(),
    };
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// A random (version 4) UUID.
fn random_uuid() -> Result<String, AuthError> {
    let mut b = random_bytes::<16>()?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn write_private(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("tmp");
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        std::io::Write::write_all(&mut file, text.as_bytes())?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jwt(claims: Value) -> String {
        let part = |v: &Value| URL_SAFE_NO_PAD.encode(v.to_string());
        format!(
            "{}.{}.sig",
            part(&serde_json::json!({"alg": "RS256"})),
            part(&claims)
        )
    }

    #[test]
    fn id_token_checks() {
        let good = serde_json::json!({
            "iss": "https://auth.openai.com", "aud": "oaiapp_1", "exp": 2000,
            "nonce": "n1", "sub": "user-1", "email": "a@example.com"
        });
        let c = check_id_token(&jwt(good.clone()), "oaiapp_1", "n1", 1000).unwrap();
        assert_eq!(c.subject, "user-1");
        assert_eq!(c.email.as_deref(), Some("a@example.com"));

        let mut wrong = good.clone();
        wrong["aud"] = "other".into();
        assert!(check_id_token(&jwt(wrong), "oaiapp_1", "n1", 1000).is_err());
        assert!(check_id_token(&jwt(good.clone()), "oaiapp_1", "n2", 1000).is_err());
        assert!(check_id_token(&jwt(good), "oaiapp_1", "n1", 3000).is_err());
    }

    #[test]
    fn callback_parsing() {
        let cb = parse_callback(
            "/auth/callback?code=abc&state=s1&client_id=oaiapp_9&scope=openid+email",
        )
        .unwrap();
        assert_eq!(cb.code.as_deref(), Some("abc"));
        assert_eq!(cb.state.as_deref(), Some("s1"));
        assert_eq!(cb.client_id.as_deref(), Some("oaiapp_9"));
        assert!(parse_callback("/favicon.ico").is_none());
        let denied = parse_callback("/auth/callback?error=access_denied&state=s1").unwrap();
        assert_eq!(denied.error.as_deref(), Some("access_denied"));
    }

    #[test]
    fn models_are_filtered_to_listed_ones() {
        let body = serde_json::json!({"models": [
            {"slug": "gpt-a", "display_name": "GPT A", "visibility": "list"},
            {"slug": "gpt-hidden", "display_name": "Hidden", "visibility": "hide"}
        ]});
        assert_eq!(
            parse_models(&body),
            vec![RemoteModel {
                slug: "gpt-a".into(),
                display_name: "GPT A".into()
            }]
        );
    }

    #[test]
    fn pkce_values_look_right() {
        let token = random_token(32).unwrap();
        assert_eq!(token.len(), 43);
        let uuid = random_uuid().unwrap();
        assert_eq!(uuid.len(), 36);
        assert_eq!(&uuid[14..15], "4");
    }

    #[cfg(unix)]
    #[test]
    fn saved_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chatgpt.json");
        write_private(&path, &Saved::default()).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    /// The whole flow against a fake OpenAI: register, swap the code,
    /// refresh, sign out.
    #[tokio::test]
    async fn sign_in_refresh_and_sign_out() {
        use wiremock::matchers::{body_string_contains, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("chatgpt.json");
        let http = reqwest::Client::new();
        let auth = std::sync::Arc::new(ChatGpt::with_endpoints(
            http.clone(),
            &file,
            &server.uri(),
            &format!("{}/v1", server.uri()),
        ));

        // The nonce is only known once the authorize URL is built, so the
        // token reply is mounted from inside `open`.
        let (tx, rx) = tokio::sync::oneshot::channel::<(String, String, String)>();
        let open = move |url: &str| {
            let url = reqwest::Url::parse(url).unwrap();
            let q: std::collections::HashMap<String, String> =
                url.query_pairs().into_owned().collect();
            assert_eq!(q["client_id"], "dynamic_agent_client");
            assert_eq!(q["agent_name_hint"], "OSRS Local Helper");
            assert_eq!(q["code_challenge_method"], "S256");
            assert!(q["scope"].contains("chatgpt.tokens.use.direct"));
            tx.send((
                q["redirect_uri"].clone(),
                q["state"].clone(),
                q["nonce"].clone(),
            ))
            .unwrap();
            Ok(())
        };
        let sign_in = {
            let auth = auth.clone();
            tokio::spawn(async move { auth.sign_in(open).await })
        };
        let (redirect, state, nonce) = rx.await.unwrap();
        let id_token = jwt(serde_json::json!({
            "iss": "https://auth.openai.com", "aud": "oaiapp_7", "exp": now() + 3600,
            "nonce": nonce, "sub": "user-7", "email": "player@example.com"
        }));
        Mock::given(method("POST"))
            .and(path("/api/accounts/oauth/token"))
            .and(body_string_contains("grant_type=authorization_code"))
            .and(body_string_contains("client_id=oaiapp_7"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "access-1", "refresh_token": "refresh-1",
                "id_token": id_token, "expires_in": 1, "token_type": "Bearer",
                "scope": "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct"
            })))
            .mount(&server)
            .await;
        let back = format!("{redirect}?code=c1&state={state}&client_id=oaiapp_7");
        let page = http.get(&back).send().await.unwrap();
        assert!(page.status().is_success());

        let status = sign_in.await.unwrap().unwrap();
        assert!(status.signed_in && status.plan_usage);
        assert_eq!(status.email.as_deref(), Some("player@example.com"));

        // The access token "expired" straight away, so this refreshes, and
        // the rotated refresh token is saved.
        Mock::given(method("POST"))
            .and(path("/api/accounts/oauth/token"))
            .and(body_string_contains("grant_type=refresh_token"))
            .and(body_string_contains("refresh_token=refresh-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "access-2", "refresh_token": "refresh-2", "expires_in": 3600
            })))
            .mount(&server)
            .await;
        assert_eq!(auth.access_token().await.unwrap(), "access-2");
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(saved.contains("refresh-2") && saved.contains("oaiapp_7"));

        Mock::given(method("GET"))
            .and(path("/.well-known/openid-configuration"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "revocation_endpoint": format!("{}/oauth/revoke", server.uri())
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/oauth/revoke"))
            .and(body_string_contains("token=refresh-2"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        assert!(auth.sign_out().await.unwrap().revoked);
        assert!(!auth.status().await.signed_in);
        // The registration stays for next time; the tokens are gone.
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(saved.contains("oaiapp_7") && !saved.contains("refresh-2"));
    }
}
