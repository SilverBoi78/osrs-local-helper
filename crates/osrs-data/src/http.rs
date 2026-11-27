use std::time::Duration;

/// The User-Agent sent with every request. The wiki asks API users to send a
/// descriptive agent that says who is calling and how to reach them.
pub const USER_AGENT: &str = concat!(
    "osrs-local-helper/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/SilverBoi78/osrs-local-helper)"
);

/// Build the shared HTTP client. Create one and clone it; clones share the
/// connection pool.
pub fn client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
}

/// Send a GET request and decode a JSON body, mapping errors into [`DataError`].
pub(crate) async fn get_json<T: serde::de::DeserializeOwned>(
    req: reqwest::RequestBuilder,
) -> crate::Result<T> {
    use crate::DataError;

    let resp = req.send().await.map_err(DataError::network)?;
    let url = resp.url().to_string();
    let status = resp.status();
    if !status.is_success() {
        return Err(DataError::Status {
            url,
            status: status.as_u16(),
        });
    }
    let bytes = resp.bytes().await.map_err(DataError::network)?;
    serde_json::from_slice(&bytes).map_err(|source| DataError::Decode { url, source })
}
