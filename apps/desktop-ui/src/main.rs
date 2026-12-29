#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{Context, Result};
use nsh_engine::{HostCall, HostChannel};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Read, Write},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
};

#[cfg(target_os = "linux")]
use nsh_platform_linux as backend;
#[cfg(windows)]
use nsh_platform_windows as backend;

fn disconnected(error: anyhow::Error) -> ! {
    eprintln!("Relay UI bridge disconnected: {error:#}");
    // A GUI that has lost its tray must not absorb a future activation.
    std::process::exit(1)
}

fn run() -> Result<()> {
    let bundle_dir = std::env::current_exe()?
        .parent()
        .context("找不到 Relay 本机资源")?
        .join("nsh");
    // Only the bundled bytecode next to the installed executable is loaded.
    let bundle = unsafe { backend::Bundle::read_trusted(&bundle_dir.join("bundle.nshc")) }
        .map_err(|error| anyhow::anyhow!("NSH 界面加载失败：{error}"))?;
    let host = HostChannel::new();
    let (send, receive) = mpsc::sync_channel::<HostCall>(32);
    for name in [
        "client.command",
        "desktop.state",
        "desktop.toggle-proxy",
        "desktop.toggle-tun",
        "profile.pick-file",
        "logs.export",
    ] {
        let send = send.clone();
        host.handle(name, move |call| {
            if let Err(error) = send.try_send(call) {
                let (call, text) = match error {
                    mpsc::TrySendError::Full(call) => (call, "操作队列已满，请稍后重试"),
                    mpsc::TrySendError::Disconnected(call) => (call, "Relay 服务已退出"),
                };
                call.reply(Err(text.to_owned()));
            }
        });
    }
    // The NSH callback never waits for I/O. A bounded pending map plus an
    // independent reader avoids blocking snapshots behind a long download.
    let pending = Arc::new((Mutex::new(BTreeMap::<u64, HostCall>::new()), Condvar::new()));
    let write_pending = pending.clone();
    thread::spawn(move || {
        let mut output = io::stdout().lock();
        let mut next_id = 0u64;
        for call in receive {
            next_id += 1;
            let request = json!({"id":next_id,"name": call.name(), "data": call.data()});
            let mut calls = write_pending.0.lock().unwrap();
            while calls.len() >= 16 {
                calls = write_pending.1.wait(calls).unwrap();
            }
            calls.insert(next_id, call);
            drop(calls);
            let written = (|| -> Result<()> {
                serde_json::to_writer(&mut output, &request)?;
                output.write_all(b"\n")?;
                output.flush()?;
                Ok(())
            })();
            if let Err(error) = written {
                disconnected(error);
            }
        }
    });
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            let result = (|| -> Result<(u64, Value)> {
                let mut response = String::new();
                anyhow::ensure!(
                    (&mut input)
                        .take(64 * 1024 * 1024 + 1)
                        .read_line(&mut response)?
                        != 0
                        && response.ends_with('\n'),
                    "Relay 服务已退出或响应不完整"
                );
                let value: Value = serde_json::from_str(&response)?;
                let id = value["id"].as_u64().context("响应缺少请求编号")?;
                Ok((id, value))
            })();
            let (id, mut response) = match result {
                Ok(value) => value,
                Err(error) => disconnected(error),
            };
            let call = pending.0.lock().unwrap().remove(&id);
            pending.1.notify_one();
            let Some(call) = call else {
                disconnected(anyhow::anyhow!("未知 Relay 响应编号"));
            };
            let reply = match response.get("error").and_then(Value::as_str) {
                Some(error) => Err(error.to_owned()),
                None => Ok(response["result"].take()),
            };
            call.reply(reply);
        }
    });
    backend::set_ui_sets(vec![nsh_base::registry()]);
    let status = backend::run_app(
        backend::AppSource::Bundle(bundle),
        backend::AppOptions {
            host,
            asset_base: Some(backend::AssetBase::Directory(bundle_dir.join("assets"))),
            app_id: "net.relay.client".into(),
            title: "Relay".into(),
            size: (1080, 780),
            single_instance: true,
            ..Default::default()
        },
    );
    #[cfg(target_os = "linux")]
    anyhow::ensure!(
        status == backend::gtk4::glib::ExitCode::SUCCESS,
        "Relay 界面异常退出"
    );
    #[cfg(windows)]
    anyhow::ensure!(
        status == std::process::ExitCode::SUCCESS,
        "Relay 界面异常退出"
    );
    Ok(())
}

fn main() {
    let mut logging = nsh_engine::logging::LogOptions::default();
    logging.output = Some(Box::new(|record| {
        eprintln!("{} {}: {}", record.level(), record.target(), record.args())
    }));
    nsh_engine::logging::install(logging);
    if let Err(error) = run() {
        eprintln!("Relay: {error:#}");
        std::process::exit(1);
    }
}
