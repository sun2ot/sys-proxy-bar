use crate::desktop_ipc::{self, DesktopUi, Request};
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
    process::Command,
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
    let enabled = !engine.tun_active();
    if enabled {
        engine.authorize_tun()?;
    }
    engine.set_tun(enabled, None)
}

fn native(request: &Request, shared: &relay_core::Shared, proxy: &Proxy) -> Result<Value> {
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
            let result = shared
                .lock()
                .unwrap()
                .native_command(command, request.data["params"].clone())?;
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
            let selection = Command::new("kdialog")
                .args([
                    "--title",
                    "选择 YAML 文件",
                    "--getopenfilename",
                    "",
                    "*.yaml *.yml|YAML",
                ])
                .output()?;
            if selection.status.code() == Some(1) {
                return Ok(Value::Null);
            }
            ensure!(selection.status.success(), "无法打开文件选择器");
            let path = String::from_utf8(selection.stdout)?;
            desktop_ipc::read_profile(&PathBuf::from(path.trim_end_matches(['\r', '\n'])))
        }
        "logs.export" => {
            let selection = Command::new("kdialog")
                .args([
                    "--title",
                    "导出日志",
                    "--getsavefilename",
                    "relay-logs.txt",
                    "*.txt|文本文件",
                ])
                .output()?;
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
    relay_core::install_ui(&PathBuf::from("/usr/share/relay/ui"), &dir.join("ui"))?;
    let ui_startup_log = dir.join("ui-startup.log");
    let retarget = proxy.clone();
    engine.on_proxy_changed(move |port| retarget.retarget(port));
    if let Err(error) = engine.start() {
        show_error(&format!("{error:#}"));
    }
    let shared = Arc::new(Mutex::new(engine));
    let stopped = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT] {
        signal_hook::flag::register(signal, stopped.clone())?;
    }
    let (actions, receiver) = mpsc::channel();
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
                let enabling_proxy = match &action {
                    Action::System => true,
                    Action::Native(request) => request.name == "desktop.toggle-proxy",
                    _ => false,
                } && !proxy.observed_active();
                let enabling_tun = match &action {
                    Action::Tun => true,
                    Action::Native(request) => request.name == "desktop.toggle-tun",
                    _ => false,
                } && !shared.lock().unwrap().tun_active();
                if enabling_proxy || enabling_tun {
                    state.status = TrayStatus::Connecting;
                    handle.update(|tray| tray.state = state);
                }
                if let Action::ProxyError(error) = action {
                    return Err(error);
                }
                let applied = (|| -> Result<()> {
                    match action {
                        Action::Home => open_home(&mut ui, &actions),
                        Action::System => toggle_system(&mut shared.lock().unwrap(), &proxy),
                        Action::Tun => toggle_tun(&mut shared.lock().unwrap()),
                        Action::Native(request) => {
                            let result = native(&request, &shared, &proxy)
                                .map_err(|error| format!("{error:#}"));
                            let _ = request.reply.send(result);
                            Ok(())
                        }
                        Action::Exit | Action::ProxyObserved => Ok(()),
                        Action::ProxyError(error) => Err(error),
                    }
                })();
                if let Err(error) = applied {
                    show_error(&format!("{error:#}"));
                }
            }
            let mut engine = match shared.try_lock() {
                Ok(engine) => engine,
                Err(_) => continue,
            };
            if !engine.running() {
                proxy.restore()?;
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
    drop(stop_observer);
    let observation = observer
        .join()
        .map_err(|_| anyhow::anyhow!("系统代理状态监控异常退出"));
    let ui_shutdown = ui.shutdown();
    let restore = proxy.restore();
    shared.lock().unwrap().stop();
    handle.shutdown().wait();
    restore?;
    ui_shutdown?;
    observation?;
    result
}
