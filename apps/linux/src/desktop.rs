use crate::desktop_ipc::{self, DesktopUi, Request, Worker};
#[path = "../../tray_icons.rs"]
mod tray_icons;
use crate::proxy::Proxy;
use anyhow::{ensure, Context, Result};
use ksni::blocking::TrayMethods;
use relay_core::Engine;
use serde_json::{json, Value};
use std::{
    env,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use tray_icons::TrayStatus;

enum Action {
    Home,
    System,
    Tun,
    Exit,
    Native(Request),
    WorkFinished { route: bool, error: Option<String> },
    RestoreFinished(Result<()>),
    ProxyObserved,
    ProxyError(anyhow::Error),
}

#[derive(Clone, Copy, Default, PartialEq)]
struct State {
    system: bool,
    tun: bool,
    status: TrayStatus,
}

struct Tray {
    actions: Sender<Action>,
    state: State,
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "relay".into()
    }

    fn title(&self) -> String {
        "Relay".into()
    }

    fn activate(&mut self, _horizontal: i32, _vertical: i32, _xdg_token: Option<String>) {
        let _ = self.actions.send(Action::Home);
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![ksni::Icon {
            width: 32,
            height: 32,
            data: self.state.status.argb().to_vec(),
        }]
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        let status = |enabled| match enabled {
            true => "已开启",
            false => "已关闭",
        };
        ksni::ToolTip {
            title: "Relay".into(),
            description: format!(
                "{} · 系统代理{} · TUN {}",
                self.state.status.label(),
                status(self.state.system),
                status(self.state.tun)
            ),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        vec![
            StandardItem {
                label: "打开 Relay".into(),
                icon_name: "relay".into(),
                activate: Box::new(|tray: &mut Self, _xdg_token| {
                    let _ = tray.actions.send(Action::Home);
                }),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "系统代理".into(),
                icon_name: if self.state.system {
                    "relay-menu-checkbox-on"
                } else {
                    "relay-menu-checkbox-off"
                }
                .into(),
                activate: Box::new(|tray: &mut Self, _xdg_token| {
                    let _ = tray.actions.send(Action::System);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "TUN 模式".into(),
                icon_name: if self.state.tun {
                    "relay-menu-checkbox-on"
                } else {
                    "relay-menu-checkbox-off"
                }
                .into(),
                activate: Box::new(|tray: &mut Self, _xdg_token| {
                    let _ = tray.actions.send(Action::Tun);
                }),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "退出".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|tray: &mut Self, _xdg_token| {
                    let _ = tray.actions.send(Action::Exit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

pub fn show_error(message: &str) {
    eprintln!("Relay: {message}");
    let _ = Command::new("kdialog")
        .args(["--title", "Relay", "--error", message])
        .status();
}

fn open_home(ui: &mut DesktopUi, actions: &Sender<Action>) -> Result<()> {
    let actions = actions.clone();
    ui.open(move |request| actions.send(Action::Native(request)).is_ok())
}

fn toggle_system(engine: &mut Engine, proxy: &Proxy) -> Result<()> {
    ensure!(
        !engine.shutdown_signal().load(Ordering::Acquire),
        "Relay 正在退出"
    );
    if proxy.active()? {
        return proxy.restore();
    }
    if !engine.running() {
        engine.start()?;
    }
    let (settings, pac) = engine.proxy_network()?;
    proxy.enable_with_network(engine.port, &settings, pac.as_deref())
}

fn toggle_tun(engine: &mut Engine) -> Result<()> {
    ensure!(
        !engine.shutdown_signal().load(Ordering::Acquire),
        "Relay 正在退出"
    );
    let enabled = !engine.tun_active();
    if enabled {
        engine.authorize_tun()?;
    }
    engine.set_tun(enabled, None)
}

fn dialog(args: &[&str], cancelled: &AtomicBool) -> Result<Output> {
    let mut child = Command::new("kdialog")
        .args(args)
        .stdout(Stdio::piped())
        .spawn()?;
    loop {
        if cancelled.load(Ordering::Acquire) {
            let _ = child.kill();
            child.wait()?;
            anyhow::bail!("Relay 正在退出");
        }
        if child.try_wait()?.is_some() {
            return Ok(child.wait_with_output()?);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn native(
    request: &Request,
    shared: &relay_core::Shared,
    proxy: &Proxy,
    cancelled: &AtomicBool,
) -> Result<Value> {
    match request.name.as_str() {
        "client.command" => {
            let command = request.data["command"].as_str().context("缺少命令")?;
            if command == "network-save" {
                let params = &request.data["params"];
                if ["pacMode", "pacScript", "bypassDomain"]
                    .iter()
                    .any(|key| params.get(key).is_some())
                {
                    ensure!(!proxy.active()?, "请关闭系统代理后修改 PAC 和绕过域名");
                }
            }
            let result = Engine::execute_native(shared, command, request.data["params"].clone())?;
            if command == "stop" {
                proxy.restore()?;
            }
            Ok(result)
        }
        "desktop.state" | "desktop.toggle-proxy" | "desktop.toggle-tun" => {
            let mut engine = shared.lock().unwrap();
            match request.name.as_str() {
                "desktop.toggle-proxy" => toggle_system(&mut engine, proxy)?,
                "desktop.toggle-tun" => toggle_tun(&mut engine)?,
                _ => (),
            }
            Ok(json!({"proxy": proxy.observed_active(), "tun": engine.tun_active()}))
        }
        "profile.pick-file" => {
            let selection = dialog(
                &[
                    "--title",
                    "选择 YAML 文件",
                    "--getopenfilename",
                    "",
                    "*.yaml *.yml|YAML",
                ],
                cancelled,
            )?;
            if selection.status.code() == Some(1) {
                return Ok(Value::Null);
            }
            ensure!(selection.status.success(), "无法打开文件选择器");
            let path = String::from_utf8(selection.stdout)?;
            desktop_ipc::read_profile(&PathBuf::from(path.trim_end_matches(['\r', '\n'])))
        }
        "logs.export" => {
            let selection = dialog(
                &[
                    "--title",
                    "导出日志",
                    "--getsavefilename",
                    "relay-logs.txt",
                    "*.txt|文本文件",
                ],
                cancelled,
            )?;
            if selection.status.code() == Some(1) {
                return Ok(json!(false));
            }
            ensure!(selection.status.success(), "无法打开文件选择器");
            let path = String::from_utf8(selection.stdout)?;
            desktop_ipc::export_logs(
                &PathBuf::from(path.trim_end_matches(['\r', '\n'])),
                &request.data,
            )
        }
        _ => anyhow::bail!("未知客户端操作"),
    }
}

pub fn run() -> Result<()> {
    unsafe { libc::umask(0o077) };
    let dir = match env::var_os("XDG_DATA_HOME") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env::var_os("HOME").context("缺少 HOME")?).join(".local/share"),
    }
    .join("relay");
    let proxy = Proxy::new(&dir);
    if env::args().nth(1).as_deref() == Some("--restore-proxy") {
        return proxy.restore();
    }
    let open_requested = Arc::new(AtomicBool::new(false));
    signal_hook::flag::register(signal_hook::consts::SIGUSR1, open_requested.clone())?;
    relay_core::install_geo_resources(&PathBuf::from("/usr/lib/relay/geo"), &dir)?;
    let binary = relay_core::active_binary(&dir, "/usr/lib/relay/mihomo".into())?;
    let mut engine = Engine::open(dir.clone(), binary)?;
    proxy.restore()?;
    #[cfg(feature = "legacy-web")]
    relay_core::install_ui(&PathBuf::from("/usr/share/relay/ui"), &dir.join("ui"))?;
    let ui_startup_log = dir.join("ui-startup.log");
    let retarget = proxy.clone();
    engine.on_proxy_changed(move |port| retarget.retarget(port));
    if let Err(error) = engine.start() {
        show_error(&format!("{error:#}"));
    }
    let shutdown_signal = engine.shutdown_signal();
    let shared = Arc::new(Mutex::new(engine));
    let stopped = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT] {
        signal_hook::flag::register(signal, stopped.clone())?;
    }
    let (actions, receiver) = mpsc::channel();
    let mut normal = Worker::new("relay-native", 8)?;
    let mut deferred = Worker::new("relay-deferred", 4)?;
    let mut dialogs = Worker::new("relay-file-dialog", 2)?;
    let dialog_cancelled = dialogs.cancellation();
    let handle = Tray {
        actions: actions.clone(),
        state: State::default(),
    }
    .xdg_token_timeout(Duration::ZERO)
    .spawn()?;
    let mut ui = DesktopUi::new("/usr/lib/relay/relay-native-ui".into(), ui_startup_log)?;
    if let Err(error) = open_home(&mut ui, &actions) {
        show_error(&format!("{error:#}"));
    }
    let (stop_observer, observer_stop) = mpsc::channel::<()>();
    let observed_proxy = proxy.clone();
    let observed_actions = actions.clone();
    let observer = thread::spawn(move || {
        while observer_stop.recv_timeout(Duration::from_secs(2))
            == Err(mpsc::RecvTimeoutError::Timeout)
        {
            let before = observed_proxy.observed_active();
            match observed_proxy.active() {
                Ok(after) if after != before => {
                    if observed_actions.send(Action::ProxyObserved).is_err() {
                        break;
                    }
                }
                Ok(_) => (),
                Err(error) => {
                    let _ = observed_actions.send(Action::ProxyError(error));
                    break;
                }
            }
        }
    });
    let mut state = State::default();
    let mut route_pending = false;
    let mut restore_pending = false;
    let result = (|| -> Result<()> {
        // Start/reload cannot race the SIGUSR1 handler registration.
        if env::var_os("NOTIFY_SOCKET").is_some() {
            ensure!(
                Command::new("systemd-notify")
                    .arg("--ready")
                    .status()?
                    .success(),
                "无法报告 Relay 服务已就绪"
            );
        }
        while !stopped.load(Ordering::Relaxed) && !handle.is_stopped() {
            normal.check_alive()?;
            deferred.check_alive()?;
            dialogs.check_alive()?;
            let action = receiver.recv_timeout(Duration::from_secs(2)).ok();
            if stopped.load(Ordering::Relaxed) || matches!(action, Some(Action::Exit)) {
                break;
            }
            if let Err(error) = ui.check_exit() {
                show_error(&format!("{error:#}"));
            }
            if open_requested.swap(false, Ordering::Relaxed) {
                if let Err(error) = open_home(&mut ui, &actions) {
                    show_error(&format!("{error:#}"));
                }
            }
            if let Some(action) = action {
                let route = matches!(&action, Action::System | Action::Tun)
                    || matches!(&action,Action::Native(request) if matches!(request.name.as_str(), "desktop.toggle-proxy" | "desktop.toggle-tun"));
                if route && route_pending {
                    if let Action::Native(request) = action {
                        let _ = request.reply.send(Err("正在切换系统代理或 TUN".into()));
                    }
                    continue;
                }
                let enabling = match &action {
                    Action::System => !proxy.observed_active(),
                    Action::Tun => !state.tun,
                    Action::Native(request) if request.name == "desktop.toggle-proxy" => {
                        !proxy.observed_active()
                    }
                    Action::Native(request) if request.name == "desktop.toggle-tun" => !state.tun,
                    _ => false,
                };
                let mut submitted = false;
                match action {
                    Action::Home => {
                        if let Err(error) = open_home(&mut ui, &actions) {
                            show_error(&format!("{error:#}"));
                        }
                    }
                    Action::System | Action::Tun => {
                        let shared = shared.clone();
                        let proxy = proxy.clone();
                        let actions = actions.clone();
                        let system = matches!(action, Action::System);
                        let task = normal.submit(move || {
                            let result = if system {
                                toggle_system(&mut shared.lock().unwrap(), &proxy)
                            } else {
                                toggle_tun(&mut shared.lock().unwrap())
                            };
                            let _ = actions.send(Action::WorkFinished {
                                route: true,
                                error: result.err().map(|e| format!("{e:#}")),
                            });
                        });
                        submitted = task.is_ok();
                        if let Err(error) = task {
                            show_error(&format!("{error:#}"));
                        }
                    }
                    Action::Native(request) => {
                        let worker =
                            if matches!(request.name.as_str(), "profile.pick-file" | "logs.export")
                            {
                                &dialogs
                            } else if request.name == "client.command"
                                && request.data["command"].as_str().is_some_and(|command| {
                                    Engine::is_deferred_native(command, &request.data["params"])
                                })
                            {
                                &deferred
                            } else {
                                &normal
                            };
                        let shared = shared.clone();
                        let proxy = proxy.clone();
                        let cancelled = dialog_cancelled.clone();
                        let actions = actions.clone();
                        submitted = worker.submit_request(
                            request,
                            move |request| native(request, &shared, &proxy, &cancelled),
                            move || {
                                let _ = actions.send(Action::WorkFinished { route, error: None });
                            },
                        );
                    }
                    Action::WorkFinished { route, error } => {
                        if route {
                            route_pending = false;
                        }
                        if let Some(error) = error {
                            show_error(&error);
                        }
                    }
                    Action::RestoreFinished(result) => {
                        restore_pending = false;
                        result?;
                    }
                    Action::ProxyError(error) => return Err(error),
                    Action::Exit | Action::ProxyObserved => (),
                }
                if route && submitted {
                    route_pending = true;
                    if enabling {
                        state.status = TrayStatus::Connecting;
                        handle.update(|tray| tray.state = state);
                    }
                }
            }
            if route_pending {
                continue;
            }
            let mut engine = match shared.try_lock() {
                Ok(engine) => engine,
                Err(_) => continue,
            };
            // Core death may leave an owned system proxy behind. Restore it
            // on the serialized worker instead of running settings tools on
            // the tray loop, and recheck liveness before mutating the OS.
            if !engine.running() && proxy.has_snapshot() && !restore_pending {
                let shared = shared.clone();
                let proxy = proxy.clone();
                let actions = actions.clone();
                restore_pending = normal
                    .submit(move || {
                        let mut engine = shared.lock().unwrap();
                        let result = if engine.running() {
                            Ok(())
                        } else {
                            proxy.restore()
                        };
                        drop(engine);
                        let _ = actions.send(Action::RestoreFinished(result));
                    })
                    .is_ok();
            }
            let system = proxy.observed_active();
            let tun = engine.tun_active();
            let next = State {
                system,
                tun,
                status: TrayStatus::from_route(system, tun, engine.failed()),
            };
            drop(engine);
            if state != next {
                state = next;
                handle.update(|tray| tray.state = next);
            }
        }
        Ok(())
    })();
    shutdown_signal.store(true, Ordering::Release);
    normal.close();
    deferred.close();
    dialogs.close();
    let ui_shutdown = ui.shutdown();
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .close_deferred();
    deferred.detach();
    let work_shutdown = normal.join();
    let dialog_shutdown = dialogs.join();
    drop(stop_observer);
    let observation = observer
        .join()
        .map_err(|_| anyhow::anyhow!("系统代理状态监控异常退出"));
    let restore = proxy.restore();
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .stop();
    handle.shutdown().wait();
    restore?;
    ui_shutdown?;
    observation?;
    work_shutdown?;
    dialog_shutdown?;
    result
}
