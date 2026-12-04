use iremote_core::ConnState;

/// Data-plane channel API consumed by media/input modules.
pub trait DataChannel {
    fn send_video_packet(&mut self, data: &[u8]) -> Result<(), String>;
    fn send_input_packet(&mut self, data: &[u8]) -> Result<(), String>;
    fn send_control_packet(&mut self, data: &[u8]) -> Result<(), String>;
    fn close(&mut self, reason: &str);
}

/// Phase 0 null channel — always errors on send.
#[derive(Debug)]
pub struct NullChannel {
    pub state: ConnState,
}

impl NullChannel {
    pub fn new() -> Self {
        Self {
            state: ConnState::Idle,
        }
    }
}

impl Default for NullChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl DataChannel for NullChannel {
    fn send_video_packet(&mut self, _data: &[u8]) -> Result<(), String> {
        Err("channel not connected".into())
    }

    fn send_input_packet(&mut self, _data: &[u8]) -> Result<(), String> {
        Err("channel not connected".into())
    }

    fn send_control_packet(&mut self, _data: &[u8]) -> Result<(), String> {
        Err("channel not connected".into())
    }

    fn close(&mut self, _reason: &str) {
        self.state = ConnState::Disconnected;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_channel_starts_idle() {
        let mut ch = NullChannel::new();
        assert_eq!(ch.state, ConnState::Idle);
        assert!(ch.send_video_packet(b"x").is_err());
        ch.close("test");
        assert_eq!(ch.state, ConnState::Disconnected);
    }
}
