#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{Context, Result};
use nsh_engine::{HostCall, HostChannel};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    sync::mpsc,
    thread,
};

#[cfg(target_os = "linux")]
use nsh_platform_linux as backend;
#[cfg(windows)]
use nsh_platform_windows as backend;

fn run() -> Result<()> {
    let bundle_dir = std::env::current_exe()?
        .parent()
        .context("找不到 Relay 本机资源")?
        .join("nsh");
    // Only the bundled bytecode next to the installed executable is loaded.
    let bundle = unsafe { backend::Bundle::read_trusted(&bundle_dir.join("bundle.nshc")) }
        .map_err(|error| anyhow::anyhow!("NSH 界面加载失败：{error}"))?;
    let host = HostChannel::new();
    let (send, receive) = mpsc::channel::<HostCall>();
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
            let _ = send.send(call);
        });
    }
    // The engine callback must return immediately. A single pipe worker keeps
    // replies ordered even when multiple widgets request state concurrently.
    thread::spawn(move || {
        let mut output = io::stdout().lock();
        let mut input = io::stdin().lock();
        for call in receive {
            let result = (|| -> Result<Value> {
                serde_json::to_writer(
                    &mut output,
                    &json!({"name": call.name(), "data": call.data()}),
                )?;
                output.write_all(b"\n")?;
                output.flush()?;
                let mut response = String::new();
                anyhow::ensure!(input.read_line(&mut response)? != 0, "Relay 服务已退出");
                Ok(serde_json::from_str(&response)?)
            })();
            let mut response = match result {
                Ok(value) => value,
                Err(error) => {
                    eprintln!("Relay UI bridge disconnected: {error:#}");
                    // A GUI that has lost its tray must not absorb a later
                    // single-instance activation with a broken host connection.
                    std::process::exit(1);
                }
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
