//! Sync WebSocket signaling client.

use std::net::TcpStream;
use std::time::Duration;

use thiserror::Error;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{connect, Message, WebSocket};
use url::Url;

use crate::signaling::SignalMessage;

#[derive(Debug, Error)]
pub enum WsError {
    #[error("ws: {0}")]
    Proto(String),
    #[error("decode: {0}")]
    Decode(String),
}

pub struct SignalingSocket {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
}

impl SignalingSocket {
    pub fn connect(http_base: &str, access_token: &str, device_id: &str) -> Result<Self, WsError> {
        let ws_base = http_to_ws(http_base);
        let mut url = Url::parse(&format!("{ws_base}/api/v1/signaling"))
            .map_err(|e| WsError::Proto(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("access_token", access_token)
            .append_pair("device_id", device_id);
        let (mut socket, _) = connect(url.as_str()).map_err(|e| WsError::Proto(e.to_string()))?;
        if let MaybeTlsStream::Plain(stream) = socket.get_mut() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        }
        Ok(Self { socket })
    }

    pub fn send(&mut self, msg: &SignalMessage) -> Result<(), WsError> {
        let raw = serde_json::to_string(msg).map_err(|e| WsError::Decode(e.to_string()))?;
        self.socket
            .send(Message::Text(raw))
            .map_err(|e| WsError::Proto(e.to_string()))
    }

    /// Non-blocking-ish read: returns None on timeout / WouldBlock.
    pub fn try_recv(&mut self) -> Result<Option<SignalMessage>, WsError> {
        match self.socket.read() {
            Ok(Message::Text(text)) => {
                let msg =
                    serde_json::from_str(&text).map_err(|e| WsError::Decode(e.to_string()))?;
                Ok(Some(msg))
            }
            Ok(Message::Ping(p)) => {
                let _ = self.socket.send(Message::Pong(p));
                Ok(None)
            }
            Ok(Message::Close(_)) => Err(WsError::Proto("closed".into())),
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                Ok(None)
            }
            Err(e) => Err(WsError::Proto(e.to_string())),
        }
    }

    pub fn close(&mut self) {
        let _ = self.socket.close(None);
    }
}

fn http_to_ws(base: &str) -> String {
    let b = base.trim_end_matches('/');
    if let Some(rest) = b.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = b.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if b.starts_with("ws://") || b.starts_with("wss://") {
        b.to_string()
    } else {
        format!("ws://{b}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_to_ws_conversion() {
        assert_eq!(http_to_ws("http://127.0.0.1:8080"), "ws://127.0.0.1:8080");
        assert_eq!(http_to_ws("https://example.com/"), "wss://example.com");
    }
}
