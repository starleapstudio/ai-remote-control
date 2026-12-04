IRemote 被控端（Windows）

用法
1. 解压本目录全部文件到任意文件夹（例如 C:\IRemote）。
2. 双击运行 iremote-agent.exe（无需安装 Rust）。
3. 填写信令服务器地址（例如 http://192.168.x.x:8080），登录后保持在线。
4. 关闭窗口不会退出进程（仍会心跳）；请在界面内点「退出被控端」结束。

调试日志（落盘）
- 目录：%LOCALAPPDATA%\starleapstudio\IRemote-agent\logs\
- 文件：按天滚动，前缀 iremote-agent.log
- 级别：默认 info。需要更细时，不要双击 exe，在终端里启动：

  PowerShell:
    $env:IREMOTE_LOG = "debug"
    .\iremote-agent.exe

  cmd:
    set IREMOTE_LOG=debug
    iremote-agent.exe

配置
- %APPDATA%\starleapstudio\IRemote-agent\config.json

公网打洞（STUN）
- 默认使用公共 STUN（Google / Cloudflare）收集 srflx 候选
- 可自定义：set IREMOTE_STUN_SERVERS=stun.example.com:3478,stun2.example.com:3478
- 公司网若拦截 UDP/STUN，日志会出现 STUN failed；同局域网仍可能靠 host 连上
