use crate::proxy::Proxy;
use anyhow::{ensure, Context, Result};
use ksni::blocking::TrayMethods;
use relay_core::Engine;
use std::{
    env,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    time::Duration,
};

#[derive(Clone, Copy)]
enum Action {
    Home,
    Settings,
    System,
    Tun,
    Exit,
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
                label: "打开面板".into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.actions.send(Action::Home);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "订阅与配置".into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.actions.send(Action::Settings);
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

fn open(url: &str) -> Result<()> {
    ensure!(
        Command::new("systemd-run")
            .args([
                "--user",
                "--scope",
                "--quiet",
                "--collect",
                "--description=Relay browser",
                "--",
                "xdg-open"
            ])
            .arg(url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?
            .success(),
        "无法打开默认浏览器"
    );
    Ok(())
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
    let binary = relay_core::active_binary(&dir, "/usr/lib/relay/mihomo".into())?;
    let mut engine = Engine::open(dir.clone(), binary)?;
    proxy.restore()?;
    relay_core::install_ui(&PathBuf::from("/usr/share/relay/ui"), &dir.join("ui"))?;
    engine.on_proxy_changed(move |port| Proxy::new(&dir).retarget(port));
    if let Err(error) = engine.start() {
        show_error(&format!("{error:#}"));
    }
    let first_run = !engine.configured();
    let shared = Arc::new(Mutex::new(engine));
    let url = relay_core::serve(shared.clone())?;
    let stopped = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT] {
        signal_hook::flag::register(signal, stopped.clone())?;
    }
    let (actions, receiver) = mpsc::channel();
    let handle = Tray {
        actions,
        state: State::default(),
    }
    .spawn()?;
    if first_run {
        if let Err(error) = open(&url) {
            show_error(&format!("{error:#}"));
        }
    }
    let result = (|| -> Result<()> {
        while !stopped.load(Ordering::Relaxed) && !handle.is_closed() {
            let action = receiver.recv_timeout(Duration::from_secs(2)).ok();
            if matches!(action, Some(Action::Exit)) {
                break;
            }
            if let Some(action) = action {
                let applied = (|| -> Result<()> {
                    if matches!(action, Action::Settings) {
                        return open(&url);
                    }
                    let mut engine = shared.lock().unwrap();
                    match action {
                        Action::Home => {
                            let destination = match engine.configured() && engine.running() {
                                true => engine.panel(),
                                false => url.clone(),
                            };
                            drop(engine);
                            open(&destination)?;
                        }
                        Action::System if proxy.active()? => proxy.restore()?,
                        Action::System => {
                            if !engine.running() {
                                engine.start()?;
                            }
                            proxy.enable(engine.port)?;
                        }
                        Action::Tun => {
                            let enabled = !engine.tun_active();
                            if enabled {
                                engine.authorize_tun()?;
                            }
                            engine.set_tun(enabled, None)?;
                        }
                        _ => (),
                    }
                    Ok(())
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
