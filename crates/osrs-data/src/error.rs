use thiserror::Error;

pub type Result<T, E = DataError> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum DataError {
    /// The hiscores have no entry for this name (it doesn't exist, or the
    /// account is too new or too low level to be ranked anywhere).
    #[error("no player called \"{0}\" was found on the hiscores")]
    PlayerNotFound(String),

    #[error("\"{0}\" is not a valid RuneScape name (1-12 letters, numbers, spaces, - or _)")]
    InvalidName(String),

    #[error("request to {url} failed with status {status}")]
    Status { url: String, status: u16 },

    #[error("couldn't reach {host}. Check your internet connection")]
    Network {
        host: String,
        #[source]
        source: reqwest::Error,
    },

    #[error("unexpected response from {url}")]
    Decode {
        url: String,
        #[source]
        source: serde_json::Error,
    },
}

impl DataError {
    pub(crate) fn network(source: reqwest::Error) -> Self {
        let host = source
            .url()
            .and_then(|u| u.host_str())
            .unwrap_or("the server")
            .to_string();
        DataError::Network { host, source }
    }

    /// True when the failure is about connectivity or the remote service,
    /// so falling back to cached data makes sense.
    pub fn is_transient(&self) -> bool {
        match self {
            DataError::Network { .. } => true,
            DataError::Status { status, .. } => *status == 429 || *status >= 500,
            _ => false,
        }
    }
}
