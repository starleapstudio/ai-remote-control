//! Minimal STUN Binding client (RFC 5389) for srflx discovery.
//!
//! Uses the same UDP socket that will later punch, so the NAT mapping matches.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use rand::RngCore;
use thiserror::Error;

const MAGIC_COOKIE: u32 = 0x2112_A442;
const BINDING_REQUEST: u16 = 0x0001;
const BINDING_SUCCESS: u16 = 0x0101;
const ATTR_MAPPED_ADDRESS: u16 = 0x0001;
const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum StunError {
    #[error("stun_io: {0}")]
    Io(String),
    #[error("stun_timeout")]
    Timeout,
    #[error("stun_bad_response: {0}")]
    BadResponse(String),
}

/// Default public STUN servers (UDP). Override with `IREMOTE_STUN_SERVERS`
/// (comma-separated `host:port`).
pub fn configured_stun_servers() -> Vec<String> {
    if let Ok(raw) = std::env::var("IREMOTE_STUN_SERVERS") {
        let list: Vec<String> = raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !list.is_empty() {
            return list;
        }
    }
    vec![
        "stun.l.google.com:19302".into(),
        "stun1.l.google.com:19302".into(),
        "stun.cloudflare.com:3478".into(),
    ]
}

/// Query STUN Binding on `sock`; returns the reflected (srflx) address.
pub fn query_srflx(
    sock: &UdpSocket,
    server: &str,
    timeout: Duration,
) -> Result<SocketAddr, StunError> {
    let server_addr: SocketAddr = resolve_stun_server(server)?;
    let mut txn = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut txn);

    let mut req = Vec::with_capacity(20);
    req.extend_from_slice(&BINDING_REQUEST.to_be_bytes());
    req.extend_from_slice(&0u16.to_be_bytes()); // length
    req.extend_from_slice(&MAGIC_COOKIE.to_be_bytes());
    req.extend_from_slice(&txn);

    sock.send_to(&req, server_addr)
        .map_err(|e| StunError::Io(e.to_string()))?;

    // PunchSocket keeps the UDP socket non-blocking; flip for the short STUN wait.
    sock.set_nonblocking(false)
        .map_err(|e| StunError::Io(e.to_string()))?;
    let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));

    let start = Instant::now();
    let mut buf = [0u8; 512];
    let result = loop {
        if start.elapsed() >= timeout {
            break Err(StunError::Timeout);
        }
        match sock.recv_from(&mut buf) {
            Ok((n, from)) => {
                if from != server_addr {
                    continue;
                }
                match parse_binding_success(&buf[..n], &txn) {
                    Ok(addr) => break Ok(addr),
                    Err(StunError::BadResponse(_)) => continue,
                    Err(e) => break Err(e),
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                let _ = sock.send_to(&req, server_addr);
                continue;
            }
            Err(e) => break Err(StunError::Io(e.to_string())),
        }
    };

    let _ = sock.set_read_timeout(None);
    let _ = sock.set_nonblocking(true);
    result
}

/// Try configured STUN servers until one returns a mapped address.
pub fn query_srflx_any(
    sock: &UdpSocket,
    timeout_per_server: Duration,
) -> Result<SocketAddr, StunError> {
    let mut last = StunError::Timeout;
    for server in configured_stun_servers() {
        match query_srflx(sock, &server, timeout_per_server) {
            Ok(addr) => {
                tracing::info!(server = %server, srflx = %addr, "STUN binding ok");
                return Ok(addr);
            }
            Err(e) => {
                tracing::warn!(server = %server, err = %e, "STUN binding failed");
                last = e;
            }
        }
    }
    Err(last)
}

fn resolve_stun_server(server: &str) -> Result<SocketAddr, StunError> {
    let with_port = if server
        .rfind(':')
        .is_some_and(|i| server[i + 1..].parse::<u16>().is_ok())
    {
        server.to_string()
    } else {
        format!("{server}:3478")
    };
    with_port
        .to_socket_addrs()
        .map_err(|e| StunError::Io(e.to_string()))?
        .find(|a| a.is_ipv4())
        .ok_or_else(|| StunError::Io(format!("no IPv4 for STUN server {server}")))
}

fn parse_binding_success(data: &[u8], expect_txn: &[u8; 12]) -> Result<SocketAddr, StunError> {
    if data.len() < 20 {
        return Err(StunError::BadResponse("too short".into()));
    }
    let msg_type = u16::from_be_bytes([data[0], data[1]]);
    if msg_type != BINDING_SUCCESS {
        return Err(StunError::BadResponse(format!("type={msg_type:#06x}")));
    }
    let len = u16::from_be_bytes([data[2], data[3]]) as usize;
    let cookie = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    if cookie != MAGIC_COOKIE {
        return Err(StunError::BadResponse("bad magic cookie".into()));
    }
    if &data[8..20] != expect_txn {
        return Err(StunError::BadResponse("txn mismatch".into()));
    }
    if data.len() < 20 + len {
        return Err(StunError::BadResponse("truncated attrs".into()));
    }

    let mut offset = 20;
    let end = 20 + len;
    while offset + 4 <= end {
        let atype = u16::from_be_bytes([data[offset], data[offset + 1]]);
        let alen = u16::from_be_bytes([data[offset + 2], data[offset + 3]]) as usize;
        offset += 4;
        if offset + alen > end {
            break;
        }
        let aval = &data[offset..offset + alen];
        if atype == ATTR_XOR_MAPPED_ADDRESS {
            if let Some(addr) = parse_xor_mapped(aval, expect_txn) {
                return Ok(addr);
            }
        } else if atype == ATTR_MAPPED_ADDRESS {
            if let Some(addr) = parse_mapped(aval) {
                return Ok(addr);
            }
        }
        offset += alen;
        let pad = (4 - (alen % 4)) % 4;
        offset += pad;
    }
    Err(StunError::BadResponse("no mapped address".into()))
}

fn parse_mapped(val: &[u8]) -> Option<SocketAddr> {
    if val.len() < 8 {
        return None;
    }
    let family = val[1];
    let port = u16::from_be_bytes([val[2], val[3]]);
    if family == 0x01 {
        let ip = Ipv4Addr::new(val[4], val[5], val[6], val[7]);
        Some(SocketAddr::new(IpAddr::V4(ip), port))
    } else {
        None
    }
}

fn parse_xor_mapped(val: &[u8], txn: &[u8; 12]) -> Option<SocketAddr> {
    if val.len() < 8 {
        return None;
    }
    let family = val[1];
    let xport = u16::from_be_bytes([val[2], val[3]]);
    let port = xport ^ ((MAGIC_COOKIE >> 16) as u16);
    if family == 0x01 {
        let mut raw = [0u8; 4];
        raw.copy_from_slice(&val[4..8]);
        let cookie = MAGIC_COOKIE.to_be_bytes();
        for i in 0..4 {
            raw[i] ^= cookie[i];
        }
        let ip = Ipv4Addr::new(raw[0], raw[1], raw[2], raw[3]);
        Some(SocketAddr::new(IpAddr::V4(ip), port))
    } else if family == 0x02 && val.len() >= 20 {
        let mut raw = [0u8; 16];
        raw.copy_from_slice(&val[4..20]);
        let mut mask = [0u8; 16];
        mask[..4].copy_from_slice(&MAGIC_COOKIE.to_be_bytes());
        mask[4..].copy_from_slice(txn);
        for i in 0..16 {
            raw[i] ^= mask[i];
        }
        let ip = std::net::Ipv6Addr::from(raw);
        Some(SocketAddr::new(IpAddr::V6(ip), port))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_xor_mapped_v4_fixture() {
        let txn = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let ip = Ipv4Addr::new(203, 0, 113, 10);
        let port: u16 = 54320;
        let xport = port ^ ((MAGIC_COOKIE >> 16) as u16);
        let ip_bytes = ip.octets();
        let cookie = MAGIC_COOKIE.to_be_bytes();
        let mut xip = [0u8; 4];
        for i in 0..4 {
            xip[i] = ip_bytes[i] ^ cookie[i];
        }

        let mut attrs = Vec::new();
        attrs.extend_from_slice(&ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
        attrs.extend_from_slice(&8u16.to_be_bytes());
        attrs.push(0);
        attrs.push(0x01);
        attrs.extend_from_slice(&xport.to_be_bytes());
        attrs.extend_from_slice(&xip);

        let mut msg = Vec::new();
        msg.extend_from_slice(&BINDING_SUCCESS.to_be_bytes());
        msg.extend_from_slice(&(attrs.len() as u16).to_be_bytes());
        msg.extend_from_slice(&MAGIC_COOKIE.to_be_bytes());
        msg.extend_from_slice(&txn);
        msg.extend_from_slice(&attrs);

        let addr = parse_binding_success(&msg, &txn).unwrap();
        assert_eq!(addr, SocketAddr::new(IpAddr::V4(ip), port));
    }

    #[test]
    fn parse_mapped_v4_fixture() {
        let txn = [9u8; 12];
        let mut attrs = Vec::new();
        attrs.extend_from_slice(&ATTR_MAPPED_ADDRESS.to_be_bytes());
        attrs.extend_from_slice(&8u16.to_be_bytes());
        attrs.push(0);
        attrs.push(0x01);
        attrs.extend_from_slice(&12345u16.to_be_bytes());
        attrs.extend_from_slice(&[198, 51, 100, 7]);

        let mut msg = Vec::new();
        msg.extend_from_slice(&BINDING_SUCCESS.to_be_bytes());
        msg.extend_from_slice(&(attrs.len() as u16).to_be_bytes());
        msg.extend_from_slice(&MAGIC_COOKIE.to_be_bytes());
        msg.extend_from_slice(&txn);
        msg.extend_from_slice(&attrs);

        let addr = parse_binding_success(&msg, &txn).unwrap();
        assert_eq!(
            addr,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7)), 12345)
        );
    }
}
