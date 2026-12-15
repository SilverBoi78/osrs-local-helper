// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod state;

use std::time::Duration;

use tauri::{Emitter, Manager};

/// How often prices refresh while the app is open. The prices API publishes
/// a new 5-minute block every 5 minutes; one bulk request each time.
const PRICE_REFRESH: Duration = Duration::from_secs(5 * 60);

/// Keep prices fresh in the background and tell the open screen, so lists
/// re-rank themselves and the chat always answers with current numbers.
async fn refresh_prices(app: tauri::AppHandle) {
    let mut tick: u32 = 0;
    loop {
        let state = app.state::<state::AppState>();
        let latest = state.hub.latest(osrs_store::Refresh::Force).await;
        let hour = state.hub.recent_hour(osrs_store::Refresh::Force).await;
        match (latest, hour) {
            (Ok(latest), Ok(_)) => {
                let _ = app.emit("prices-updated", latest.fetched_at);
            }
            (Err(err), _) | (_, Err(err)) => {
                tracing::warn!(error = %err, "background price refresh failed; will retry");
            }
        }
        // Stats every half hour too, so progress history builds up while
        // the app is open (each fresh fetch saves a snapshot).
        tick += 1;
        if tick.is_multiple_of(6) {
            let name = state.config().player.name.clone();
            if let Some(name) = name {
                let _ = state.hub.player(&name, osrs_store::Refresh::Force).await;
            }
        }
        tokio::time::sleep(PRICE_REFRESH).await;
    }
}

/// Stop any model runner the app started. One still starting is left be.
fn stop_runners(app: &tauri::AppHandle) {
    let state = app.state::<state::AppState>();
    if let Ok(mut started) = state.runners.try_lock() {
        for runner in started.drain(..) {
            osrs_llm::runner::stop(runner);
        }
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .init();

    let state = match state::AppState::load() {
        Ok(state) => state,
        Err(err) => {
            eprintln!("OSRS Local Helper could not start: {err:#}");
            std::process::exit(1);
        }
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .setup(|app| {
            tauri::async_runtime::spawn(refresh_prices(app.handle().clone()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::set_player,
            commands::get_player,
            commands::search_items,
            commands::item_price,
            commands::detect_models,
            commands::set_model,
            commands::find_runners,
            commands::start_runner,
            commands::set_start_runner,
            commands::chatgpt_status,
            commands::chatgpt_sign_in,
            commands::chatgpt_models,
            commands::chatgpt_sign_out,
            commands::set_chat_provider,
            commands::clear_cache,
            commands::ai_recommendation,
            commands::download_model,
            commands::money_report,
            commands::wiki_guides_info,
            commands::update_wiki_guides,
            commands::set_members,
            commands::chat_status,
            commands::chat_send,
            commands::chat_reset,
            commands::training_report,
            commands::account_check,
            commands::training_plan,
            commands::gear_get,
            commands::gear_search,
            commands::gear_set,
            commands::combat_settings,
            commands::monster_search,
            commands::gear_dps,
            commands::gear_upgrades,
            commands::gear_best_setup,
            commands::set_level,
            commands::goals_list,
            commands::goal_add,
            commands::goal_set_done,
            commands::goal_remove,
            commands::progress,
            commands::notes_list,
            commands::note_add,
            commands::note_approve,
            commands::note_remove,
            commands::bosses_readiness,
        ])
        .build(tauri::generate_context!())
        .expect("error while building OSRS Local Helper")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                stop_runners(app);
            }
        });
}
