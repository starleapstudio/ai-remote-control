# 视频分片头字段（v0.1）

编码：H.264（**仅硬编**）。经 P2P 加密通道的 `video` 逻辑信道发送。

明文分片在应用层 E2E 加密 **之前** 组好；线上传输为加密后二进制。详设：[`docs/design/issue-3-win-capture-encode.md`](../../docs/design/issue-3-win-capture-encode.md)。

## 逻辑字段

| 字段 | 类型 | 说明 |
|---|---|---|
| `version` | uint8 | 协议版本，v0.1 = `1` |
| `session_id` | 16 bytes | 与信令会话绑定的不透明 ID |
| `frame_id` | uint32 | 帧序号 |
| `frag_index` | uint16 | 分片索引，从 0 起 |
| `frag_total` | uint16 | 本帧分片总数（≥ 1） |
| `is_keyframe` | bool | 是否关键帧（IDR） |
| `timestamp_ms` | uint64 | 采集侧时间戳（Unix ms 或会话单调时钟，两端约定同一来源） |
| `payload` | bytes | Annex-B 码流片段 |

## Wire 布局（小端，加密前明文）

总固定头 **36 字节**：

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | `version` (=1) |
| 1 | 1 | `flags`（bit0 = `is_keyframe`；其余 bit 必须为 0） |
| 2 | 2 | `reserved`（必须为 0） |
| 4 | 16 | `session_id` |
| 20 | 4 | `frame_id` |
| 24 | 2 | `frag_index` |
| 26 | 2 | `frag_total` |
| 28 | 8 | `timestamp_ms` |
| 36 | N | `payload` |

## 约束

- 单包上限：`MAX_VIDEO_PACKET_BYTES = 1200`（含 36B 头 ⇒ payload ≤ 1164）。Issue #2 若调整加密开销，只改该常量。
- 码流容器：Annex-B（起始码分隔 NAL）。
- 缺分片或损坏 → 丢弃整帧；经 `control` 信道请求关键帧（PLI）。
- `frag_total` 上限 4096；超出视为非法帧。

## 测试向量

- 逻辑：`contracts/test-vectors/video-fragment-logical.json`
- 二进制：`contracts/test-vectors/video-fragment-binary.json`
