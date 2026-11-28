//! Client tests against recorded responses served by a local mock server.
//! No live network calls.

use osrs_data::{DataError, HiscoresClient, PricesClient, USER_AGENT, client};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[tokio::test]
async fn hiscores_parses_maxed_player() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/index_lite.json"))
        .and(query_param("player", "Lynx Titan"))
        .and(header("user-agent", USER_AGENT))
        .respond_with(
            ResponseTemplate::new(200).set_body_string(fixture("hiscores_lynx_titan.json")),
        )
        .mount(&server)
        .await;

    let hs = HiscoresClient::with_base(client().unwrap(), server.uri());
    let p = hs.lookup(" Lynx Titan ").await.unwrap();
    assert_eq!(p.name, "Lynx Titan");
    assert_eq!(p.overall().unwrap().level, Some(2278));
    assert_eq!(p.skill("attack").unwrap().xp, Some(200_000_000));
    assert!(p.ranked_activities().any(|a| a.name == "TzTok-Jad"));
}

#[tokio::test]
async fn hiscores_unranked_skills_are_unknown() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/index_lite.json"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("hiscores_fresh.json")))
        .mount(&server)
        .await;

    let hs = HiscoresClient::with_base(client().unwrap(), server.uri());
    let p = hs.lookup("Fresh Start").await.unwrap();
    let mining = p.skill("Mining").unwrap();
    assert_eq!((mining.level, mining.xp, mining.rank), (None, None, None));
    assert_eq!(p.skill("Woodcutting").unwrap().level, Some(15));
    assert_eq!(p.ranked_activities().count(), 0);
}

#[tokio::test]
async fn hiscores_404_is_player_not_found() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404).set_body_string("<html>404</html>"))
        .mount(&server)
        .await;

    let hs = HiscoresClient::with_base(client().unwrap(), server.uri());
    let err = hs.lookup("nobody").await.unwrap_err();
    assert!(matches!(err, DataError::PlayerNotFound(ref n) if n == "nobody"));
    assert!(!err.is_transient());
}

#[tokio::test]
async fn hiscores_server_error_is_transient() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;

    let hs = HiscoresClient::with_base(client().unwrap(), server.uri());
    assert!(hs.lookup("someone").await.unwrap_err().is_transient());
}

#[tokio::test]
async fn prices_bulk_endpoints_parse() {
    let server = MockServer::start().await;
    for (p, f) in [
        ("/mapping", "prices_mapping.json"),
        ("/latest", "prices_latest.json"),
        ("/1h", "prices_1h.json"),
        ("/5m", "prices_5m.json"),
    ] {
        Mock::given(method("GET"))
            .and(path(p))
            .and(header("user-agent", USER_AGENT))
            .respond_with(ResponseTemplate::new(200).set_body_string(fixture(f)))
            .expect(1)
            .mount(&server)
            .await;
    }

    let prices = PricesClient::with_base(client().unwrap(), server.uri());
    let mapping = prices.mapping().await.unwrap();
    let whip = mapping.iter().find(|i| i.name == "Abyssal whip").unwrap();
    assert_eq!(
        (whip.id, whip.limit, whip.highalch),
        (4151, Some(70), Some(72_000))
    );
    assert!(whip.wiki_url().ends_with("id=4151"));

    let latest = prices.latest().await.unwrap();
    assert!(latest[&4151].high.is_some());

    let hour = prices.one_hour().await.unwrap();
    assert!(hour.timestamp.is_some());
    assert!(hour.data[&2].total_volume() > 0);

    let five = prices.five_minute().await.unwrap();
    assert!(!five.data.is_empty());
}

#[tokio::test]
async fn wikisync_parses_quests_and_diaries() {
    use osrs_data::{QuestState, WikiSyncClient};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/runelite/player/Mid%20Main/STANDARD"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture("wikisync_mid_main.json")))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/runelite/player/nobody/STANDARD"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_string(r#"{"code":"NO_USER_DATA","error":"No user data found."}"#),
        )
        .mount(&server)
        .await;

    let ws = WikiSyncClient::with_base(client().unwrap(), server.uri());
    let data = ws.lookup("Mid Main").await.unwrap().unwrap();
    assert_eq!(data.quest("druidic ritual"), QuestState::Done);
    assert_eq!(data.quest("Regicide"), QuestState::Started);
    assert_eq!(data.quest("Dragon Slayer II"), QuestState::NotStarted);
    assert!(data.diary_done("varrock", "easy"));
    assert!(!data.diary_done("Varrock", "Elite"));
    assert_eq!(data.levels["Herblore"], 52);

    assert!(ws.lookup("nobody").await.unwrap().is_none());
}

#[tokio::test]
async fn wiki_guides_page_through_bucket() {
    use osrs_data::WikiClient;
    use wiremock::matchers::query_param_contains;
    let server = MockServer::start().await;
    let row = |n: usize| {
        format!(r#"{{"page_name":"Money making guide/G{n}","json":"{{\"activity\":\"G{n}\"}}"}}"#)
    };
    let first: Vec<String> = (0..500).map(row).collect();
    Mock::given(method("GET"))
        .and(query_param_contains("query", "offset(0)"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(format!(r#"{{"bucket":[{}]}}"#, first.join(","))),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(query_param_contains("query", "offset(500)"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string(format!(r#"{{"bucket":[{}]}}"#, row(500))),
        )
        .mount(&server)
        .await;

    let wiki = WikiClient::with_api(client().unwrap(), format!("{}/api.php", server.uri()));
    let guides = wiki.money_guides().await.unwrap();
    assert_eq!(guides.len(), 501);
    assert_eq!(guides[0].data["activity"], "G0");
}

#[tokio::test]
async fn account_type_from_the_ironman_boards() {
    use osrs_data::AccountType;
    let server = MockServer::start().await;
    let body = fixture("hiscores_lynx_titan.json");
    // "Uim Guy" is on the ironman and ultimate boards; nobody else is.
    for board in ["ironman", "ultimate"] {
        Mock::given(method("GET"))
            .and(path(format!(
                "/m=hiscore_oldschool_{board}/index_lite.json"
            )))
            .and(query_param("player", "Uim Guy"))
            .respond_with(ResponseTemplate::new(200).set_body_string(body.clone()))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let hs = HiscoresClient::with_base(
        client().unwrap(),
        format!("{}/m=hiscore_oldschool", server.uri()),
    );
    assert_eq!(
        hs.account_type("Uim Guy").await.unwrap(),
        AccountType::UltimateIronman
    );
    assert_eq!(
        hs.account_type("Main Guy").await.unwrap(),
        AccountType::Normal
    );
}
