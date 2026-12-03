# 契约测试向量

存放跨语言共享的最小样例，供 Go / Rust 单测与 CI 契约冒烟解析。

| 文件 | 说明 |
|---|---|
| `error-codes.json` | 错误码列表（与 `errors/error-codes.md` 同步） |
| `signaling-conn-offer.json` | `conn_offer` 样例 |
| `video-fragment-logical.json` | 视频分片逻辑字段样例 |
| `video-fragment-binary.json` | 视频分片 36B 头 + payload 的 hex 样例 |
| `input-mouse-move.json` | 鼠标移动事件样例 |

规则：修改 `contracts/` 字段时，同步更新对应向量，并保证 JSON 可被标准解析器解析。
