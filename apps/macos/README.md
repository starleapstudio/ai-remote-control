# IRemote 控制端 — macOS 壳

## 当前可运行实现

v0.1 功能 UI 暂由 Rust/egui 实现，便于与被控端、服务端联调：

```bash
cargo run -p iremote-controller
```

应用标题与文案为 **「IRemote 控制端」**（角色语义），平台说明为当前支持 macOS。

## SwiftUI 迁移（后续）

按详设，控制端最终为 **SwiftUI + UniFFI/`iremote-ffi`**：

| 层 | 位置 |
|---|---|
| UI | 本目录 SwiftUI |
| FFI | `crates/iremote-ffi` |
| 网络/协议 | `iremote-net` / `iremote-core` |

本目录后续补充 Xcode/SwiftPM 工程；在 SwiftUI 壳就绪前，请使用 `iremote-controller` 验收 Issue #1 控制端流程（登录、设备列表、连接进度窗步骤 1）。
