# 视频分片头字段（v0.1 初稿）

编码：H.264（仅硬编）。经 P2P 加密通道的 `video` 逻辑信道发送。

明文分片头（加密前逻辑字段；线上为加密后二进制，编解码细节在 Issue #2/#3 详设）：

| 字段 | 类型 | 说明 |
|---|---|---|
| `version` | uint8 | 协议版本，v0.1 = `1` |
| `session_id` | string/bytes | 与信令会话绑定 |
| `frame_id` | uint32 | 帧序号 |
| `frag_index` | uint16 | 分片索引，从 0 起 |
| `frag_total` | uint16 | 本帧分片总数 |
| `is_keyframe` | bool | 是否关键帧（IDR） |
| `timestamp_ms` | uint64 | 采集侧时间戳 |
| `payload` | bytes | NALU/码流片段 |

约束：

- 单包不超过链路安全 MTU 载荷上限（具体数值在 Issue #2 详设钉死）
- 缺分片或损坏 → 丢弃整帧；可通过 `control` 信道请求关键帧（PLI）
