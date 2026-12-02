# 信令消息字段（v0.1 初稿）

传输：WebSocket（WSS）。每条消息为 JSON 对象。

## 公共头

| 字段 | 类型 | 说明 |
|---|---|---|
| `type` | string | 消息类型 |
| `session_id` | string | 远控会话 ID |
| `seq` | uint64 | 发送方单调序号 |
| `timestamp_ms` | int64 | Unix 毫秒 |
| `session_ticket` | string | 短效票据（需要鉴权的消息必填） |

## 类型与载荷

### `conn_offer` / `conn_answer`

| 字段 | 类型 | 说明 |
|---|---|---|
| `from_device_id` | string | 发起方设备 |
| `to_device_id` | string | 目标设备 |
| `e2e_pub` | string | X25519 公钥（base64），用于 E2E 密钥协商 |

### `candidate`

| 字段 | 类型 | 说明 |
|---|---|---|
| `candidate_id` | string | 候选 ID |
| `protocol` | string | 目前仅 `udp` |
| `ip` | string | 地址 |
| `port` | uint16 | 端口 |
| `candidate_type` | string | `host` \| `srflx`（避免与消息头 `type` 冲突） |
| `priority` | uint32 | 优先级（越大越优先） |

### `conn_state`

| 字段 | 类型 | 说明 |
|---|---|---|
| `state` | string | `signaling` \| `punching` \| `connected` \| `failed` \| `disconnected` |
| `error_code` | string? | 失败时填 [`error-codes`](../errors/error-codes.md) |

### `conn_cancel` / `ping` / `pong`

- `conn_cancel`：可带 `reason`（string）
- `ping` / `pong`：可带 `nonce`（string）做 RTT

## 端侧状态机（摘要）

`idle` → `authenticating` → `signaling` → `punching` → `connected` | `failed` | `disconnected`
