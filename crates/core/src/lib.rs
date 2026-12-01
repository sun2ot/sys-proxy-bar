mod config;
#[cfg(windows)]
mod job;
#[cfg(windows)]
mod update;
mod web;
#[cfg(windows)]
pub use update::active_binary;

use anyhow::{anyhow, bail, ensure, Context, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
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

#[derive(Clone, Serialize, Deserialize)]
struct Profile {
    yaml: String,
    subscription: String,
    configured: bool,
}

pub struct Engine {
    pub dir: PathBuf,
    binary: PathBuf,
    profile: Profile,
    controller: u16,
    pub port: u16,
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
        let profile = match fs::read(dir.join("profile.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("无法读取已保存的配置")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Profile {
                yaml: "mode: rule\nlog-level: info\nrules:\n  - MATCH,DIRECT\n".into(),
                subscription: String::new(),
                configured: false,
            },
            Err(e) => return Err(e.into()),
        };
        // Hold both reservations until distinct port numbers have been selected.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let controller = listener.local_addr()?.port();
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        Ok(Self {
            dir,
            binary,
            profile,
            controller,
            port,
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
        self.profile.configured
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
                    #[cfg(target_os = "android")]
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

    fn prepare(&self, yaml: &str) -> Result<()> {
        let rendered = config::render(
            yaml,
            self.controller,
            self.port,
            &self.secret,
            self.tun,
            self.fd,
        )?;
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
        candidate.persist(self.dir.join("runtime.yaml"))?;
        Ok(())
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
        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline && self.running() {
            if let Ok(response) = self.api("GET", "/configs").call() {
                let info: Value = response.into_json()?;
                if self.tun {
                    let log = fs::read_to_string(self.dir.join("mihomo.log")).unwrap_or_default();
                    if let Some(reason) = log
                        .lines()
                        .find(|line| line.contains("Start TUN listening error"))
                    {
                        self.stop();
                        bail!("{reason}");
                    }
                }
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
        self.stop();
        let log = fs::read_to_string(self.dir.join("mihomo.log")).unwrap_or_default();
        bail!(
            "Mihomo 未就绪\n{}",
            log.lines()
                .rev()
                .take(5)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n")
        )
    }
    pub fn start(&mut self) -> Result<()> {
        self.prepare(&self.profile.yaml)?;
        self.stop();
        self.launch()
    }
    pub fn set_tun(&mut self, enabled: bool, fd: Option<i32>) -> Result<()> {
        let previous = (self.tun, self.fd);
        self.tun = enabled;
        self.fd = fd;
        if let Err(error) = self.start() {
            (self.tun, self.fd) = previous;
            self.start()
                .context(format!("模式切换失败，恢复原模式也失败：{error:#}"))?;
            return Err(error);
        }
        Ok(())
    }
    pub fn detach_vpn(&mut self) -> Result<()> {
        self.stop();
        self.fd = None;
        self.tun = false;
        self.start()
    }
    fn apply(&mut self, next: Profile) -> Result<()> {
        let bytes = serde_json::to_vec(&next)?;
        self.prepare(&next.yaml)?;
        self.stop();
        if let Err(error) = self
            .launch()
            .and_then(|_| atomic_write(&self.dir.join("profile.json"), &bytes))
        {
            self.start()
                .context(format!("应用失败，恢复原配置也失败：{error:#}"))?;
            return Err(error);
        }
        self.profile = next;
        Ok(())
    }
    fn status(&mut self) -> Value {
        json!({"running":self.running(), "tun":self.tun_active(), "port":self.port, "panel":self.panel(),
            "configured":self.profile.configured, "yaml":self.profile.yaml, "subscription":self.profile.subscription,
            "windows":cfg!(windows)})
    }
    fn download(&mut self, url: &str) -> Result<ureq::Request> {
        let mut builder = ureq::AgentBuilder::new().try_proxy_from_env(true);
        if self.profile.configured && self.running() {
            builder = builder.proxy(ureq::Proxy::new(format!("http://127.0.0.1:{}", self.port))?);
        }
        Ok(builder.build().get(url))
    }
    fn action(&mut self, action: &str, body: Value) -> Result<Value> {
        match action {
            "state" => (),
            "save" => {
                let yaml = body["yaml"].as_str().context("缺少 YAML 配置")?;
                self.apply(Profile {
                    yaml: yaml.into(),
                    subscription: self.profile.subscription.clone(),
                    configured: true,
                })?;
            }
            "subscribe" => {
                let url = body["url"].as_str().context("缺少订阅地址")?.trim();
                ensure!(
                    url.starts_with("https://") || url.starts_with("http://"),
                    "请输入 HTTP(S) 订阅链接"
                );
                let response = self
                    .download(url)?
                    .set("User-Agent", "clash.meta/relay")
                    .timeout(Duration::from_secs(45))
                    .call()
                    .map_err(|_| anyhow!("订阅下载失败，请检查地址和网络"))?;
                use std::io::Read;
                let mut yaml = String::new();
                response
                    .into_reader()
                    .take(4_194_305)
                    .read_to_string(&mut yaml)?;
                ensure!(yaml.len() <= 4_194_304, "订阅超过 4 MiB");
                self.apply(Profile {
                    yaml,
                    subscription: url.into(),
                    configured: true,
                })?;
            }
            "update-ui" => {
                self.api("POST", "/upgrade/ui")
                    .timeout(Duration::from_secs(180))
                    .call()?;
            }
            #[cfg(windows)]
            "update-core" => self.update_binary()?,
            _ => bail!("未知操作"),
        }
        Ok(self.status())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}
