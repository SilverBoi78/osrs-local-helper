//! Live check of the WikiSync client: `cargo run -p osrs-data --example wikisync_probe -- <name>`.
#[tokio::main]
async fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "Zezima".into());
    let client = osrs_data::WikiSyncClient::new(osrs_data::client().unwrap());
    match client.lookup(&name).await {
        Ok(Some(d)) => println!(
            "ok: {} quests, {} diary regions, synced {}",
            d.quests.len(),
            d.diaries.len(),
            d.synced_at
        ),
        Ok(None) => println!("not synced"),
        Err(e) => {
            let mut err: &dyn std::error::Error = &e;
            println!("error: {err}");
            while let Some(s) = err.source() {
                println!("  caused by: {s}");
                err = s;
            }
        }
    }
}
