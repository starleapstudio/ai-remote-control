# macOS ↔ Win11 键位映射（v0.1）

控制端捕获 macOS 键码，映射为 Windows Virtual-Key（`mapped_vk`）后注入。  
完整表见 `crates/iremote-input` 中 `map_mac_keycode_to_vk`；本文列出常用项与限制。

## 常用映射

| 功能 | macOS keycode | Win VK | 十六进制 |
|---|---:|---|---|
| A–Z | 0–25（QWERTY 区位，见源码表） | `'A'`–`'Z'` | 0x41–0x5A |
| 0–9 | 29,18,19,20,21,23,22,26,28,25 | `'0'`–`'9'` | 0x30–0x39 |
| Return | 36 | `VK_RETURN` | 0x0D |
| Tab | 48 | `VK_TAB` | 0x09 |
| Space | 49 | `VK_SPACE` | 0x20 |
| Delete（退格） | 51 | `VK_BACK` | 0x08 |
| Escape | 53 | `VK_ESCAPE` | 0x1B |
| ← ↑ → ↓ | 123,126,124,125 | LEFT/UP/RIGHT/DOWN | 0x25–0x28 |
| Shift | 56 / 60 | `VK_SHIFT` | 0x10 |
| Control | 59 / 62 | `VK_CONTROL` | 0x11 |
| Option | 58 / 61 | `VK_MENU` | 0x12 |
| Command | 55 / 54 | `VK_LWIN` | 0x5B |

## modifiers 位掩码

| bit | 含义 |
|---|---|
| 0 | Shift |
| 1 | Control |
| 2 | Alt / Option |
| 3 | Meta / Command |

## v0.1 不支持 / 限制

- 系统级全局热键（如 Mission Control、截图快捷键）不转发或行为未定义  
- Fn 键、触控栏、输入法候选窗按键不保证  
- 媒体键 / 亮度 / 音量不注入  
- Win 侧注入受当前用户会话权限限制（无 UAC 安全桌面注入）  
- 失焦或断开时两端必须释放已记录的按下键，避免卡键  
