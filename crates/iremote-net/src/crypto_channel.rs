//! E2E encrypted UDP payload framing (X25519 + HKDF + AES-256-GCM).

use std::net::SocketAddr;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use hkdf::Hkdf;
use rand::rngs::OsRng;
use sha2::Sha256;
use thiserror::Error;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::channel::DataChannel;
use crate::punch::{PunchError, PunchSocket};

/// Bidirectional sealed transport (send + non-blocking recv) for encode loops.
pub trait MediaTransport: DataChannel {
    fn try_recv_frame(&mut self) -> Result<Option<(ChannelType, Vec<u8>)>, String>;
}

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("crypto failed: {0}")]
    Crypto(String),
    #[error("bad frame")]
    BadFrame,
}

pub struct KeyPair {
    secret: StaticSecret,
    pub public: PublicKey,
}

impl KeyPair {
    pub fn generate() -> Self {
        let secret = StaticSecret::random_from_rng(OsRng);
        let public = PublicKey::from(&secret);
        Self { secret, public }
    }

    pub fn public_b64(&self) -> String {
        B64.encode(self.public.as_bytes())
    }

    pub fn parse_public_b64(s: &str) -> Result<PublicKey, CryptoError> {
        let bytes = B64
            .decode(s)
            .map_err(|e| CryptoError::Crypto(e.to_string()))?;
        if bytes.len() != 32 {
            return Err(CryptoError::Crypto("bad public key length".into()));
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&bytes);
        Ok(PublicKey::from(arr))
    }

    pub fn derive_session_key(&self, peer: &PublicKey, session_id: &str) -> [u8; 32] {
        let shared = self.secret.diffie_hellman(peer);
        let hk = Hkdf::<Sha256>::new(Some(session_id.as_bytes()), shared.as_bytes());
        let mut out = [0u8; 32];
        hk.expand(b"iremote-v1-e2e", &mut out).expect("hkdf expand");
        out
    }
}

/// Logical channel id in encrypted frame header.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelType {
    Video = 1,
    Input = 2,
    Control = 3,
}

impl ChannelType {
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Video),
            2 => Some(Self::Input),
            3 => Some(Self::Control),
            _ => None,
        }
    }
}

/// Encrypted session over an abstract datagram sink/source for tests / UDP.
pub struct CryptoSession {
    cipher: Aes256Gcm,
    send_counter: u64,
    session_id: String,
}

impl CryptoSession {
    pub fn new(key: [u8; 32], session_id: impl Into<String>) -> Self {
        Self {
            cipher: Aes256Gcm::new_from_slice(&key).expect("aes key"),
            send_counter: 0,
            session_id: session_id.into(),
        }
    }

    pub fn seal(&mut self, channel: ChannelType, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        self.send_counter += 1;
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes[4..].copy_from_slice(&self.send_counter.to_be_bytes());
        let nonce = Nonce::from_slice(&nonce_bytes);
        let aad = frame_aad(&self.session_id, channel, self.send_counter);
        let mut out = Vec::with_capacity(1 + 8 + plaintext.len() + 16);
        out.push(channel as u8);
        out.extend_from_slice(&self.send_counter.to_be_bytes());
        let ct = self
            .cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext,
                    aad: &aad,
                },
            )
            .map_err(|e| CryptoError::Crypto(e.to_string()))?;
        out.extend_from_slice(&ct);
        Ok(out)
    }

    pub fn open(&self, frame: &[u8]) -> Result<(ChannelType, Vec<u8>), CryptoError> {
        if frame.len() < 1 + 8 + 16 {
            return Err(CryptoError::BadFrame);
        }
        let channel = ChannelType::from_u8(frame[0]).ok_or(CryptoError::BadFrame)?;
        let mut seq_bytes = [0u8; 8];
        seq_bytes.copy_from_slice(&frame[1..9]);
        let seq = u64::from_be_bytes(seq_bytes);
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes[4..].copy_from_slice(&seq_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let aad = frame_aad(&self.session_id, channel, seq);
        let pt = self
            .cipher
            .decrypt(
                nonce,
                Payload {
                    msg: &frame[9..],
                    aad: &aad,
                },
            )
            .map_err(|_| CryptoError::BadFrame)?;
        Ok((channel, pt))
    }
}

fn frame_aad(session_id: &str, channel: ChannelType, seq: u64) -> Vec<u8> {
    let mut aad = Vec::new();
    aad.extend_from_slice(session_id.as_bytes());
    aad.push(channel as u8);
    aad.extend_from_slice(&seq.to_be_bytes());
    aad
}

/// In-memory datagram pipe for loopback tests.
#[derive(Default)]
pub struct MemoryPipe {
    pub inbox: std::sync::Mutex<Vec<Vec<u8>>>,
}

impl MemoryPipe {
    pub fn push(&self, pkt: Vec<u8>) {
        self.inbox.lock().unwrap().push(pkt);
    }

    pub fn pop(&self) -> Option<Vec<u8>> {
        let mut g = self.inbox.lock().unwrap();
        if g.is_empty() {
            None
        } else {
            Some(g.remove(0))
        }
    }
}

pub struct EncryptedPipeChannel {
    session: CryptoSession,
    peer: std::sync::Arc<MemoryPipe>,
}

impl EncryptedPipeChannel {
    pub fn new(session: CryptoSession, peer: std::sync::Arc<MemoryPipe>) -> Self {
        Self { session, peer }
    }

    pub fn recv(&self) -> Result<Option<(ChannelType, Vec<u8>)>, CryptoError> {
        match self.peer.pop() {
            Some(frame) => Ok(Some(self.session.open(&frame)?)),
            None => Ok(None),
        }
    }
}

impl DataChannel for EncryptedPipeChannel {
    fn send_video_packet(&mut self, data: &[u8]) -> Result<(), String> {
        let frame = self
            .session
            .seal(ChannelType::Video, data)
            .map_err(|e| e.to_string())?;
        self.peer.push(frame);
        Ok(())
    }

    fn send_input_packet(&mut self, data: &[u8]) -> Result<(), String> {
        let frame = self
            .session
            .seal(ChannelType::Input, data)
            .map_err(|e| e.to_string())?;
        self.peer.push(frame);
        Ok(())
    }

    fn send_control_packet(&mut self, data: &[u8]) -> Result<(), String> {
        let frame = self
            .session
            .seal(ChannelType::Control, data)
            .map_err(|e| e.to_string())?;
        self.peer.push(frame);
        Ok(())
    }

    fn close(&mut self, _reason: &str) {}
}

impl MediaTransport for EncryptedPipeChannel {
    fn try_recv_frame(&mut self) -> Result<Option<(ChannelType, Vec<u8>)>, String> {
        self.recv().map_err(|e| e.to_string())
    }
}

/// E2E sealed datagrams over the punched UDP socket (production data plane).
pub struct EncryptedUdpChannel<'a> {
    session: CryptoSession,
    punch: &'a PunchSocket,
    peer: SocketAddr,
}

impl<'a> EncryptedUdpChannel<'a> {
    pub fn new(session: CryptoSession, punch: &'a PunchSocket, peer: SocketAddr) -> Self {
        Self {
            session,
            punch,
            peer,
        }
    }

    pub fn peer(&self) -> SocketAddr {
        self.peer
    }

    /// Try to open one inbound sealed frame (non-blocking).
    pub fn try_recv(&mut self) -> Result<Option<(ChannelType, Vec<u8>)>, CryptoError> {
        match self.punch.try_recv_datagram() {
            Ok(Some((_addr, data))) => Ok(Some(self.session.open(&data)?)),
            Ok(None) => Ok(None),
            Err(PunchError::Io(e)) => Err(CryptoError::Crypto(e)),
            Err(PunchError::Timeout) => Ok(None),
        }
    }
}

impl DataChannel for EncryptedUdpChannel<'_> {
    fn send_video_packet(&mut self, data: &[u8]) -> Result<(), String> {
        let frame = self
            .session
            .seal(ChannelType::Video, data)
            .map_err(|e| e.to_string())?;
        self.punch
            .send_datagram(self.peer, &frame)
            .map_err(|e| e.to_string())
    }

    fn send_input_packet(&mut self, data: &[u8]) -> Result<(), String> {
        let frame = self
            .session
            .seal(ChannelType::Input, data)
            .map_err(|e| e.to_string())?;
        self.punch
            .send_datagram(self.peer, &frame)
            .map_err(|e| e.to_string())
    }

    fn send_control_packet(&mut self, data: &[u8]) -> Result<(), String> {
        let frame = self
            .session
            .seal(ChannelType::Control, data)
            .map_err(|e| e.to_string())?;
        self.punch
            .send_datagram(self.peer, &frame)
            .map_err(|e| e.to_string())
    }

    fn close(&mut self, _reason: &str) {}
}

impl MediaTransport for EncryptedUdpChannel<'_> {
    fn try_recv_frame(&mut self) -> Result<Option<(ChannelType, Vec<u8>)>, String> {
        self.try_recv().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::DataChannel;
    use std::sync::Arc;

    #[test]
    fn e2e_loopback_video_and_input() {
        let a = KeyPair::generate();
        let b = KeyPair::generate();
        let session_id = "sess_loop";
        let key_a = a.derive_session_key(&b.public, session_id);
        let key_b = b.derive_session_key(&a.public, session_id);
        assert_eq!(key_a, key_b);

        let pipe = Arc::new(MemoryPipe::default());
        let mut tx = EncryptedPipeChannel::new(CryptoSession::new(key_a, session_id), pipe.clone());
        let rx = EncryptedPipeChannel::new(CryptoSession::new(key_b, session_id), pipe);

        tx.send_video_packet(b"frame-1").unwrap();
        let (ct, payload) = rx.recv().unwrap().unwrap();
        assert_eq!(ct, ChannelType::Video);
        assert_eq!(payload, b"frame-1");

        tx.send_input_packet(b"click").unwrap();
        let (ct, payload) = rx.recv().unwrap().unwrap();
        assert_eq!(ct, ChannelType::Input);
        assert_eq!(payload, b"click");
    }
}
