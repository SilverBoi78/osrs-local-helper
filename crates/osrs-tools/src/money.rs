//! "What's the best money for my account right now?"

use osrs_data::{Player, SyncData};
use osrs_engine::GeTax;
use osrs_engine::money::{self, Account, Filter, Method, PriceBook, Report};
use osrs_store::{Fresh, Hub, Origin, Refresh, Result, StoreError};
use serde::Serialize;

#[derive(Debug, Clone, Default)]
pub struct MoneyOptions {
    pub refresh: Refresh,
    pub filter: Filter,
    /// Also rank the wiki guides imported on this computer, if any.
    pub include_wiki: bool,
}

/// The ranked report plus where its data came from, for "data as of" notes.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoneyView {
    pub player: String,
    pub members: bool,
    pub report: Report,
    /// When the player last synced WikiSync, if they use it.
    pub wikisync_synced_at: Option<String>,
    pub prices_fetched_at: i64,
    pub prices_origin: Origin,
    pub curated_methods: usize,
    pub wiki_methods: usize,
    /// When the wiki guides were downloaded, if they have been.
    pub wiki_fetched_at: Option<i64>,
    /// Method id -> the goal skill it trains, for marking them.
    pub goal_methods: std::collections::BTreeMap<String, String>,
}

/// Everything needed to evaluate money methods for one account.
pub struct MoneyData {
    pub player: Fresh<Player>,
    pub sync: Option<SyncData>,
    pub account: Account,
    pub prices: PriceBook,
    pub prices_fetched_at: i64,
    pub prices_origin: Origin,
    pub methods: Vec<Method>,
    pub curated_methods: usize,
    pub wiki_methods: usize,
    pub wiki_fetched_at: Option<i64>,
}

/// Load the player, prices and methods.
pub async fn load(
    hub: &Hub,
    name: &str,
    members: bool,
    refresh: Refresh,
    include_wiki: bool,
) -> Result<MoneyData> {
    let player = hub.player(name, refresh).await?;
    // WikiSync is optional: if it's down, carry on without quest data.
    let sync = match hub.wikisync(name, refresh).await {
        Ok(fresh) => fresh.value,
        Err(err) => {
            tracing::warn!(error = %err, "WikiSync unavailable; quests will show as unknown");
            None
        }
    };
    let account = Account::new(&player.value, sync.as_ref(), members);

    let mapping = hub.mapping(Refresh::IfStale).await?;
    let latest = hub.latest(refresh).await?;
    let hour = hub.recent_hour(refresh).await?;
    let prices = PriceBook::new(&mapping.value, &latest.value, &hour.value.data);

    let curated = money::curated().map_err(StoreError::Invalid)?;
    let curated_methods = curated.len();
    let (methods, wiki_methods, wiki_fetched_at) =
        match include_wiki.then(|| hub.money_guides_local()) {
            Some(Ok(Some(guides))) => {
                let imported: Vec<_> = guides
                    .value
                    .iter()
                    .filter_map(money::import::from_wiki)
                    .collect();
                let merged = money::import::merge(curated, imported);
                let count = merged.len() - curated_methods;
                (merged, count, Some(guides.fetched_at))
            }
            _ => (curated, 0, None),
        };
    Ok(MoneyData {
        player,
        sync,
        account,
        prices,
        prices_fetched_at: latest.fetched_at,
        prices_origin: latest.origin,
        methods,
        curated_methods,
        wiki_methods,
        wiki_fetched_at,
    })
}

pub async fn money_report(
    hub: &Hub,
    name: &str,
    members: bool,
    options: &MoneyOptions,
) -> Result<MoneyView> {
    let data = load(hub, name, members, options.refresh, options.include_wiki).await?;
    let report = money::rank(
        &data.methods,
        &data.account,
        &data.prices,
        &GeTax::default(),
        &options.filter,
    );
    Ok(MoneyView {
        player: data.player.value.name.clone(),
        members,
        report,
        wikisync_synced_at: data.sync.map(|s| s.synced_at),
        prices_fetched_at: data.prices_fetched_at,
        prices_origin: data.prices_origin,
        curated_methods: data.curated_methods,
        wiki_methods: data.wiki_methods,
        wiki_fetched_at: data.wiki_fetched_at,
        goal_methods: Default::default(),
    })
}
