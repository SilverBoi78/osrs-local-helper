//! Cache-aware access to every data source.
//!
//! Each dataset has a time-to-live. A fresh cached copy is served without a
//! network call; an expired one triggers a fetch; if that fetch fails for a
//! network reason the stale copy is served and marked as such, so the app
//! keeps working offline.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};

use osrs_data::hiscores::normalize_name;
use osrs_data::prices::{AverageSnapshot, search_items};
use osrs_data::{
    HiscoresClient, ItemMapping, LatestPrice, Player, PricesClient, SyncData, WikiClient,
    WikiGuide, WikiPage, WikiRecipe, WikiSyncClient,
};
use serde::{Serialize, de::DeserializeOwned};

use crate::{Config, Result, Store, StoreError, now};

/// Cache lifetimes, in seconds.
pub mod ttl {
    pub const HISCORES: i64 = 10 * 60;
    pub const MAPPING: i64 = 24 * 60 * 60;
    pub const LATEST: i64 = 5 * 60;
    pub const ONE_HOUR: i64 = 60 * 60;
    pub const WIKISYNC: i64 = 60 * 60;
    /// The wiki guide snapshot is rebuilt weekly (or on `osrs data update`).
    pub const GUIDES: i64 = 7 * 24 * 60 * 60;
    pub const WIKI_SEARCH: i64 = 24 * 60 * 60;
}

const GUIDES_KEY: &str = "wiki:money_guides";
const RECIPES_KEY: &str = "wiki:recipes";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Refresh {
    /// Use the cache while it is fresh.
    #[default]
    IfStale,
    /// Always try the network first (the refresh button).
    Force,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Fetched just now.
    Network,
    /// Served from a cached copy that is still within its TTL.
    Cache,
    /// The fetch failed, so this is an expired cached copy.
    Stale,
}

/// A value plus where it came from and when it was fetched.
#[derive(Debug, Clone, Serialize)]
pub struct Fresh<T> {
    pub value: T,
    pub fetched_at: i64,
    pub origin: Origin,
}

impl<T> Fresh<T> {
    fn map<U>(self, f: impl FnOnce(T) -> U) -> Fresh<U> {
        Fresh {
            value: f(self.value),
            fetched_at: self.fetched_at,
            origin: self.origin,
        }
    }
}

/// Everything about one item's price.
#[derive(Debug, Clone, Serialize)]
pub struct PriceView {
    pub item: ItemMapping,
    pub latest: Option<LatestPrice>,
    pub latest_fetched_at: i64,
    pub latest_origin: Origin,
    pub hour: Option<osrs_data::AveragePrice>,
    pub hour_fetched_at: i64,
}

type Memo<T> = Mutex<Option<Fresh<Arc<T>>>>;

pub struct Hub {
    store: Arc<Store>,
    hiscores: HiscoresClient,
    prices: PricesClient,
    wikisync: Option<WikiSyncClient>,
    wiki: Option<WikiClient>,
    // Parsed copies of the big bulk datasets, so repeated lookups don't
    // re-read and re-parse them from SQLite.
    mapping: Memo<Vec<ItemMapping>>,
    latest: Memo<HashMap<u32, LatestPrice>>,
    one_hour: Memo<AverageSnapshot>,
    recent_hour: Memo<AverageSnapshot>,
    guides: Memo<Vec<WikiGuide>>,
    recipes: Memo<Vec<WikiRecipe>>,
}

impl Hub {
    pub fn new(store: Arc<Store>, hiscores: HiscoresClient, prices: PricesClient) -> Self {
        Self {
            store,
            hiscores,
            prices,
            wikisync: None,
            wiki: None,
            mapping: Mutex::default(),
            latest: Mutex::default(),
            one_hour: Mutex::default(),
            recent_hour: Mutex::default(),
            guides: Mutex::default(),
            recipes: Mutex::default(),
        }
    }

    pub fn with_wikisync(mut self, client: WikiSyncClient) -> Self {
        self.wikisync = Some(client);
        self
    }

    pub fn with_wiki(mut self, client: WikiClient) -> Self {
        self.wiki = Some(client);
        self
    }

    /// Build a hub from the config: open the database and create the clients.
    pub fn from_config(config: &Config, http: osrs_data::reqwest::Client) -> Result<Self> {
        let store = Arc::new(Store::open(&config.db_path()?)?);
        let hiscores = match &config.sources.hiscores {
            Some(base) => HiscoresClient::with_base(http.clone(), base),
            None => HiscoresClient::new(http.clone()),
        };
        let prices = match &config.sources.prices {
            Some(base) => PricesClient::with_base(http.clone(), base),
            None => PricesClient::new(http.clone()),
        };
        Ok(Self::new(store, hiscores, prices)
            .with_wikisync(WikiSyncClient::new(http.clone()))
            .with_wiki(WikiClient::new(http)))
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Drop all cached responses, on disk and in memory.
    pub fn clear_cache(&self) -> Result<()> {
        self.store.clear_cache()?;
        *lock(&self.mapping) = None;
        *lock(&self.latest) = None;
        *lock(&self.one_hour) = None;
        *lock(&self.recent_hour) = None;
        *lock(&self.guides) = None;
        *lock(&self.recipes) = None;
        Ok(())
    }

    async fn cached<T, F, Fut>(
        &self,
        key: &str,
        ttl: i64,
        refresh: Refresh,
        fetch: F,
    ) -> Result<Fresh<T>>
    where
        T: Serialize + DeserializeOwned,
        F: FnOnce() -> Fut,
        Fut: Future<Output = osrs_data::Result<T>>,
    {
        let t = now();
        let row = self.store.cache_get(key)?;
        if let (Some(row), Refresh::IfStale) = (&row, refresh)
            && t - row.fetched_at < ttl
            && let Ok(value) = serde_json::from_str(&row.value)
        {
            return Ok(Fresh {
                value,
                fetched_at: row.fetched_at,
                origin: Origin::Cache,
            });
        }
        match fetch().await {
            Ok(value) => {
                self.store
                    .cache_put(key, &serde_json::to_string(&value)?, t)?;
                Ok(Fresh {
                    value,
                    fetched_at: t,
                    origin: Origin::Network,
                })
            }
            Err(err) if err.is_transient() => {
                let Some(row) = row else {
                    return Err(err.into());
                };
                tracing::warn!(%key, error = %err, "fetch failed, serving stale cache");
                Ok(Fresh {
                    value: serde_json::from_str(&row.value)?,
                    fetched_at: row.fetched_at,
                    origin: Origin::Stale,
                })
            }
            Err(err) => Err(err.into()),
        }
    }

    async fn memoized<T, F, Fut>(
        &self,
        memo: &Memo<T>,
        key: &str,
        ttl: i64,
        refresh: Refresh,
        fetch: F,
    ) -> Result<Fresh<Arc<T>>>
    where
        T: Serialize + DeserializeOwned,
        F: FnOnce() -> Fut,
        Fut: Future<Output = osrs_data::Result<T>>,
    {
        if refresh == Refresh::IfStale
            && let Some(hit) = lock(memo).as_ref()
            && hit.origin != Origin::Stale
            && now() - hit.fetched_at < ttl
        {
            return Ok(Fresh {
                origin: Origin::Cache,
                ..hit.clone()
            });
        }
        let fresh = self.cached(key, ttl, refresh, fetch).await?.map(Arc::new);
        *lock(memo) = Some(fresh.clone());
        Ok(fresh)
    }

    /// A player's hiscores. Each network fetch is also saved to stat history.
    pub async fn player(&self, name: &str, refresh: Refresh) -> Result<Fresh<Player>> {
        let name = normalize_name(name)?;
        let key = format!("hiscores:normal:{}", name.to_lowercase());
        let fresh = self
            .cached(&key, ttl::HISCORES, refresh, || self.hiscores.lookup(&name))
            .await?;
        if fresh.origin == Origin::Network {
            let data = serde_json::to_string(&fresh.value)?;
            self.store
                .record_snapshot(&fresh.value.name, fresh.fetched_at, &data)?;
        }
        Ok(fresh)
    }

    /// Whether the name is a normal account or an ironman of some kind.
    /// Cached for a day: account types rarely change.
    pub async fn account_type(&self, name: &str) -> Result<Fresh<osrs_data::AccountType>> {
        let name = normalize_name(name)?;
        let key = format!("account_type:{}", name.to_lowercase());
        self.cached(&key, 24 * 60 * 60, Refresh::IfStale, || {
            self.hiscores.account_type(&name)
        })
        .await
    }

    /// Quests, diaries and levels the player shares through WikiSync, or
    /// `None` if they don't use it.
    pub async fn wikisync(&self, name: &str, refresh: Refresh) -> Result<Fresh<Option<SyncData>>> {
        let name = normalize_name(name)?;
        let Some(client) = &self.wikisync else {
            return Ok(Fresh {
                value: None,
                fetched_at: now(),
                origin: Origin::Cache,
            });
        };
        let key = format!("wikisync:{}", name.to_lowercase());
        self.cached(&key, ttl::WIKISYNC, refresh, || client.lookup(&name))
            .await
    }

    /// The wiki's money-making guides as last downloaded, without touching
    /// the network. `None` until [`Hub::update_money_guides`] has run once.
    pub fn money_guides_local(&self) -> Result<Option<Fresh<Arc<Vec<WikiGuide>>>>> {
        if let Some(hit) = lock(&self.guides).as_ref() {
            return Ok(Some(hit.clone()));
        }
        let Some(row) = self.store.cache_get(GUIDES_KEY)? else {
            return Ok(None);
        };
        let fresh = Fresh {
            value: Arc::new(serde_json::from_str(&row.value)?),
            fetched_at: row.fetched_at,
            origin: if now() - row.fetched_at < ttl::GUIDES {
                Origin::Cache
            } else {
                Origin::Stale
            },
        };
        *lock(&self.guides) = Some(fresh.clone());
        Ok(Some(fresh))
    }

    /// Download every money-making guide from the wiki (a few requests).
    pub async fn update_money_guides(&self) -> Result<Fresh<Arc<Vec<WikiGuide>>>> {
        let Some(client) = &self.wiki else {
            return Ok(Fresh {
                value: Arc::new(Vec::new()),
                fetched_at: now(),
                origin: Origin::Cache,
            });
        };
        self.memoized(
            &self.guides,
            GUIDES_KEY,
            ttl::GUIDES,
            Refresh::Force,
            || client.money_guides(),
        )
        .await
    }

    /// The wiki's production recipes as last downloaded, without touching
    /// the network. `None` until [`Hub::update_recipes`] has run once.
    pub fn recipes_local(&self) -> Result<Option<Fresh<Arc<Vec<WikiRecipe>>>>> {
        if let Some(hit) = lock(&self.recipes).as_ref() {
            return Ok(Some(hit.clone()));
        }
        let Some(row) = self.store.cache_get(RECIPES_KEY)? else {
            return Ok(None);
        };
        let fresh = Fresh {
            value: Arc::new(serde_json::from_str(&row.value)?),
            fetched_at: row.fetched_at,
            origin: if now() - row.fetched_at < ttl::GUIDES {
                Origin::Cache
            } else {
                Origin::Stale
            },
        };
        *lock(&self.recipes) = Some(fresh.clone());
        Ok(Some(fresh))
    }

    /// Download every recipe from the wiki (about 16 requests).
    pub async fn update_recipes(&self) -> Result<Fresh<Arc<Vec<WikiRecipe>>>> {
        let Some(client) = &self.wiki else {
            return Ok(Fresh {
                value: Arc::new(Vec::new()),
                fetched_at: now(),
                origin: Origin::Cache,
            });
        };
        self.memoized(
            &self.recipes,
            RECIPES_KEY,
            ttl::GUIDES,
            Refresh::Force,
            || client.recipes(),
        )
        .await
    }

    /// The recipes, downloading them the first time they're needed and
    /// refreshing them weekly. Falls back to the old copy when offline.
    pub async fn recipes(&self) -> Result<Fresh<Arc<Vec<WikiRecipe>>>> {
        match self.recipes_local()? {
            Some(local) if local.origin != Origin::Stale => Ok(local),
            Some(stale) => match self.update_recipes().await {
                Ok(fresh) => Ok(fresh),
                Err(err) => {
                    tracing::warn!(error = %err, "couldn't refresh recipes; using the old copy");
                    Ok(stale)
                }
            },
            None => self.update_recipes().await,
        }
    }

    /// Search the wiki. Results are cached for a day.
    pub async fn wiki_search(&self, query: &str) -> Result<Fresh<Vec<WikiPage>>> {
        let Some(client) = &self.wiki else {
            return Ok(Fresh {
                value: Vec::new(),
                fetched_at: now(),
                origin: Origin::Cache,
            });
        };
        let query = query.trim();
        let key = format!("wiki:search:{}", query.to_lowercase());
        self.cached(&key, ttl::WIKI_SEARCH, Refresh::IfStale, || {
            client.search(query, 3)
        })
        .await
    }

    pub async fn mapping(&self, refresh: Refresh) -> Result<Fresh<Arc<Vec<ItemMapping>>>> {
        self.memoized(
            &self.mapping,
            "prices:mapping",
            ttl::MAPPING,
            refresh,
            || self.prices.mapping(),
        )
        .await
    }

    pub async fn latest(&self, refresh: Refresh) -> Result<Fresh<Arc<HashMap<u32, LatestPrice>>>> {
        self.memoized(&self.latest, "prices:latest", ttl::LATEST, refresh, || {
            self.prices.latest()
        })
        .await
    }

    pub async fn one_hour(&self, refresh: Refresh) -> Result<Fresh<Arc<AverageSnapshot>>> {
        self.memoized(&self.one_hour, "prices:1h", ttl::ONE_HOUR, refresh, || {
            self.prices.one_hour()
        })
        .await
    }

    /// Volume-weighted averages over the last hour, built from the twelve
    /// newest 5-minute blocks, so it is never more than about 5 minutes
    /// behind (the API's own hourly block can be two hours old). Blocks are
    /// kept in the cache, so after the first call each refresh is one small
    /// request. Falls back to the API's hourly block if 5-minute data can't
    /// be fetched.
    pub async fn recent_hour(&self, refresh: Refresh) -> Result<Fresh<Arc<AverageSnapshot>>> {
        if refresh == Refresh::IfStale
            && let Some(hit) = lock(&self.recent_hour).as_ref()
            && hit.origin != Origin::Stale
            && now() - hit.fetched_at < ttl::LATEST
        {
            return Ok(Fresh {
                origin: Origin::Cache,
                ..hit.clone()
            });
        }
        let newest = match self.prices.five_minute().await {
            Ok(block) => block,
            Err(err) => {
                tracing::warn!(error = %err, "5-minute prices unavailable; using the hourly block");
                return self.one_hour(refresh).await;
            }
        };
        let Some(start) = newest.timestamp else {
            return self.one_hour(refresh).await;
        };
        let t = now();
        let mut blocks = vec![newest.clone()];
        self.store.cache_put(
            &format!("prices:5m:{start}"),
            &serde_json::to_string(&newest)?,
            t,
        )?;
        for k in 1..12 {
            let ts = start - 300 * k;
            let key = format!("prices:5m:{ts}");
            if let Some(row) = self.store.cache_get(&key)?
                && let Ok(block) = serde_json::from_str::<AverageSnapshot>(&row.value)
            {
                blocks.push(block);
                continue;
            }
            match self.prices.five_minute_at(ts).await {
                Ok(block) => {
                    self.store
                        .cache_put(&key, &serde_json::to_string(&block)?, t)?;
                    blocks.push(block);
                }
                // A missing block only makes the window a little shorter.
                Err(err) => tracing::warn!(%ts, error = %err, "couldn't fetch a 5-minute block"),
            }
        }
        // Blocks that have left the window.
        for k in 12..24 {
            self.store
                .cache_delete(&format!("prices:5m:{}", start - 300 * k))?;
        }
        let fresh = Fresh {
            value: Arc::new(AverageSnapshot::combine(&blocks)),
            fetched_at: t,
            origin: Origin::Network,
        };
        *lock(&self.recent_hour) = Some(fresh.clone());
        Ok(fresh)
    }

    /// Items whose names best match `query`.
    pub async fn search_items(&self, query: &str, limit: usize) -> Result<Vec<ItemMapping>> {
        let mapping = self.mapping(Refresh::IfStale).await?;
        Ok(search_items(&mapping.value, query, limit)
            .into_iter()
            .cloned()
            .collect())
    }

    /// Full price details for one item.
    pub async fn price(&self, item_id: u32, refresh: Refresh) -> Result<PriceView> {
        let mapping = self.mapping(Refresh::IfStale).await?;
        let item = mapping
            .value
            .iter()
            .find(|i| i.id == item_id)
            .cloned()
            .ok_or(StoreError::UnknownItem(item_id))?;
        let latest = self.latest(refresh).await?;
        let hour = self.recent_hour(refresh).await?;
        Ok(PriceView {
            latest: latest.value.get(&item_id).copied(),
            latest_fetched_at: latest.fetched_at,
            latest_origin: latest.origin,
            hour: hour.value.data.get(&item_id).copied(),
            hour_fetched_at: hour.fetched_at,
            item,
        })
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
