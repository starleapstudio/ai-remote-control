# 视频分片头字段（v0.1）

编码：H.264（仅硬编）。经 P2P 加密通道的 `video` 逻辑信道发送。

## 逻辑字段

| 字段 | 类型 | 说明 |
|---|---|---|
| `version` | uint8 | 协议版本，v0.1 = `1` |
| `session_id` | string | 与信令会话绑定（**线上省略**：已在 E2E AAD / 会话上下文） |
| `frame_id` | uint32 | 帧序号 |
| `frag_index` | uint16 | 分片索引，从 0 起 |
| `frag_total` | uint16 | 本帧分片总数 |
| `is_keyframe` | bool | 是否关键帧（IDR） |
| `timestamp_ms` | uint64 | 采集侧时间戳 |
| `payload` | bytes | NALU/码流片段 |

## 线上二进制（加密前明文）

| 偏移 | 字段 | 类型 |
|---|---|---|
| 0 | `version` | u8 = 1 |
| 1 | `flags` | u8；bit0 = `is_keyframe` |
| 2 | `frame_id` | u32 BE |
| 6 | `frag_index` | u16 BE |
| 8 | `frag_total` | u16 BE |
| 10 | `timestamp_ms` | u64 BE |
| 18 | `payload` | bytes |

约束：

- **明文 MTU**：单片总长 ≤ **1200** 字节（头 18 + payload ≤ 1182）
- 缺分片或损坏 → 丢弃整帧；可通过 `control` 信道请求关键帧（PLI）
- 详见 `docs/design/issue-3-win-capture-encode.md`
