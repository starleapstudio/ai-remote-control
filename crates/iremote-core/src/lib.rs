//! Shared protocol primitives for IRemote.

mod api;
mod assembler;
mod control;
mod video;

pub use api::*;
pub use assembler::{AssemblerPush, FragmentAssembler};
pub use control::{ControlCodecError, ControlMessage, CONTROL_MSG_REQUEST_KEYFRAME};
pub use video::{
    fragment_access_unit, reassemble_frame, VideoCodecError, VideoFragment, MAX_VIDEO_FRAG_PAYLOAD,
    MAX_VIDEO_FRAG_PLAINTEXT, VIDEO_FRAG_HEADER_LEN, VIDEO_FRAG_VERSION,
};

use serde::Deserialize;

/// Stable error codes mirrored from `contracts/errors/error-codes.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    Ok,
    InvalidRequest,
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict,
    TicketInvalid,
    DeviceOffline,
    PeerOffline,
    SignalTimeout,
    StunFailed,
    PunchTimeout,
    SymmetricOrCgnatSuspected,
    UdpBlocked,
    CryptoOrTicket,
    NoHwEncoder,
    InternalError,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::InvalidRequest => "invalid_request",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::Conflict => "conflict",
            Self::TicketInvalid => "ticket_invalid",
            Self::DeviceOffline => "device_offline",
            Self::PeerOffline => "peer_offline",
            Self::SignalTimeout => "signal_timeout",
            Self::StunFailed => "stun_failed",
            Self::PunchTimeout => "punch_timeout",
            Self::SymmetricOrCgnatSuspected => "symmetric_or_cgnat_suspected",
            Self::UdpBlocked => "udp_blocked",
            Self::CryptoOrTicket => "crypto_or_ticket",
            Self::NoHwEncoder => "no_hw_encoder",
            Self::InternalError => "internal_error",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        Some(match code {
            "ok" => Self::Ok,
            "invalid_request" => Self::InvalidRequest,
            "unauthorized" => Self::Unauthorized,
            "forbidden" => Self::Forbidden,
            "not_found" => Self::NotFound,
            "conflict" => Self::Conflict,
            "ticket_invalid" => Self::TicketInvalid,
            "device_offline" => Self::DeviceOffline,
            "peer_offline" => Self::PeerOffline,
            "signal_timeout" => Self::SignalTimeout,
            "stun_failed" => Self::StunFailed,
            "punch_timeout" => Self::PunchTimeout,
            "symmetric_or_cgnat_suspected" => Self::SymmetricOrCgnatSuspected,
            "udp_blocked" => Self::UdpBlocked,
            "crypto_or_ticket" => Self::CryptoOrTicket,
            "no_hw_encoder" => Self::NoHwEncoder,
            "internal_error" => Self::InternalError,
            _ => return None,
        })
    }
}

/// High-level connection state machine states (Issue #2 will flesh out transitions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnState {
    Idle,
    Authenticating,
    Signaling,
    Punching,
    Connected,
    Failed,
    Disconnected,
}

#[derive(Debug, Deserialize)]
struct ErrorCodesFile {
    version: u32,
    codes: Vec<String>,
}

/// Load and validate `contracts/test-vectors/error-codes.json` relative to the repo root.
pub fn load_error_codes_vector(repo_root: &std::path::Path) -> Result<Vec<String>, String> {
    let path = repo_root.join("contracts/test-vectors/error-codes.json");
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("{path:?}: {e}"))?;
    let parsed: ErrorCodesFile =
        serde_json::from_str(&raw).map_err(|e| format!("parse error-codes.json: {e}"))?;
    if parsed.version != 1 {
        return Err(format!("unexpected version {}", parsed.version));
    }
    if parsed.codes.is_empty() {
        return Err("error codes empty".into());
    }
    for code in &parsed.codes {
        if ErrorCode::parse(code).is_none() {
            return Err(format!("unknown code in vector: {code}"));
        }
    }
    Ok(parsed.codes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root_from_crate() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("repo root")
    }

    #[test]
    fn error_code_roundtrip() {
        assert_eq!(
            ErrorCode::parse("punch_timeout"),
            Some(ErrorCode::PunchTimeout)
        );
        assert_eq!(ErrorCode::PunchTimeout.as_str(), "punch_timeout");
    }

    #[test]
    fn contract_error_codes_vector_matches_enum() {
        let codes = load_error_codes_vector(&repo_root_from_crate()).expect("load vector");
        assert!(codes.contains(&"unauthorized".to_string()));
        assert!(codes.contains(&"no_hw_encoder".to_string()));
    }

    #[test]
    fn other_vectors_parse() {
        let root = repo_root_from_crate();
        for name in [
            "signaling-conn-offer.json",
            "video-fragment-logical.json",
            "input-mouse-move.json",
        ] {
            let path = root.join("contracts/test-vectors").join(name);
            let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            let _: serde_json::Value =
                serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
