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
use osrs_data::{HiscoresClient, ItemMapping, LatestPrice, Player, PricesClient};
use serde::{Serialize, de::DeserializeOwned};

use crate::{Config, Result, Store, StoreError, now};

/// Cache lifetimes, in seconds.
pub mod ttl {
    pub const HISCORES: i64 = 10 * 60;
    pub const MAPPING: i64 = 24 * 60 * 60;
    pub const LATEST: i64 = 5 * 60;
    pub const ONE_HOUR: i64 = 60 * 60;
}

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
    // Parsed copies of the big bulk datasets, so repeated lookups don't
    // re-read and re-parse them from SQLite.
    mapping: Memo<Vec<ItemMapping>>,
    latest: Memo<HashMap<u32, LatestPrice>>,
    one_hour: Memo<AverageSnapshot>,
}

impl Hub {
    pub fn new(store: Arc<Store>, hiscores: HiscoresClient, prices: PricesClient) -> Self {
        Self {
            store,
            hiscores,
            prices,
            mapping: Mutex::default(),
            latest: Mutex::default(),
            one_hour: Mutex::default(),
        }
    }

    /// Build a hub from the config: open the database and create the clients.
    pub fn from_config(config: &Config, http: osrs_data::reqwest::Client) -> Result<Self> {
        let store = Arc::new(Store::open(&config.db_path()?)?);
        let hiscores = match &config.sources.hiscores {
            Some(base) => HiscoresClient::with_base(http.clone(), base),
            None => HiscoresClient::new(http.clone()),
        };
        let prices = match &config.sources.prices {
            Some(base) => PricesClient::with_base(http, base),
            None => PricesClient::new(http),
        };
        Ok(Self::new(store, hiscores, prices))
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
        let hour = self.one_hour(refresh).await?;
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
