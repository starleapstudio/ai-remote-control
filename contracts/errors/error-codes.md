# IRemote 错误码（v0.1 初稿）

约定：

- API / 信令 / 客户端日志尽量使用同一 `code` 字符串
- HTTP 映射见各码说明；非 HTTP 场景可只使用 `code`
- Phase 0 仅定义表；实现落在后续 Issue

| code | HTTP | 含义 |
|---|---|---|
| `ok` | 200 | 成功 |
| `invalid_request` | 400 | 参数缺失或格式错误 |
| `unauthorized` | 401 | 未登录、token 无效/过期/篡改 |
| `forbidden` | 403 | 已认证但无权限（如非同账号设备） |
| `not_found` | 404 | 资源不存在 |
| `conflict` | 409 | 冲突（如用户名已注册） |
| `ticket_invalid` | 401/403 | `session_ticket` 无效、过期或已消费 |
| `device_offline` | 409 | 目标设备离线，不可发起远控 |
| `peer_offline` | — | 建连过程中对端掉线 |
| `signal_timeout` | — | 信令超时 |
| `stun_failed` | — | STUN 未获得 srflx |
| `punch_timeout` | — | UDP 打洞超时 |
| `symmetric_or_cgnat_suspected` | — | 疑似硬 NAT / CGNAT |
| `udp_blocked` | — | 疑似 UDP 出网被拦 |
| `crypto_or_ticket` | — | E2E 握手或票据绑定失败 |
| `no_hw_encoder` | — | Win 端无可用硬编 |
| `internal_error` | 500 | 未分类服务端错误 |

连通率相关码的产品含义见 [`docs/connectivity.md`](../../docs/connectivity.md)。
