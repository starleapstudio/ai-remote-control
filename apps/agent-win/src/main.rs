//! IRemote 被控端 — v0.1 功能 UI（egui）。
//! 角色：被控端；当前支持平台：Windows 11。
//! 关窗后继续心跳（隐藏窗口）；「退出被控端」结束进程。
//! 系统托盘图标在后续补齐；当前用隐藏窗口 + 任务栏/程序坞恢复。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use eframe::egui;
use iremote_app_common::{
    hostname, init_logging, install_cjk_fonts, load_config, log_dir, save_config, AppConfig,
};
use iremote_core::{ClientRole, ControlMessage};
use iremote_input::{decode_input_event, InputInjector, MockInjector};
use iremote_media_win::{open_pipeline_after_probe, DynEncodePipeline, QualityTier};
use iremote_net::{
    accept_agent, ApiClient, ChannelType, DataChannel, EncryptedUdpChannel, EstablishedSession,
    MediaTransport,
};

/// After P2P connect: optional video encode + input injection until `stop`.
/// No software encode fallback — `no_hw_encoder` keeps session without video.
fn run_agent_media_session(
    sess: EstablishedSession,
    stop: &Arc<AtomicBool>,
    tx: &mpsc::Sender<AcceptMsg>,
) {
    let EstablishedSession {
        crypto,
        punch,
        peer,
        session_id: _,
        machine: _,
    } = sess;

    tracing::info!(peer = %peer, "agent media session started");
    let mut channel = EncryptedUdpChannel::new(crypto, &punch, peer);
    let mut pipe: Option<DynEncodePipeline> = match open_pipeline_after_probe(
        QualityTier::default_tier(),
    ) {
        Ok(p) => {
            let info = p.encoder_info().clone();
            tracing::info!(api = %info.api, name = %info.name, "capture/encode pipeline ready");
            let _ = tx.send(AcceptMsg::Media(format!(
                "采集编码已启动 ({}/{})",
                info.api, info.name
            )));
            Some(p)
        }
        Err(e) => {
            tracing::warn!(code = e.code(), err = %e, "video pipeline unavailable (no software fallback)");
            let _ = tx.send(AcceptMsg::Media(format!(
                "视频未启动 ({}) — 不回落软编；仍接收键鼠",
                e.code()
            )));
            None
        }
    };

    #[cfg(windows)]
    let mut injector: Box<dyn InputInjector> = Box::new(iremote_input::WinInjector::new());
    #[cfg(not(windows))]
    let mut injector: Box<dyn InputInjector> = Box::new(MockInjector::new(1920, 1080));

    while !stop.load(Ordering::SeqCst) {
        while let Ok(Some((ct, payload))) = channel.try_recv_frame() {
            match ct {
                ChannelType::Input => match decode_input_event(&payload) {
                    Ok(ev) => {
                        if let Err(e) = injector.inject(&ev) {
                            let _ = tx.send(AcceptMsg::Media(format!("注入失败: {e}")));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(AcceptMsg::Media(format!("input 解码失败: {e}")));
                    }
                },
                ChannelType::Control => {
                    if let Ok(ControlMessage::RequestKeyframe { .. }) =
                        ControlMessage::decode(&payload)
                    {
                        if let Some(p) = pipe.as_mut() {
                            p.request_keyframe();
                        }
                    }
                }
                ChannelType::Video => {}
            }
        }

        if let Some(pipe) = pipe.as_mut() {
            let _ = pipe.tick(&mut |pkt| {
                channel
                    .send_video_packet(pkt)
                    .map_err(iremote_media_win::MediaError::Sink)
            });
        } else {
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(1));
    }

    let _ = injector.release_all();
    if let Some(pipe) = pipe.as_ref() {
        let stats = pipe.stats();
        tracing::info!(
            frames = stats.frames_out,
            keyframes = stats.keyframes,
            bytes = stats.bytes_out,
            "agent media session stopped"
        );
        let _ = tx.send(AcceptMsg::Media(format!(
            "媒体停止 frames={} keyframes={} bytes={}",
            stats.frames_out, stats.keyframes, stats.bytes_out
        )));
    } else {
        tracing::info!("agent media session stopped (no video pipeline)");
    }
}

fn main() -> eframe::Result<()> {
    let _log_guard = init_logging(ClientRole::Agent);
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        "iremote-agent starting"
    );

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 420.0])
            .with_title("IRemote 被控端"),
        ..Default::default()
    };
    eframe::run_native(
        "IRemote 被控端",
        options,
        Box::new(|cc| {
            install_cjk_fonts(&cc.egui_ctx);
            Ok(Box::new(AgentApp::new()))
        }),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Server,
    Auth,
    Status,
    ChangePassword,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthMode {
    Login,
    Register,
}

struct AgentApp {
    role: ClientRole,
    cfg: AppConfig,
    client: ApiClient,
    screen: Screen,
    auth_mode: AuthMode,
    password: String,
    password2: String,
    old_password: String,
    new_password: String,
    new_password2: String,
    status_line: String,
    online: bool,
    controlled: bool,
    control_detail: String,
    busy: bool,
    heartbeat_stop: Option<Arc<AtomicBool>>,
    accept_stop: Option<Arc<AtomicBool>>,
    accept_rx: Option<Receiver<AcceptMsg>>,
}

enum AcceptMsg {
    Waiting(String),
    Connected(String),
    /// Non-fatal media/status update while session stays connected.
    Media(String),
    Failed(String),
    Idle(String),
}

impl AgentApp {
    fn new() -> Self {
        let role = ClientRole::Agent;
        let cfg = load_config(role);
        let client = ApiClient::new(&cfg.server_url);
        Self {
            role,
            cfg,
            client,
            screen: Screen::Server,
            auth_mode: AuthMode::Login,
            password: String::new(),
            password2: String::new(),
            old_password: String::new(),
            new_password: String::new(),
            new_password2: String::new(),
            status_line: String::new(),
            online: false,
            controlled: false,
            control_detail: String::new(),
            busy: false,
            heartbeat_stop: None,
            accept_stop: None,
            accept_rx: None,
        }
    }

    fn save(&self) {
        let _ = save_config(self.role, &self.cfg);
    }

    fn stop_heartbeat(&mut self) {
        if let Some(flag) = self.heartbeat_stop.take() {
            flag.store(true, Ordering::SeqCst);
        }
        self.online = false;
    }

    fn stop_accept(&mut self) {
        if let Some(flag) = self.accept_stop.take() {
            flag.store(true, Ordering::SeqCst);
        }
        self.accept_rx = None;
        self.controlled = false;
    }

    fn start_accept_loop(&mut self) {
        self.stop_accept();
        let stop = Arc::new(AtomicBool::new(false));
        self.accept_stop = Some(stop.clone());
        let (tx, rx) = mpsc::channel();
        self.accept_rx = Some(rx);

        let server = self.cfg.server_url.clone();
        let device_id = self.cfg.device_id.clone();
        let access = self.client.access_token().unwrap_or_default().to_string();
        let refresh = self.client.refresh_token().unwrap_or_default().to_string();

        thread::spawn(move || {
            let mut client = ApiClient::new(&server);
            client.set_tokens(&iremote_core::TokenPair {
                access_token: access.clone(),
                refresh_token: refresh,
                expires_in: 900,
            });
            tracing::info!(device_id = %device_id, "accept loop started");
            while !stop.load(Ordering::SeqCst) {
                let _ = tx.send(AcceptMsg::Waiting("信令已就绪，等待控制端发起连接…".into()));
                let token = client
                    .access_token()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| access.clone());
                match accept_agent(&server, &token, &device_id, Duration::from_secs(30), |_| {}) {
                    Ok(sess) => {
                        tracing::info!(peer = %sess.peer, session = %sess.session_id, "accepted controller");
                        let _ = tx.send(AcceptMsg::Connected(format!(
                            "已连接控制端 peer={}",
                            sess.peer
                        )));
                        run_agent_media_session(sess, &stop, &tx);
                        let _ = tx.send(AcceptMsg::Idle("会话结束".into()));
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        if msg.contains("signal_timeout") {
                            tracing::debug!("accept wait timed out; retrying");
                            continue;
                        }
                        tracing::warn!(error = %msg, "accept_agent failed");
                        let _ = tx.send(AcceptMsg::Failed(msg));
                        thread::sleep(Duration::from_secs(2));
                    }
                }
            }
            tracing::info!("accept loop stopped");
        });
    }

    fn poll_accept(&mut self, ctx: &egui::Context) {
        let mut msgs = Vec::new();
        if let Some(rx) = &self.accept_rx {
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
        }
        for m in msgs {
            match m {
                AcceptMsg::Waiting(s) => {
                    self.controlled = false;
                    self.control_detail = s;
                }
                AcceptMsg::Connected(s) => {
                    self.controlled = true;
                    self.control_detail = s;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                AcceptMsg::Media(s) => {
                    self.control_detail = s;
                }
                AcceptMsg::Failed(s) => {
                    self.control_detail = s;
                }
                AcceptMsg::Idle(s) => {
                    self.controlled = false;
                    self.control_detail = s;
                }
            }
            ctx.request_repaint();
        }
    }

    fn start_heartbeat(&mut self) {
        self.stop_heartbeat();
        let stop = Arc::new(AtomicBool::new(false));
        self.heartbeat_stop = Some(stop.clone());
        let mut client = ApiClient::new(&self.cfg.server_url);
        if let (Some(a), Some(r)) = (self.client.access_token(), self.client.refresh_token()) {
            client.set_tokens(&iremote_core::TokenPair {
                access_token: a.to_string(),
                refresh_token: r.to_string(),
                expires_in: 900,
            });
        }
        let device_id = self.cfg.device_id.clone();
        let host = hostname();
        let role = self.role;
        tracing::info!(device_id = %device_id, host = %host, "heartbeat loop starting");
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                if let Err(e) = client.heartbeat(&device_id, &host, role) {
                    tracing::warn!(code = e.code(), err = %e, "heartbeat failed");
                    // try refresh once
                    if e.code() == "unauthorized" {
                        match client.refresh() {
                            Ok(_) => tracing::info!("token refreshed after unauthorized heartbeat"),
                            Err(re) => tracing::warn!(err = %re, "token refresh failed"),
                        }
                        if let Err(e2) = client.heartbeat(&device_id, &host, role) {
                            tracing::warn!(code = e2.code(), err = %e2, "heartbeat retry failed");
                        }
                    }
                }
                for _ in 0..15 {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    thread::sleep(Duration::from_secs(1));
                }
            }
            tracing::info!("heartbeat loop stopped");
        });
        self.online = true;
    }

    fn do_login(&mut self) {
        self.busy = true;
        self.status_line.clear();
        self.client = ApiClient::new(&self.cfg.server_url);
        tracing::info!(
            server = %self.cfg.server_url,
            user = %self.cfg.username,
            device_id = %self.cfg.device_id,
            "login attempt"
        );
        match self.client.login(
            &self.cfg.username,
            &self.password,
            self.role,
            &self.cfg.device_id,
        ) {
            Ok(pair) => {
                self.cfg.refresh_token = pair.refresh_token;
                self.save();
                self.start_heartbeat();
                self.start_accept_loop();
                self.screen = Screen::Status;
                self.status_line = "已登录，正在保持在线".into();
                tracing::info!("login ok");
            }
            Err(e) => {
                tracing::warn!(code = e.code(), err = %e, "login failed");
                self.status_line = e.message();
            }
        }
        self.busy = false;
    }

    fn do_register(&mut self) {
        self.busy = true;
        self.status_line.clear();
        self.client = ApiClient::new(&self.cfg.server_url);
        tracing::info!(user = %self.cfg.username, "register attempt");
        match self.client.register(&self.cfg.username, &self.password) {
            Ok(_) => {
                // register returns tokens but windows needs device binding via login
                match self.client.login(
                    &self.cfg.username,
                    &self.password,
                    self.role,
                    &self.cfg.device_id,
                ) {
                    Ok(pair) => {
                        self.cfg.refresh_token = pair.refresh_token;
                        self.save();
                        self.start_heartbeat();
                        self.start_accept_loop();
                        self.screen = Screen::Status;
                        self.status_line = "注册并登录成功".into();
                        tracing::info!("register+login ok");
                    }
                    Err(e) => {
                        tracing::warn!(code = e.code(), err = %e, "post-register login failed");
                        self.status_line = e.message();
                    }
                }
            }
            Err(e) => {
                tracing::warn!(code = e.code(), err = %e, "register failed");
                self.status_line = e.message();
            }
        }
        self.busy = false;
    }

    fn logout(&mut self) {
        tracing::info!("logout");
        self.stop_accept();
        self.stop_heartbeat();
        self.client.clear_tokens();
        self.cfg.refresh_token.clear();
        self.save();
        self.screen = Screen::Auth;
        self.password.clear();
        self.status_line = "已退出登录".into();
    }
}

impl eframe::App for AgentApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_accept(ctx);
        // Hide-on-close: keep process for heartbeat (tray substitute).
        ctx.input(|i| {
            if i.viewport().close_requested() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("IRemote 被控端");
                ui.weak("被控端");
                ui.label("· 当前平台支持：Windows 11");
            });
            ui.separator();

            match self.screen {
                Screen::Server => self.ui_server(ui, ctx),
                Screen::Auth => self.ui_auth(ui),
                Screen::Status => self.ui_status(ui, ctx),
                Screen::ChangePassword => self.ui_change_password(ui),
            }
        });
    }
}

impl AgentApp {
    fn ui_server(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label("安装被控端后保持在线，即可被控制端远程连接。");
        ui.label("被控端当前仅支持 Windows 11。");
        ui.add_space(8.0);
        ui.label("服务器地址");
        ui.text_edit_singleline(&mut self.cfg.server_url);
        if !self.status_line.is_empty() {
            ui.colored_label(egui::Color32::RED, &self.status_line);
        }
        if ui
            .add_enabled(!self.busy, egui::Button::new("保存并继续"))
            .clicked()
        {
            if self.cfg.server_url.trim().is_empty() {
                self.status_line = "请填写服务器地址".into();
            } else {
                self.client = ApiClient::new(&self.cfg.server_url);
                self.save();
                self.screen = Screen::Auth;
                self.status_line.clear();
            }
        }
        if ui.button("显示窗口（若已隐藏）").clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn ui_auth(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(format!("服务器: {}", self.cfg.server_url));
            if ui.button("更改").clicked() {
                self.screen = Screen::Server;
            }
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.auth_mode, AuthMode::Login, "登录");
            ui.selectable_value(&mut self.auth_mode, AuthMode::Register, "注册");
        });
        ui.label("用户名");
        ui.text_edit_singleline(&mut self.cfg.username);
        ui.label("密码");
        ui.add(egui::TextEdit::singleline(&mut self.password).password(true));
        if self.auth_mode == AuthMode::Register {
            ui.label("确认密码");
            ui.add(egui::TextEdit::singleline(&mut self.password2).password(true));
        }
        if !self.status_line.is_empty() {
            ui.colored_label(egui::Color32::RED, &self.status_line);
        }
        let label = if self.auth_mode == AuthMode::Login {
            "登录并保持后台运行"
        } else {
            "注册并登录"
        };
        if ui
            .add_enabled(!self.busy, egui::Button::new(label))
            .clicked()
        {
            if self.auth_mode == AuthMode::Register {
                if self.password != self.password2 {
                    self.status_line = "两次密码不一致".into();
                } else {
                    self.do_register();
                }
            } else {
                self.do_login();
            }
        }
        ui.label("关闭窗口后仍保持运行（心跳）；请用「退出被控端」结束进程。");
    }

    fn ui_status(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(format!("账号：{}", self.cfg.username));
        ui.label(format!("本机：{}", hostname()));
        ui.label(format!("设备 ID：{}", self.cfg.device_id));
        ui.label(format!(
            "在线状态：{}",
            if self.online {
                "● 在线（心跳正常）"
            } else {
                "○ 离线"
            }
        ));
        ui.label(format!(
            "远控状态：{}",
            if self.controlled {
                "正在被控制"
            } else {
                "空闲（等待控制端连接）"
            }
        ));
        if !self.control_detail.is_empty() {
            ui.label(&self.control_detail);
        }
        if self.controlled {
            ui.group(|ui| {
                ui.colored_label(
                    egui::Color32::from_rgb(220, 120, 40),
                    "本机桌面正由控制端远程操作",
                );
                ui.label("预留：Esc 快速结束被控（后续版本）");
                if ui.button("断开远控").clicked() {
                    self.stop_accept();
                    self.start_accept_loop();
                    self.status_line = "已断开，重新等待控制端".into();
                }
            });
        }
        ui.add_space(8.0);
        if !self.status_line.is_empty() {
            ui.label(&self.status_line);
        }
        ui.horizontal(|ui| {
            if ui.button("隐藏到后台").clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
            if ui.button("改密").clicked() {
                self.old_password.clear();
                self.new_password.clear();
                self.new_password2.clear();
                self.screen = Screen::ChangePassword;
            }
            if ui.button("退出登录").clicked() {
                self.logout();
            }
            if ui.button("退出被控端").clicked() {
                self.stop_accept();
                self.stop_heartbeat();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                // Force process exit after close command.
                std::process::exit(0);
            }
        });
        ui.label(format!(
            "硬编探测： {:?}",
            iremote_media_win::probe_hw_encoder()
        ));
        ui.weak(format!("调试日志：{}", log_dir(self.role).display()));
    }

    fn ui_change_password(&mut self, ui: &mut egui::Ui) {
        ui.heading("修改密码");
        ui.label("旧密码");
        ui.add(egui::TextEdit::singleline(&mut self.old_password).password(true));
        ui.label("新密码");
        ui.add(egui::TextEdit::singleline(&mut self.new_password).password(true));
        ui.label("确认新密码");
        ui.add(egui::TextEdit::singleline(&mut self.new_password2).password(true));
        if !self.status_line.is_empty() {
            ui.colored_label(egui::Color32::RED, &self.status_line);
        }
        ui.horizontal(|ui| {
            if ui.button("返回").clicked() {
                self.screen = Screen::Status;
                self.status_line.clear();
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new("确认修改"))
                .clicked()
            {
                if self.new_password != self.new_password2 {
                    self.status_line = "两次新密码不一致".into();
                } else {
                    match self
                        .client
                        .change_password(&self.old_password, &self.new_password)
                    {
                        Ok(()) => {
                            self.status_line = "密码已修改".into();
                            self.screen = Screen::Status;
                        }
                        Err(e) => self.status_line = e.message(),
                    }
                }
            }
        });
    }
}

impl Drop for AgentApp {
    fn drop(&mut self) {
        self.stop_accept();
        self.stop_heartbeat();
    }
}
