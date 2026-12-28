use crate::desktop_ipc::{self, DesktopUi, Request};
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
    time::Duration,
};

enum Action {
    Home,
    System,
    Tun,
    Exit,
    Native(Request),
}

#[derive(Clone, Copy, Default, PartialEq)]
struct State {
    system: bool,
    tun: bool,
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

    fn activate(&mut self, _horizontal: i32, _vertical: i32) {
        let _ = self.actions.send(Action::Home);
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let background = match (self.state.system, self.state.tun) {
            (false, false) => [255, 95, 105, 116],
            (true, false) => [255, 32, 122, 83],
            (false, true) => [255, 28, 94, 168],
            (true, true) => [255, 48, 87, 119],
        };
        let mut data = Vec::with_capacity(32 * 32 * 4);
        for row in 0..32i32 {
            for column in 0..32i32 {
                if (column - 15).pow(2) + (row - 15).pow(2) >= 225 {
                    data.extend_from_slice(&[0; 4]);
                    continue;
                }
                let mark = ((9..13).contains(&column) && (6..19).contains(&row))
                    || ((13..22).contains(&column)
                        && ((6..9).contains(&row) || (12..15).contains(&row)))
                    || ((19..22).contains(&column) && (9..12).contains(&row))
                    || ((17..21).contains(&column) && (15..19).contains(&row));
                let dot = self.state.system && (column - 10).pow(2) + (row - 23).pow(2) <= 9;
                let diamond = self.state.tun && (column - 21).abs() + (row - 23).abs() <= 4;
                let color = match mark || dot || diamond {
                    true => [255; 4],
                    false => background,
                };
                data.extend_from_slice(&color);
            }
        }
        vec![ksni::Icon {
            width: 32,
            height: 32,
            data,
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
                "系统代理{} · TUN {}",
                status(self.state.system),
                status(self.state.tun)
            ),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{CheckmarkItem, StandardItem};
        vec![
            StandardItem {
                label: "打开 Relay".into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.actions.send(Action::Home);
                }),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            CheckmarkItem {
                label: "系统代理".into(),
                checked: self.state.system,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.actions.send(Action::System);
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "TUN 模式".into(),
                checked: self.state.tun,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.actions.send(Action::Tun);
                }),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "退出".into(),
                activate: Box::new(|tray: &mut Self| {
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
            if command == "network-save" && proxy.active()? {
                let params = &request.data["params"];
                ensure!(
                    params.get("pacMode").is_none()
                        && params.get("pacScript").is_none()
                        && params.get("bypassDomain").is_none(),
                    "请关闭系统代理后修改 PAC 和绕过域名"
                );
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
            Ok(json!({"proxy": proxy.active()?, "tun": engine.tun_active()}))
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
    let binary = relay_core::active_binary(&dir, "/usr/lib/relay/mihomo".into())?;
    let mut engine = Engine::open(dir.clone(), binary)?;
    proxy.restore()?;
    relay_core::install_ui(&PathBuf::from("/usr/share/relay/ui"), &dir.join("ui"))?;
    let ui_startup_log = dir.join("ui-startup.log");
    engine.on_proxy_changed(move |port| Proxy::new(&dir).retarget(port));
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
    .spawn()?;
    let mut ui = DesktopUi::new("/usr/lib/relay/relay-native-ui".into(), ui_startup_log);
    if let Err(error) = open_home(&mut ui, &actions) {
        show_error(&format!("{error:#}"));
    }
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
        while !stopped.load(Ordering::Relaxed) && !handle.is_closed() {
            let action = receiver.recv_timeout(Duration::from_secs(2)).ok();
            if let Err(error) = ui.check_exit() {
                show_error(&format!("{error:#}"));
            }
            if open_requested.swap(false, Ordering::Relaxed) {
                if let Err(error) = open_home(&mut ui, &actions) {
                    show_error(&format!("{error:#}"));
                }
            }
            if matches!(action, Some(Action::Exit)) {
                break;
            }
            if let Some(action) = action {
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
                        Action::Exit => Ok(()),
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
            let state = State {
                system: proxy.active()?,
                tun: engine.tun_active(),
            };
            drop(engine);
            handle.update(|tray| tray.state = state);
        }
        Ok(())
    })();
    handle.shutdown();
    shared.lock().unwrap().stop();
    proxy.restore()?;
    result
}
