//! The tray owns Mihomo and the OS proxy settings; the UI is a native NSH
//! child process. Its private pipes carry commands without a bearer token or
//! new listening interface.
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
        Arc,
    },
    thread::{self, JoinHandle},
};

#[derive(Deserialize)]
struct Call {
    id: u64,
    name: String,
    data: Value,
}

struct Response {
    id: u64,
    snapshot: bool,
    result: Result<Value, String>,
}

#[derive(Clone)]
pub struct Reply {
    id: u64,
    snapshot: bool,
    output: SyncSender<Response>,
}

impl Reply {
    pub fn send(self, result: Result<Value, String>) -> Result<()> {
        self.output
            .try_send(Response {
                id: self.id,
                snapshot: self.snapshot,
                result,
            })
            .map_err(|_| anyhow::anyhow!("Relay 界面响应队列不可用"))
    }
}

pub struct Request {
    pub name: String,
    pub data: Value,
    pub reply: Reply,
}

type Work = Box<dyn FnOnce() + Send>;

/// Each lane runs bounded work serially without blocking the tray or renderer.
/// Closing prevents queued jobs from starting; the active normal operation is
/// joined before restoring proxy state and stopping the core.
pub struct Worker {
    sender: Option<SyncSender<Work>>,
    stopped: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn new(name: &str, capacity: usize) -> Result<Self> {
        let (sender, receive) = mpsc::sync_channel::<Work>(capacity);
        let stopped = Arc::new(AtomicBool::new(false));
        let cancellation = stopped.clone();
        let thread = thread::Builder::new().name(name.into()).spawn(move || {
            for job in receive {
                if cancellation.load(Ordering::Acquire) {
                    break;
                }
                job();
            }
        })?;
        Ok(Self {
            sender: Some(sender),
            stopped,
            thread: Some(thread),
        })
    }

    pub fn submit(&self, job: impl FnOnce() + Send + 'static) -> Result<()> {
        let sender = self.sender.as_ref().context("Relay 正在退出")?;
        sender.try_send(Box::new(job)).map_err(|error| match error {
            mpsc::TrySendError::Full(_) => anyhow::anyhow!("操作队列已满，请稍后重试"),
            mpsc::TrySendError::Disconnected(_) => anyhow::anyhow!("操作服务已退出"),
        })
    }

    pub fn submit_request(
        &self,
        request: Request,
        execute: impl FnOnce(&Request) -> Result<Value> + Send + 'static,
        finished: impl FnOnce() + Send + 'static,
    ) -> bool {
        let error_reply = request.reply.clone();
        let submitted = self.submit(move || {
            let result = execute(&request).map_err(|error| format!("{error:#}"));
            let _ = request.reply.send(result);
            finished();
        });
        if let Err(error) = submitted {
            let _ = error_reply.send(Err(format!("{error:#}")));
            return false;
        }
        true
    }

    #[cfg(target_os = "linux")]
    pub fn cancellation(&self) -> Arc<AtomicBool> {
        self.stopped.clone()
    }

    pub fn check_alive(&self) -> Result<()> {
        anyhow::ensure!(
            self.thread
                .as_ref()
                .is_some_and(|thread| !thread.is_finished()),
            "Relay 操作线程异常退出"
        );
        Ok(())
    }

    pub fn close(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.sender.take();
    }

    pub fn join(&mut self) -> Result<()> {
        self.close();
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| anyhow::anyhow!("Relay 操作线程异常退出"))?;
        }
        Ok(())
    }

    /// The core must permanently fence deferred commits before abandoning a
    /// download that is already in progress. Process exit then ends that worker.
    pub fn detach(&mut self) {
        self.close();
        self.thread.take();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.join();
    }
}

pub struct DesktopUi {
    executable: PathBuf,
    startup_log: PathBuf,
    children: Vec<Child>,
    #[cfg(windows)]
    job: relay_core::Job,
}

impl DesktopUi {
    pub fn new(executable: PathBuf, startup_log: PathBuf) -> Result<Self> {
        Ok(Self {
            executable,
            startup_log,
            children: Vec::new(),
            #[cfg(windows)]
            job: relay_core::Job::new()?,
        })
    }

    pub fn open(&mut self, dispatch: impl Fn(Request) -> bool + Send + 'static) -> Result<()> {
        let mut log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.startup_log)
            .with_context(|| format!("无法打开界面启动日志：{}", self.startup_log.display()))?;
        if log.metadata()?.len() > 1024 * 1024 {
            log.set_len(0)?;
        }
        writeln!(log, "\nRelay {} UI launch", env!("CARGO_PKG_VERSION"))?;
        let mut status_log = log.try_clone()?;
        let mut command = Command::new(&self.executable);
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::process::CommandExt;
            let parent = std::process::id();
            unsafe {
                command.pre_exec(move || {
                    if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    if libc::getppid() as u32 != parent {
                        return Err(std::io::Error::other("Relay 服务已退出"));
                    }
                    Ok(())
                });
            }
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log))
            .spawn()
            .context("无法启动 Relay 原生界面")?;
        #[cfg(windows)]
        if let Err(error) = self.job.attach(&child) {
            // Fast single-instance forwarding may already have exited normally.
            if child.try_wait()?.is_some_and(|status| status.success()) {
                return Ok(());
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.context("无法将界面进程纳入 Relay 生命周期"));
        }
        let input = child.stdout.take().unwrap();
        let mut output = child.stdin.take().unwrap();
        self.children.push(child);
        // NSH's own single-instance handling focuses the previous window when
        // another tray activation launches the runner again.
        // The bundled renderer permits up to sixteen outstanding requests.
        // Read and write independently so deferred I/O cannot head-of-line
        // block a later snapshot. Replies carry the requesting call's ID.
        let (responses, receive) = mpsc::sync_channel::<Response>(16);
        thread::spawn(move || {
            let mut snapshot_logged = false;
            for response in receive {
                let mut result = json!({"id": response.id});
                match response.result {
                    Ok(value) => result["result"] = value,
                    Err(error) => result["error"] = Value::String(error),
                }
                if serde_json::to_writer(&mut output, &result).is_err()
                    || output
                        .write_all(b"\n")
                        .and_then(|_| output.flush())
                        .is_err()
                {
                    break;
                }
                if !snapshot_logged && response.snapshot && result.get("result").is_some() {
                    let _ = writeln!(status_log, "Relay UI host snapshot ready");
                    snapshot_logged = true;
                }
            }
        });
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
                let snapshot = call.name == "client.command" && call.data["command"] == "snapshot";
                if !dispatch(Request {
                    name: call.name,
                    data: call.data,
                    reply: Reply {
                        id: call.id,
                        snapshot,
                        output: responses.clone(),
                    },
                }) {
                    break;
                }
            }
        });
        Ok(())
    }

    pub fn check_exit(&mut self) -> Result<()> {
        let mut failed = None;
        self.children.retain_mut(|child| match child.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                if !status.success() {
                    failed = Some(status.to_string());
                }
                false
            }
            Err(error) => {
                failed = Some(error.to_string());
                true
            }
        });
        if let Some(status) = failed {
            anyhow::bail!(
                "Relay 原生界面异常退出（{status}）。启动日志：{}",
                self.startup_log.display()
            );
        }
        Ok(())
    }

    pub fn shutdown(&mut self) -> Result<()> {
        let mut failure = None;
        self.children.retain_mut(|child| {
            let result = (|| -> std::io::Result<()> {
                if child.try_wait()?.is_none() {
                    if let Err(error) = child.kill() {
                        if child.try_wait()?.is_none() {
                            return Err(error);
                        }
                    }
                }
                child.wait()?;
                Ok(())
            })();
            match result {
                Ok(()) => false,
                Err(error) => {
                    failure = Some(error);
                    true
                }
            }
        });
        if let Some(error) = failure {
            return Err(error).context("未能退出 Relay 原生界面进程");
        }
        Ok(())
    }
}

impl Drop for DesktopUi {
    fn drop(&mut self) {
        let _ = self.shutdown();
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
    fn native_child_failure_is_reported_and_stderr_is_preserved() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let executable = dir.path().join("ui-fixture");
        let log = dir.path().join("ui-startup.log");
        fs::write(
            &executable,
            "#!/bin/sh\necho renderer-start-failed >&2\nexit 7\n",
        )?;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
        let mut ui = DesktopUi::new(executable, log.clone())?;
        ui.open(|_| false)?;
        assert_eq!(ui.children[0].wait()?.code(), Some(7));
        let error = ui.check_exit().unwrap_err().to_string();
        assert!(error.contains("7") && error.contains("ui-startup.log"));
        assert!(fs::read_to_string(log)?.contains("renderer-start-failed"));
        assert!(ui.check_exit().is_ok());
        Ok(())
    }

    #[test]
    fn shutdown_reaps_every_owned_renderer_and_allows_fresh_launch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let executable = dir.path().join("ui-fixture");
        fs::write(&executable, "#!/bin/sh\nexec sleep 300\n")?;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
        let mut ui = DesktopUi::new(executable, dir.path().join("ui-startup.log"))?;
        ui.open(|_| false)?;
        ui.open(|_| false)?;
        let pids: Vec<_> = ui.children.iter().map(Child::id).collect();
        ui.shutdown()?;
        assert!(ui.children.is_empty());
        for pid in pids {
            assert_eq!(unsafe { libc::kill(pid as i32, 0) }, -1);
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH)
            );
        }
        ui.shutdown()?;
        ui.open(|_| false)?;
        assert!(ui.children[0].try_wait()?.is_none());
        ui.shutdown()?;
        Ok(())
    }

    #[test]
    fn native_child_exchanges_ordered_commands_through_private_pipes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let executable = dir.path().join("ui-fixture");
        fs::write(
            &executable,
            r#"#!/bin/sh
printf '%s\n' '{"id":1,"name":"client.command","data":{"command":"snapshot"}}'
IFS= read -r first || exit 1
printf '%s\n' '{"id":2,"name":"desktop.toggle-tun","data":{}}'
IFS= read -r second || exit 1
printf '%s\n%s\n' "$first" "$second" > "$0.response"
"#,
        )?;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
        let mut ui = DesktopUi::new(executable.clone(), dir.path().join("ui-startup.log"))?;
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
        assert!(fs::read_to_string(dir.path().join("ui-startup.log"))?
            .contains("Relay UI host snapshot ready"));
        let response = fs::read_to_string(executable.with_extension("response"))?;
        let messages: Vec<Value> = response
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()?;
        assert_eq!(
            messages,
            [
                json!({"id":1,"result": {"running": true}}),
                json!({"id":2,"error": "授权已取消"})
            ]
        );
        Ok(())
    }

    #[test]
    fn native_pipes_allow_snapshot_to_complete_before_deferred_work() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let executable = dir.path().join("ui-fixture");
        fs::write(
            &executable,
            r#"#!/bin/sh
printf '%s\n' '{"id":1,"name":"client.command","data":{"command":"slow"}}' '{"id":2,"name":"client.command","data":{"command":"snapshot"}}'
IFS= read -r first || exit 1
IFS= read -r second || exit 1
printf '%s\n%s\n' "$first" "$second" > "$0.response"
"#,
        )?;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
        let mut ui = DesktopUi::new(executable.clone(), dir.path().join("ui-startup.log"))?;
        use std::{
            sync::Mutex,
            time::{Duration, Instant},
        };
        let normal = Worker::new("fixture-normal", 2)?;
        let deferred = Worker::new("fixture-deferred", 2)?;
        let (released, waiting) = mpsc::sync_channel::<()>(1);
        let waiting = Arc::new(Mutex::new(waiting));
        ui.open(move |request| {
            if request.data["command"] == "slow" {
                let waiting = waiting.clone();
                return deferred.submit_request(
                    request,
                    move |_| {
                        waiting
                            .lock()
                            .unwrap()
                            .recv_timeout(Duration::from_secs(2))?;
                        Ok(json!("slow"))
                    },
                    || {},
                );
            }
            let released = released.clone();
            normal.submit_request(
                request,
                |_| Ok(json!("snapshot")),
                move || {
                    let _ = released.send(());
                },
            )
        })?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = ui.children[0].try_wait()? {
                assert!(status.success());
                break;
            }
            if Instant::now() >= deadline {
                ui.shutdown()?;
                anyhow::bail!("native pipe did not deliver both correlated replies");
            }
            thread::sleep(Duration::from_millis(10));
        }
        let responses = fs::read_to_string(executable.with_extension("response"))?;
        let actual: Vec<Value> = responses
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()?;
        assert_eq!(
            actual,
            [
                json!({"id":2,"result":"snapshot"}),
                json!({"id":1,"result":"slow"})
            ]
        );
        Ok(())
    }

    #[test]
    fn worker_queue_is_bounded_and_does_not_execute_pending_jobs_after_close() -> Result<()> {
        use std::time::Duration;
        let mut worker = Worker::new("test-worker", 1)?;
        let (started, waiting) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        worker.submit(move || {
            started.send(()).unwrap();
            blocked.recv().unwrap();
        })?;
        waiting.recv_timeout(Duration::from_secs(2))?;
        let (ran, should_not_run) = mpsc::channel();
        worker.submit(move || {
            let _ = ran.send(());
        })?;
        assert!(worker.submit(|| {}).is_err());
        worker.close();
        release.send(())?;
        worker.join()?;
        assert!(should_not_run.try_recv().is_err());
        Ok(())
    }
}
