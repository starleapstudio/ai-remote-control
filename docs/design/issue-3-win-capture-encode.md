# Issue #3 详设 — Win11 屏幕采集与低延迟硬编发送

> 分支：`cursor/issue-3-win-capture-encode-ace5`（对齐 Issue 建议名 `feat/issue-sub3-win-capture-encode`）  
> 状态：**详设待人工确认**（确认前不进行大规模实现）  
> 依据：GitHub Issue #3、`docs/architecture.md`、`roadmap.md` Phase 3、`contracts/media/video-fragment.md`  
> 前置：Phase 0 骨架已在 `chore/phase0-monorepo-ci`；Issue #2 通道抽象可先以 trait/mock 对接，本 Issue **不实现**打洞/加密。

## 1. 目标与非目标

### 目标

在 Windows 11 被控端落地：

1. 桌面帧采集（默认主显示器；可指定索引；分辨率/DPI/无新帧/锁屏类场景可重建或安全等待）。
2. **仅硬编** H.264 低延迟编码（无硬编 → 明确失败 `no_hw_encoder`，**禁止软编兜底**）。
3. 自定义分片封包（`frame_id` / `frag_*` / `is_keyframe` / `timestamp_ms`），经已建立的 P2P `video` 逻辑信道发送。
4. 基础画质档位与弱网/丢包反馈下的降档 / 强制 IDR。
5. 可 Mock 的采集/编码接口 + 封包拆包与策略单测；CI 可跑的跨平台部分在 Ubuntu 全绿。

### 非目标（Out of Scope）

- 系统音频 / 麦克风
- HDR 精确色域映射、多显示器拼接、画质滤镜
- 休眠唤醒、关屏后继续采集、虚拟显示驱动
- TURN / 中继、完整 WebRTC 媒体栈
- macOS 解码渲染（Issue #4）
- 真实 P2P 加密与打洞（Issue #2）；本 Issue 只产出「待 `SendVideoPacket` 的明文分片」与 `control` 侧 PLI 处理钩子

## 2. 模块边界

```
apps/agent-win
    └─ 调用 media pipeline（本 Issue 提供库 API；Agent 集成可仅挂 stub 入口）

crates/iremote-media-win          # Win 专用：DXGI 采集 + 硬编 + 管线编排
    ├─ capture::DesktopCapturer   # Init / CaptureFrame / Release
    ├─ encode::HwEncoder          # 硬编探测与编码
    └─ pipeline::CaptureEncodePipeline

crates/iremote-core               # 跨平台：分片编解码、画质档位、PLI 策略、指标结构
    ├─ media::fragment            # VideoFragmentHeader 二进制编解码
    ├─ media::packetizer          # 按 MTU 切分 / 重组辅助（重组消费在 #4）
    ├─ media::quality             # 档位表 + 自适应策略（纯逻辑）
    └─ media::stats               # 采集/编码/发送统计字段

crates/iremote-net                # 仅依赖 DataChannel::send_video_packet（#2 落地）
                                  # Issue #3 测试用 NullChannel / 内存 sink
```

**原则**：凡不依赖 Win API 的协议与策略放进 `iremote-core`，保证 Linux CI 可测；Win 真机路径放 `iremote-media-win`，无 GPU/非 Windows 上 `#[ignore]` 或 `cfg(windows)`。

## 3. 数据流

```
DXGI Desktop Duplication
        │ RawFrame { width, height, stride, format=Bgra8, pts_ms, is_black/timeout }
        ▼
HwEncoder (MF / vendor path)  ←── QualityController (bitrate_kbps, fps, force_idr)
        │ EncodedAccessUnit { annex_b or avcc NAL blob, is_keyframe, pts_ms }
        ▼
packetize(session_id, frame_id, mtu) → Vec<VideoFragment>
        ▼
DataChannel.send_video_packet(fragment_bytes)   // Issue #2 加密封装之外的明文逻辑帧
```

控制面反馈（来自 Mac，经 `control` 信道，Issue #2 定义传输；本 Issue 定义语义）：

| 控制消息 | 语义 | 管线动作 |
|---|---|---|
| `pli` / `request_keyframe` | 丢包/花屏，需关键帧 | 下一帧 `force_idr=true` |
| `suggest_bitrate_kbps` | 弱网建议码率 | 夹到档位表后 `SetBitrate`；可伴随降 FPS |
| `suggest_fps` | 可选 | 调整采集/编码目标帧率 |

## 4. 采集器接口

```rust
/// 跨测试可用的采集抽象（Win 实现 + Mock）。
pub trait FrameCapturer {
    fn init(&mut self, display_index: u32) -> Result<(), MediaError>;
    /// timeout_ms 内无新帧：返回 Ok(CaptureOutcome::Timeout) 或 BlackFrame（锁屏策略见下），不 panic。
    fn capture_frame(&mut self, timeout_ms: u32) -> Result<CaptureOutcome, MediaError>;
    fn release(&mut self);
}

pub enum CaptureOutcome {
    Frame(RawFrame),
    /// DXGI 返回超时/无更新：调用方可跳过编码或按策略重复上一关键策略（v0.1：跳过本 tick）。
    Timeout,
    /// 显示模式变化等：调用方必须 Release + Init 重建后继续。
    RecreateRequired { reason: RecreateReason },
}

pub struct RawFrame {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: PixelFormat, // v0.1: Bgra8
    pub pts_ms: u64,
    pub bytes: bytes::Bytes, // CPU 可读；硬编路径可后续加 GPU texture handle 扩展，但 v0.1 API 以 CPU 缓冲为准以便 Mock
}
```

### 4.1 显示器选择

- `display_index == 0`：主显示器（系统 primary）。
- `display_index >= 1`：按枚举顺序的第 N 个输出；越界 → `invalid_request`。
- v0.1 **不**做多路同时采集。

### 4.2 异常与重建

| 场景 | 行为 |
|---|---|
| 分辨率 / 刷新率 / 显示拓扑变化 | `RecreateRequired`；上层重建 DXGI + **重建编码器**（尺寸可能变）并强制下一帧 IDR |
| DPI 变化 | 随 DXGI 模式变化处理；输出仍为像素尺寸 |
| 锁屏 / 会话切换导致 Access Lost | `RecreateRequired`；短暂失败可重试 Init；持续失败向上报错但不崩溃 |
| 无新帧（桌面静止） | `Timeout`：本 tick 不编码，统计 `capture_timeouts++` |
| 黑帧（可选探测） | 仍编码，标记普通帧；不特殊过滤（避免误判） |

### 4.3 实现选型（Win）

- **首选**：DXGI Desktop Duplication API（`IDXGIOutputDuplication`）。
- 采集线程与编码线程分离（有界队列，深度建议 1–2 帧，积压则丢最旧非参考意图帧 / 跳过采集 tick），保证低延迟。

## 5. 编码与封包

### 5.1 编码器接口

```rust
pub trait VideoEncoder {
    fn open(&mut self, cfg: EncoderConfig) -> Result<(), MediaError>;
    fn encode(&mut self, frame: &RawFrame, opts: EncodeOptions) -> Result<Vec<EncodedAu>, MediaError>;
    fn request_idr(&mut self);
    fn set_bitrate_kbps(&mut self, kbps: u32) -> Result<(), MediaError>;
    fn set_fps(&mut self, fps: u32) -> Result<(), MediaError>;
    fn close(&mut self);
}

pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub keyframe_interval_frames: u32, // 默认 60（约 2s@30fps）；PLI 可提前
}

pub struct EncodeOptions {
    pub force_idr: bool,
    pub pts_ms: u64,
}
```

### 5.2 硬编探测顺序（v0.1）

1. 枚举 Media Foundation / 厂商编码器：NVENC → AMF → QSV → 其它 MF H.264 hardware MFT。
2. 打开失败或仅软件 MFT → **`MediaError::NoHwEncoder`**（映射 `no_hw_encoder`）。
3. 低延迟偏好：Baseline / Constrained Baseline；`LowLatency` / `CABAC off` 等按 API 能力尽力设置；GOP 短、禁用 B 帧。

输出码流：**Annex-B**（起始码分隔 NAL），便于分片与 Issue #4 VideoToolbox 接入；若硬编默认 AVCC，在封包前转换为 Annex-B。

### 5.3 管线一站式 API（Issue 契约对齐）

```rust
/// EncodeAndPacketize(raw_frame, target_bitrate_kbps, force_idr) → packets
fn encode_and_packetize(
    encoder: &mut dyn VideoEncoder,
    packetizer: &FragmentPacketizer,
    session_id: &[u8; 16],
    frame_id: u32,
    raw: &RawFrame,
    target_bitrate_kbps: u32,
    force_idr: bool,
) -> Result<Vec<Vec<u8>>, MediaError>;
```

## 6. 视频分片二进制契约

逻辑字段见 `contracts/media/video-fragment.md`。本详设钉死 **v0.1 wire format（加密前明文）**：

### 6.1 固定头（小端）

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | `version` | `1` |
| 1 | 1 | `flags` | bit0 = `is_keyframe`；其余保留 0 |
| 2 | 2 | `header_len` | 含本字段之后到 payload 前的可变区长度；v0.1 固定布局下为 `28` |
| 4 | 16 | `session_id` | 16 字节二进制（与信令 session 绑定；字符串 session 在 #2 映射为 16B id） |
| 20 | 4 | `frame_id` | u32 LE |
| 24 | 2 | `frag_index` | u16 LE，从 0 |
| 26 | 2 | `frag_total` | u16 LE，≥1 |
| 28 | 8 | `timestamp_ms` | u64 LE |
| 36 | N | `payload` | 本分片码流字节 |

总固定头长度：**36 字节**（`header_len` 语义：从 offset 4 起算 32 字节 → 文档与实现以「总头 36B」为准；编解码单测锁死）。

> 实现约定（写入契约）：`version(1) + flags(1) + reserved_u16(2) + session_id(16) + frame_id(4) + frag_index(2) + frag_total(2) + timestamp_ms(8) = 36`。不使用可变 `header_len`，避免歧义。`reserved_u16` 必须为 0。

### 6.2 MTU / 安全载荷

Issue #2 尚未钉死链路 MTU。Issue #3 **暂定**：

- `MAX_VIDEO_PACKET_BYTES = 1200`（含 36B 头 → **payload ≤ 1164**）
- 常量放在 `iremote-core::media::packetizer::MAX_VIDEO_PACKET_BYTES`，#2 若调整加密开销，只改常量与契约，不改字段布局

分片规则：

- 按 payload 上限顺序切分 Annex-B 字节流；**不在 NAL 中间做特殊对齐要求**（接收端按帧重组后再喂解码器）。
- `frag_total` 必须准确；`frag_index ∈ [0, frag_total)`。
- 单帧 `frag_total` 上限：`4096`（防御异常巨帧）；超出 → 丢弃该帧并打错误日志 + 请求下一帧 IDR。

### 6.3 重组（供 #4，本 Issue 提供库函数）

`reassemble(fragments) -> Option<FrameBlob>`：

- 同一 `frame_id` 收齐且无缺口 → 拼接
- 缺片 / `session_id` 不符 / version 不符 → `None`（调用方发 PLI）

## 7. 画质档位与自适应

### 7.1 预设档位

| Tier | 名称 | 目标 FPS | 目标码率 | 备注 |
|---|---|---|---|---|
| 0 | `low` | 15 | 1500 kbps | 弱网 |
| 1 | `medium` | 30 | 4000 kbps | **默认** |
| 2 | `high` | 30 | 8000 kbps | 同局域网 |

分辨率：v0.1 **保持采集原分辨率**，不在发送端缩放（控制端窗口缩放属 #4）。

### 7.2 策略（纯逻辑，单测覆盖）

输入信号：

- 发送侧：`send_queue_depth`、`encode_latency_ms` 滑动窗口
- 对端：`pli` 计数、`suggest_bitrate_kbps`

动作：

1. `pli` → 立即 `force_idr`；连续 PLI（如 3 次 / 2s）→ 降一档。
2. `send_queue_depth > 2` → 降码率 20%（不低于档位下限）或降一档；可降 FPS 至档位 FPS。
3. 恢复：队列空且 5s 无 PLI → 尝试升一档（迟滞，避免震荡）。
4. 外部 `SetTier(tier)` 立即生效，并 `force_idr`。

## 8. 错误码

沿用 `contracts/errors/error-codes.md`，本 Issue 使用：

| code | 场景 |
|---|---|
| `no_hw_encoder` | 探测/打开硬编失败 |
| `invalid_request` | 非法 display_index、档位、空帧等 |
| `internal_error` | DXGI/MF 未预期失败（日志带 Win HRESULT） |

可选新增（若确认需要再改契约）：

| code | 建议 | 默认方案 |
|---|---|---|
| `capture_reinit_failed` | 多次重建采集失败 | **暂不新增**：用 `internal_error` + 结构化 `reason=capture_reinit_failed` 字段 |

## 9. 日志与指标

结构化字段（日志 / 内部 `PipelineStats`）：

| 字段 | 说明 |
|---|---|
| `capture_ms` | 单次 CaptureFrame 耗时 |
| `encode_ms` | 单次 encode 耗时 |
| `packetize_ms` | 封包耗时 |
| `fps_out` | 近 1s 成功发送帧数 |
| `bitrate_out_kbps` | 近 1s 载荷字节换算 |
| `frames_dropped` | 主动丢弃/跳过 |
| `capture_timeouts` | 无新帧次数 |
| `pli_received` | 收到关键帧请求次数 |
| `idr_sent` | 发出的关键帧数 |
| `recreates` | 采集/编码重建次数 |
| `trace_id` / `session_id` / `device_id` | 与全局日志约定对齐 |

## 10. 测试计划

### 10.1 自动（CI / Ubuntu）

| 用例 | 位置 |
|---|---|
| 分片头 encode/decode 边界、flags、端序 | `iremote-core` |
| 按 MTU 切分：`frag_total`、单包 ≤ 1200、往返重组 | `iremote-core` |
| 缺片重组失败 | `iremote-core` |
| 档位表与 PLI/队列触发的升降档、force_idr | `iremote-core` |
| Mock capturer + Mock encoder 管线：`EncodeAndPacketize` 输出可重组 | `iremote-media-win`（非 Windows 也可编 Mock）或 `iremote-core` 集成测 |
| 无硬编探测（非 Windows）返回明确错误 | `iremote-media-win` |
| 契约向量：`video-fragment-logical.json` + 新增 binary hex 向量 | `scripts/check_contracts.py` / core 测试 |

### 10.2 集成（Windows，可 `#[ignore]` 于 CI）

```text
cargo test -p iremote-media-win --features hw-tests -- --ignored
```

- 真机：连续采集 N 分钟无句柄泄漏（人工 + 可选测试钩子计数）
- 改分辨率后重建成功
- 输出 Annex-B 可被 `ffmpeg -f h264` 或 VideoToolbox 试解（人工）

### 10.3 建议本地命令（实现后写入 README）

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 scripts/check_contracts.py
# Windows + GPU:
cargo test -p iremote-media-win --features hw-tests -- --ignored
```

## 11. 实现切片（确认后的提交顺序）

1. **契约**：更新 `contracts/media/video-fragment.md` + binary test vector。  
2. **`iremote-core`**：`fragment` / `packetizer` / `quality` / `stats` + 单测。  
3. **`iremote-media-win`**：trait + Mock 管线 + 非 Win 探测错误；`cfg(windows)` 下 DXGI/MF 骨架。  
4. **Windows 硬编路径**与 `#[ignore]` 集成测。  
5. **文档**：README 测试命令；`roadmap.md` Phase 3 自动项勾选。

## 12. 与 Issue #2 / #4 的接口冻结点

| 依赖方 | 本 Issue 提供 | 等待对方 |
|---|---|---|
| #2 | 明文 `Vec<u8>` 分片；`MAX_VIDEO_PACKET_BYTES` | `DataChannel::send_video_packet`；`control` 上 PLI/码率建议的解码入口 |
| #4 | Annex-B + 准确 `is_keyframe`；`reassemble` API | 解码渲染、缺片发 PLI |

## 13. 验收标准映射

| Issue #3 AC | 详设落点 |
|---|---|
| 桌面采集稳定性 / 分辨率变化重建 | §4 + Win 集成测 + 人工 |
| 可解码 H.264、关键帧标记、MTU 分片 | §5–§6 + 单测 + 人工 ffmpeg |
| 档位与丢包恢复（IDR） | §7 + 策略单测 + 人工 |
| 日志与测试 | §9–§10 |

## 14. 待人工确认项（请勾选/批注）

- [ ] **Wire 头 36B 小端布局**与 `MAX_VIDEO_PACKET_BYTES=1200` 是否采纳（#2 加密开销预留是否够）
- [ ] **session_id 固定 16 字节**：信令侧字符串如何稳定映射（ULID/UUID bytes）由 #2 确认；#3 只当不透明 16B
- [ ] 硬编探测顺序 NVENC → AMF → QSV → 其它 MF 是否接受
- [ ] 默认档 `medium` 30fps / 4Mbps；三档表数值是否调整
- [ ] v0.1 采集输出坚持 **CPU Bgra8**（实现简单、易 Mock）；允许后续加 GPU zero-copy 扩展但不进本 Issue
- [ ] 锁屏/Access Lost：重建重试策略（次数/间隔）是否需产品文案
- [ ] 确认本详设后，再在同分支大规模实现（或新开实现提交）

---

**请确认本文后回复「确认 Issue #3 详设」或批注修改点。** 确认前代理仅维护契约/文档对齐，不合并大规模 Win DXGI/MF 实现。
