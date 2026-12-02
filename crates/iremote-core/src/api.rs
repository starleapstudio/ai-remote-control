//! Control-plane API DTOs shared by clients.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenPair {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApiErrorBody {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub trace_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeviceSummary {
    pub device_id: String,
    #[serde(default)]
    pub hostname: String,
    pub client_type: String,
    pub status: String,
    pub last_seen_at: String,
    #[serde(default)]
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeviceListResponse {
    pub devices: Vec<DeviceSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PresenceResponse {
    pub device_id: String,
    pub status: String,
    pub last_seen_at: String,
    #[serde(default)]
    pub session_ticket: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub ticket_ttl_sec: Option<i64>,
    #[serde(default)]
    pub hostname: Option<String>,
    #[serde(default)]
    pub client_type: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Candidate {
    pub protocol: String,
    pub ip: String,
    pub port: u16,
    #[serde(rename = "type")]
    pub candidate_type: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientRole {
    /// 控制端 — v0.1 runs on macOS.
    Controller,
    /// 被控端 — v0.1 runs on Windows.
    Agent,
}

impl ClientRole {
    pub fn as_label(self) -> &'static str {
        match self {
            Self::Controller => "控制端",
            Self::Agent => "被控端",
        }
    }

    pub fn client_type(self) -> &'static str {
        match self {
            Self::Controller => "macos",
            Self::Agent => "windows",
        }
    }
}
