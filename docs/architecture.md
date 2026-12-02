# IRemote v0.1 MVP — 整体技术方案

> 状态：待人工确认后进入分 Issue 详细设计  
> 目标：macOS 13 控制端通过 P2P 远控 Win11 被控端；服务端仅认证 / 在线 / 信令打洞，不做中继。

相关文档：

- 术语表见本文 **附录 A**
- P2P 连通率、失败原因与后续优化：[connectivity.md](./connectivity.md)

## 1. 产品边界

| 项 | v0.1 约定 |
|---|---|
| 控制端 | macOS 13+ |
| 被控端 | Windows 11 |
| 账号 | 同一账号挂多设备（类似 ToDesk） |
| 登录 | 用户名密码自注册、登录、改密；不做找回 |
| 部署 | 公网 VPS 与局域网均可自建同一套服务 |
| 传输 | 纯 P2P；无 TURN / 无中继 |
| 连通性期望 | 同局域网 / 可直连 NAT 下流畅；跨运营商 / CGNAT **允许失败** |
| 画质 | 原分辨率采集，控制端窗口等比缩放；默认 **30 FPS**；同城期望 **<100ms** RTT 观感 |
| 编码 | **仅硬编**（NVENC / QSV / AMF / MediaFoundation）；无硬编则明确失败，不做软编兜底 |
| 安全 | P2P 载荷端到端加密；服务端不可解密媒体/键鼠 |
| 授权 | 同账号登录后可直接控制；无二次确认弹窗 |
| 值守 | 开机自启 + 无人值守接听；Win 端必有托盘界面（见 §6） |
| 休眠 / 关屏 | **v0.1 不做**；后续版本再优化 |

**v0.1 明确不做**：剪贴板、文件传输、音频、RBAC/SSO、TURN、多显示器拼接、休眠唤醒、关闭显示器继续远控、虚拟显示驱动。

## 2. 推荐架构总览

```
┌─────────────────────┐         HTTPS / WSS          ┌──────────────────────────┐
│  macOS Controller   │◄────────────────────────────►│  Signaling Server (Go)   │
│  SwiftUI shell      │  login / presence / signaling │  - Auth + JWT            │
│  + Rust core (FFI)  │  session_ticket / candidates │  - Device presence       │
└──────────┬──────────┘                              │  - Signaling fanout     │
           │                                         │  - STUN(可选同机或旁路)   │
           │  UDP P2P (E2E encrypted)                └──────────────────────────┘
           │  video + input + control                         ▲
           ▼                                                  │
┌─────────────────────┐         HTTPS / WSS                   │
│  Win11 Agent (Rust) │◄──────────────────────────────────────┘
│  Windows Service    │
│  + 必选托盘 / 主界面 │  状态可见、关界面进托盘、托盘退出则停 Service
└─────────────────────┘
```

**数据面与控制面分离：**

- **控制面（经服务端）**：注册登录、心跳在线、发起远控、交换候选、会话票据校验。
- **数据面（端到端 UDP）**：H.264 分片、键鼠事件、关键帧请求、链路保活。服务端不转发、不可解密。

## 3. 各端职责与语言

| 组件 | 语言 | 职责 |
|---|---|---|
| `server/` | Go | 认证、设备注册/心跳、在线状态、WebSocket 信令转发、session_ticket 签发与校验 |
| `crates/iremote-core` | Rust | 协议编解码、错误码、状态机、E2E 密钥协商、分片/重组、日志字段约定 |
| `crates/iremote-net` | Rust | 信令客户端、STUN、打洞、加密 UDP 通道抽象 |
| `crates/iremote-media-win` | Rust | DXGI 采集 + 硬编 + 封包（仅 Win） |
| `crates/iremote-media-mac` | Rust | 解码（VideoToolbox）+ 渲染桥接 |
| `crates/iremote-input` | Rust | 键鼠协议、坐标归一化、Win 注入、Mac 捕获接口 |
| `apps/agent-win` | Rust | 被控端：**Service + 主界面/托盘（必选）**；无人值守 |
| `apps/macos` | SwiftUI + UniFFI/Rust | 控制端 UI：登录、设备列表、远控窗口 |

Monorepo；共享契约放在 `contracts/`（OpenAPI + 二进制帧 schema 文档/测试向量）。

## 4. P2P / 媒体协议选型（推荐）

### 4.1 推荐：**自研轻量 UDP 打洞 + 应用层 E2E**，不用完整 WebRTC 媒体栈

> 无 TURN 时，WebRTC 与自研 STUN+UDP 的 **P2P 连通率天花板接近**；商业远控常中转是为了覆盖打洞失败场景，不是因为「不会 P2P」。详见 [connectivity.md](./connectivity.md)。

| 方案 | 工期 | 与硬编 H.264 契合度 | 无 TURN 的可控性 | 结论 |
|---|---|---|---|---|
| 完整 WebRTC (RTP/SRTP) | 高（注入外置硬编帧、调参复杂） | 中 | 高（ICE 成熟） | 过重，MVP 不划算 |
| 仅 WebRTC DataChannel 传视频 | 中 | 差（SCTP 延迟/拥塞不适配实时视频） | 高 | 不推荐 |
| **STUN + UDP 打洞 + AES-GCM 多路复用** | **中低** | **高** | 中（符合「可直连才成功」） | **采用** |

### 4.2 连通流程（简）

1. 双端登录，Win Agent 心跳维持 `online`，并上报 host / srflx 候选摘要。
2. Mac 查询 presence，获取短效 `session_ticket`（含 `session_id`、ttl、nonce、签名）。
3. 经 WSS 交换 `conn_offer` / `conn_answer` / `candidate`（host + server-reflexive）。
4. 并发打洞与连通性探测；成功后用 **ECDH（X25519）+ session_ticket 绑定** 派生会话密钥；载荷 **AES-256-GCM**。
5. 多路复用逻辑通道：`video` / `input` / `control`（PLI、码率建议、ping）。
6. 超时（建议 12s）未连通 → `failed`，可换新 `session_id` 重试；**绝不回落中继**。

STUN：默认支持配置公共 STUN 与自建；局域网模式可仅用 host 候选。

### 4.3 视频与输入

- Win：DXGI Desktop Duplication → 硬编 H.264（低延迟档）→ 自定义分片（`frame_id` / `frag_*` / `is_keyframe` / `timestamp_ms`）。
- Mac：重组 → VideoToolbox 解码 → 远控窗口等比缩放（留黑边）。
- 输入：归一化坐标 `[0,1]` + Win VK 映射；失焦/断开时清理修饰键，防卡键。

## 5. 服务端（Go）能力切片

- `POST /api/v1/auth/register` | `login` | `refresh` | `change-password`
- `POST /api/v1/devices/heartbeat`（鉴权）
- `GET /api/v1/devices` / `.../presence`（返回在线信息 + `session_ticket`）
- `WSS /api/v1/signaling`：按 `session_id` 转发信令；校验 ticket；不转发媒体
- 存储：MVP 可用 SQLite（单机局域网）或 PostgreSQL（VPS）；用驱动抽象切换
- 配置：一份二进制，通过 env/config 区分 `lan` / `public`

## 6. Win 被控端形态：Service + 界面 / 托盘（v0.1 必做）

不能「装完只有后台服务、用户感知不到状态」。v0.1 约定：

| 能力 | 约定 |
|---|---|
| 进程模型 | **Windows Service**（开机自启、无人值守接听）+ **前台 UI / 系统托盘**（用户可见入口） |
| 主界面 | 登录/改密入口、本机在线状态、基础连接信息；可关闭窗口 |
| 关窗口 | **不退出进程**：最小化到托盘，Service 继续跑 |
| 托盘 | 常驻图标；菜单至少含：打开主界面、退出 |
| 被控提示 | 远控会话建立后，托盘/主界面须明确显示 **「正在被控制」**（及断开后恢复空闲态） |
| 退出 | 托盘「退出」→ **同步停止 Service 并退出全部相关进程**（避免只关 UI 留僵尸服务） |

实现提示（详设阶段再钉）：UI 与 Service 可用命名管道/本地 RPC 同步状态；「退出」走统一 shutdown（停心跳、断 P2P、停 Service、退托盘）。

## 7. 安全模型

- 传输到服务端：TLS（HTTPS/WSS）。
- 密码：服务端单向哈希（如 argon2id）。
- `session_ticket`：短 TTL、单次/有限次消费、服务端签名、防重放 nonce。
- P2P：X25519 握手结果与 ticket/`session_id` 绑定，防中间人（即使信令被观察也无法解密数据面）。
- 无硬编能力：拒绝开播并返回明确错误码。

## 8. 仓库与质量门禁（Phase 0）

```
/
  contracts/           # OpenAPI、帧格式、错误码、测试向量
  docs/                # architecture、各 Issue 详设
  server/              # Go module
  crates/              # Rust workspace
  apps/macos/          # SwiftUI
  apps/agent-win/      # Service + 托盘 UI
  roadmap.md
  .github/workflows/   # fmt / lint / unit / contract tests
```

先合入骨架与 CI，再按 Issue 填肉；Mock 弱网 Harness 与真机清单在功能齐后收口（Issue #5）。

## 9. 关键风险（需在 roadmap 中显式验收）

1. 无 TURN → 部分家庭 CGNAT 必失败（产品文案已接受）。
2. 仅硬编 → 部分 VM/精简核显环境不可用。
3. Mac「Rust + 原生 UI」采用 **SwiftUI 壳 + Rust 核心**，需尽早钉死 UniFFI 边界。
4. Win Service 与托盘的生命周期耦合（退出一致性、登录会话与 Service 会话桌面交互）需在 Issue 详设中写清，避免「托盘退出了服务还在」。

## 10. 与现有 GitHub Issue 映射

| Phase | Issue | 内容 |
|---|---|---|
| 0 | （从 #5 拆出） | Monorepo / contracts / CI 骨架 |
| 1 | #1 | 认证、设备、在线、ticket；Win 托盘壳 + 登录/在线态 |
| 2 | #2 | 信令、打洞、E2E 通道；托盘「正在被控制」状态联动 |
| 3 | #3 | Win 采集硬编发送 |
| 4 | #4 | Mac 解码渲染与键鼠 |
| 5 | #5 | Mock/弱网 Harness、真机联调清单、CI 收口 |

## 11. 后续优化（非 v0.1）

- 休眠 / 联网待机唤醒、Wake-on-LAN
- 关闭物理显示器仍保持采集（含虚拟显示驱动等方案）
- P2P 连通率增强与可选中继：见 [connectivity.md](./connectivity.md)

---

## 附录 A — 术语表（给非 P2P 背景读者）

按阅读本架构时最常碰到的词解释；更完整的连通率讨论见 [connectivity.md](./connectivity.md)。

| 术语 | 一句话 |
|---|---|
| **P2P**（Peer-to-Peer） | 控制端与被控端 **直接传画面/键鼠**，流量不经你们的业务服务器转发。延迟通常更低，但受双方网络环境影响，**不能保证 100% 连上**。 |
| **中继 / Relay** | 两端连不上时，把数据经一台中间服务器转发。连通率高，但占带宽、高峰易卡，也是很多远控 VIP 收费点。v0.1 **不做**。 |
| **NAT** | 路由器/运营商把家里多台设备的「内网 IP」转换成少量「公网侧地址」。外网不能随便主动连进内网设备，所以需要打洞或中继。 |
| **CGNAT** | 运营商级 NAT：你连「家用路由」之外，运营商再套一层 NAT。打洞更难，是家宽 P2P 失败的常见原因。 |
| **打洞（Hole punching）** | 双方先对外「打一声招呼」，在 NAT 上留下允许回来的映射，再尝试互发 UDP，争取直连。 |
| **STUN** | 一套小协议/服务：客户端问公网 STUN 服务器「**我在外面看起来是什么 IP:端口？**」。只做发现，**不转发**音视频。 |
| **TURN**（易与 STUN 混淆；不是 SURN） | 打洞失败时的 **中继服务**：数据经 TURN 服务器转发。WebRTC 里常和 STUN 一起出现；v0.1 **不上 TURN**。 |
| **ICE** | WebRTC 里的连通性框架：收集多种候选地址、成对探测、选出能通的路径；可含 host / STUN / TURN。 |
| **候选（Candidate）** | 一端可用于连通的地址之一。常见：`host`（本机局域网地址）、`srflx`（经 STUN 看到的公网反射地址）、`relay`（TURN 中继地址）。 |
| **host / srflx / relay** | host＝局域网直连首选；srflx＝靠 STUN 辅助的公网侧地址；relay＝走中继。v0.1 只用前两类。 |
| **信令（Signaling）** | 经你们 Go 服务端转发的 **控制消息**（谁要连谁、交换候选、会话票据）。信令很小；**不是**画面中继。 |
| **session_ticket** | 短效「允许发起这次远控」的票据，防未授权乱连。 |
| **E2E 加密** | 画面与键鼠在两端加密，服务端即便看到信令，也 **解不开** 数据面内容。 |
| **UDP / TCP** | UDP 更适合实时低延迟（远控常用）；TCP 更可靠但延迟特性不同。打洞与实时视频主流用 UDP。 |
| **WebRTC** | 浏览器实时音视频整套标准（ICE/STUN/TURN、加密、音视频）。连通能力强（尤其带 TURN），但接外置硬编 H.264 偏重，故 MVP 不用其完整媒体栈。 |
| **H.264 / 硬编** | 视频压缩格式；硬编＝用显卡/核显芯片编码，延迟与占用通常优于纯 CPU 软编。 |
| **DXGI / VideoToolbox** | Win 桌面采集常用接口 / Mac 硬解常用框架。 |
| **PLI / 关键帧（IDR）** | 控制端发现花屏或丢包时，请求被控端立刻发一帧「完整画面」，便于恢复。 |

记忆钩子：

- **STUN** ≈「问问我的公网长相」（不传画面）
- **TURN** ≈ 「连不上就让我帮你转发」（传画面，费带宽）
- **信令服务器** ≈ 「帮你们交换电话号码」
- **P2P 成功** ≈ 「交换完号码后自己打电话」；失败才需要 TURN/中继
