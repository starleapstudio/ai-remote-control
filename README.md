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
```

### Windows 被控端（无需本机安装 Rust）

CI（`package-windows-agent`）会在 `windows-latest` 上打出 release zip，Artifacts 名：`iremote-agent-windows-x64`。

1. 打开最新成功的 GitHub Actions 运行页 → Artifacts → 下载 zip  
2. 解压后运行 `iremote-agent.exe`（说明见包内 `README.txt`）  
3. 本机有 Rust 时也可本地打包：`powershell -File scripts/package_agent_win.ps1`

### 真机调试日志

两端启动时会把日志持久化到磁盘（按天滚动），同时输出到 stderr。

| 端 | 日志目录 |
|---|---|
| 控制端 (macOS) | `~/Library/Application Support/com.starleapstudio.IRemote-controller/logs/` |
| 被控端 (Windows) | `%LOCALAPPDATA%\starleapstudio\IRemote-agent\logs\` |

级别默认 `info`。需要更细日志时，在**启动进程的同一终端**里先设环境变量再启动（设完后只对本次进程生效）：

```bash
# macOS 控制端（当前终端）
export IREMOTE_LOG=debug
cargo run -p iremote-controller
# 或：IREMOTE_LOG=debug cargo run -p iremote-controller
```

```powershell
# Windows 被控端（PowerShell，在 exe 所在目录）
$env:IREMOTE_LOG = "debug"
.\iremote-agent.exe
```

```bat
REM Windows 被控端（cmd）
set IREMOTE_LOG=debug
iremote-agent.exe
```

也可用 `RUST_LOG=debug`（效果相同）。改完后必须重新启动客户端；界面状态页会显示日志目录。

### 公网打洞（STUN / srflx）

建连时两端在**同一 UDP 套接字**上查询 STUN，交换 `host` + `srflx` 候选后再打洞（无 TURN）。默认公共 STUN；可覆盖：

```bash
export IREMOTE_STUN_SERVERS='stun.l.google.com:19302,stun.cloudflare.com:3478'
```

日志里应能看到 `STUN binding ok` / `local candidate kind=srflx`。公司网若拦 UDP，STUN 会失败，跨网打洞仍可能 `punch_timeout`（同局域网 host 仍可用）。

### 契约冒烟

```bash
python3 scripts/check_contracts.py
```

## 当前分支节奏

- 日常开发在 **`dev`**
- 提交格式：`feat: #<issue-id> <简述>`
- 按 `roadmap.md`：详设确认 → 实现 → 再开下一阶段
