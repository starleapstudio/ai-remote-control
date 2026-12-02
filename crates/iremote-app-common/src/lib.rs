//! Shared helpers for desktop clients.

use std::fs;
use std::path::PathBuf;

use directories::ProjectDirs;
use iremote_core::ClientRole;
use iremote_net::ApiClient;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    pub server_url: String,
    pub device_id: String,
    pub username: String,
    #[serde(default)]
    pub refresh_token: String,
}

pub fn config_path(role: ClientRole) -> PathBuf {
    let quals = match role {
        ClientRole::Controller => "controller",
        ClientRole::Agent => "agent",
    };
    let dirs = ProjectDirs::from("com", "starleapstudio", &format!("IRemote-{quals}"))
        .expect("project dirs");
    dirs.config_dir().join("config.json")
}

pub fn load_config(role: ClientRole) -> AppConfig {
    let path = config_path(role);
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
            if cfg.device_id.is_empty() {
                cfg.device_id = Uuid::new_v4().to_string();
            }
            return cfg;
        }
    }
    AppConfig {
        server_url: "http://127.0.0.1:8080".into(),
        device_id: Uuid::new_v4().to_string(),
        username: String::new(),
        refresh_token: String::new(),
    }
}

pub fn save_config(role: ClientRole, cfg: &AppConfig) -> std::io::Result<()> {
    let path = config_path(role);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(cfg).unwrap())
}

pub fn hostname() -> String {
    hostname::get()
        .ok()
        .and_then(|h| h.into_string().ok())
        .unwrap_or_else(|| "unknown-host".into())
}

pub fn client_from_config(cfg: &AppConfig) -> ApiClient {
    let mut client = ApiClient::new(&cfg.server_url);
    if !cfg.refresh_token.is_empty() {
        // Access will be refreshed on demand; stash refresh for ApiClient.
        client.set_tokens(&iremote_core::TokenPair {
            access_token: String::new(),
            refresh_token: cfg.refresh_token.clone(),
            expires_in: 0,
        });
    }
    client
}
