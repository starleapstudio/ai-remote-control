//! IRemote 控制端 — v0.1 功能 UI（egui）。
//! 角色：控制端；当前支持平台：macOS（亦可在开发机上运行做联调）。

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use eframe::egui;
use iremote_app_common::{hostname, load_config, save_config, AppConfig};
use iremote_core::{ClientRole, DeviceSummary};
use iremote_net::{connect_controller, ApiClient, ProgressEvent, ProgressStatus, ProgressStepKind};

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([720.0, 480.0])
            .with_title("IRemote 控制端"),
        ..Default::default()
    };
    eframe::run_native(
        "IRemote 控制端",
        options,
        Box::new(|_cc| Ok(Box::new(ControllerApp::new()))),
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
            }
            Err(e) => self.status = e.message(),
        }
        self.busy = false;
    }

    fn refresh_devices(&mut self) {
        match self.client.list_devices() {
            Ok(list) => {
                self.devices = list;
                self.status.clear();
            }
            Err(e) => self.status = e.message(),
        }
    }

    fn start_connect(&mut self, device: &DeviceSummary) {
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
                let _ = tx.send(BgMsg::Finished(Err("missing session_id".into())));
                return;
            };
            let Some(ticket) = presence.session_ticket.clone() else {
                let _ = tx.send(BgMsg::Finished(Err("missing session_ticket".into())));
                return;
            };
            let Some(access) = client.access_token().map(|s| s.to_string()) else {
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
                    let _ = tx.send(BgMsg::Finished(Ok(format!(
                        "已连接 peer={}（视频流待 #3/#4）",
                        sess.peer
                    ))));
                }
                Err(e) => {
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
                            // mark current running as failed
                            for s in p.steps.iter_mut() {
                                if s.status == StepStatus::Running {
                                    s.status = StepStatus::Failed;
                                }
                            }
                        }
                    }
                }
            }
            ctx.request_repaint();
        }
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
            ui.label("成功后将自动打开远控画面窗（#3/#4 接线后生效），无二次确认。");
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
}
