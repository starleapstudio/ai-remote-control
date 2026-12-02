# Issue #1 详设 — 账号认证、设备注册与在线状态

> Issue：https://github.com/starleapstudio/ai-remote-control/issues/1  
> 分支策略：在 **`dev`** 上直接开发与提交  
> 提交格式：`feat: #1 <描述>`  
> 状态：**UI 已确认，开工实现中**  
> 前置：Phase 0（`feat: #5`）已合入 `dev`  
> UI 设计：[`issue-1-ui.md`](./issue-1-ui.md)（角色=控制端/被控端；进度+画面∈控制端；被控提示∈被控端）

## 1. 目标与范围

### In Scope

- 用户名密码：**自注册、登录、刷新 Token、改密**（不做找回）
- Win11 设备注册元数据 + **周期心跳** → 服务端 `online` / `offline`
- Mac 查询同账号设备列表与目标 **presence**，在线时签发短效 **`session_ticket`**
- Win **托盘壳 + 主界面登录/在线态**；关窗进托盘；托盘退出统一停进程（见 §6）
- Mac 控制端：**最小登录 + 设备列表/在线展示**（可为 SwiftUI 薄壳 + UniFFI；允许先用临时 CLI 验证 API，但合入前至少有 Mac 可点的登录/列表）
- 结构化日志字段：`trace_id`、`device_id`、`user_id`

### Out of Scope（本 Issue 不做）

- WebSocket 信令转发与打洞（#2）
- 采集/编码/解码/键鼠（#3/#4）
- 密码找回、SSO、RBAC、设备分组
- 休眠唤醒、关屏
- 完整 P2P 打洞与远控画面（#2/#3/#4）；本 Issue 控制端需有 **进度窗壳**，步骤 1 取票可跑通（见 UI 文）

## 2. 模块与目录

| 路径 | 变更 |
|---|---|
| `server/internal/auth` | 注册/登录/refresh/改密、argon2id、JWT access、refresh 存储与轮换 |
| `server/internal/device` | 设备 upsert、心跳、在线判定、列表 |
| `server/internal/ticket` | `session_ticket` 签发/校验/消费 |
| `server/internal/store` | 存储接口；**Issue #1 实现 SQLite**（见 §3.1） |
| `server/internal/httpapi` | 路由、中间件（Bearer、`trace_id`）、错误体 |
| `server/cmd/iremote-server` | 组装配置与依赖 |
| `crates/iremote-core` | 错误码、API DTO（与 contracts 对齐） |
| `crates/iremote-net` | HTTP 客户端：auth / devices / presence（尚无 WSS） |
| `crates/iremote-ffi` | 导出登录、改密、设备列表、presence 给 Mac |
| `apps/agent-win` | 托盘 + 主界面 + 心跳循环 + 统一退出 |
| `apps/macos` | 最小 SwiftUI：登录、设备列表 |
| `contracts/` | 若实现中发现字段缺口，同步 OpenAPI / 错误码 / 向量 |

## 3. 配置（服务端）

环境变量（初稿）：

| 变量 | 默认 | 说明 |
|---|---|---|
| `IREMOTE_HTTP_ADDR` | `:8080` | 监听地址 |
| `IREMOTE_DB_URL` | `sqlite://data/iremote.db` | Issue #1 仅实现 SQLite 文件路径 |
| `IREMOTE_JWT_SECRET` | （必填，非空） | 签发 access 用 HMAC 密钥 |
| `IREMOTE_TICKET_SECRET` | （可与 JWT 分开） | ticket HMAC |
| `IREMOTE_ACCESS_TTL_SEC` | `900` | access 15 分钟 |
| `IREMOTE_REFRESH_TTL_SEC` | `2592000` | refresh 30 天 |
| `IREMOTE_HEARTBEAT_TIMEOUT_SEC` | `45` | 超过则 offline（客户端建议 15s 心跳） |
| `IREMOTE_TICKET_TTL_SEC` | `60` | session_ticket 有效期 |
| `IREMOTE_CORS_ORIGINS` | `*`（dev） | 后续收紧 |

局域网与公网共用二进制，仅配置不同（含不同的 SQLite 文件路径或以后的远端库）。

### 3.1 数据库怎么选？（原「CI 与 SQLite/Postgres」说明）

服务端要把用户、设备、心跳时间等存下来，必须有一个数据库。两种常见选择：

| | **SQLite** | **PostgreSQL** |
|---|---|---|
| 是什么 | 一个本地文件，不另装数据库服务 | 独立数据库进程，常用于公网 VPS |
| 适合 | 本机开发、家庭局域网单机部署、**CI 自动化测试** | 多实例、运维规范的生产环境 |
| 和 CI 的关系 | GitHub Actions 里直接跑测试即可，**不必再起数据库容器** | CI 要额外起 Postgres 服务再跑集成测试 |

之前问「CI 以 SQLite 为准」意思是：**自动测试连 SQLite，简单稳定**；不是说产品只能用 SQLite。  
架构上以后仍可加 Postgres；**Issue #1 只做 SQLite**，公网 VPS 也可以先单机跑 SQLite，不够用了再迁。

## 4. 数据模型

### users

| 列 | 类型 | 说明 |
|---|---|---|
| `id` | UUID/TEXT PK | |
| `username` | TEXT UNIQUE | 大小写不敏感唯一（存规范化小写） |
| `password_hash` | TEXT | argon2id |
| `created_at` / `updated_at` | DATETIME | |

### refresh_tokens

| 列 | 类型 | 说明 |
|---|---|---|
| `id` | TEXT PK | |
| `user_id` | TEXT FK | |
| `token_hash` | TEXT UNIQUE | 只存哈希 |
| `expires_at` | DATETIME | |
| `revoked_at` | DATETIME NULL | 轮换/改密时作废 |
| `created_at` | DATETIME | |

### devices

| 列 | 类型 | 说明 |
|---|---|---|
| `device_id` | TEXT PK | 客户端生成的稳定 ID（Win 必填） |
| `user_id` | TEXT FK | 同账号多设备 |
| `client_type` | TEXT | `macos` \| `windows` |
| `hostname` / `os_version` / `arch` | TEXT | |
| `candidates_json` | TEXT | 最近一次心跳候选摘要 |
| `last_seen_at` | DATETIME | |
| `created_at` / `updated_at` | DATETIME | |

在线不持久化单独布尔：查询时 `now - last_seen_at <= HEARTBEAT_TIMEOUT` ⇒ `online`。

### session_tickets（或仅签名无表 + 消费表）

推荐：**HMAC 签名 JWT 型 ticket 载荷** + **`ticket_consumptions`** 防重放：

载荷：`session_id`、`user_id`、`from_device_id`、`to_device_id`、`nonce`、`exp`  
消费：首次用于后续信令（#2）或本 Issue 提供 `POST /api/v1/sessions/consume-ticket` 可选；**本 Issue 最低要求**：presence 签发；校验函数单测覆盖；**重复校验策略**在 #2 消费点落地前，本 Issue 实现 `ValidateTicket`（验签+未过期），并提供 `TryConsume` 供 #2 调用（内存/DB 一次性）。

## 5. API 行为细则

统一错误体：`{ "code", "message", "trace_id" }`，`code` 见 `contracts/errors/error-codes.md`。

| 接口 | 成功 | 主要失败 |
|---|---|---|
| `POST /register` | `201` + TokenPair | 用户名冲突 `conflict` |
| `POST /login` | `200` + TokenPair；Win 须带 `device_id`，并 upsert 设备行 | 密码错 `unauthorized` |
| `POST /refresh` | `200` 新对；**旧 refresh 立刻 revoke（旋转）** | 无效/已撤 `unauthorized` |
| `POST /change-password` | `204`；**撤销该用户全部 refresh** | 旧密错 `unauthorized` |
| `POST /devices/heartbeat` | `200` `{status:online}`；更新 `last_seen_at` 与元数据 | `unauthorized` |
| `GET /devices` | 同账号设备列表（含计算后的 status） | |
| `GET /devices/{id}/presence` | 在线：`online` + `session_ticket` + `session_id` + `ticket_ttl_sec`；离线：`409` + `device_offline` | 非同账号 `403`/`forbidden` |

Access Token claims（初稿）：`sub=user_id`、`username`、`device_id?`、`client_type?`、`exp`、`iat`、`jti`。

**幂等**：同一 `device_id` 换用户登录 → 绑定到新 `user_id`（并写审计日志）；MVP 允许，文档注明。

## 6. Win 进程模型（本 Issue 落地范围）

与 [`issue-1-ui.md`](./issue-1-ui.md) 一致，采用 **方案 A：用户会话 Agent + 托盘**（Windows SCM Service 无法直接画托盘，真正的 `services.msc` 服务留到后续如需锁屏前自启再做）。

```
┌─────────────────────────────────────────┐
│  agent-win.exe（用户会话）               │
│  - 主界面（登录/改密/状态）               │
│  - 系统托盘（打开界面 / 退出）            │
│  - 后台任务：token 刷新 + 心跳           │
│  - 开机启动：HKCU Run 或 任务计划程序     │
└─────────────────────────────────────────┘
```

| 能力 | Issue #1 |
|---|---|
| 登录后心跳保持 online | 要 |
| 关窗 → 托盘，进程不退 | 要 |
| 托盘退出 → 停心跳、清资源、进程退出 | 要 |
| 开机自启（当前用户登录后） | 要 |
| `services.msc` 系统服务 | 不做（后续优化） |

本地凭证：DPAPI 加密存 refresh/access（或仅 refresh）。

## 7. Mac 控制端（本 Issue）

- UniFFI：`login` / `refresh` / `change_password` / `list_devices` / `get_presence`
- SwiftUI：登录页、设备列表（在线/离线）、点击在线设备先只展示 ticket 获取成功（真正发起远控留 #2）
- `device_id`：Keychain 持久化 UUID

## 8. 状态与时序

### 设备在线

```
heartbeat 成功 → last_seen_at=now → 查询为 online
无心跳超过 TIMEOUT → 查询为 offline（无主动推送；Mac 列表刷新或下次 presence 感知）
```

### 登录（Win）

```
UI 登录 → POST /login → 存 token → 启动 heartbeat loop → 托盘显示「在线」
退出 → 停 loop →（可选 refresh revoke 调不调都行，MVP 可不调）→ 进程结束
```

### presence（Mac）

```
GET presence(target)
  if offline → device_offline
  if other user → forbidden
  if online → 签发 ticket（TTL 60s）返回
```

## 9. 测试计划

### 自动（CI / 本地）

- 注册/登录/错误密码/冲突用户名
- refresh 旋转：旧 refresh 再用不通过
- 改密后 refresh 全废
- 心跳 → online；将超时调短的集成测试 → offline
- presence：在线出 ticket；离线 409；篡改 ticket 校验失败
- 契约向量仍通过；OpenAPI 路径与实现一致（人工抽查 + 必要时加路由表测试）

### 人工

- SQLite 下局域网（或本机）走通注册登录
- Win / Mac UI 对照 [`issue-1-ui.md`](./issue-1-ui.md) 清单
- 改密后旧客户端 refresh 失败需重新登录

## 10. 验收对照（Issue #1 AC）

- [ ] 登录与刷新行为符合上表
- [ ] 心跳与超时离线
- [ ] presence + ticket；离线/无权限错误明确
- [ ] 日志含 `trace_id` / `device_id`
- [ ] Win 托盘壳行为（§6）
- [ ] 单测与 API 集成测试在 CI 绿

## 11. 实现顺序建议

0. **确认 UI 稿** [`issue-1-ui.md`](./issue-1-ui.md)  
1. store（SQLite）+ auth API + 测试  
2. device heartbeat / list / presence + ticket  
3. Rust HTTP 客户端 + FFI  
4. Win UI（按 UI 稿）+ 心跳 + 托盘  
5. Mac SwiftUI（按 UI 稿）  
6. README 补充运行方式与配置  

## 12. 确认进度（已锁定）

| # | 问题 | 结论 |
|---|---|---|
| 1 | Win 进程 + UI | **方案 A**；UI 按 `issue-1-ui.md`（含控制端/被控端区分） |
| 2 | Mac SwiftUI | **必须** |
| 3 | 数据库 | **仅 SQLite**（§3.1） |
| 4 | ticket Consume | **留给 #2** |
| 5 | 连接 UX | 控制端：进度窗 → 成功自动开**远控画面窗**；被控端：**被控提示窗**；无二次确认 |
| 6 | 高保真 | **后续再做** |
| 7 | 角色语义 | 控制端/被控端是角色；v0.1 平台分别为 macOS / Win11，不把 OS 当成角色名 |
