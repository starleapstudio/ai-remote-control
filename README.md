# IRemote

macOS 控制端通过 P2P 远控 Windows 被控端（v0.1 MVP）。

服务端（Go）只做登录认证、设备在线与信令打洞辅助，**不做媒体中继**。

## 文档

- 技术方案与术语表：[`docs/architecture.md`](docs/architecture.md)
- P2P 连通率与后续优化：[`docs/connectivity.md`](docs/connectivity.md)
- 阶段路线与验收：[`roadmap.md`](roadmap.md)
- Phase 0 详设：[`docs/design/phase-0-monorepo-ci.md`](docs/design/phase-0-monorepo-ci.md)
- Issue #3 详设（Win 采集/硬编）：[`docs/design/issue-3-win-capture-encode.md`](docs/design/issue-3-win-capture-encode.md)

## 仓库结构

```
contracts/             # OpenAPI、错误码、信令/媒体/输入字段、测试向量
server/                # Go 信令/认证服务
crates/                # Rust workspace（core / net / input / media / ffi）
apps/agent-win/        # Win 被控端（Service + 托盘，后续 Issue 填充）
apps/macos/            # macOS SwiftUI 壳（占位；经 UniFFI 调 Rust）
scripts/               # 契约冒烟等脚本
.github/workflows/     # CI
```

## 本地开发（Phase 0）

### 服务端（Go）

```bash
cd server
go test ./...
go run ./cmd/iremote-server
# curl http://127.0.0.1:8080/healthz
```

### 客户端核心（Rust）

```bash
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### 契约冒烟

```bash
python3 scripts/check_contracts.py
```

## 当前分支节奏

按 `roadmap.md`：每阶段先详设 → 人工确认 → 再实现。当前 Issue #3 详设已出，**待确认后再实现** Win 采集/硬编。
