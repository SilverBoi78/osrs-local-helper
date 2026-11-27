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

    #[error("could not reach {0}")]
    Network(#[source] reqwest::Error),

    #[error("unexpected response from {url}")]
    Decode {
        url: String,
        #[source]
        source: serde_json::Error,
    },
}

impl DataError {
    /// True when the failure is about connectivity or the remote service,
    /// so falling back to cached data makes sense.
    pub fn is_transient(&self) -> bool {
        match self {
            DataError::Network(_) => true,
            DataError::Status { status, .. } => *status == 429 || *status >= 500,
            _ => false,
        }
    }
}
