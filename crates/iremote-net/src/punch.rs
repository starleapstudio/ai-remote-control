//! UDP host-candidate collection and hole punching.

use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use thiserror::Error;

const MAGIC_PUNCH: &[u8] = b"IRP1PUNCH";
const MAGIC_PONG: &[u8] = b"IRP1PONG!";

#[derive(Debug, Clone)]
pub struct HostCandidate {
    pub id: String,
    pub ip: String,
    pub port: u16,
    pub priority: u32,
}

#[derive(Debug, Error)]
pub enum PunchError {
    #[error("udp: {0}")]
    Io(String),
    #[error("punch_timeout")]
    Timeout,
}

pub struct PunchSocket {
    sock: UdpSocket,
    pub local_port: u16,
}

impl PunchSocket {
    pub fn bind_ephemeral() -> Result<Self, PunchError> {
        let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| PunchError::Io(e.to_string()))?;
        sock.set_nonblocking(true)
            .map_err(|e| PunchError::Io(e.to_string()))?;
        let port = sock
            .local_addr()
            .map_err(|e| PunchError::Io(e.to_string()))?
            .port();
        Ok(Self {
            sock,
            local_port: port,
        })
    }

    pub fn host_candidates(&self) -> Vec<HostCandidate> {
        let mut out = Vec::new();
        let port = self.local_port;
        for (i, ip) in discover_local_ips().into_iter().enumerate() {
            out.push(HostCandidate {
                id: format!("host-{i}"),
                ip,
                port,
                priority: 1000 - i as u32,
            });
        }
        if out.is_empty() {
            out.push(HostCandidate {
                id: "host-loopback".into(),
                ip: "127.0.0.1".into(),
                port,
                priority: 1,
            });
        }
        out
    }

    pub fn send_punch(&self, peer: SocketAddr, session_id: &str) -> Result<(), PunchError> {
        let mut buf = MAGIC_PUNCH.to_vec();
        buf.extend_from_slice(session_id.as_bytes());
        self.sock
            .send_to(&buf, peer)
            .map_err(|e| PunchError::Io(e.to_string()))?;
        Ok(())
    }

    pub fn send_pong(&self, peer: SocketAddr, session_id: &str) -> Result<(), PunchError> {
        let mut buf = MAGIC_PONG.to_vec();
        buf.extend_from_slice(session_id.as_bytes());
        self.sock
            .send_to(&buf, peer)
            .map_err(|e| PunchError::Io(e.to_string()))?;
        Ok(())
    }

    /// Poll one datagram. Returns peer addr if punch/pong matched session.
    pub fn poll(&self, session_id: &str) -> Result<Option<SocketAddr>, PunchError> {
        let mut buf = [0u8; 2048];
        match self.sock.recv_from(&mut buf) {
            Ok((n, addr)) => {
                let data = &buf[..n];
                if data.starts_with(MAGIC_PUNCH) {
                    let sid = &data[MAGIC_PUNCH.len()..];
                    if sid == session_id.as_bytes() {
                        let _ = self.send_pong(addr, session_id);
                        return Ok(Some(addr));
                    }
                }
                if data.starts_with(MAGIC_PONG) {
                    let sid = &data[MAGIC_PONG.len()..];
                    if sid == session_id.as_bytes() {
                        return Ok(Some(addr));
                    }
                }
                Ok(None)
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(PunchError::Io(e.to_string())),
        }
    }

    pub fn sock(&self) -> &UdpSocket {
        &self.sock
    }

    /// Send an opaque datagram (E2E media / control frames) to `peer`.
    pub fn send_datagram(&self, peer: SocketAddr, data: &[u8]) -> Result<(), PunchError> {
        self.sock
            .send_to(data, peer)
            .map_err(|e| PunchError::Io(e.to_string()))?;
        Ok(())
    }

    /// Non-blocking receive of one datagram. Skips punch/pong keepalives (returns `Ok(None)`).
    pub fn try_recv_datagram(&self) -> Result<Option<(SocketAddr, Vec<u8>)>, PunchError> {
        let mut buf = [0u8; 2048];
        match self.sock.recv_from(&mut buf) {
            Ok((n, addr)) => {
                let data = &buf[..n];
                if data.starts_with(MAGIC_PUNCH) || data.starts_with(MAGIC_PONG) {
                    // Keep NAT mapping warm; ignore as media.
                    return Ok(None);
                }
                Ok(Some((addr, data.to_vec())))
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(PunchError::Io(e.to_string())),
        }
    }

    /// Punch until timeout; returns first confirmed peer address.
    pub fn punch_until(
        &self,
        session_id: &str,
        peers: &[SocketAddr],
        timeout: Duration,
    ) -> Result<SocketAddr, PunchError> {
        let start = Instant::now();
        let mut last_send = Instant::now() - Duration::from_secs(1);
        while start.elapsed() < timeout {
            if last_send.elapsed() >= Duration::from_millis(200) {
                for p in peers {
                    let _ = self.send_punch(*p, session_id);
                }
                last_send = Instant::now();
            }
            if let Some(addr) = self.poll(session_id)? {
                return Ok(addr);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(PunchError::Timeout)
    }
}

fn discover_local_ips() -> Vec<String> {
    let mut ips = Vec::new();
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(SocketAddr::V4(a)) = sock.local_addr() {
                ips.push(a.ip().to_string());
            }
        }
    }
    ips.push("127.0.0.1".into());
    ips.sort();
    ips.dedup();
    ips
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn localhost_punch() {
        let a = PunchSocket::bind_ephemeral().unwrap();
        let b = PunchSocket::bind_ephemeral().unwrap();
        let session = "sess_punch_test";
        let addr_b: SocketAddr = format!("127.0.0.1:{}", b.local_port).parse().unwrap();
        let addr_a: SocketAddr = format!("127.0.0.1:{}", a.local_port).parse().unwrap();

        let t = thread::spawn(move || b.punch_until(session, &[addr_a], Duration::from_secs(3)));
        let got = a
            .punch_until(session, &[addr_b], Duration::from_secs(3))
            .expect("a punch");
        assert_eq!(got.port(), addr_b.port());
        t.join().unwrap().expect("b punch");
    }

    #[test]
    fn punch_timeout_error_code() {
        let a = PunchSocket::bind_ephemeral().unwrap();
        // Unreachable peer — expect punch_timeout.
        let peer: SocketAddr = "127.0.0.1:1".parse().unwrap();
        let err = a
            .punch_until("sess_timeout", &[peer], Duration::from_millis(250))
            .unwrap_err();
        assert!(matches!(err, PunchError::Timeout));
        assert_eq!(err.to_string(), "punch_timeout");
    }
}
