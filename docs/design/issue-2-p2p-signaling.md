# Issue #2 详设 — 信令、P2P 打洞与 E2E 通道

> Issue：https://github.com/starleapstudio/ai-remote-control/issues/2  
> 开发：`dev` · 提交：`feat: #2 ...`  
> 状态：**直接实现**（人工联调延后至 MVP 统一测试）

## 目标

- WSS 信令转发（不转发媒体）
- host（及可选 STUN srflx）候选交换与 UDP 打洞
- X25519 + AES-256-GCM 数据面；逻辑通道 `video` / `input` / `control`
- 状态机与超时失败；无 TURN

## 服务端

- `GET /api/v1/signaling` Upgrade WebSocket
- 鉴权：`Authorization: Bearer <access>` 或 `?access_token=`
- 连接绑定 `device_id`（query 必填）
- `conn_offer`：校验并 **Consume** `session_ticket`
- 按 `to_device_id` 转发 JSON；对端不在线 → 回 `conn_state failed/peer_offline`

## 客户端

- `SessionStateMachine`：`Idle→Authenticating→Signaling→Punching→Connected|Failed|Disconnected`
- 本地回环测试：双 UDP + 内存信令，加密互发
- UI：进度窗步骤 2–5 可接线（可后续提交）

## 非目标

TURN、完整 STUN 全矩阵、视频/键鼠业务帧（#3/#4）
