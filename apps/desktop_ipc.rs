//! The tray owns Mihomo and the OS proxy settings; the UI is a native NSH
//! child process. Its private pipes carry commands without a bearer token or
//! new listening interface.
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, SyncSender},
    thread,
};

#[derive(Deserialize)]
struct Call {
    name: String,
    data: Value,
}

pub struct Request {
    pub name: String,
    pub data: Value,
    pub reply: SyncSender<Result<Value, String>>,
}

pub struct DesktopUi {
    executable: PathBuf,
    children: Vec<Child>,
}

impl DesktopUi {
    pub fn new(executable: PathBuf) -> Self {
        Self {
            executable,
            children: Vec::new(),
        }
    }

    pub fn open(&mut self, dispatch: impl Fn(Request) -> bool + Send + 'static) -> Result<()> {
        self.children
            .retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_))));
        let mut child = Command::new(&self.executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("无法启动 Relay 原生界面")?;
        let input = child.stdout.take().unwrap();
        let mut output = child.stdin.take().unwrap();
        self.children.push(child);
        // NSH's own single-instance handling focuses the previous window when
        // another tray activation launches the runner again.
        thread::spawn(move || {
            let mut input = BufReader::new(input);
            loop {
                let mut line = String::new();
                match (&mut input).take(26_000_001).read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if !line.ends_with('\n') => break,
                    Ok(_) => (),
                }
                let Ok(call) = serde_json::from_str::<Call>(&line) else {
                    break;
                };
                let (reply, response) = mpsc::sync_channel(1);
                if !dispatch(Request {
                    name: call.name,
                    data: call.data,
                    reply,
                }) {
                    break;
                }
                let result = match response.recv() {
                    Ok(Ok(value)) => json!({"result": value}),
                    Ok(Err(error)) => json!({"error": error}),
                    Err(_) => break,
                };
                if serde_json::to_writer(&mut output, &result).is_err()
                    || output
                        .write_all(b"\n")
                        .and_then(|_| output.flush())
                        .is_err()
                {
                    break;
                }
            }
        });
        Ok(())
    }
}

impl Drop for DesktopUi {
    fn drop(&mut self) {
        for child in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub fn read_profile(path: &Path) -> Result<Value> {
    let file = std::fs::File::open(path)?;
    let mut yaml = String::new();
    file.take(4 * 1024 * 1024 + 1).read_to_string(&mut yaml)?;
    anyhow::ensure!(yaml.len() <= 4 * 1024 * 1024, "配置文件超过 4 MiB");
    let name = path.file_stem().context("缺少配置名称")?.to_string_lossy();
    Ok(json!({"name": name, "yaml": yaml}))
}

pub fn export_logs(path: &Path, data: &Value) -> Result<Value> {
    let text = data["text"].as_str().context("日志内容无效")?;
    anyhow::ensure!(text.len() <= 2 * 1024 * 1024, "日志文件超过 2 MiB");
    std::fs::write(path, text)?;
    Ok(json!(true))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn exported_logs_preserve_utf8_and_do_not_create_invalid_payload() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("logs.txt");
        let text = "time=now level=info msg=测试\n";
        assert_eq!(export_logs(&path, &json!({"text":text}))?, json!(true));
        assert_eq!(fs::read_to_string(&path)?, text);
        assert!(export_logs(&path, &json!({})).is_err());
        assert_eq!(fs::read_to_string(&path)?, text);
        Ok(())
    }

    #[test]
    fn native_child_exchanges_ordered_commands_through_private_pipes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let executable = dir.path().join("ui-fixture");
        fs::write(
            &executable,
            r#"#!/bin/sh
printf '%s\n' '{"name":"client.command","data":{"command":"snapshot"}}'
IFS= read -r first || exit 1
printf '%s\n' '{"name":"desktop.toggle-tun","data":{}}'
IFS= read -r second || exit 1
printf '%s\n%s\n' "$first" "$second" > "$0.response"
"#,
        )?;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
        let mut ui = DesktopUi::new(executable.clone());
        ui.open(|request| {
            let result = match request.name.as_str() {
                "client.command" if request.data["command"] == "snapshot" => {
                    Ok(json!({"running": true}))
                }
                "desktop.toggle-tun" => Err("授权已取消".into()),
                _ => Err("unexpected fixture command".into()),
            };
            request.reply.send(result).is_ok()
        })?;
        assert!(ui.children[0].wait()?.success());
        let response = fs::read_to_string(executable.with_extension("response"))?;
        let messages: Vec<Value> = response
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()?;
        assert_eq!(
            messages,
            [
                json!({"result": {"running": true}}),
                json!({"error": "授权已取消"})
            ]
        );
        Ok(())
    }
}
