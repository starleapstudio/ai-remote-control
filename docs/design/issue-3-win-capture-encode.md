# Issue #3 详设 — Win11 采集与硬编发送

> Issue：https://github.com/starleapstudio/ai-remote-control/issues/3  
> 开发：`dev` · 提交：`feat: #3 ...`  
> 状态：**已确认（18B / BE）并实现；真机 DXGI/MF 已接线**（人工联调延后至 MVP 统一测试）  
> 前置：#2 数据面通道可用（`video` / `control`）  
> 说明：否决云端 PR #6 的 36B/LE 草案；线上明文头固定 **18 字节大端**，`session_id` 不进分片头。

## 1. 目标与范围

### In Scope

- DXGI Desktop Duplication 采集抽象（真机 Win11；CI 用 Mock）
- **仅硬编** H.264：探测 Media Foundation / 厂商硬编；无硬编 → `no_hw_encoder`，**绝不**回落软编
- 视频分片封包 / 拆包（`frame_id` / `frag_*` / `is_keyframe` / `timestamp_ms`）
- 默认 **30 FPS** 档；可切换码率档位
- 控制信道 **PLI / 请求关键帧** 策略（冷却、强制 IDR）
- 采集→编码→分片→`DataChannel::send_video_packet` 管线；接通后由被控端启动

### Out of Scope

- Mac 解码渲染与键鼠（#4）
- 多显示器拼接、音频、虚拟显示
- 休眠 / 关屏继续远控
- 自适应拥塞的完整算法（本 Issue 只做档位 + 手动/PLI）

## 2. 模块

| 路径 | 职责 |
|---|---|
| `crates/iremote-core` | 视频分片二进制编解码、拆包重组辅助、控制消息（PLI）编解码 |
| `crates/iremote-media-win` | 采集/硬编 trait、档位策略、管线、Win 真身（`cfg(windows)`）、Mock |
| `crates/iremote-net` | 已有 `ChannelType::Video` / `Control`；本 Issue 只消费 `DataChannel` |
| `apps/agent-win` | 会话 `connected` 后启动/停止管线钩子 |
| `contracts/media/video-fragment.md` | 钉死 MTU 与线上二进制头 |

## 3. 线上分片格式（v1）

加密前明文（经 `video` 信道 seal）：

| 偏移 | 字段 | 类型 | 说明 |
|---|---|---|---|
| 0 | `version` | u8 | `1` |
| 1 | `flags` | u8 | bit0=`is_keyframe`；其余保留 0 |
| 2 | `frame_id` | u32 BE | 帧序号 |
| 6 | `frag_index` | u16 BE | 从 0 |
| 8 | `frag_total` | u16 BE | ≥1 |
| 10 | `timestamp_ms` | u64 BE | 采集侧单调时钟毫秒 |
| 18 | `payload` | bytes | Annex-B 码流片段 |

- `session_id` **不**重复写入分片头：已绑定 E2E AAD / 会话上下文。
- **明文 MTU**：单片明文总长 ≤ **1200** 字节（含 18 字节头）→ 单片 `payload` ≤ **1182**。
- 缺片 / `frag_total` 不一致 / version≠1 → 丢弃整帧；可发 PLI。

## 4. 控制消息（PLI）

`control` 信道明文（最小 JSON 或定长二进制；本 Issue 用定长便于单测）：

| 字段 | 说明 |
|---|---|
| `version` | u8 = 1 |
| `msg_type` | u8：`1` = request_keyframe (PLI) |
| `frame_hint` | u32 BE：可选，丢失的 `frame_id`（0=未知） |

策略：

- 收齐失败或解码侧请求 → 发 PLI
- 发送冷却默认 **500ms**，冷却内合并为一次
- 编码器侧收到 PLI → 下一帧强制 IDR

## 5. 画质档位

| 档位 | FPS | 目标码率 | 说明 |
|---|---|---|---|
| `Low` | 15 | 2 Mbps | 弱网 / 手动降档 |
| `Medium` | 30 | 6 Mbps | **默认** |
| `High` | 30 | 12 Mbps | 局域网 |

切换档位时下一关键帧起生效；可不中断管线。

## 6. 硬编探测

顺序（Win）：

1. 枚举 Media Foundation H.264 **Hardware** MFT
2. （可选后续）NVENC / QSV / AMF 专用路径

全部失败 → `ErrorCode::NoHwEncoder`（`no_hw_encoder`）。  
非 Windows 构建：同样返回该错误（平台不支持），保证 API 稳定。

## 7. 管线生命周期

```
Connected → probe_hw_encoder → open capture → encode loop @ tier.fps
         → fragment → send_video_packet
PLI / tier change ← control / API
Disconnected / stop → 释放 DXGI / encoder
```

统计日志字段（可读即可）：`capture_ms`、`encode_ms`、`bytes_out`、`frame_id`、`keyframes`。

## 8. 测试策略

| 测试 | 环境 |
|---|---|
| 封包/拆包、分片边界、关键帧 flag | 全平台单测 |
| 档位与 PLI 冷却 | 全平台单测 |
| `probe` 无硬编错误码 | 全平台；Win 真机另人工 |
| Mock 采集→编码→分片→MemoryPipe | 全平台集成测 |
| 真 DXGI+硬编 | `#[ignore]` 或仅 `cfg(windows)`，CI 跳过 |

## 9. 非目标确认

不做软编兜底；不做 TURN；不解码（#4）。
