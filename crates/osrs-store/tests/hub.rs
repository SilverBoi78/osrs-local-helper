//! Cache behaviour of the hub against a mock server.

use std::sync::Arc;

use osrs_data::{HiscoresClient, PricesClient, client};
use osrs_store::{Hub, Origin, Refresh, Store};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    let dir = env!("CARGO_MANIFEST_DIR");
    std::fs::read_to_string(format!("{dir}/../osrs-data/tests/fixtures/{name}")).unwrap()
}

fn hub(server: &MockServer) -> Hub {
    let http = client().unwrap();
    Hub::new(
        Arc::new(Store::open_in_memory().unwrap()),
        HiscoresClient::with_base(http.clone(), server.uri()),
        PricesClient::with_base(http, server.uri()),
    )
}

#[tokio::test]
async fn player_is_cached_then_served_stale_when_offline() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/index_lite.json"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string(fixture("hiscores_lynx_titan.json")),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;

    let hub = hub(&server);
    let first = hub.player("Lynx Titan", Refresh::IfStale).await.unwrap();
    assert_eq!(first.origin, Origin::Network);

    let second = hub.player("lynx titan", Refresh::IfStale).await.unwrap();
    assert_eq!(second.origin, Origin::Cache);

    // Forced refresh hits the 503 and falls back to the stored copy.
    let third = hub.player("Lynx Titan", Refresh::Force).await.unwrap();
    assert_eq!(third.origin, Origin::Stale);
    assert_eq!(third.value.name, "Lynx Titan");

    assert_eq!(hub.store().snapshot_count("Lynx Titan").unwrap(), 1);
}

#[tokio::test]
async fn unknown_player_is_an_error_not_stale() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let err = hub(&server)
        .player("nobody", Refresh::IfStale)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("nobody"));
}

#[tokio::test]
async fn price_lookup_combines_bulk_endpoints_once() {
    let server = MockServer::start().await;
    for (p, f) in [
        ("/mapping", "prices_mapping.json"),
        ("/latest", "prices_latest.json"),
        ("/1h", "prices_1h.json"),
    ] {
        Mock::given(method("GET"))
            .and(path(p))
            .respond_with(ResponseTemplate::new(200).set_body_string(fixture(f)))
            .expect(1)
            .mount(&server)
            .await;
    }

    let hub = hub(&server);
    let hits = hub.search_items("whip", 5).await.unwrap();
    assert_eq!(hits[0].name, "Abyssal whip");

    for _ in 0..3 {
        let view = hub.price(4151, Refresh::IfStale).await.unwrap();
        assert!(view.latest.unwrap().high.is_some());
        assert!(view.hour.is_some());
    }
    assert!(hub.price(999_999, Refresh::IfStale).await.is_err());
    // `expect(1)` on each mock checks the bulk endpoints were hit only once.
}
