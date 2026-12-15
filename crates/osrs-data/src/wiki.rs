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

/// A wiki page found by [`WikiClient::search`], with its opening sentences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WikiPage {
    pub title: String,
    pub url: String,
    pub extract: String,
}

/// A wiki page's text, read by [`WikiClient::article`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WikiArticle {
    /// The page's real title (after redirects).
    pub title: String,
    pub url: String,
    /// Plain text with `## ` headings and `|`-separated table cells; see
    /// [`crate::wiki_text`].
    pub text: String,
}

/// Link to a wiki page by title.
pub fn page_url(title: &str) -> String {
    let mut path = String::new();
    for c in title.trim().chars() {
        match c {
            ' ' => path.push('_'),
            '?' => path.push_str("%3F"),
            '#' => path.push_str("%23"),
            '%' => path.push_str("%25"),
            '&' => path.push_str("%26"),
            c => path.push(c),
        }
    }
    format!("https://oldschool.runescape.wiki/w/{path}")
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    query: Option<SearchQuery>,
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    pages: std::collections::HashMap<String, SearchPage>,
}

#[derive(Deserialize)]
struct SearchPage {
    title: String,
    #[serde(default)]
    index: u32,
    #[serde(default)]
    extract: String,
}

/// One production recipe ("make X from Y at level Z for N XP"), as the
/// wiki's raw structured data. The engine interprets it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WikiRecipe {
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
    #[serde(alias = "production_json")]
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

    /// Search the wiki and return the best matches with the first few
    /// sentences of each page. One request.
    pub async fn search(&self, query: &str, limit: usize) -> Result<Vec<WikiPage>> {
        let limit = limit.clamp(1, 10).to_string();
        let req = self.http.get(&self.api).query(&[
            ("action", "query"),
            ("format", "json"),
            ("generator", "search"),
            ("gsrsearch", query),
            ("gsrlimit", limit.as_str()),
            ("prop", "extracts"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("exsentences", "3"),
            ("exlimit", limit.as_str()),
            ("redirects", "1"),
        ]);
        let resp: SearchResponse = get_json(req).await?;
        let mut pages: Vec<SearchPage> = resp
            .query
            .map(|q| q.pages.into_values().collect())
            .unwrap_or_default();
        pages.sort_by_key(|p| p.index);
        Ok(pages
            .into_iter()
            .map(|p| WikiPage {
                url: page_url(&p.title),
                extract: p.extract.trim().to_string(),
                title: p.title,
            })
            .collect())
    }

    /// One page's full text, tables included. `None` if there's no page
    /// with that title (redirects are followed). One request.
    pub async fn article(&self, title: &str) -> Result<Option<WikiArticle>> {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(default)]
            parse: Option<Parsed>,
        }
        #[derive(Deserialize)]
        struct Parsed {
            title: String,
            #[serde(default)]
            text: String,
        }
        let req = self.http.get(&self.api).query(&[
            ("action", "parse"),
            ("format", "json"),
            ("formatversion", "2"),
            ("page", title.trim()),
            ("prop", "text"),
            ("redirects", "1"),
            ("disablelimitreport", "1"),
            ("disableeditsection", "1"),
            ("disabletoc", "1"),
        ]);
        // A missing page comes back as `{"error": {...}}`, without `parse`.
        let resp: Resp = get_json(req).await?;
        Ok(resp.parse.map(|p| WikiArticle {
            url: page_url(&p.title),
            text: crate::wiki_text::html_to_text(&p.text),
            title: p.title,
        }))
    }

    /// Every money-making guide, a few requests in total (500 per request).
    pub async fn money_guides(&self) -> Result<Vec<WikiGuide>> {
        Ok(self
            .bucket_rows("money_making_guide", "json")
            .await?
            .into_iter()
            .map(|(page, data)| WikiGuide { page, data })
            .collect())
    }

    /// Every production recipe on the wiki (about 8,000; one request per 500).
    pub async fn recipes(&self) -> Result<Vec<WikiRecipe>> {
        Ok(self
            .bucket_rows("recipe", "production_json")
            .await?
            .into_iter()
            .map(|(page, data)| WikiRecipe { page, data })
            .collect())
    }

    /// Every piece of equipment's bonuses, slot and weapon stats (about
    /// 5,500 rows; one request per 500).
    pub async fn equipment(&self) -> Result<Vec<serde_json::Value>> {
        self.bucket_select(
            "infobox_bonuses",
            &[
                "page_name",
                "page_name_sub",
                "stab_attack_bonus",
                "slash_attack_bonus",
                "crush_attack_bonus",
                "magic_attack_bonus",
                "range_attack_bonus",
                "strength_bonus",
                "ranged_strength_bonus",
                "magic_damage_bonus",
                "prayer_bonus",
                "equipment_slot",
                "weapon_attack_speed",
                "combat_style",
            ],
        )
        .await
    }

    /// Every monster's defensive stats and attributes.
    pub async fn monsters(&self) -> Result<Vec<serde_json::Value>> {
        self.bucket_select(
            "infobox_monster",
            &[
                "page_name",
                "page_name_sub",
                "name",
                "version_anchor",
                "default_version",
                "combat_level",
                "hitpoints",
                "defence_level",
                "magic_level",
                "stab_defence_bonus",
                "slash_defence_bonus",
                "crush_defence_bonus",
                "magic_defence_bonus",
                "range_defence_bonus",
                "standard_range_defence_bonus",
                "magic_attack_bonus",
                "attribute",
            ],
        )
        .await
    }

    /// The wikitext of up to 50 pages per request, by title. Missing pages
    /// are left out.
    pub async fn page_texts(&self, titles: &[String]) -> Result<Vec<(String, String)>> {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(default)]
            query: Option<Query>,
        }
        #[derive(Deserialize)]
        struct Query {
            #[serde(default)]
            pages: Vec<PageText>,
        }
        #[derive(Deserialize)]
        struct PageText {
            title: String,
            #[serde(default)]
            revisions: Vec<Revision>,
        }
        #[derive(Deserialize)]
        struct Revision {
            #[serde(default)]
            slots: Option<Slots>,
        }
        #[derive(Deserialize)]
        struct Slots {
            main: Main,
        }
        #[derive(Deserialize)]
        struct Main {
            #[serde(default)]
            content: String,
        }
        let mut out = Vec::new();
        for chunk in titles.chunks(50) {
            let joined = chunk.join("|");
            let req = self.http.get(&self.api).query(&[
                ("action", "query"),
                ("format", "json"),
                ("formatversion", "2"),
                ("prop", "revisions"),
                ("rvprop", "content"),
                ("rvslots", "main"),
                ("redirects", "1"),
                ("titles", joined.as_str()),
            ]);
            let resp: Resp = get_json(req).await?;
            for page in resp.query.map(|q| q.pages).unwrap_or_default() {
                if let Some(text) = page
                    .revisions
                    .into_iter()
                    .next()
                    .and_then(|r| r.slots)
                    .map(|s| s.main.content)
                {
                    out.push((page.title, text));
                }
            }
        }
        Ok(out)
    }

    /// All rows of a Bucket table, with the given fields.
    async fn bucket_select(&self, bucket: &str, fields: &[&str]) -> Result<Vec<serde_json::Value>> {
        #[derive(Deserialize)]
        struct Rows {
            #[serde(default)]
            bucket: Vec<serde_json::Value>,
        }
        let select = fields
            .iter()
            .map(|f| format!("'{f}'"))
            .collect::<Vec<_>>()
            .join(",");
        let mut out = Vec::new();
        for page in 0.. {
            let query = format!(
                "bucket('{bucket}').select({select}).limit({PAGE}).offset({}).run()",
                page * PAGE
            );
            let req = self.http.get(&self.api).query(&[
                ("action", "bucket"),
                ("format", "json"),
                ("query", query.as_str()),
            ]);
            let resp: Rows = get_json(req).await?;
            let n = resp.bucket.len();
            out.extend(resp.bucket);
            if n < PAGE {
                break;
            }
        }
        Ok(out)
    }

    /// All rows of a Bucket table: page name plus one JSON column, parsed.
    async fn bucket_rows(
        &self,
        bucket: &str,
        column: &str,
    ) -> Result<Vec<(String, serde_json::Value)>> {
        let mut out = Vec::new();
        for page in 0.. {
            let query = format!(
                "bucket('{bucket}').select('page_name','{column}').limit({PAGE}).offset({}).run()",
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
                    out.push((row.page_name, data));
                }
            }
            if rows < PAGE {
                break;
            }
        }
        Ok(out)
    }
}
