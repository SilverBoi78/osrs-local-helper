//! The OSRS Wiki's structured data ("Bucket" tables), queried through the
//! MediaWiki API. Wiki content is CC BY-NC-SA 3.0: the app downloads it to
//! the player's own computer, and it is never committed to the repository.

use serde::{Deserialize, Serialize};

use crate::{Result, http::get_json};

pub const DEFAULT_API: &str = "https://oldschool.runescape.wiki/api.php";

/// Rows per request. The Bucket API caps a query at 500.
const PAGE: usize = 500;

/// One money-making guide: its page name and the guide's structured data,
/// kept as raw JSON so the engine can interpret it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WikiGuide {
    pub page: String,
    pub data: serde_json::Value,
}

#[derive(Deserialize)]
struct BucketResponse {
    #[serde(default)]
    bucket: Vec<BucketRow>,
}

#[derive(Deserialize)]
struct BucketRow {
    page_name: String,
    json: String,
}

#[derive(Debug, Clone)]
pub struct WikiClient {
    http: reqwest::Client,
    api: String,
}

impl WikiClient {
    pub fn new(http: reqwest::Client) -> Self {
        Self::with_api(http, DEFAULT_API)
    }

    pub fn with_api(http: reqwest::Client, api: impl Into<String>) -> Self {
        Self {
            http,
            api: api.into(),
        }
    }

    /// Every money-making guide, a few requests in total (500 per request).
    pub async fn money_guides(&self) -> Result<Vec<WikiGuide>> {
        let mut out = Vec::new();
        for page in 0.. {
            let query = format!(
                "bucket('money_making_guide').select('page_name','json').limit({PAGE}).offset({}).run()",
                page * PAGE
            );
            let req = self.http.get(&self.api).query(&[
                ("action", "bucket"),
                ("format", "json"),
                ("query", query.as_str()),
            ]);
            let resp: BucketResponse = get_json(req).await?;
            let rows = resp.bucket.len();
            for row in resp.bucket {
                if let Ok(data) = serde_json::from_str(&row.json) {
                    out.push(WikiGuide {
                        page: row.page_name,
                        data,
                    });
                }
            }
            if rows < PAGE {
                break;
            }
        }
        Ok(out)
    }
}
