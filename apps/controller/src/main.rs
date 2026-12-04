//! IRemote 控制端 — v0.1 功能 UI（egui）。
//! 角色：控制端；当前支持平台：macOS（亦可在开发机上运行做联调）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;
use iremote_app_common::{
    hostname, init_logging, install_cjk_fonts, load_config, log_dir, save_config, AppConfig,
};
use iremote_core::{ClientRole, DeviceSummary, FragmentAssembler, VideoFragment};
use iremote_input::{
    encode_input_event, map_mac_keycode_to_vk, map_pointer_to_norm, modifier_mask, InputEvent,
    KeyType, MouseButton, MouseType, PressedKeys, VK_UNSUPPORTED,
};
use iremote_media_mac::{
    create_preferred_decoder, push_video_fragment, ControllerStats, DecodedFrame, VideoDecoder,
};
use iremote_net::{
    connect_controller, ApiClient, ChannelType, DataChannel, EncryptedUdpChannel,
    EstablishedSession, MediaTransport, ProgressEvent, ProgressStatus, ProgressStepKind,
};

fn main() -> eframe::Result<()> {
    let _log_guard = init_logging(ClientRole::Controller);
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        "iremote-controller starting"
    );

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([720.0, 480.0])
            .with_title("IRemote 控制端"),
        ..Default::default()
    };
    eframe::run_native(
        "IRemote 控制端",
        options,
        Box::new(|cc| {
            install_cjk_fonts(&cc.egui_ctx);
            Ok(Box::new(ControllerApp::new()))
        }),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Server,
    Auth,
    Devices,
    ChangePassword,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthMode {
    Login,
    Register,
}

#[derive(Clone)]
struct ProgressStep {
    title: String,
    status: StepStatus,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StepStatus {
    Pending,
    Running,
    Done,
    Failed,
    Skipped,
}

struct ConnectProgress {
    target_name: String,
    target_id: String,
    steps: Vec<ProgressStep>,
    detail: String,
    finished: Option<Result<String, String>>,
}

enum BgMsg {
    Progress(ProgressEvent),
    Finished(Result<String, String>),
    /// Media session threads are live; UI owns receivers.
    RemoteReady {
        target_name: String,
        peer: String,
        frame_rx: Receiver<DecodedFrame>,
        stats_rx: Receiver<ControllerStats>,
        input_tx: Sender<InputEvent>,
        stop: Arc<AtomicBool>,
    },
}

struct RemoteSession {
    target_name: String,
    peer: String,
    frame_rx: Receiver<DecodedFrame>,
    stats_rx: Receiver<ControllerStats>,
    input_tx: Sender<InputEvent>,
    stop: Arc<AtomicBool>,
    texture: Option<egui::TextureHandle>,
    video_w: u32,
    video_h: u32,
    stats: ControllerStats,
    seq: u64,
    pressed: PressedKeys,
    fps_window: Vec<Instant>,
    last_latency_ms: u64,
}

struct ControllerApp {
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
    status: String,
    busy: bool,
    devices: Vec<DeviceSummary>,
    progress: Option<ConnectProgress>,
    bg_rx: Option<Receiver<BgMsg>>,
    _bg_tx: Option<Sender<BgMsg>>,
    logged_in: bool,
    remote: Option<RemoteSession>,
}

impl ControllerApp {
    fn new() -> Self {
        let role = ClientRole::Controller;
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
            status: String::new(),
            busy: false,
            devices: Vec::new(),
            progress: None,
            bg_rx: None,
            _bg_tx: None,
            logged_in: false,
            remote: None,
        }
    }

    fn stop_remote(&mut self) {
        if let Some(mut remote) = self.remote.take() {
            let now_ms = now_timestamp_ms();
            for ev in remote.pressed.release_events(remote.seq, now_ms) {
                remote.seq += 1;
                let _ = remote.input_tx.send(ev);
            }
            remote.stop.store(true, Ordering::SeqCst);
        }
    }

    fn save(&self) {
        let _ = save_config(self.role, &self.cfg);
    }

    fn do_register(&mut self) {
        self.busy = true;
        self.status.clear();
        match self.client.register(&self.cfg.username, &self.password) {
            Ok(pair) => {
                self.cfg.refresh_token = pair.refresh_token;
                self.save();
                self.logged_in = true;
                self.screen = Screen::Devices;
                self.refresh_devices();
            }
            Err(e) => self.status = e.message(),
        }
        self.busy = false;
    }

    fn do_login(&mut self) {
        self.busy = true;
        self.status.clear();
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
                self.logged_in = true;
                self.screen = Screen::Devices;
                let _ = self
                    .client
                    .heartbeat(&self.cfg.device_id, &hostname(), self.role);
                self.refresh_devices();
                tracing::info!("login ok");
            }
            Err(e) => {
                tracing::warn!(code = e.code(), msg = %e.message(), "login failed");
                self.status = e.message();
            }
        }
        self.busy = false;
    }

    fn refresh_devices(&mut self) {
        match self.client.list_devices() {
            Ok(list) => {
                tracing::debug!(count = list.len(), "devices refreshed");
                self.devices = list;
                self.status.clear();
            }
            Err(e) => {
                tracing::warn!(code = e.code(), msg = %e.message(), "list_devices failed");
                self.status = e.message();
            }
        }
    }

    fn start_connect(&mut self, device: &DeviceSummary) {
        tracing::info!(
            target_id = %device.device_id,
            target_host = %device.hostname,
            "start remote connect"
        );
        let steps = vec![
            ProgressStep {
                title: "1. 校验在线并获取会话票据".into(),
                status: StepStatus::Running,
            },
            ProgressStep {
                title: "2. 连接信令服务".into(),
                status: StepStatus::Pending,
            },
            ProgressStep {
                title: "3. 交换网络候选".into(),
                status: StepStatus::Pending,
            },
            ProgressStep {
                title: "4. P2P 打洞与连通性检测".into(),
                status: StepStatus::Pending,
            },
            ProgressStep {
                title: "5. 建立加密通道".into(),
                status: StepStatus::Pending,
            },
            ProgressStep {
                title: "6. 等待视频流".into(),
                status: StepStatus::Pending,
            },
        ];
        self.progress = Some(ConnectProgress {
            target_name: if device.hostname.is_empty() {
                device.device_id.clone()
            } else {
                device.hostname.clone()
            },
            target_id: device.device_id.clone(),
            steps,
            detail: "开始连接…".into(),
            finished: None,
        });

        let (tx, rx) = mpsc::channel::<BgMsg>();
        self.bg_rx = Some(rx);
        self._bg_tx = Some(tx.clone());

        let server = self.cfg.server_url.clone();
        let device_id = self.cfg.device_id.clone();
        let target = device.device_id.clone();
        let mut client = ApiClient::new(&server);
        if let (Some(a), Some(r)) = (self.client.access_token(), self.client.refresh_token()) {
            client.set_tokens(&iremote_core::TokenPair {
                access_token: a.to_string(),
                refresh_token: r.to_string(),
                expires_in: 900,
            });
        }

        thread::spawn(move || {
            let presence = match client.presence(&target) {
                Ok(p) => {
                    let _ = tx.send(BgMsg::Progress(ProgressEvent {
                        step: ProgressStepKind::Ticket,
                        status: ProgressStatus::Done,
                        detail: format!(
                            "票据 session_id={}",
                            p.session_id.clone().unwrap_or_default()
                        ),
                    }));
                    p
                }
                Err(e) => {
                    tracing::warn!(code = e.code(), msg = %e.message(), "presence/ticket failed");
                    let _ = tx.send(BgMsg::Progress(ProgressEvent {
                        step: ProgressStepKind::Ticket,
                        status: ProgressStatus::Failed,
                        detail: e.message(),
                    }));
                    let _ = tx.send(BgMsg::Finished(Err(e.message())));
                    return;
                }
            };
            let Some(session_id) = presence.session_id.clone() else {
                tracing::error!("presence missing session_id");
                let _ = tx.send(BgMsg::Finished(Err("missing session_id".into())));
                return;
            };
            let Some(ticket) = presence.session_ticket.clone() else {
                tracing::error!("presence missing session_ticket");
                let _ = tx.send(BgMsg::Finished(Err("missing session_ticket".into())));
                return;
            };
            let Some(access) = client.access_token().map(|s| s.to_string()) else {
                tracing::error!("missing access_token before connect_controller");
                let _ = tx.send(BgMsg::Finished(Err("missing access_token".into())));
                return;
            };

            let tx2 = tx.clone();
            let result = connect_controller(
                &server,
                &access,
                &device_id,
                &target,
                &session_id,
                &ticket,
                move |ev| {
                    let _ = tx2.send(BgMsg::Progress(ev));
                },
            );
            match result {
                Ok(sess) => {
                    let peer = sess.peer.to_string();
                    tracing::info!(peer = %peer, session = %sess.session_id, "p2p connected");
                    let (frame_tx, frame_rx) = mpsc::channel::<DecodedFrame>();
                    let (stats_tx, stats_rx) = mpsc::channel::<ControllerStats>();
                    let (input_tx, input_rx) = mpsc::channel::<InputEvent>();
                    let stop = Arc::new(AtomicBool::new(false));
                    let stop_bg = stop.clone();
                    let target_name = target.clone();
                    thread::spawn(move || {
                        run_controller_media_session(sess, frame_tx, stats_tx, input_rx, stop_bg);
                    });
                    let _ = tx.send(BgMsg::Finished(Ok(format!("已连接 peer={peer}"))));
                    let _ = tx.send(BgMsg::RemoteReady {
                        target_name,
                        peer,
                        frame_rx,
                        stats_rx,
                        input_tx,
                        stop,
                    });
                }
                Err(e) => {
                    tracing::warn!(error = %e, "connect_controller failed");
                    let _ = tx.send(BgMsg::Finished(Err(e.to_string())));
                }
            }
        });
    }

    fn poll_bg(&mut self, ctx: &egui::Context) {
        let mut msgs = Vec::new();
        if let Some(rx) = &self.bg_rx {
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
        }
        for m in msgs {
            match m {
                BgMsg::Progress(ev) => {
                    if let Some(p) = self.progress.as_mut() {
                        apply_progress(p, &ev);
                    }
                }
                BgMsg::Finished(r) => {
                    if let Some(p) = self.progress.as_mut() {
                        p.finished = Some(r.clone());
                        p.detail = match &r {
                            Ok(s) => s.clone(),
                            Err(e) => e.clone(),
                        };
                        if r.is_err() {
                            for s in p.steps.iter_mut() {
                                if s.status == StepStatus::Running {
                                    s.status = StepStatus::Failed;
                                }
                            }
                        } else if let Some(step) = p.steps.get_mut(5) {
                            step.status = StepStatus::Done;
                        }
                    }
                }
                BgMsg::RemoteReady {
                    target_name,
                    peer,
                    frame_rx,
                    stats_rx,
                    input_tx,
                    stop,
                } => {
                    self.stop_remote();
                    self.remote = Some(RemoteSession {
                        target_name,
                        peer,
                        frame_rx,
                        stats_rx,
                        input_tx,
                        stop,
                        texture: None,
                        video_w: 1280,
                        video_h: 720,
                        stats: ControllerStats::default(),
                        seq: 1,
                        pressed: PressedKeys::default(),
                        fps_window: Vec::new(),
                        last_latency_ms: 0,
                    });
                    // Auto-close progress window — open remote viewport immediately.
                    self.progress = None;
                }
            }
            ctx.request_repaint();
        }
    }
}

fn now_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn run_controller_media_session(
    sess: EstablishedSession,
    frame_tx: Sender<DecodedFrame>,
    stats_tx: Sender<ControllerStats>,
    input_rx: Receiver<InputEvent>,
    stop: Arc<AtomicBool>,
) {
    let EstablishedSession {
        crypto,
        punch,
        peer,
        ..
    } = sess;
    tracing::info!(peer = %peer, "controller media session started");
    let mut channel = EncryptedUdpChannel::new(crypto, &punch, peer);
    let mut assembler = FragmentAssembler::new();
    let mut decoder: Box<dyn VideoDecoder> = match create_preferred_decoder() {
        Ok(d) => {
            tracing::info!("video decoder ready");
            d
        }
        Err(e) => {
            tracing::warn!(err = %e, "preferred decoder failed; using mock");
            // Fall back only when VT init fails at construction; still prefer HW when possible.
            Box::new(iremote_media_mac::MockDecoder::default())
        }
    };
    let mut stats = ControllerStats::default();
    let mut last_stats = Instant::now();

    while !stop.load(Ordering::SeqCst) {
        while let Ok(ev) = input_rx.try_recv() {
            if let Ok(bytes) = encode_input_event(&ev) {
                let _ = channel.send_input_packet(&bytes);
            }
        }

        while let Ok(Some((ct, payload))) = channel.try_recv_frame() {
            if ct != ChannelType::Video {
                continue;
            }
            let Ok(frag) = VideoFragment::decode(&payload) else {
                continue;
            };
            match push_video_fragment(&mut assembler, decoder.as_mut(), &mut stats, frag) {
                Ok((frame, pli)) => {
                    if let Some(msg) = pli {
                        let _ = channel.send_control_packet(&msg.encode());
                    }
                    if let Some(f) = frame {
                        let _ = frame_tx.send(f);
                    }
                }
                Err(_) => {
                    let _ = channel.send_control_packet(
                        &iremote_core::ControlMessage::RequestKeyframe { frame_hint: 0 }.encode(),
                    );
                    stats.pli_sent += 1;
                }
            }
        }

        if last_stats.elapsed() >= Duration::from_millis(500) {
            let _ = stats_tx.send(stats.clone());
            last_stats = Instant::now();
        }
        thread::sleep(Duration::from_millis(2));
    }
}

fn apply_progress(p: &mut ConnectProgress, ev: &ProgressEvent) {
    let idx = match ev.step {
        ProgressStepKind::Ticket => 0,
        ProgressStepKind::Signaling => 1,
        ProgressStepKind::Candidates => 2,
        ProgressStepKind::Punch => 3,
        ProgressStepKind::Crypto => 4,
        ProgressStepKind::MediaWait => 5,
    };
    if let Some(step) = p.steps.get_mut(idx) {
        step.status = match ev.status {
            ProgressStatus::Running => StepStatus::Running,
            ProgressStatus::Done => StepStatus::Done,
            ProgressStatus::Failed => StepStatus::Failed,
            ProgressStatus::Skipped => StepStatus::Skipped,
        };
    }
    p.detail = ev.detail.clone();
}

impl eframe::App for ControllerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_bg(ctx);
        self.poll_remote_frames(ctx);
        self.show_remote_viewport(ctx);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("IRemote 控制端");
                ui.weak("控制端");
                ui.label("· 当前平台支持：macOS");
            });
            ui.separator();

            if self.progress.is_some() {
                self.ui_progress(ui);
                return;
            }

            if let Some(remote) = &self.remote {
                ui.label(format!(
                    "远控进行中 · {} · peer={}",
                    remote.target_name, remote.peer
                ));
                ui.label("远控画面已在独立窗口打开；关闭该窗口即断开。");
                if ui.button("断开远控").clicked() {
                    self.stop_remote();
                    return;
                }
                ui.separator();
            }

            match self.screen {
                Screen::Server => self.ui_server(ui),
                Screen::Auth => self.ui_auth(ui),
                Screen::Devices => self.ui_devices(ui),
                Screen::ChangePassword => self.ui_change_password(ui),
            }
        });
    }
}

impl ControllerApp {
    fn ui_server(&mut self, ui: &mut egui::Ui) {
        ui.label("使用控制端连接在线的被控端，查看并操作对方桌面。");
        ui.label("控制端当前仅支持 macOS（开发联调可在本机运行）。");
        ui.add_space(8.0);
        ui.label("服务器地址");
        ui.text_edit_singleline(&mut self.cfg.server_url);
        if !self.status.is_empty() {
            ui.colored_label(egui::Color32::RED, &self.status);
        }
        if ui
            .add_enabled(!self.busy, egui::Button::new("保存并继续"))
            .clicked()
        {
            if self.cfg.server_url.trim().is_empty() {
                self.status = "请填写服务器地址".into();
            } else {
                self.client = ApiClient::new(&self.cfg.server_url);
                self.save();
                self.screen = Screen::Auth;
                self.status.clear();
            }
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
        if !self.status.is_empty() {
            ui.colored_label(egui::Color32::RED, &self.status);
        }
        let label = if self.auth_mode == AuthMode::Login {
            "登录"
        } else {
            "注册"
        };
        if ui
            .add_enabled(!self.busy, egui::Button::new(label))
            .clicked()
        {
            if self.auth_mode == AuthMode::Register {
                if self.password != self.password2 {
                    self.status = "两次密码不一致".into();
                } else {
                    self.do_register();
                }
            } else {
                self.do_login();
            }
        }
    }

    fn ui_devices(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(format!("用户: {}", self.cfg.username));
            if ui.button("刷新").clicked() {
                self.refresh_devices();
            }
            if ui.button("改密").clicked() {
                self.old_password.clear();
                self.new_password.clear();
                self.new_password2.clear();
                self.screen = Screen::ChangePassword;
            }
            if ui.button("退出登录").clicked() {
                self.client.clear_tokens();
                self.cfg.refresh_token.clear();
                self.save();
                self.logged_in = false;
                self.screen = Screen::Auth;
                self.password.clear();
            }
        });
        ui.label(format!("本机设备 ID: {}", self.cfg.device_id));
        ui.separator();
        ui.heading("在线被控设备");
        let agents: Vec<_> = self
            .devices
            .iter()
            .filter(|d| d.role == "agent" || d.client_type == "windows")
            .cloned()
            .collect();
        if agents.is_empty() {
            ui.label("暂无被控端。请先在 Windows 上安装并登录 IRemote 被控端。");
        }
        for d in &agents {
            ui.group(|ui| {
                ui.label(if d.hostname.is_empty() {
                    d.device_id.clone()
                } else {
                    d.hostname.clone()
                });
                ui.label(format!(
                    "被控端 · {} · {}",
                    d.client_type,
                    if d.status == "online" {
                        "●在线"
                    } else {
                        "○离线"
                    }
                ));
                let can = d.status == "online";
                if ui.add_enabled(can, egui::Button::new("连接远控")).clicked() {
                    self.start_connect(d);
                }
            });
        }
        ui.separator();
        ui.heading("其他设备");
        for d in self
            .devices
            .iter()
            .filter(|d| !(d.role == "agent" || d.client_type == "windows"))
        {
            ui.group(|ui| {
                ui.label(format!(
                    "{} · 控制端 · {} · 不可作为远控目标",
                    if d.hostname.is_empty() {
                        &d.device_id
                    } else {
                        &d.hostname
                    },
                    d.client_type
                ));
            });
        }
        if !self.status.is_empty() {
            ui.colored_label(egui::Color32::YELLOW, &self.status);
        }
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
        if !self.status.is_empty() {
            ui.colored_label(egui::Color32::RED, &self.status);
        }
        ui.horizontal(|ui| {
            if ui.button("返回").clicked() {
                self.screen = Screen::Devices;
                self.status.clear();
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new("确认修改"))
                .clicked()
            {
                if self.new_password != self.new_password2 {
                    self.status = "两次新密码不一致".into();
                } else {
                    match self
                        .client
                        .change_password(&self.old_password, &self.new_password)
                    {
                        Ok(()) => {
                            self.status = "密码已修改，其他端可能需重新登录".into();
                            self.screen = Screen::Devices;
                        }
                        Err(e) => self.status = e.message(),
                    }
                }
            }
        });
    }

    fn ui_progress(&mut self, ui: &mut egui::Ui) {
        let Some(progress) = self.progress.as_ref() else {
            return;
        };
        let target_name = progress.target_name.clone();
        let target_id = progress.target_id.clone();
        let steps = progress.steps.clone();
        let detail = progress.detail.clone();
        let finished = progress.finished.clone();
        let can_retry = finished.as_ref().map(|r| r.is_err()).unwrap_or(false);

        ui.heading(format!("正在连接 · {target_name}"));
        ui.label("IRemote 控制端 · P2P 连接进度");
        ui.separator();
        for step in &steps {
            let mark = match step.status {
                StepStatus::Pending => "○",
                StepStatus::Running => "●",
                StepStatus::Done => "✓",
                StepStatus::Failed => "✕",
                StepStatus::Skipped => "–",
            };
            ui.label(format!("{mark} {}", step.title));
        }
        ui.add_space(8.0);
        ui.label(&detail);
        if let Some(Ok(msg)) = &finished {
            ui.colored_label(egui::Color32::LIGHT_GREEN, msg);
            ui.label("连接成功，正在打开远控画面窗（无二次确认）。");
        }
        if let Some(Err(err)) = &finished {
            ui.colored_label(egui::Color32::RED, err);
        }
        ui.horizontal(|ui| {
            if ui.button("关闭").clicked() {
                self.progress = None;
                self.bg_rx = None;
                self._bg_tx = None;
            }
            if can_retry && ui.button("重试").clicked() {
                if let Some(d) = self
                    .devices
                    .iter()
                    .find(|d| d.device_id == target_id)
                    .cloned()
                {
                    self.start_connect(&d);
                }
            }
        });
    }

    fn poll_remote_frames(&mut self, ctx: &egui::Context) {
        let Some(remote) = self.remote.as_mut() else {
            return;
        };
        while let Ok(stats) = remote.stats_rx.try_recv() {
            remote.stats = stats;
        }
        let mut latest: Option<DecodedFrame> = None;
        while let Ok(frame) = remote.frame_rx.try_recv() {
            latest = Some(frame);
        }
        if let Some(frame) = latest {
            remote.video_w = frame.width;
            remote.video_h = frame.height;
            let now = Instant::now();
            remote.fps_window.push(now);
            remote
                .fps_window
                .retain(|t| now.duration_since(*t) < Duration::from_secs(1));
            let now_ms = now_timestamp_ms();
            remote.last_latency_ms = now_ms.saturating_sub(frame.timestamp_ms);
            let color = egui::ColorImage::from_rgba_unmultiplied(
                [frame.width as usize, frame.height as usize],
                &frame.rgba,
            );
            match remote.texture.as_mut() {
                Some(tex) => tex.set(color, Default::default()),
                None => {
                    remote.texture =
                        Some(ctx.load_texture("remote-video", color, Default::default()));
                }
            }
            ctx.request_repaint();
        }
    }

    fn show_remote_viewport(&mut self, ctx: &egui::Context) {
        if self.remote.is_none() {
            return;
        }
        let viewport_id = egui::ViewportId::from_hash_of("iremote-remote-view");
        let mut close_requested = false;
        let mut disconnect = false;

        // Gather display strings without holding conflicting borrows during input send.
        let (title, status_line) = {
            let remote = self.remote.as_ref().unwrap();
            let fps = remote.fps_window.len();
            (
                format!("远控中 · {} · 控制端", remote.target_name),
                format!(
                    "peer={}  FPS≈{fps}  延迟~{}ms  frames={} drop={} pli={}",
                    remote.peer,
                    remote.last_latency_ms,
                    remote.stats.frames_decoded,
                    remote.stats.frames_dropped,
                    remote.stats.pli_sent
                ),
            )
        };

        ctx.show_viewport_immediate(
            viewport_id,
            egui::ViewportBuilder::default()
                .with_title(title)
                .with_inner_size([960.0, 600.0]),
            |ctx, _class| {
                if ctx.input(|i| i.viewport().close_requested()) {
                    close_requested = true;
                }
                egui::TopBottomPanel::top("remote_status").show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(&status_line);
                        if ui.button("断开").clicked() {
                            disconnect = true;
                        }
                    });
                });
                egui::CentralPanel::default().show(ctx, |ui| {
                    let available = ui.available_size();
                    let (video_w, video_h, tex) = {
                        let remote = self.remote.as_ref().unwrap();
                        (remote.video_w, remote.video_h, remote.texture.clone())
                    };
                    if let Some(tex) = tex {
                        let resp = ui.add(
                            egui::Image::new((tex.id(), available))
                                .maintain_aspect_ratio(true)
                                .bg_fill(egui::Color32::BLACK),
                        );
                        self.handle_remote_pointer(ui, &resp, available, video_w, video_h);
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.label("等待视频首帧…");
                        });
                    }
                });
                self.handle_remote_keyboard(ctx);
            },
        );

        if close_requested || disconnect {
            self.stop_remote();
        }
    }

    fn handle_remote_pointer(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        available: egui::Vec2,
        video_w: u32,
        video_h: u32,
    ) {
        let Some(remote) = self.remote.as_mut() else {
            return;
        };
        let Some(pos) = resp.hover_pos() else {
            // Pointer left content — still process buttons via interact if needed.
            return;
        };
        let local = pos - resp.rect.min;
        let Some((nx, ny)) = map_pointer_to_norm(
            local.x as f64,
            local.y as f64,
            available.x as f64,
            available.y as f64,
            f64::from(video_w),
            f64::from(video_h),
        ) else {
            return;
        };

        let now_ms = now_timestamp_ms();
        let mut send = |mouse_type: MouseType,
                        button: Option<MouseButton>,
                        dx: Option<f64>,
                        dy: Option<f64>| {
            let seq = remote.seq;
            remote.seq += 1;
            let ev = InputEvent::Mouse {
                seq,
                timestamp_ms: now_ms,
                mouse_type,
                button,
                norm_x: nx,
                norm_y: ny,
                wheel_dx: dx,
                wheel_dy: dy,
            };
            let _ = remote.input_tx.send(ev);
        };

        if ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) || resp.hovered() {
            send(MouseType::Move, None, None, None);
        }
        if resp.clicked_by(egui::PointerButton::Primary) {
            send(MouseType::Down, Some(MouseButton::Left), None, None);
            send(MouseType::Up, Some(MouseButton::Left), None, None);
        }
        if resp.clicked_by(egui::PointerButton::Secondary) {
            send(MouseType::Down, Some(MouseButton::Right), None, None);
            send(MouseType::Up, Some(MouseButton::Right), None, None);
        }
        if resp.clicked_by(egui::PointerButton::Middle) {
            send(MouseType::Down, Some(MouseButton::Middle), None, None);
            send(MouseType::Up, Some(MouseButton::Middle), None, None);
        }
        let scroll = ui.input(|i| i.smooth_scroll_delta);
        if scroll != egui::Vec2::ZERO {
            send(
                MouseType::Wheel,
                None,
                Some(scroll.x as f64 / 50.0),
                Some(scroll.y as f64 / 50.0),
            );
        }
    }

    fn handle_remote_keyboard(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        let Some(remote) = self.remote.as_mut() else {
            return;
        };
        if !focused {
            let now_ms = now_timestamp_ms();
            let ups = remote.pressed.release_events(remote.seq, now_ms);
            remote.seq += ups.len() as u64;
            for ev in ups {
                let _ = remote.input_tx.send(ev);
            }
            return;
        }

        let events: Vec<egui::Event> = ctx.input(|i| i.events.clone());
        let modifiers = ctx.input(|i| i.modifiers);
        let mod_mask = modifier_mask(
            modifiers.shift,
            modifiers.ctrl,
            modifiers.alt,
            modifiers.mac_cmd || modifiers.command,
        );
        let now_ms = now_timestamp_ms();
        for ev in events {
            let (keycode, down) = match ev {
                egui::Event::Key {
                    key,
                    pressed,
                    physical_key: _,
                    ..
                } => {
                    // egui Key → approximate mac keycode via a small bridge.
                    let code = egui_key_to_mac_keycode(key);
                    (code, pressed)
                }
                _ => continue,
            };
            let vk = map_mac_keycode_to_vk(keycode);
            if vk == VK_UNSUPPORTED {
                continue;
            }
            let seq = remote.seq;
            remote.seq += 1;
            let input = InputEvent::Keyboard {
                seq,
                timestamp_ms: now_ms,
                key_type: if down {
                    KeyType::KeyDown
                } else {
                    KeyType::KeyUp
                },
                platform_keycode: keycode,
                mapped_vk: vk,
                modifiers: mod_mask,
            };
            remote.pressed.note(&input);
            let _ = remote.input_tx.send(input);
        }
    }
}

fn egui_key_to_mac_keycode(key: egui::Key) -> u32 {
    use egui::Key::*;
    match key {
        A => 0,
        S => 1,
        D => 2,
        F => 3,
        H => 4,
        G => 5,
        Z => 6,
        X => 7,
        C => 8,
        V => 9,
        B => 11,
        Q => 12,
        W => 13,
        E => 14,
        R => 15,
        Y => 16,
        T => 17,
        Num1 => 18,
        Num2 => 19,
        Num3 => 20,
        Num4 => 21,
        Num6 => 22,
        Num5 => 23,
        Num9 => 25,
        Num7 => 26,
        Num8 => 28,
        Num0 => 29,
        O => 31,
        U => 32,
        I => 34,
        P => 35,
        Enter => 36,
        L => 37,
        J => 38,
        K => 40,
        N => 45,
        M => 46,
        Tab => 48,
        Space => 49,
        Backspace => 51,
        Escape => 53,
        ArrowLeft => 123,
        ArrowRight => 124,
        ArrowDown => 125,
        ArrowUp => 126,
        _ => 9999,
    }
}
