//! Connection state machine.

use iremote_core::ConnState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionMachine {
    state: ConnState,
    pub session_id: Option<String>,
    pub last_error: Option<String>,
    seen_seqs: std::collections::BTreeSet<u64>,
}

impl Default for SessionMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionMachine {
    pub fn new() -> Self {
        Self {
            state: ConnState::Idle,
            session_id: None,
            last_error: None,
            seen_seqs: std::collections::BTreeSet::new(),
        }
    }

    pub fn state(&self) -> ConnState {
        self.state
    }

    pub fn begin_auth(&mut self) -> Result<(), String> {
        self.transition(ConnState::Authenticating)
    }

    pub fn begin_signaling(&mut self, session_id: String) -> Result<(), String> {
        self.session_id = Some(session_id);
        self.transition(ConnState::Signaling)
    }

    pub fn begin_punching(&mut self) -> Result<(), String> {
        self.transition(ConnState::Punching)
    }

    pub fn mark_connected(&mut self) -> Result<(), String> {
        self.transition(ConnState::Connected)
    }

    pub fn fail(&mut self, code: impl Into<String>) {
        self.last_error = Some(code.into());
        self.state = ConnState::Failed;
    }

    pub fn disconnect(&mut self) {
        self.state = ConnState::Disconnected;
        self.session_id = None;
        self.seen_seqs.clear();
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Returns false if duplicate seq should be ignored.
    pub fn accept_seq(&mut self, seq: u64) -> bool {
        if !self.seen_seqs.insert(seq) {
            return false;
        }
        // keep set bounded
        if self.seen_seqs.len() > 2048 {
            if let Some(&first) = self.seen_seqs.iter().next() {
                self.seen_seqs.remove(&first);
            }
        }
        true
    }

    fn transition(&mut self, next: ConnState) -> Result<(), String> {
        let ok = matches!(
            (self.state, next),
            (ConnState::Idle, ConnState::Authenticating)
                | (ConnState::Authenticating, ConnState::Signaling)
                | (ConnState::Signaling, ConnState::Punching)
                | (ConnState::Punching, ConnState::Connected)
                | (ConnState::Idle, ConnState::Signaling) // allow skip auth when already logged in
                | (ConnState::Signaling, ConnState::Connected) // loopback shortcut
        );
        if !ok {
            return Err(format!("invalid transition {:?} -> {:?}", self.state, next));
        }
        self.state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path() {
        let mut m = SessionMachine::new();
        m.begin_auth().unwrap();
        m.begin_signaling("s".into()).unwrap();
        m.begin_punching().unwrap();
        m.mark_connected().unwrap();
        assert_eq!(m.state(), ConnState::Connected);
    }

    #[test]
    fn duplicate_seq_dropped() {
        let mut m = SessionMachine::new();
        assert!(m.accept_seq(1));
        assert!(!m.accept_seq(1));
    }

    #[test]
    fn fail_sets_error() {
        let mut m = SessionMachine::new();
        m.fail("punch_timeout");
        assert_eq!(m.state(), ConnState::Failed);
        assert_eq!(m.last_error.as_deref(), Some("punch_timeout"));
        m.reset();
        assert_eq!(m.state(), ConnState::Idle);
    }
}
