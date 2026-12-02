# Phase 0 详设 — Monorepo 骨架、契约与 CI

> 开发分支：`dev`  
> 提交：`feat: #5 monorepo 骨架、契约与 CI 门禁`  
> 状态：已完成并落在 `dev`  
> 依据：`docs/architecture.md`、`roadmap.md` Phase 0

## 1. 目标与非目标

**目标**

- Monorepo 目录落地，Go / Rust 可本地与 CI 编译、跑通占位测试
- `contracts/` 冻结 v0.1 字段与错误码初稿，供 Issue #1–#4 引用
- PR 门禁：fmt / vet|clippy / unit / 契约冒烟

**非目标**

- 不实现真实登录、打洞、采集、渲染
- 不上 Win Service/托盘真实逻辑、不上 macOS SwiftUI 工程编译（仅占位说明）
- 不引入 TURN / 中继

## 2. 目录契约

```
contracts/           # 唯一「跨语言字段真相源」初稿
server/              # Go module：健康检查级空舱
crates/              # Rust workspace：core/net/input/media-*/ffi
apps/agent-win/      # Win 被控端占位 binary（全平台可编译空实现）
apps/macos/          # SwiftUI 壳占位（README + UniFFI 边界说明）
.github/workflows/   # CI
```

UniFFI 边界预定：`crates/iremote-ffi`（导出给 `apps/macos`），Phase 0 仅占位，不生成绑定。

## 3. 契约范围（Phase 0）

| 文件 | 内容 |
|---|---|
| `contracts/openapi/openapi.yaml` | Auth / device / presence 路径草稿 |
| `contracts/errors/error-codes.md` | 稳定错误码表 |
| `contracts/signaling/messages.md` | 信令消息字段 |
| `contracts/media/video-fragment.md` | 视频分片头字段 |
| `contracts/input/input-events.md` | 键鼠事件字段 |
| `contracts/test-vectors/` | 最小 JSON 向量 + README |

契约变更规则：改字段必须同步测试向量；合并前 CI 契约冒烟通过。

## 4. 测试与 CI

- `go test ./...`、`gofmt -l`、`go vet`
- `cargo test`、`cargo fmt --check`、`cargo clippy -D warnings`
- 契约冒烟：校验 `error-codes` 与 test-vectors 文件存在且 JSON 可解析（脚本或小测试）

## 5. 退出标准

与 `roadmap.md` Phase 0 checklist 一致；合入后方可开 Issue #1 详设与实现。
