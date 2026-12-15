use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use osrs_store::{Config, Hub, paths};

pub struct AppState {
    pub config_path: PathBuf,
    config: Mutex<Config>,
    pub hub: Hub,
    pub http: osrs_data::reqwest::Client,
    /// The chat so far (questions and final answers only, to keep the
    /// context small for local models).
    pub chat: Mutex<osrs_llm::Conversation>,
    /// Model runners this app started, to stop on exit. Async so two
    /// start requests at once don't start one twice.
    pub runners: tokio::sync::Mutex<Vec<osrs_llm::runner::Started>>,
    /// The player's Sign in with ChatGPT session, if any.
    pub chatgpt: std::sync::Arc<osrs_llm::chatgpt::ChatGpt>,
}

impl AppState {
    pub fn load() -> Result<Self, Box<dyn std::error::Error>> {
        let config_path = paths::config_file()?;
        let config = Config::load(&config_path)?;
        let http = osrs_data::client()?;
        let hub = Hub::from_config(&config, http.clone())?;
        let chatgpt = std::sync::Arc::new(osrs_llm::chatgpt::ChatGpt::load(
            http.clone(),
            paths::chatgpt_file()?,
        ));
        Ok(Self {
            config_path,
            config: Mutex::new(config),
            hub,
            http,
            chat: Mutex::default(),
            runners: tokio::sync::Mutex::default(),
            chatgpt,
        })
    }

    pub fn config(&self) -> MutexGuard<'_, Config> {
        self.config.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn chat_history(&self) -> MutexGuard<'_, osrs_llm::Conversation> {
        self.chat.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Change the config and write it to disk.
    pub fn update_config(&self, f: impl FnOnce(&mut Config)) -> Result<(), String> {
        let mut config = self.config();
        f(&mut config);
        config.save(&self.config_path).map_err(|e| e.to_string())
    }
}
