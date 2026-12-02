# macOS Controller（SwiftUI 壳）

Phase 0 仅占位，不要求在 CI 编译 Xcode 工程。

## 预定边界

| 层 | 位置 | 职责 |
|---|---|---|
| UI | 本目录（后续 Xcode / SwiftPM） | 登录、设备列表、远控窗口、状态展示 |
| FFI | `crates/iremote-ffi` | UniFFI 导出 Rust 核心 API |
| 核心 | `crates/iremote-core` / `iremote-net` / `iremote-media-mac` / `iremote-input` | 协议、网络、解码、输入 |

Issue #1 起再引入最小 SwiftUI 工程与 UniFFI 生成物目录（见仓库根 `.gitignore` 中的 `Generated/`）。
