mod config;
#[cfg(windows)]
mod job;
mod profiles;
mod sync;
#[cfg(windows)]
mod update;
#[cfg(target_os = "linux")]
#[path = "update_linux.rs"]
mod update;
mod web;
#[cfg(any(windows, target_os = "linux"))]
pub use update::active_binary;

use anyhow::{bail, ensure, Context, Result};
use fs2::FileExt;
use profiles::Profiles;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub type Shared = Arc<Mutex<Engine>>;
pub use web::serve;

const DEFAULT_YAML: &str = "mode: rule\nlog-level: info\nrules:\n  - MATCH,DIRECT\n";

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ports {
    settings: Option<std::num::NonZeroU16>,
    controller: Option<std::num::NonZeroU16>,
}

pub struct Engine {
    pub dir: PathBuf,
    binary: PathBuf,
    profiles: Profiles,
    ports: Ports,
    settings_port: u16,
    settings_listener: Option<TcpListener>,
    controller: u16,
    pub port: u16,
    start_error: Option<String>,
    #[cfg(any(windows, target_os = "linux"))]
    proxy_changed: Option<Box<dyn Fn(u16) -> Result<()> + Send>>,
    secret: String,
    child: Option<Child>,
    tun: bool,
    fd: Option<i32>,
    _lock: File,
    #[cfg(windows)]
    job: job::Job,
}

pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("缺少配置目录")?)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

pub fn install_ui(source: &Path, target: &Path) -> Result<()> {
    if target.join("index.html").is_file() {
        return Ok(());
    }
    fn copy_dir(source: &Path, target: &Path) -> Result<()> {
        fs::create_dir_all(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let dest = target.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy_dir(&entry.path(), &dest)?;
                continue;
            }
            fs::copy(entry.path(), dest)?;
        }
        Ok(())
    }
    ensure!(source.join("index.html").is_file(), "安装包缺少 zashboard");
    let staging = tempfile::tempdir_in(target.parent().context("缺少面板目录")?)?;
    copy_dir(source, staging.path())?;
    if target.exists() {
        fs::remove_dir_all(target)?;
    }
    fs::rename(staging.path(), target)?;
    Ok(())
}

impl Engine {
    pub fn open(dir: PathBuf, binary: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("client.lock"))?;
        lock.try_lock_exclusive().context("客户端已在运行")?;
        let profiles = Profiles::open(&dir)?;
        let ports: Ports = match fs::read(dir.join("ports.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("无法读取应用端口设置")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ports::default(),
            Err(e) => return Err(e.into()),
        };
        let proxy = config::mixed_port(
            profiles
                .active
                .as_ref()
                .map_or(DEFAULT_YAML, |item| &item.yaml),
        )?;
        let requested_controller = ports.controller.map(|port| port.get());
        let settings_listener = reserve_port(
            "Relay 设置页",
            ports.settings.map(|port| port.get()),
            &[proxy, requested_controller],
        )?;
        let settings_port = settings_listener.local_addr()?.port();
        // Keep settings accessible if a fixed controller port is occupied at startup.
        let automatic_controller = requested_controller
            .is_none()
            .then(|| reserve_port("zashboard 控制器", None, &[proxy, Some(settings_port)]))
            .transpose()?;
        let controller = match automatic_controller.as_ref() {
            Some(listener) => listener.local_addr()?.port(),
            None => requested_controller.unwrap(),
        };
        let port = match proxy {
            Some(port) => port,
            None => reserve_port("本机代理", None, &[Some(settings_port), Some(controller)])?
                .local_addr()?
                .port(),
        };
        Ok(Self {
            dir,
            binary,
            profiles,
            ports,
            settings_port,
            settings_listener: Some(settings_listener),
            controller,
            port,
            start_error: None,
            #[cfg(any(windows, target_os = "linux"))]
            proxy_changed: None,
            secret: Uuid::new_v4().simple().to_string(),
            child: None,
            tun: false,
            fd: None,
            _lock: lock,
            #[cfg(windows)]
            job: job::Job::new()?,
        })
    }

    pub fn panel(&self) -> String {
        format!("http://127.0.0.1:{0}/ui/#/setup?hostname=127.0.0.1&port={0}&secret={1}&disableUpgradeCore=1&disableTunMode=1", self.controller, self.secret)
    }
    pub fn configured(&self) -> bool {
        self.profiles.active.is_some()
    }
    #[cfg(any(windows, target_os = "linux"))]
    pub fn on_proxy_changed(&mut self, update: impl Fn(u16) -> Result<()> + Send + 'static) {
        self.proxy_changed = Some(Box::new(update));
    }
    pub fn running(&mut self) -> bool {
        matches!(self.child.as_mut().map(Child::try_wait), Some(Ok(None)))
    }
    pub fn tun_active(&mut self) -> bool {
        self.tun && self.running()
    }
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.binary);
        cmd.current_dir(&self.dir).arg("-d").arg(&self.dir);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        #[cfg(unix)]
        {
            let inherited = self.fd;
            use std::os::unix::process::CommandExt;
            unsafe {
                cmd.pre_exec(move || {
                    #[cfg(any(target_os = "android", target_os = "linux"))]
                    if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) < 0
                        || libc::getppid() == 1
                    {
                        return Err(std::io::Error::other("客户端进程已退出"));
                    }
                    if let Some(fd) = inherited {
                        if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                    }
                    Ok(())
                });
            }
        }
        cmd
    }

    fn api(&self, method: &str, route: &str) -> ureq::Request {
        ureq::request(
            method,
            &format!("http://127.0.0.1:{}{route}", self.controller),
        )
        .set("Authorization", &format!("Bearer {}", self.secret))
        .timeout(Duration::from_secs(3))
    }

    fn active_yaml(&self) -> &str {
        self.profiles
            .active
            .as_ref()
            .map_or(DEFAULT_YAML, |item| &item.yaml)
    }

    fn prepare(&self, yaml: &str, port: u16) -> Result<tempfile::NamedTempFile> {
        let rendered =
            config::render(yaml, self.controller, port, &self.secret, self.tun, self.fd)?;
        let mut candidate = tempfile::Builder::new()
            .suffix(".yaml")
            .tempfile_in(&self.dir)?;
        candidate.write_all(rendered.as_bytes())?;
        candidate.as_file().sync_all()?;
        let output = self
            .command()
            .arg("-t")
            .arg("-f")
            .arg(candidate.path())
            .output()
            .context("无法执行 Mihomo")?;
        ensure!(
            output.status.success(),
            "配置校验失败\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(candidate)
    }
    fn launch(&mut self) -> Result<()> {
        let log = File::create(self.dir.join("mihomo.log"))?;
        self.child = Some(
            self.command()
                .arg("-f")
                .arg(self.dir.join("runtime.yaml"))
                .stdout(Stdio::from(log.try_clone()?))
                .stderr(Stdio::from(log))
                .spawn()?,
        );
        #[cfg(windows)]
        if let Err(error) = self.job.attach(self.child.as_ref().unwrap()) {
            self.stop();
            return Err(error);
        }
        let result = self.wait_ready(0);
        if result.is_err() {
            self.stop();
        }
        result
    }

    fn wait_ready(&mut self, log_offset: u64) -> Result<()> {
        let mut log = File::open(self.dir.join("mihomo.log"))?;
        log.seek(SeekFrom::Start(log_offset))?;
        let mut messages = String::new();
        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline && self.running() {
            log.read_to_string(&mut messages)?;
            if self.tun {
                if let Some(reason) = messages
                    .lines()
                    .find(|line| line.contains("Start TUN listening error"))
                {
                    bail!("{reason}");
                }
            }
            if let Ok(response) = self.api("GET", "/configs").call() {
                let info: Value = response.into_json()?;
                let port_ready = TcpStream::connect_timeout(
                    &SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port).into(),
                    Duration::from_millis(150),
                )
                .is_ok();
                if port_ready
                    && info["mixed-port"] == self.port
                    && info["tun"]["enable"].as_bool().unwrap_or(false) == self.tun
                {
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(120));
        }
        log.read_to_string(&mut messages)?;
        bail!(
            "Mihomo 未就绪\n{}",
            messages
                .lines()
                .rev()
                .take(5)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n")
        )
    }

    #[cfg(any(windows, target_os = "linux"))]
    fn reload(&mut self, path: &Path) -> Result<()> {
        let log_offset = fs::metadata(self.dir.join("mihomo.log"))?.len();
        self.api("PUT", "/configs?force=true")
            .timeout(Duration::from_secs(25))
            .send_json(json!({"path":path}))?;
        self.wait_ready(log_offset)
    }

    pub fn start(&mut self) -> Result<()> {
        let result = (|| {
            if !self.running() {
                reserve_port(
                    "zashboard 控制器",
                    Some(self.controller),
                    &[Some(self.port), Some(self.settings_port)],
                )?;
                reserve_port("本机代理", Some(self.port), &[Some(self.settings_port)])?;
            }
            self.prepare(self.active_yaml(), self.port)?
                .persist(self.dir.join("runtime.yaml"))?;
            self.stop();
            self.launch()
        })();
        self.start_error = result.as_ref().err().map(|error| format!("{error:#}"));
        result
    }
    pub fn set_tun(&mut self, enabled: bool, fd: Option<i32>) -> Result<()> {
        let previous = (self.tun, self.fd);
        self.tun = enabled;
        self.fd = fd;
        let candidate = match self.prepare(self.active_yaml(), self.port) {
            Ok(candidate) => candidate,
            Err(error) => {
                (self.tun, self.fd) = previous;
                return Err(error);
            }
        };
        let applied = (|| {
            #[cfg(any(windows, target_os = "linux"))]
            if self.running() {
                self.reload(candidate.path())?;
                candidate.persist(self.dir.join("runtime.yaml"))?;
                return Ok(());
            }
            candidate.persist(self.dir.join("runtime.yaml"))?;
            self.stop();
            self.launch()
        })();
        if let Err(error) = applied {
            (self.tun, self.fd) = previous;
            #[cfg(any(windows, target_os = "linux"))]
            if self.running() {
                self.reload(&self.dir.join("runtime.yaml"))
                    .context(format!("模式切换失败，恢复原模式也失败：{error:#}"))?;
                return Err(error);
            }
            self.start()
                .context(format!("模式切换失败，恢复原模式也失败：{error:#}"))?;
            return Err(error);
        }
        self.start_error = None;
        Ok(())
    }
    pub fn detach_vpn(&mut self) -> Result<()> {
        self.stop();
        self.fd = None;
        self.tun = false;
        self.start()
    }
    fn save_profiles(&mut self, next: Profiles) -> Result<()> {
        atomic_write(&self.dir.join("profiles.json"), &serde_json::to_vec(&next)?)?;
        self.profiles = next;
        Ok(())
    }

    fn activate(&mut self, next: Profiles) -> Result<()> {
        let candidate = &next.active.as_ref().unwrap().yaml;
        let explicit = config::mixed_port(candidate)?;
        let reserved = [
            Some(self.settings_port),
            Some(self.controller),
            self.ports.settings.map(|port| port.get()),
            self.ports.controller.map(|port| port.get()),
        ];
        let next_port = match explicit {
            Some(port) => {
                ensure!(
                    !reserved.contains(&Some(port)),
                    "mixed-port {port} 与 Relay 设置页或 zashboard 控制器端口冲突"
                );
                port
            }
            None if config::mixed_port(self.active_yaml())?.is_none()
                && !reserved.contains(&Some(self.port)) =>
            {
                self.port
            }
            None => reserve_port("本机代理", None, &reserved)?
                .local_addr()?
                .port(),
        };
        let was_running = self.running();
        if !was_running {
            reserve_port("zashboard 控制器", Some(self.controller), &[])?;
        }
        if !was_running || next_port != self.port {
            reserve_port("mixed-port", Some(next_port), &[])?;
        }
        self.prepare(candidate, next_port)?
            .persist(self.dir.join("runtime.yaml"))?;
        let previous_port = self.port;
        self.stop();
        self.port = next_port;
        let applied = (|| {
            self.launch()?;
            #[cfg(any(windows, target_os = "linux"))]
            if next_port != previous_port {
                if let Some(update) = &self.proxy_changed {
                    update(next_port)?;
                }
            }
            self.save_profiles(next)
        })();
        if let Err(error) = applied {
            self.stop();
            self.port = previous_port;
            if was_running {
                self.start()
                    .context(format!("启用失败，恢复原配置也失败：{error:#}"))?;
            }
            #[cfg(any(windows, target_os = "linux"))]
            if next_port != previous_port {
                if let Some(update) = &self.proxy_changed {
                    update(previous_port)
                        .context(format!("启用失败，恢复系统代理也失败：{error:#}"))?;
                }
            }
            return Err(error);
        }
        self.start_error = None;
        Ok(())
    }
    fn status(&mut self) -> Value {
        json!({"running":self.running(), "tun":self.tun_active(), "port":self.port, "panel":self.panel(),
            "profiles":self.profiles.summary(), "proxyFromYaml":config::mixed_port(self.active_yaml()).ok().flatten().is_some(),
            "ports":self.ports, "settingsPort":self.settings_port, "controllerPort":self.controller,
            "startError":self.start_error,
            "windows":cfg!(windows), "desktop":cfg!(any(windows, target_os = "linux"))})
    }
    fn download(&mut self, url: &str) -> Result<ureq::Request> {
        let mut builder = ureq::AgentBuilder::new().try_proxy_from_env(true);
        if self.configured() && self.running() {
            builder = builder.proxy(ureq::Proxy::new(format!("http://127.0.0.1:{}", self.port))?);
        }
        Ok(builder.build().get(url))
    }
    fn action(&mut self, action: &str, body: Value) -> Result<Value> {
        if let Some(operation) = action.strip_prefix("sync-") {
            return self.sync(operation, body);
        }
        if action.starts_with("profile-") {
            return self.profile_action(action, body);
        }
        match action {
            "state" => (),
            "health" => return Ok(json!({"running":self.running(),"tun":self.tun_active()})),
            "ports-save" => {
                let ports: Ports = serde_json::from_value(body)
                    .context("端口必须为 1–65535 间的整数，或者留空")?;
                let settings = ports.settings.map(|port| port.get());
                let controller = ports.controller.map(|port| port.get());
                let proxy = config::mixed_port(self.active_yaml())?;
                for (name, port, other) in [
                    ("Relay 设置页", settings, controller),
                    ("zashboard 控制器", controller, settings),
                ] {
                    if let Some(port) = port {
                        ensure!(
                            Some(port) != other && Some(port) != proxy,
                            "{name}端口 {port} 与其他监听端口冲突"
                        );
                        if port != self.settings_port
                            && !(self.running() && (port == self.controller || port == self.port))
                        {
                            reserve_port(name, Some(port), &[])?;
                        }
                    }
                }
                atomic_write(&self.dir.join("ports.json"), &serde_json::to_vec(&ports)?)?;
                self.ports = ports;
            }
            "update-ui" => {
                self.api("POST", "/upgrade/ui")
                    .timeout(Duration::from_secs(180))
                    .call()?;
            }
            #[cfg(any(windows, target_os = "linux"))]
            "update-core" => self.update_binary()?,
            _ => bail!("未知操作"),
        }
        Ok(self.status())
    }
}

fn reserve_port(name: &str, port: Option<u16>, excluded: &[Option<u16>]) -> Result<TcpListener> {
    if let Some(port) = port {
        ensure!(
            !excluded.contains(&Some(port)),
            "{name}端口 {port} 与其他监听端口冲突"
        );
        return TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .with_context(|| format!("{name}端口 {port} 无法监听，请检查是否被占用"));
    }
    loop {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        if !excluded.contains(&Some(listener.local_addr()?.port())) {
            return Ok(listener);
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}
