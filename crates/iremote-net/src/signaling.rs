//! Signaling message types (JSON over WebSocket).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalMessage {
    /// Message kind: conn_offer | conn_answer | candidate | conn_state | conn_cancel | ping | pong
    #[serde(rename = "type")]
    pub kind: String,
    pub session_id: String,
    pub seq: u64,
    pub timestamp_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_ticket: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub e2e_pub: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// host | srflx — named candidate_type to avoid clashing with message `type`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
}

impl SignalMessage {
    pub fn now_ms() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    pub fn conn_offer(
        session_id: &str,
        seq: u64,
        ticket: &str,
        from: &str,
        to: &str,
        e2e_pub_b64: &str,
    ) -> Self {
        Self {
            kind: "conn_offer".into(),
            session_id: session_id.into(),
            seq,
            timestamp_ms: Self::now_ms(),
            session_ticket: Some(ticket.into()),
            from_device_id: Some(from.into()),
            to_device_id: Some(to.into()),
            e2e_pub: Some(e2e_pub_b64.into()),
            candidate_id: None,
            protocol: None,
            ip: None,
            port: None,
            candidate_type: None,
            priority: None,
            state: None,
            error_code: None,
            reason: None,
            nonce: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offer_roundtrip() {
        let m = SignalMessage::conn_offer("s1", 1, "t", "a", "b", "pub");
        let raw = serde_json::to_string(&m).unwrap();
        let back: SignalMessage = serde_json::from_str(&raw).unwrap();
        assert_eq!(back.kind, "conn_offer");
        assert_eq!(back.to_device_id.as_deref(), Some("b"));
    }
}
