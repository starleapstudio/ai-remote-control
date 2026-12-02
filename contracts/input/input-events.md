# 键鼠输入事件字段（v0.1 初稿）

方向：控制端（macOS）→ 被控端（Win11）。经 P2P `input` 逻辑信道。

## 公共字段

| 字段 | 类型 | 说明 |
|---|---|---|
| `seq` | uint64 | 事件序号 |
| `timestamp_ms` | uint64 | 控制端时间戳 |
| `kind` | string | `mouse` \| `keyboard` |

## 鼠标 `mouse`

| 字段 | 类型 | 说明 |
|---|---|---|
| `type` | string | `move` \| `down` \| `up` \| `wheel` |
| `button` | string? | `left` \| `middle` \| `right`（down/up 时） |
| `norm_x` | float64 | 归一化 X，`[0.0, 1.0]`（相对远控画面内容区） |
| `norm_y` | float64 | 归一化 Y，`[0.0, 1.0]` |
| `wheel_dx` | float64? | 水平滚轮 |
| `wheel_dy` | float64? | 垂直滚轮 |

## 键盘 `keyboard`

| 字段 | 类型 | 说明 |
|---|---|---|
| `type` | string | `key_down` \| `key_up` |
| `platform_keycode` | uint32 | macOS 侧键码（调试用） |
| `mapped_vk` | uint32 | 映射后的 Win Virtual-Key |
| `modifiers` | uint32 | 修饰键位掩码（详设钉位定义） |

失焦或断开时，控制端/被控端须清理已按下修饰键，避免卡键。
