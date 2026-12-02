# IRemote

macOS 控制端通过 P2P 远控 Windows 被控端（v0.1 MVP）。

服务端（Go）只做登录认证、设备在线与信令打洞辅助，**不做媒体中继**。

## 文档

- 技术方案与术语表：[`docs/architecture.md`](docs/architecture.md)
- P2P 连通率与后续优化：[`docs/connectivity.md`](docs/connectivity.md)
- 阶段路线与验收：[`roadmap.md`](roadmap.md)
- Phase 0 详设：[`docs/design/phase-0-monorepo-ci.md`](docs/design/phase-0-monorepo-ci.md)

## 仓库结构

```
contracts/             # OpenAPI、错误码、信令/媒体/输入字段、测试向量
server/                # Go 信令/认证服务
crates/                # Rust workspace（core / net / input / media / ffi / app-common）
apps/controller/       # 控制端功能 UI（egui；角色=控制端）
apps/agent-win/        # 被控端功能 UI（egui；角色=被控端）
apps/macos/            # SwiftUI 壳迁移说明
scripts/               # 契约冒烟等脚本
.github/workflows/     # CI
```

## 本地开发（Phase 0）

### 服务端（Go）

```bash
cd server
go test ./...
export IREMOTE_JWT_SECRET='dev-only-change-me-jwt-secret'
export IREMOTE_SQLITE_PATH='data/iremote.db'
go run ./cmd/iremote-server
# curl http://127.0.0.1:8080/healthz
# API: /api/v1/auth/register|login|refresh|change-password
#      /api/v1/devices /heartbeat /{id}/presence
```

### 客户端（Rust）

```bash
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 控制端（角色：控制端；v0.1 面向 macOS）
cargo run -p iremote-controller

# 被控端（角色：被控端；v0.1 面向 Win11）
cargo run -p iremote-agent
```

### 契约冒烟

```bash
python3 scripts/check_contracts.py
```

## 当前分支节奏

- 日常开发在 **`dev`**
- 提交格式：`feat: #<issue-id> <简述>`
- 按 `roadmap.md`：详设确认 → 实现 → 再开下一阶段
