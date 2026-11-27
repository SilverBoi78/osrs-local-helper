//! Print the money report for a player as JSON (what the desktop app gets):
//! `cargo run -p osrs-tools --example money_json -- <name>`
use osrs_store::{Config, Hub, paths};
use osrs_tools::money::{MoneyOptions, money_report};

#[tokio::main]
async fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "Zezima".into());
    let config = Config::load(&paths::config_file().unwrap()).unwrap();
    let hub = Hub::from_config(&config, osrs_data::client().unwrap()).unwrap();
    let options = MoneyOptions {
        include_wiki: true,
        ..Default::default()
    };
    let mut view = money_report(&hub, &name, config.player.is_member(), &options)
        .await
        .unwrap();
    view.report.available.truncate(40);
    view.report.unconfirmed.truncate(15);
    view.report.nearly.truncate(10);
    println!("{}", serde_json::to_string(&view).unwrap());
}
