//! P2P session orchestration (controller / agent).

use std::net::SocketAddr;
use std::time::Duration;

use thiserror::Error;

use crate::crypto_channel::{CryptoSession, KeyPair};
use crate::punch::{HostCandidate, PunchSocket};
use crate::session::SessionMachine;
use crate::signaling::SignalMessage;
use crate::ws::SignalingSocket;
use iremote_core::ConnState;

const CANDIDATE_WAIT: Duration = Duration::from_secs(8);
const PUNCH_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressStepKind {
    Ticket = 1,
    Signaling = 2,
    Candidates = 3,
    Punch = 4,
    Crypto = 5,
    MediaWait = 6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressStatus {
    Running,
    Done,
    Failed,
    Skipped,
}

#[derive(Debug, Clone)]
pub struct ProgressEvent {
    pub step: ProgressStepKind,
    pub status: ProgressStatus,
    pub detail: String,
}

#[derive(Debug, Error)]
pub enum ConnectError {
    #[error("{0}")]
    Msg(String),
}

impl From<String> for ConnectError {
    fn from(s: String) -> Self {
        Self::Msg(s)
    }
}

pub struct EstablishedSession {
    pub session_id: String,
    pub peer: SocketAddr,
    pub punch: PunchSocket,
    pub crypto: CryptoSession,
    pub machine: SessionMachine,
}

fn wait_msg(
    ws: &mut SignalingSocket,
    pred: impl Fn(&SignalMessage) -> bool,
    timeout: Duration,
) -> Result<SignalMessage, ConnectError> {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        match ws.try_recv() {
            Ok(Some(m)) if pred(&m) => return Ok(m),
            Ok(_) => {}
            Err(e) => return Err(ConnectError::Msg(e.to_string())),
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Err(ConnectError::Msg("signal_timeout".into()))
}

fn emit_progress(on_progress: &mut impl FnMut(ProgressEvent), ev: ProgressEvent) {
    tracing::info!(
        step = ?ev.step,
        status = ?ev.status,
        detail = %ev.detail,
        "p2p progress"
    );
    on_progress(ev);
}

/// Controller-side connect after presence ticket is obtained.
pub fn connect_controller(
    http_base: &str,
    access_token: &str,
    local_device_id: &str,
    target_device_id: &str,
    session_id: &str,
    session_ticket: &str,
    mut on_progress: impl FnMut(ProgressEvent),
) -> Result<EstablishedSession, ConnectError> {
    let mut machine = SessionMachine::new();
    machine
        .begin_signaling(session_id.to_string())
        .map_err(ConnectError::Msg)?;

    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Signaling,
            status: ProgressStatus::Running,
            detail: "连接信令服务…".into(),
        },
    );
    let mut ws = SignalingSocket::connect(http_base, access_token, local_device_id)
        .map_err(|e| ConnectError::Msg(e.to_string()))?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Signaling,
            status: ProgressStatus::Done,
            detail: "信令已连接".into(),
        },
    );

    let kp = KeyPair::generate();
    let mut seq = 1u64;
    ws.send(&SignalMessage::conn_offer(
        session_id,
        seq,
        session_ticket,
        local_device_id,
        target_device_id,
        &kp.public_b64(),
    ))
    .map_err(|e| ConnectError::Msg(e.to_string()))?;

    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Candidates,
            status: ProgressStatus::Running,
            detail: "等待 answer 与候选…".into(),
        },
    );

    let answer = wait_msg(
        &mut ws,
        |m| m.kind == "conn_answer" && m.session_id == session_id,
        Duration::from_secs(12),
    )?;
    if !machine.accept_seq(answer.seq) {
        // duplicate ok to ignore but first should be fine
    }
    let peer_pub_b64 = answer
        .e2e_pub
        .ok_or_else(|| ConnectError::Msg("answer missing e2e_pub".into()))?;
    let peer_pub =
        KeyPair::parse_public_b64(&peer_pub_b64).map_err(|e| ConnectError::Msg(e.to_string()))?;

    let punch = PunchSocket::bind_ephemeral().map_err(|e| ConnectError::Msg(e.to_string()))?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Candidates,
            status: ProgressStatus::Running,
            detail: "收集 host/STUN 候选…".into(),
        },
    );
    let local_cands = punch
        .gather_candidates()
        .map_err(|e| ConnectError::Msg(e.to_string()))?;
    seq = send_candidates(
        &mut ws,
        &mut seq,
        session_id,
        local_device_id,
        target_device_id,
        &local_cands,
    )?;

    let peer_addrs = collect_peer_addrs(&mut ws, session_id, CANDIDATE_WAIT)?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Candidates,
            status: ProgressStatus::Done,
            detail: format!(
                "本端 {} 个 / 对端 {} 个候选",
                local_cands.len(),
                peer_addrs.len()
            ),
        },
    );

    machine.begin_punching().map_err(ConnectError::Msg)?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Punch,
            status: ProgressStatus::Running,
            detail: "P2P 打洞中（host+srflx）…".into(),
        },
    );
    let peer = punch
        .punch_until(session_id, &peer_addrs, PUNCH_TIMEOUT)
        .map_err(|e| ConnectError::Msg(e.to_string()))?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Punch,
            status: ProgressStatus::Done,
            detail: format!("打洞成功: {peer}"),
        },
    );

    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Crypto,
            status: ProgressStatus::Running,
            detail: "派生会话密钥…".into(),
        },
    );
    let key = kp.derive_session_key(&peer_pub, session_id);
    let crypto = CryptoSession::new(key, session_id);
    machine.mark_connected().map_err(ConnectError::Msg)?;
    seq += 1;
    let _ = ws.send(&SignalMessage {
        kind: "conn_state".into(),
        session_id: session_id.into(),
        seq,
        timestamp_ms: SignalMessage::now_ms(),
        session_ticket: None,
        from_device_id: Some(local_device_id.into()),
        to_device_id: Some(target_device_id.into()),
        e2e_pub: None,
        candidate_id: None,
        protocol: None,
        ip: None,
        port: None,
        candidate_type: None,
        priority: None,
        state: Some("connected".into()),
        error_code: None,
        reason: None,
        nonce: None,
    });
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Crypto,
            status: ProgressStatus::Done,
            detail: "加密通道已建立".into(),
        },
    );
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::MediaWait,
            status: ProgressStatus::Done,
            detail: "媒体通道就绪，等待首帧…".into(),
        },
    );

    ws.close();
    assert_eq!(machine.state(), ConnState::Connected);
    Ok(EstablishedSession {
        session_id: session_id.into(),
        peer,
        punch,
        crypto,
        machine,
    })
}

/// Agent-side: wait for offer and complete punch (blocking, with timeout).
pub fn accept_agent(
    http_base: &str,
    access_token: &str,
    local_device_id: &str,
    timeout: Duration,
    mut on_progress: impl FnMut(ProgressEvent),
) -> Result<EstablishedSession, ConnectError> {
    let mut ws = SignalingSocket::connect(http_base, access_token, local_device_id)
        .map_err(|e| ConnectError::Msg(e.to_string()))?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Signaling,
            status: ProgressStatus::Done,
            detail: "被控端信令已就绪，等待控制端…".into(),
        },
    );

    let offer = wait_msg(&mut ws, |m| m.kind == "conn_offer", timeout)?;
    let session_id = offer.session_id.clone();
    let from = offer
        .from_device_id
        .clone()
        .ok_or_else(|| ConnectError::Msg("offer missing from".into()))?;
    let peer_pub_b64 = offer
        .e2e_pub
        .ok_or_else(|| ConnectError::Msg("offer missing e2e_pub".into()))?;
    let peer_pub =
        KeyPair::parse_public_b64(&peer_pub_b64).map_err(|e| ConnectError::Msg(e.to_string()))?;

    let mut machine = SessionMachine::new();
    machine
        .begin_signaling(session_id.clone())
        .map_err(ConnectError::Msg)?;

    let kp = KeyPair::generate();
    let mut seq = 1u64;
    ws.send(&SignalMessage {
        kind: "conn_answer".into(),
        session_id: session_id.clone(),
        seq,
        timestamp_ms: SignalMessage::now_ms(),
        session_ticket: None,
        from_device_id: Some(local_device_id.into()),
        to_device_id: Some(from.clone()),
        e2e_pub: Some(kp.public_b64()),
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
    })
    .map_err(|e| ConnectError::Msg(e.to_string()))?;

    let punch = PunchSocket::bind_ephemeral().map_err(|e| ConnectError::Msg(e.to_string()))?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Candidates,
            status: ProgressStatus::Running,
            detail: "收集 host/STUN 候选…".into(),
        },
    );
    let local_cands = punch
        .gather_candidates()
        .map_err(|e| ConnectError::Msg(e.to_string()))?;
    let _ = send_candidates(
        &mut ws,
        &mut seq,
        &session_id,
        local_device_id,
        &from,
        &local_cands,
    )?;

    let peer_addrs = collect_peer_addrs(&mut ws, &session_id, CANDIDATE_WAIT)?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Candidates,
            status: ProgressStatus::Done,
            detail: format!(
                "本端 {} 个 / 对端 {} 个候选",
                local_cands.len(),
                peer_addrs.len()
            ),
        },
    );

    machine.begin_punching().map_err(ConnectError::Msg)?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Punch,
            status: ProgressStatus::Running,
            detail: "打洞中（host+srflx）…".into(),
        },
    );
    let peer = punch
        .punch_until(&session_id, &peer_addrs, PUNCH_TIMEOUT)
        .map_err(|e| ConnectError::Msg(e.to_string()))?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Punch,
            status: ProgressStatus::Done,
            detail: format!("打洞成功: {peer}"),
        },
    );

    let key = kp.derive_session_key(&peer_pub, &session_id);
    let crypto = CryptoSession::new(key, session_id.clone());
    machine.mark_connected().map_err(ConnectError::Msg)?;
    emit_progress(
        &mut on_progress,
        ProgressEvent {
            step: ProgressStepKind::Crypto,
            status: ProgressStatus::Done,
            detail: "加密通道已建立；正在被控制".into(),
        },
    );
    ws.close();
    Ok(EstablishedSession {
        session_id,
        peer,
        punch,
        crypto,
        machine,
    })
}

fn send_candidates(
    ws: &mut SignalingSocket,
    seq: &mut u64,
    session_id: &str,
    from_device_id: &str,
    to_device_id: &str,
    cands: &[HostCandidate],
) -> Result<u64, ConnectError> {
    for c in cands {
        *seq += 1;
        tracing::info!(
            id = %c.id,
            kind = c.kind.as_str(),
            ip = %c.ip,
            port = c.port,
            priority = c.priority,
            "local candidate"
        );
        ws.send(&SignalMessage {
            kind: "candidate".into(),
            session_id: session_id.into(),
            seq: *seq,
            timestamp_ms: SignalMessage::now_ms(),
            session_ticket: None,
            from_device_id: Some(from_device_id.into()),
            to_device_id: Some(to_device_id.into()),
            e2e_pub: None,
            candidate_id: Some(c.id.clone()),
            protocol: Some("udp".into()),
            ip: Some(c.ip.clone()),
            port: Some(c.port),
            candidate_type: Some(c.kind.as_str().into()),
            priority: Some(c.priority),
            state: None,
            error_code: None,
            reason: None,
            nonce: None,
        })
        .map_err(|e| ConnectError::Msg(e.to_string()))?;
    }
    Ok(*seq)
}

fn collect_peer_addrs(
    ws: &mut SignalingSocket,
    session_id: &str,
    wait: Duration,
) -> Result<Vec<SocketAddr>, ConnectError> {
    let mut peer_addrs = Vec::new();
    let deadline = std::time::Instant::now() + wait;
    while std::time::Instant::now() < deadline {
        match ws.try_recv() {
            Ok(Some(m)) => {
                if m.kind == "candidate" && m.session_id == session_id {
                    if let (Some(ip), Some(port)) = (m.ip, m.port) {
                        if let Ok(addr) = format!("{ip}:{port}").parse::<SocketAddr>() {
                            tracing::info!(
                                peer = %addr,
                                kind = m.candidate_type.as_deref().unwrap_or("?"),
                                "remote candidate"
                            );
                            if !peer_addrs.contains(&addr) {
                                peer_addrs.push(addr);
                            }
                        }
                    }
                }
                if m.kind == "conn_state" && m.state.as_deref() == Some("failed") {
                    return Err(ConnectError::Msg(
                        m.error_code.unwrap_or_else(|| "failed".into()),
                    ));
                }
            }
            Ok(None) => {}
            Err(e) => return Err(ConnectError::Msg(e.to_string())),
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    if peer_addrs.is_empty() {
        return Err(ConnectError::Msg("no peer candidates".into()));
    }
    Ok(peer_addrs)
}
