//! Shared helpers for desktop clients.

use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use egui::{Context, FontData, FontDefinitions, FontFamily};
use iremote_core::ClientRole;
use iremote_net::ApiClient;
use serde::{Deserialize, Serialize};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    pub server_url: String,
    pub device_id: String,
    pub username: String,
    #[serde(default)]
    pub refresh_token: String,
}

fn project_dirs(role: ClientRole) -> ProjectDirs {
    let quals = match role {
        ClientRole::Controller => "controller",
        ClientRole::Agent => "agent",
    };
    ProjectDirs::from("com", "starleapstudio", &format!("IRemote-{quals}")).expect("project dirs")
}

pub fn config_path(role: ClientRole) -> PathBuf {
    project_dirs(role).config_dir().join("config.json")
}

/// Persistent debug logs for real-device troubleshooting (daily rolling files).
pub fn log_dir(role: ClientRole) -> PathBuf {
    project_dirs(role).data_local_dir().join("logs")
}

/// Keep the returned guard alive for the process lifetime (flushes background writer).
pub struct LogGuard {
    _guard: WorkerGuard,
    pub log_dir: PathBuf,
}

/// Init stderr + on-disk logging. Level via `IREMOTE_LOG` or `RUST_LOG` (default `info`).
pub fn init_logging(role: ClientRole) -> LogGuard {
    let dir = log_dir(role);
    let _ = fs::create_dir_all(&dir);
    let prefix = match role {
        ClientRole::Controller => "iremote-controller",
        ClientRole::Agent => "iremote-agent",
    };
    let file_appender = tracing_appender::rolling::daily(&dir, prefix);
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let filter = EnvFilter::try_from_env("IREMOTE_LOG")
        .or_else(|_| EnvFilter::try_from_default_env())
        .unwrap_or_else(|_| EnvFilter::new("info"));

    let file_layer = fmt::layer()
        .with_ansi(false)
        .with_target(true)
        .with_writer(non_blocking);
    let stderr_layer = fmt::layer().with_target(true).with_writer(std::io::stderr);

    // Ignore double-init in tests / hot reload.
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stderr_layer)
        .try_init();

    tracing::info!(
        role = role.as_label(),
        log_dir = %dir.display(),
        "logging initialized (set IREMOTE_LOG=debug for more detail)"
    );

    LogGuard {
        _guard: guard,
        log_dir: dir,
    }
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

/// Install a system CJK font as egui fallback so Simplified Chinese UI glyphs render.
///
/// egui's bundled fonts cover Latin only; without a CJK face, Han characters show as □.
/// Window titles use the OS font and are unaffected — only in-app egui text needs this.
pub fn install_cjk_fonts(ctx: &Context) {
    let Some((bytes, index, key)) = load_cjk_font_bytes() else {
        eprintln!("iremote: no system CJK font found; Chinese UI may render as boxes");
        return;
    };

    let mut fonts = FontDefinitions::default();
    let mut data = FontData::from_owned(bytes);
    data.index = index;
    fonts.font_data.insert(key.clone(), data);

    // Append as fallback so Latin still prefers egui defaults.
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .push(key.clone());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push(key);

    ctx.set_fonts(fonts);
}

fn load_cjk_font_bytes() -> Option<(Vec<u8>, u32, String)> {
    for &(path, index, key) in cjk_font_candidates() {
        if !Path::new(path).is_file() {
            continue;
        }
        match fs::read(path) {
            Ok(bytes) => return Some((bytes, index, key.to_owned())),
            Err(err) => {
                eprintln!("iremote: failed to read CJK font {path}: {err}");
            }
        }
    }
    None
}

/// `(path, TTC/TTF face index, egui font key)` preferred first.
fn cjk_font_candidates() -> &'static [(&'static str, u32, &'static str)] {
    #[cfg(target_os = "macos")]
    {
        &[
            // PingFang SC Regular (Simplified Chinese) inside PingFang.ttc
            (
                "/System/Library/Fonts/PingFang.ttc",
                2,
                "iremote_cjk_pingfang_sc",
            ),
            (
                "/System/Library/Fonts/Hiragino Sans GB.ttc",
                0,
                "iremote_cjk_hiragino_gb",
            ),
            (
                "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
                0,
                "iremote_cjk_arial_unicode",
            ),
            (
                "/Library/Fonts/Arial Unicode.ttf",
                0,
                "iremote_cjk_arial_unicode",
            ),
        ]
    }
    #[cfg(target_os = "windows")]
    {
        &[
            // Microsoft YaHei — common Simplified Chinese UI face
            (r"C:\Windows\Fonts\msyh.ttc", 0, "iremote_cjk_yahei"),
            (r"C:\Windows\Fonts\msyh.ttf", 0, "iremote_cjk_yahei"),
            (r"C:\Windows\Fonts\simhei.ttf", 0, "iremote_cjk_simhei"),
            (r"C:\Windows\Fonts\simsun.ttc", 0, "iremote_cjk_simsun"),
        ]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        &[
            (
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                0,
                "iremote_cjk_noto",
            ),
            (
                "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
                0,
                "iremote_cjk_noto",
            ),
            (
                "/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf",
                0,
                "iremote_cjk_noto_sc",
            ),
        ]
    }
}
