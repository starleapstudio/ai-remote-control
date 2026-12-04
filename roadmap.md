# IRemote v0.1 MVP Roadmap

> 依据：`docs/architecture.md` + GitHub Issues #1–#5  
> 工作方式：详设 → 在 **`dev`** 上实现 + **自动化测试** → 人工验收 **延后到 MVP 统一联调**（仅真机/NAT 等必须人工项）  
> 分支：日常开发与提交统一在 **`dev`**  
> 提交格式：`feat: #<issue-id> <简述>`（例：`feat: #1 实现登录与设备心跳`）
## 总验收（Release v0.1）

**自动**

- [ ] 主线 CI 全绿（格式化、静态检查、单元/契约/关键集成测试）
- [ ] 核心路径具备自动化覆盖：注册登录、心跳在线、ticket、信令状态机、分片重组、键码/坐标映射、E2E 加密帧往返（可用回环/Mock）

**人工**

- [ ] 公网 VPS 与纯局域网两种部署均可完成：注册 → 登录 → Win 显示在线 → Mac 发起远控
- [ ] 同局域网或可直连 NAT 下：约 30 FPS 画面 + 键鼠可用；同城有线环境体感延迟接近 <100ms 目标
- [ ] 打洞失败时明确失败/可重试，无中继回落
- [ ] 同账号无人值守可直接控制；Agent 开机自启
- [ ] Win：主界面可关到托盘；托盘能看出空闲 / **正在被控制**；托盘退出后 Service 与相关进程均退出
- [ ] 已知限制已写入文档：CGNAT/对称 NAT、无硬编；休眠唤醒与关屏明确为后续版本

---

## Phase 0 — Monorepo 骨架、契约与 CI（从 #5 前置）

**目标**：可编译的空舱 + 统一契约 + PR 门禁，不实现业务逻辑。

**提交**：`feat: #5 monorepo 骨架、契约与 CI 门禁`（在 `dev`）

### Checklist — 自动

- [x] Go module `server/` 与 Rust workspace `crates/` 可 `build`
- [x] `contracts/` 含：OpenAPI 初稿、错误码表、信令/媒体/输入消息字段、测试向量目录
- [x] CI：PR 触发 `go test` / `cargo test` / fmt / clippy（或等价）/ 契约冒烟
- [x] README 补充：仓库结构、本地启动占位说明

### Checklist — 人工

- [x] 确认目录结构与 UniFFI（Mac）边界文件位置（`crates/iremote-ffi` + `apps/macos`）
- [x] 确认 `apps/agent-win` 中 Service / 托盘进程划分占位（Phase 0 仅为可编译 stub；真身见 #1 详设）
- [x] 确认 CI 所需 runner（当前 Ubuntu；Win 真机/自托管 runner 延后）
- [x] Phase 0 已在 `dev`；Issue #1 详设见 `docs/design/issue-1-auth-presence.md`

### 退出标准

骨架合入；后续 Issue 不得随意改公共契约字段（改契约需同步测试向量）。

---

## Phase 1 — Issue #1 账号认证、设备注册与在线状态

**开发分支**：`dev`  
**详设**：`docs/design/issue-1-auth-presence.md` + UI：`docs/design/issue-1-ui.md`（**功能已落地，人工延后**）  
**提交格式示例**：`feat: #1 实现注册登录与设备心跳`  
**UX 备注**：角色=控制端/被控端（平台分别为 macOS/Win11）；控制端含进度窗+远控画面窗；被控端含被控提示窗（跨 #1/#2/#4）

### Checklist — 自动

- [x] 注册 / 登录 / refresh / 改密 API 单测与集成测试通过
- [x] 非法/过期/篡改 token → `401` + 稳定错误码
- [x] 心跳更新 `online`；停跳超过阈值 → `offline`
- [x] presence：在线返回 `session_ticket`；离线/无权限有明确错误；过期或已消费 ticket 拒绝
- [x] 关键路径带 `trace_id` / `device_id` 结构化日志字段

### Checklist — 人工

- [ ] 局域网 SQLite 与 VPS（Postgres 或同引擎）各走通一遍注册登录
- [ ] Mac 能登录并查询设备在线状态
- [ ] Win：主界面可登录；关闭窗口后托盘仍在；本机在线状态可见
- [ ] Win：托盘「退出」后 Service/相关进程不再残留
- [ ] 改密后旧 refresh 失效策略符合详设

### 退出标准

Issue #1 Acceptance Criteria 全部勾选；契约中 auth/presence 字段冻结；Win 托盘壳可用。

---

## Phase 2 — Issue #2 信令、P2P 打洞与 E2E 通道

**开发分支**：`dev`  
**详设**：`docs/design/issue-2-p2p-signaling.md`  
**提交格式示例**：`feat: #2 ...`

### Checklist — 自动

- [x] 信令编解码与状态机单测：`idle→authenticating→signaling→punching→connected|failed|disconnected`
- [x] 无效 ticket / 乱序重复信令不导致死锁（幂等/丢弃）
- [x] 本地回环或双进程模拟：打洞成功后双向收发 AES-GCM 载荷
- [x] 超时失败错误码与重连（新 `session_id`）单测
- [x] 静默超时 → `disconnected` 并释放资源

### Checklist — 人工

- [ ] 同局域网 host 候选建连成功
- [ ] 经 STUN 的常见家宽 NAT（至少一种）建连成功或失败原因可读
- [ ] 确认服务端日志中**无**媒体/键鼠明文
- [ ] Win 托盘/主界面在 `connected` 显示「正在被控制」，断开后恢复空闲态

### 退出标准

Issue #2 AC 勾选；`SendVideoPacket` / `SendInputPacket` 通道抽象可用（可先传 dummy）。

---

## Phase 3 — Issue #3 Win11 采集与硬编发送

**开发分支**：`dev`  
**详设**：`docs/design/issue-3-win-capture-encode.md`（**已确认 18B/BE，功能已落地，人工延后**）  
**提交格式示例**：`feat: #3 ...`

### Checklist — 自动

- [x] 封包/拆包、关键帧标记、分片边界单测
- [x] 码率/帧率档位与「请求关键帧」策略单测
- [x] 无可用硬编时返回明确错误（不静默软编）
- [x] 采集-编码管线集成测试（CI 允许 `ignore` 无 GPU 环境，但本地/自托管 runner 需跑）

### Checklist — 人工

- [ ] 真机：连续采集无泄漏；改分辨率后能恢复
- [ ] 默认 30 FPS 档可维持；控制端（或抓包工具）可解出 H.264
- [ ] 丢包/强制 IDR 后花屏恢复可接受
- [ ] 记录采集/编码耗时与发送统计日志可读

### 退出标准

Issue #3 AC 勾选；输出码流可被 Phase 4 解码器消费。

---

## Phase 4 — Issue #4 macOS 解码渲染与键鼠 ↔ Win 注入

**开发分支**：`dev`  
**详设**：`docs/design/issue-4-mac-decode-input.md`（**已确认并实现，人工延后**）  
**提交格式示例**：`feat: #4 ...`

### Checklist — 自动

- [x] 分片重组、坏包丢帧、坐标映射、键码转换单测
- [x] 输入协议编解码与 seq 处理测试通过

### Checklist — 人工

- [ ] Mac 远控窗口稳定出画；缩放后点击落点准确
- [ ] 常用键盘与组合键生效；失焦/断开无卡键
- [ ] 状态栏/简报：连接状态、FPS/延迟可见
- [ ] 键位映射表与「不支持热键」说明入库

### 退出标准

Issue #4 AC 勾选；打通「登录→在线→打洞→出画→键鼠」主路径（可仍缺完整 Mock 弱网）。

---

## Phase 5 — Issue #5 测试基线收口、Mock/弱网与真机清单

**开发分支**：`dev`  
**详设**：`docs/design/issue-5-e2e-harness.md`（待写；骨架部分已由 `feat: #5` 完成）  
**提交格式示例**：`feat: #5 ...`

### Checklist — 自动

- [ ] Mock 信令 + 可配置延迟/丢包/打洞失败的 harness
- [ ] CI 门禁覆盖认证、ticket、状态机、分片、键鼠映射等核心用例
- [ ] 冒烟脚本（能在文档所述环境下执行）覆盖主路径关键步骤

### Checklist — 人工

- [ ] 按《真机联调清单》完成：建连、画面、点击、键盘、断开重连、Win 托盘状态与退出一致性
- [ ] 发布说明：支持的 NAT/硬编场景；明确 **休眠唤醒 / 关屏远控为后续版本**
- [ ] 满足本文「总验收」后打 `v0.1.0` tag

### 退出标准

Issue #5 AC 勾选；发布说明与总验收一致。

---

## 阶段依赖关系

```
Phase 0 ──► Phase 1 ──► Phase 2 ──► Phase 3 ──┐
                                      │         ├──► Phase 4 ──► Phase 5 ──► v0.1
                                      └─────────┘
```

- Phase 3 与 Phase 4 在通道抽象稳定后可短重叠，但 **合入顺序建议 3 再 4**（先有可解码码流）。
- 任一阶段不得扩大范围吞并 Out of Scope（中继、软编、剪贴板、休眠/关屏等）。

## 每阶段固定流程（人工门禁）

1. 在 `dev` 上编写该 Issue `docs/design/issue-N-*.md`  
2. **你确认详设**（含文末待定问题）  
3. 在 `dev` 实现 + 单测/集成测试 + 静态检查；提交信息：`feat: #<id> ...`  
4. 输出：变更摘要、测试结果、未覆盖/需真机项  
5. 更新本 roadmap 勾选 → 开下一阶段详设；需要时再合入 `main`

## 明确延后（不进 v0.1 checklist）

- 休眠 / 联网待机唤醒、Wake-on-LAN  
- 关闭显示器仍保持桌面采集（含虚拟显示驱动）
- P2P 连通率增强（IPv6 / UPnP / TURN 中继等）：见 [`docs/connectivity.md`](docs/connectivity.md)
