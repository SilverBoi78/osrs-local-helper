// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod state;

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
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::set_player,
            commands::get_player,
            commands::search_items,
            commands::item_price,
            commands::detect_models,
            commands::set_model,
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running OSRS Local Helper");
}
