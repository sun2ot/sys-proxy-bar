mod config;
mod dns;
mod exit_ip;
mod geo;
#[cfg(windows)]
mod job;
#[cfg(windows)]
pub use job::Job;
mod native;
mod network;
pub use network::NetworkSettings;
mod profiles;
mod rules;
#[cfg(target_os = "linux")]
mod startup;
#[cfg(feature = "legacy-web")]
mod sync;
#[cfg(windows)]
mod update;
#[cfg(target_os = "linux")]
#[path = "update_linux.rs"]
mod update;
#[cfg(feature = "legacy-web")]
mod web;
#[cfg(any(windows, target_os = "linux"))]
pub use update::active_binary;

use anyhow::{bail, ensure, Context, Result};
use profiles::Profiles;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub type Shared = Arc<Mutex<Engine>>;
pub use geo::install_geo_resources;
#[cfg(feature = "legacy-web")]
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
    proxy_from_yaml: bool,
    ports: Ports,
    settings_port: u16,
    #[cfg(any(windows, target_os = "linux", feature = "legacy-web"))]
    settings_listener: Option<TcpListener>,
    #[cfg(any(windows, target_os = "linux"))]
    pac_guard: Option<Arc<()>>,
    controller: u16,
    pub port: u16,
    start_error: Option<String>,
    #[cfg(any(windows, target_os = "linux"))]
    proxy_changed: Option<Box<dyn Fn(u16) -> Result<()> + Send>>,
    secret: String,
    controller_agent: ureq::Agent,
    deferred_gate: Arc<Mutex<()>>,
    exit_probe_gate: Arc<Mutex<()>>,
    deferred_closed: Arc<AtomicBool>,
    route_generation: Arc<AtomicU64>,
    child: Option<Child>,
    preview: bool,
    preview_error: Option<String>,
    started_at: Option<Instant>,
    traffic_sample: Option<native::TrafficSample>,
    mode_override: Option<String>,
    tun: bool,
    fd: Option<i32>,
    _lock: File,
    #[cfg(windows)]
    job: job::Job,
}

struct RouteFence {
    closed: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    expected: u64,
}

impl RouteFence {
    fn check(&self) -> Result<()> {
        ensure!(
            !self.closed.load(Ordering::Acquire)
                && self.generation.load(Ordering::Acquire) == self.expected,
            "运行状态已改变，请重试"
        );
        Ok(())
    }
}

struct DownloadPlan {
    fence: RouteFence,
    proxy_port: Option<u16>,
    agent: ureq::Agent,
}

impl DownloadPlan {
    fn fetch(&self, url: &str, user_agent: &str, timeout: Duration) -> Result<ureq::Response> {
        let mut url = url::Url::parse(url).context("请输入 HTTP(S) 地址")?;
        let deadline = Instant::now() + timeout;
        // Follow redirects on the captured route only, checking cancellation
        // before every request. A redirect cannot silently downgrade HTTPS.
        let https_only = url.scheme() == "https";
        for _ in 0..=5 {
            self.fence.check()?;
            ensure!(
                url.has_host()
                    && (url.scheme() == "https" || (!https_only && url.scheme() == "http")),
                "下载地址或重定向协议无效"
            );
            let remaining = deadline.saturating_duration_since(Instant::now());
            ensure!(!remaining.is_zero(), "下载超时");
            let response = self
                .agent
                .get(url.as_str())
                .set("User-Agent", user_agent)
                .timeout(remaining)
                .call()
                .map_err(|error| match error {
                    ureq::Error::Status(code, _) => anyhow::anyhow!("下载失败：HTTP {code}"),
                    ureq::Error::Transport(_) => anyhow::anyhow!("下载失败，请检查地址和网络"),
                })?;
            self.fence.check()?;
            if !matches!(response.status(), 301 | 302 | 303 | 307 | 308) {
                return Ok(response);
            }
            url = url.join(response.header("Location").context("重定向缺少地址")?)?;
        }
        bail!("下载重定向次数超过限制")
    }

    fn reader<R: Read>(&self, inner: R) -> FencedReader<'_, R> {
        FencedReader {
            inner,
            fence: &self.fence,
        }
    }
}

struct FencedReader<'a, R> {
    inner: R,
    fence: &'a RouteFence,
}

impl<R: Read> Read for FencedReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.fence.check().map_err(std::io::Error::other)?;
        self.inner.read(buffer)
    }
}

pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("缺少配置目录")?)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[cfg(feature = "legacy-web")]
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

// Mihomo stores its Fake-IP pool allocation state in its SIGTERM handler.
// A forced kill would lose that state even when store-fake-ip is enabled.
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
fn stop_android_core(child: &mut Child, grace: Duration) {
    if matches!(child.try_wait(), Ok(None))
        && unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) } == 0
    {
        let deadline = Instant::now() + grace;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => (),
                Err(_) => break,
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Engine {
    pub fn open(dir: PathBuf, binary: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            // Previous releases created the data directory using the user's
            // default umask. Protect old as well as newly created core files.
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("client.lock"))?;
        lock.try_lock()
            .map_err(std::io::Error::from)
            .context("客户端已在运行")?;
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
            proxy_from_yaml: proxy.is_some(),
            ports,
            settings_port,
            #[cfg(any(windows, target_os = "linux", feature = "legacy-web"))]
            settings_listener: Some(settings_listener),
            #[cfg(any(windows, target_os = "linux"))]
            pac_guard: None,
            controller,
            port,
            start_error: None,
            #[cfg(any(windows, target_os = "linux"))]
            proxy_changed: None,
            secret: Uuid::new_v4().simple().to_string(),
            controller_agent: ureq::AgentBuilder::new()
                .try_proxy_from_env(false)
                .redirects(0)
                .build(),
            deferred_gate: Arc::new(Mutex::new(())),
            exit_probe_gate: Arc::new(Mutex::new(())),
            deferred_closed: Arc::new(AtomicBool::new(false)),
            route_generation: Arc::new(AtomicU64::new(0)),
            child: None,
            preview: false,
            preview_error: None,
            started_at: None,
            traffic_sample: None,
            mode_override: None,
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
        !self.preview && self.core_alive()
    }

    pub fn failed(&mut self) -> bool {
        self.start_error.is_some() || (self.started_at.is_some() && !self.running())
    }

    fn core_alive(&mut self) -> bool {
        matches!(self.child.as_mut().map(Child::try_wait), Some(Ok(None)))
    }
    pub fn tun_active(&mut self) -> bool {
        self.tun && self.running()
    }
    /// Invalidate any in-flight deferred command before changing the route or shutting down.
    pub fn cancel_deferred(&self) {
        self.route_generation.fetch_add(1, Ordering::AcqRel);
    }

    /// Independent signal so desktop shutdown stops new work without waiting
    /// for a synchronous controller transaction to release the engine mutex.
    pub fn shutdown_signal(&self) -> Arc<AtomicBool> {
        self.deferred_closed.clone()
    }

    pub fn close_deferred(&mut self) {
        self.deferred_closed.store(true, Ordering::Release);
        self.cancel_deferred();
    }

    pub fn stop(&mut self) {
        self.cancel_deferred();
        self.stop_owned_core();
    }

    fn stop_owned_core(&mut self) {
        self.preview = false;
        self.preview_error = None;
        self.started_at = None;
        self.traffic_sample = None;
        if let Some(mut child) = self.child.take() {
            #[cfg(target_os = "android")]
            stop_android_core(&mut child, Duration::from_secs(2));
            #[cfg(not(target_os = "android"))]
            {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.binary);
        cmd.current_dir(&self.dir).arg("-d").arg(&self.dir);
        // Mihomo's upstream CLI takes these variables as default flags, even
        // when Relay supplies a validated configuration file. Never inherit
        // overrides of the config, controller/secret, safe paths or shell hooks.
        for key in [
            "CLASH_CONFIG_STRING",
            "CLASH_AGE_SECRET_KEY",
            "CLASH_OVERRIDE_EXTERNAL_UI_DIR",
            "CLASH_OVERRIDE_EXTERNAL_CONTROLLER",
            "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_TLS",
            "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_UNIX",
            "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_PIPE",
            "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_ROUTING_MARK",
            "CLASH_OVERRIDE_SECRET",
            "CLASH_POST_UP",
            "CLASH_POST_DOWN",
            "SKIP_SAFE_PATH_CHECK",
            "SAFE_PATHS",
        ] {
            cmd.env_remove(key);
        }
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
        self.controller_agent
            .request(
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

    fn prepare(
        &self,
        yaml: &str,
        port: u16,
        mode: Option<&str>,
    ) -> Result<tempfile::NamedTempFile> {
        let overlay = self
            .profiles
            .active
            .as_ref()
            .map(|profile| &profile.rules_override);
        self.prepare_with_rules(yaml, port, mode, overlay)
    }

    fn prepare_with_rules(
        &self,
        yaml: &str,
        port: u16,
        mode: Option<&str>,
        overlay: Option<&rules::RuleOverride>,
    ) -> Result<tempfile::NamedTempFile> {
        self.prepare_with_overrides(
            yaml,
            port,
            mode,
            overlay,
            &crate::dns::DnsOverrides::load(&self.dir)?,
        )
    }

    fn prepare_with_overrides(
        &self,
        yaml: &str,
        port: u16,
        mode: Option<&str>,
        overlay: Option<&rules::RuleOverride>,
        dns: &crate::dns::DnsOverrides,
    ) -> Result<tempfile::NamedTempFile> {
        let yaml = dns.apply(yaml)?;
        let rendered = config::render_with_network(
            &yaml,
            self.controller,
            port,
            &self.secret,
            self.tun,
            self.fd,
            mode,
            &NetworkSettings::load(&self.dir)?,
        )?;
        let rendered = match overlay {
            Some(overlay) => overlay.apply(rendered)?,
            None => rendered,
        };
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
    fn prepare_preview(&self, mode: Option<&str>) -> Result<tempfile::NamedTempFile> {
        // Use the same validated profile and provider cache, but expose only the
        // authenticated controller. A preview must never accept user traffic.
        let mut candidate = self.prepare(self.active_yaml(), self.port, mode)?;
        let mut doc: serde_yaml::Mapping = serde_yaml::from_slice(&fs::read(candidate.path())?)?;
        for key in [
            "mixed-port",
            "port",
            "socks-port",
            "redir-port",
            "tproxy-port",
        ] {
            doc.insert(key.into(), 0.into());
        }
        for key in [
            "listeners",
            "tunnels",
            "iptables",
            "ebpf",
            "external-ui",
            "external-ui-url",
            "external-ui-name",
            "external-controller-unix",
            "external-controller-pipe",
            "external-controller-tls",
            "external-doh-server",
            "ss-config",
            "vmess-config",
            "tuic-server",
        ] {
            doc.remove(key);
        }
        doc.insert("allow-lan".into(), false.into());
        doc.insert("bind-address".into(), "127.0.0.1".into());
        doc.insert(
            "external-controller".into(),
            format!("127.0.0.1:{}", self.controller).into(),
        );
        doc.insert("secret".into(), self.secret.clone().into());
        doc.insert("tun".into(), serde_yaml::to_value(json!({"enable":false}))?);
        if let Some(dns) = doc
            .get_mut("dns")
            .and_then(serde_yaml::Value::as_mapping_mut)
        {
            dns.remove("listen");
        }
        candidate.as_file().set_len(0)?;
        candidate.seek(SeekFrom::Start(0))?;
        candidate.write_all(serde_yaml::to_string(&doc)?.as_bytes())?;
        candidate.as_file().sync_all()?;
        Ok(candidate)
    }

    fn ensure_preview(&mut self) -> Result<()> {
        if self.core_alive() {
            return Ok(());
        }
        ensure!(!self.tun && self.fd.is_none(), "请先断开 VPN/TUN");
        // The first isolated preview does not change the network route of a
        // pending direct subscription. Replacing an existing/dead core does.
        if self.child.is_some() {
            self.stop();
        } else {
            self.stop_owned_core();
        }
        reserve_port(
            "Mihomo 控制器",
            Some(self.controller),
            &[Some(self.settings_port)],
        )?;
        self.prepare_preview(self.mode_override.as_deref())?
            .persist(self.dir.join("preview.yaml"))?;
        self.launch_core(true)
    }

    fn launch(&mut self) -> Result<()> {
        self.launch_core(false)
    }

    fn launch_core(&mut self, preview: bool) -> Result<()> {
        let (config, log_name) = if preview {
            ("preview.yaml", "mihomo-preview.log")
        } else {
            ("runtime.yaml", "mihomo.log")
        };
        let log = File::create(self.dir.join(log_name))?;
        self.preview = preview;
        self.child = Some(
            self.command()
                .arg("-f")
                .arg(self.dir.join(config))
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
        if result.is_ok() && !preview {
            self.started_at = Some(Instant::now());
        }
        result
    }

    fn wait_ready(&mut self, log_offset: u64) -> Result<()> {
        let path = if self.preview {
            "mihomo-preview.log"
        } else {
            "mihomo.log"
        };
        let mut log = File::open(self.dir.join(path))?;
        log.seek(SeekFrom::Start(log_offset))?;
        let mut messages = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline && self.core_alive() {
            let caught_up = read_startup_log(&mut log, &mut messages, self.tun && !self.preview)?;
            if !caught_up {
                // Scan the whole unread startup log, but without storing it
                // all. Do not declare TUN ready before inspecting its errors.
                continue;
            }
            if let Ok(response) = self.api("GET", "/configs").call() {
                let info: Value = response.into_json()?;
                let expected_port = if self.preview { 0 } else { self.port };
                let expected_tun = !self.preview && self.tun;
                let port_ready = self.preview
                    || TcpStream::connect_timeout(
                        &SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port).into(),
                        Duration::from_millis(150),
                    )
                    .is_ok();
                if port_ready
                    && info["mixed-port"] == expected_port
                    && info["tun"]["enable"].as_bool().unwrap_or(false) == expected_tun
                {
                    // The controller starts before provider registration; a
                    // preview has no mixed listener to signal that stage.
                    let providers_ready = !self.preview
                        || self
                            .api("GET", "/providers/proxies")
                            .call()
                            .ok()
                            .and_then(|reply| reply.into_json::<Value>().ok())
                            .is_some_and(|providers| {
                                providers["providers"]["default"]["proxies"].is_array()
                            });
                    if providers_ready {
                        return Ok(());
                    }
                }
            }
            thread::sleep(Duration::from_millis(120));
        }
        let tail = log
            .metadata()?
            .len()
            .saturating_sub(STARTUP_LOG_LIMIT as u64)
            .max(log_offset);
        log.seek(SeekFrom::Start(tail))?;
        messages.clear();
        read_startup_log(&mut log, &mut messages, self.tun && !self.preview)?;
        bail!(
            "Mihomo 未就绪\n{}",
            String::from_utf8_lossy(&messages)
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
        self.cancel_deferred();
        let log_offset = fs::metadata(self.dir.join("mihomo.log"))?.len();
        self.api("PUT", "/configs?force=true")
            .timeout(Duration::from_secs(25))
            .send_json(json!({"path":path}))?;
        self.wait_ready(log_offset)
    }

    pub fn start(&mut self) -> Result<()> {
        let result = (|| {
            if self.preview {
                self.stop();
            }
            if !self.running() {
                reserve_port(
                    "zashboard 控制器",
                    Some(self.controller),
                    &[Some(self.port), Some(self.settings_port)],
                )?;
                reserve_port("本机代理", Some(self.port), &[Some(self.settings_port)])?;
            }
            self.prepare(self.active_yaml(), self.port, self.mode_override.as_deref())?
                .persist(self.dir.join("runtime.yaml"))?;
            self.stop();
            self.launch()
        })();
        self.start_error = result.as_ref().err().map(|error| format!("{error:#}"));
        result
    }
    // Android owns the actual VPN interface. A replacement descriptor supplied
    // after Builder.establish() can invalidate the previous interface, so only
    // the service can roll back by establishing a fresh interface.
    #[cfg(target_os = "android")]
    pub fn attach_vpn(&mut self, fd: i32) -> Result<()> {
        self.tun = true;
        self.fd = Some(fd);
        let applied = self.start();
        if applied.is_err() {
            self.detach_vpn()?;
        }
        applied
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub fn set_tun(&mut self, enabled: bool, fd: Option<i32>) -> Result<()> {
        let previous = (self.tun, self.fd);
        let was_running = self.running();
        self.tun = enabled;
        self.fd = fd;
        let candidate =
            match self.prepare(self.active_yaml(), self.port, self.mode_override.as_deref()) {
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
            if was_running {
                self.start()
                    .context(format!("模式切换失败，恢复原模式也失败：{error:#}"))?;
            }
            return Err(error);
        }
        self.start_error = None;
        Ok(())
    }
    pub fn detach_vpn(&mut self) -> Result<()> {
        self.stop();
        self.fd = None;
        self.tun = false;
        self.start_error = None;
        Ok(())
    }
    fn save_profiles(&mut self, next: Profiles) -> Result<()> {
        atomic_write(&self.dir.join("profiles.json"), &serde_json::to_vec(&next)?)?;
        if self.profiles.active.as_ref().map(|item| item.revision)
            != next.active.as_ref().map(|item| item.revision)
        {
            self.proxy_from_yaml = next
                .active
                .as_ref()
                .is_some_and(|item| config::mixed_port(&item.yaml).ok().flatten().is_some());
        }
        self.profiles = next;
        Ok(())
    }

    fn activate(&mut self, next: Profiles) -> Result<()> {
        self.activate_with_mode(next, None)
    }
    fn activate_with_mode(&mut self, next: Profiles, mode: Option<String>) -> Result<()> {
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
        if was_running && next_port != self.port {
            reserve_port("mixed-port", Some(next_port), &[])?;
        }
        self.prepare_with_rules(
            candidate,
            next_port,
            mode.as_deref(),
            next.active.as_ref().map(|profile| &profile.rules_override),
        )?
        .persist(self.dir.join("runtime.yaml"))?;
        let previous_port = self.port;
        self.stop();
        self.port = next_port;
        let applied = (|| {
            if was_running {
                self.launch()?;
                #[cfg(any(windows, target_os = "linux"))]
                if next_port != previous_port {
                    if let Some(update) = &self.proxy_changed {
                        update(next_port)?;
                    }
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
            if was_running && next_port != previous_port {
                if let Some(update) = &self.proxy_changed {
                    update(previous_port)
                        .context(format!("启用失败，恢复系统代理也失败：{error:#}"))?;
                }
            }
            return Err(error);
        }
        self.mode_override = mode;
        self.start_error = None;
        Ok(())
    }
    fn status(&mut self) -> Value {
        json!({"running":self.running(), "tun":self.tun_active(), "port":self.port, "panel":self.panel(),
            "profiles":self.profiles.summary(), "proxyFromYaml":self.proxy_from_yaml,
            "ports":self.ports, "settingsPort":self.settings_port, "controllerPort":self.controller,
            "startError":self.start_error,
            "windows":cfg!(windows), "desktop":cfg!(any(windows, target_os = "linux"))})
    }
    fn download_plan(&mut self) -> Result<DownloadPlan> {
        ensure!(
            !self.deferred_closed.load(Ordering::Acquire),
            "客户端正在退出"
        );
        let port = if self.configured() && self.running() {
            Some(self.port)
        } else {
            None
        };
        let mut builder = ureq::AgentBuilder::new()
            .try_proxy_from_env(true)
            .redirects(0);
        if let Some(port) = port {
            builder = builder.proxy(ureq::Proxy::new(format!("http://127.0.0.1:{port}"))?);
        }
        Ok(DownloadPlan {
            fence: self.route_fence(),
            proxy_port: port,
            agent: builder.build(),
        })
    }

    fn route_fence(&self) -> RouteFence {
        RouteFence {
            closed: self.deferred_closed.clone(),
            generation: self.route_generation.clone(),
            expected: self.route_generation.load(Ordering::Acquire),
        }
    }

    fn validate_download(&mut self, plan: &DownloadPlan) -> Result<()> {
        plan.fence.check()?;
        let port = if self.configured() && self.running() {
            Some(self.port)
        } else {
            None
        };
        ensure!(port == plan.proxy_port, "代理状态已改变，请重试");
        Ok(())
    }

    #[cfg(all(windows, feature = "legacy-web"))]
    fn download(&mut self, url: &str) -> Result<ureq::Request> {
        let mut builder = ureq::AgentBuilder::new().try_proxy_from_env(true);
        if self.configured() && self.running() {
            builder = builder.proxy(ureq::Proxy::new(format!("http://127.0.0.1:{}", self.port))?);
        }
        Ok(builder.build().get(url))
    }
    fn action(&mut self, action: &str, body: Value) -> Result<Value> {
        #[cfg(feature = "legacy-web")]
        if action == "native-command" {
            let command = body["command"].as_str().context("缺少客户端操作")?;
            return self.native_command(command, body["params"].clone());
        }
        #[cfg(feature = "legacy-web")]
        if let Some(operation) = action.strip_prefix("sync-") {
            return self.sync(operation, body);
        }
        if action.starts_with("profile-") {
            return self.profile_action(action, body);
        }
        match action {
            "state" => (),
            "health" => return Ok(json!({"running":self.running(),"tun":self.tun_active()})),
            #[cfg(feature = "legacy-web")]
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
            #[cfg(feature = "legacy-web")]
            "update-ui" => {
                self.api("POST", "/upgrade/ui")
                    .timeout(Duration::from_secs(180))
                    .call()?;
            }
            #[cfg(all(feature = "legacy-web", any(windows, target_os = "linux")))]
            "update-core" => self.update_binary()?,
            _ => bail!("未知操作"),
        }
        Ok(self.status())
    }
}

const STARTUP_LOG_LIMIT: usize = 65_536;

fn read_startup_log(log: &mut impl Read, messages: &mut Vec<u8>, check_tun: bool) -> Result<bool> {
    let mut chunk = [0; STARTUP_LOG_LIMIT];
    let read = log.read(&mut chunk)?;
    messages.extend_from_slice(&chunk[..read]);
    if check_tun {
        if let Some(reason) = String::from_utf8_lossy(messages)
            .lines()
            .find(|line| line.contains("Start TUN listening error"))
        {
            bail!("{reason}");
        }
    }
    if messages.len() > STARTUP_LOG_LIMIT {
        messages.drain(..messages.len() - STARTUP_LOG_LIMIT);
    }
    Ok(read < chunk.len())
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
        let _ = self._lock.unlock();
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn client_lock_excludes_other_processes_and_releases_on_drop() -> Result<()> {
    const CHILD_DIR: &str = "RELAY_TEST_LOCK_CHILD_DIR";
    const EXPECT_BLOCKED: &str = "RELAY_TEST_LOCK_EXPECT_BLOCKED";
    if let Some(dir) = std::env::var_os(CHILD_DIR) {
        let opened = Engine::open(dir.into(), "unused".into());
        if std::env::var_os(EXPECT_BLOCKED).is_some() {
            let error = opened
                .err()
                .context("second process acquired an owned lock")?;
            assert!(error.to_string().contains("客户端已在运行"));
            return Ok(());
        }
        opened?;
        return Ok(());
    }

    let data = tempfile::tempdir()?;
    let child = |blocked: bool| -> Result<()> {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args([
                "--exact",
                "client_lock_excludes_other_processes_and_releases_on_drop",
            ])
            .env(CHILD_DIR, data.path())
            .env_remove(EXPECT_BLOCKED);
        if blocked {
            command.env(EXPECT_BLOCKED, "1");
        }
        let mut child = command.spawn()?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = child.try_wait()? {
                ensure!(status.success(), "client lock child failed");
                return Ok(());
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                bail!("client lock child hung; try_lock must be nonblocking");
            }
            thread::sleep(Duration::from_millis(10));
        }
    };

    let owner = Engine::open(data.path().to_owned(), "unused".into())?;
    child(true)?;
    drop(owner);
    child(false)?;
    Ok(())
}

#[cfg(test)]
mod controller_tests {
    use super::*;

    #[test]
    fn core_command_does_not_inherit_configuration_or_shell_overrides() -> Result<()> {
        let data = tempfile::tempdir()?;
        let engine = Engine::open(data.path().to_owned(), "unused".into())?;
        let command = engine.command();
        let removed = command.get_envs().collect::<Vec<_>>();
        for key in [
            "CLASH_CONFIG_STRING",
            "CLASH_OVERRIDE_EXTERNAL_CONTROLLER",
            "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_TLS",
            "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_UNIX",
            "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_PIPE",
            "CLASH_OVERRIDE_SECRET",
            "CLASH_POST_UP",
            "CLASH_POST_DOWN",
            "SKIP_SAFE_PATH_CHECK",
            "SAFE_PATHS",
        ] {
            assert!(
                removed
                    .iter()
                    .any(|(name, value)| *name == key && value.is_none()),
                "{key}"
            );
        }
        Ok(())
    }

    #[test]
    fn startup_log_retains_bounded_tail_and_detects_tun_errors_across_chunks() -> Result<()> {
        let mut input = Vec::new();
        input.resize(STARTUP_LOG_LIMIT * 3 - 8, b'x');
        input.extend_from_slice(b"\nStart TUN listening error: fixture\n");
        let mut input = std::io::Cursor::new(input);
        let mut messages = Vec::new();
        for _ in 0..3 {
            assert!(!read_startup_log(&mut input, &mut messages, true)?);
            assert!(messages.len() <= STARTUP_LOG_LIMIT);
        }
        assert!(read_startup_log(&mut input, &mut messages, true)
            .unwrap_err()
            .to_string()
            .contains("Start TUN listening error"));
        Ok(())
    }

    #[test]
    fn authenticated_controller_bypasses_environment_proxy_and_disables_redirects() -> Result<()> {
        // Environment variables are isolated in a subprocess, not changed in
        // the parallel test runner. Both the controller and proxy are local.
        const CHILD_DIR: &str = "RELAY_TEST_CONTROLLER_CHILD_DIR";
        if let Some(dir) = std::env::var_os(CHILD_DIR) {
            let engine = Engine::open(dir.into(), "unused".into())?;
            let response = engine.api("GET", "/configs").call()?;
            assert_eq!(response.status(), 302);
            return Ok(());
        }
        let data = tempfile::tempdir()?;
        let controller = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let sink = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let redirect = format!("http://{}/redirect", sink.server_addr());
        let proxy = format!("http://{}", sink.server_addr());
        let controller_port = controller.server_addr().to_ip().unwrap().port();
        fs::write(
            data.path().join("ports.json"),
            serde_json::to_vec(&json!({"settings":null,"controller":controller_port}))?,
        )?;
        let server = thread::spawn(move || {
            let request = controller
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .expect("request should reach the local controller");
            assert_eq!(request.url(), "/configs");
            assert!(request
                .headers()
                .iter()
                .any(|header| header.field.equiv("Authorization")
                    && header.value.as_str().starts_with("Bearer ")));
            request
                .respond(
                    tiny_http::Response::empty(302)
                        .with_header(tiny_http::Header::from_bytes("Location", redirect).unwrap()),
                )
                .unwrap();
        });
        let child = Command::new(std::env::current_exe()?)
            .args(["--exact", "controller_tests::authenticated_controller_bypasses_environment_proxy_and_disables_redirects"])
            .env(CHILD_DIR, data.path())
            .env("HTTP_PROXY", &proxy)
            .env("http_proxy", &proxy)
            .env("ALL_PROXY", &proxy)
            .env("all_proxy", &proxy)
            .env("NO_PROXY", "")
            .env("no_proxy", "")
            .output()?;
        server.join().unwrap();
        assert!(
            child.status.success(),
            "{}",
            String::from_utf8_lossy(&child.stdout)
        );
        assert!(
            sink.try_recv().unwrap().is_none(),
            "neither proxy nor redirect should be contacted"
        );
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn android_core_shutdown_saves_state_and_reaps_an_unresponsive_child() -> Result<()> {
    use std::os::{fd::AsRawFd, unix::process::CommandExt};
    let directory = tempfile::tempdir()?;
    let ready = directory.path().join("ready");
    let saved = directory.path().join("fake-ip-state");
    let descriptor = directory.path().join("vpn-descriptor");
    fs::write(&descriptor, b"held by Android service")?;
    let mut retained = File::open(descriptor)?;
    for handler in ["trap ': > fake-ip-state; exit 0' TERM", "trap '' TERM"] {
        // Model Android's parent-owned VPN descriptor: the child inherits
        // its own copy, which must not close the service's descriptor.
        let fd = retained.as_raw_fd();
        let mut command = Command::new("sh");
        command.current_dir(directory.path()).arg("-c").arg(format!(
            "set -e; test -r /proc/self/fd/{fd}; {handler}; : > ready; while :; do :; done"
        ));
        unsafe {
            command.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn()?;
        let deadline = Instant::now() + Duration::from_secs(2);
        while !ready.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        if !ready.exists() {
            let _ = child.kill();
            let _ = child.wait();
            bail!("shutdown test child was not ready");
        }
        let started = Instant::now();
        stop_android_core(&mut child, Duration::from_millis(250));
        assert!(child.try_wait()?.is_some(), "owned child must be reaped");
        assert!(started.elapsed() < Duration::from_secs(2));
        retained.seek(SeekFrom::Start(0))?;
        let mut parent_data = String::new();
        retained.read_to_string(&mut parent_data)?;
        assert_eq!(parent_data, "held by Android service");
        if handler.contains("fake-ip-state") {
            assert!(saved.is_file(), "TERM handler must run before exit");
            fs::remove_file(&saved)?;
        } else {
            assert!(!saved.exists());
            assert!(started.elapsed() >= Duration::from_millis(250));
        }
        fs::remove_file(&ready)?;
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn an_existing_data_directory_becomes_private() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir()?;
    let dir = root.path().join("legacy");
    fs::create_dir(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
    let engine = Engine::open(dir.clone(), root.path().join("mihomo"))?;
    assert_eq!(fs::metadata(&dir)?.permissions().mode() & 0o777, 0o700);
    drop(engine);
    Ok(())
}
