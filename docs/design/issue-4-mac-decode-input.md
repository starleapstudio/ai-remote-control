# Issue #4 详设 — macOS 解码渲染与键鼠 ↔ Win 注入

> Issue：https://github.com/starleapstudio/ai-remote-control/issues/4  
> 开发：`dev` · 提交：`feat: #4 ...`  
> 状态：**已实现；真机 VideoToolbox 已接线**（人工联调延后至 MVP 统一测试）  
> 前置：#2 数据面、#3 分片/发送（18B/BE）

## 1. 目标与范围

### In Scope

- 控制端收 `video` 分片 → 重组 → 解码 → 远控窗等比留黑边渲染
- 缺片/坏包丢帧 + 发 PLI；状态栏展示连接 / FPS / 延迟简报
- 远控窗内捕获鼠标（move/down/up/wheel）与键盘（down/up），归一化坐标 + Win VK 映射后经 `input` 信道发送
- 被控端解析 input 并注入（Win `SendInput`；CI 用 Mock）
- 失焦 / 断开时清理按下键，防卡键
- 键位映射表与 v0.1 不支持热键说明

### Out of Scope

- 剪贴板、文件拖拽、多点触控、UAC 提权会话注入
- SwiftUI / UniFFI 完整远控窗（v0.1 以 `apps/controller` egui 为准）
- 完整 VideoToolbox 真机硬解联调（库内抽象 + Mock；`#[ignore]` 真机测）

## 2. 模块

| 路径 | 职责 |
|---|---|
| `crates/iremote-core` | 分片重组缓冲 `FragmentAssembler`（跨端） |
| `crates/iremote-input` | 输入 JSON 契约、坐标映射、VK 映射、注入 trait、Mock / Win |
| `crates/iremote-media-mac` | 解码 trait、Mock 解码、接收会话辅助 |
| `apps/controller` | 保留会话、远控窗、捕获键鼠、出画 |
| `apps/agent-win` | 收 input 并注入；与采集管线同会话循环 |
| `docs/keymap.md` | macOS ↔ Win VK 对照与限制 |

## 3. 输入线上格式（v0.1）

明文 JSON（UTF-8），经 `input` 信道 seal。与 `contracts/input/input-events.md` 对齐，`kind` 作 tag：

**鼠标**

```json
{"kind":"mouse","seq":10,"timestamp_ms":1733126400200,"type":"move","norm_x":0.5,"norm_y":0.5}
```

**键盘**

```json
{"kind":"keyboard","seq":11,"timestamp_ms":...,"type":"key_down","platform_keycode":0,"mapped_vk":65,"modifiers":0}
```

修饰键掩码：`bit0=Shift bit1=Ctrl bit2=Alt bit3=Meta`。

## 4. 坐标

1. 远控窗客户区 → **letterbox 内容矩形**（相对视频宽高比）  
2. 落在黑边外的点击 **丢弃**（不发包）  
3. 内容区 → `norm_x/y ∈ [0,1]`  
4. 被控端：`pixel = (norm * screen_w/h)`，再注入

## 5. 解码与 PLI

```
UDP video frag → FragmentAssembler → bitstream
                ↓ incomplete
              send PLI (control)
                ↓ complete
              VideoDecoder::decode → RGBA → UI texture
```

Mock 解码器消费 #3 Mock 编码器的伪 Annex-B，产出可测色块；不引入软解真 H.264 依赖。

## 6. 防卡键

- 控制端：viewport 失焦 / 关闭远控 / 断开 → 对所有 tracked pressed keys 发 `key_up`，并 `release_all` 本地集合  
- 被控端：会话结束 `injector.release_all()`

## 7. 测试

| 用例 | 位置 |
|---|---|
| 输入 JSON ↔ 契约向量 | `iremote-input` |
| 坐标 letterbox / clamp | `iremote-input` |
| mac keycode → VK | `iremote-input` |
| 分片缓冲缺片丢帧 | `iremote-core` |
| Mock 解码 + 重组 | `iremote-media-mac` |
| 注入 Mock 日志 | `iremote-input` |
| 真 VT / SendInput | `#[ignore]` |

## 8. 非目标确认

不做剪贴板；不做 UAC 跨越；Swift 远控窗后置。
