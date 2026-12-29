use super::*;

const CORE_STORE: &str = "/var/lib/relay/cores";

pub fn active_binary(dir: &Path, seed: PathBuf) -> Result<PathBuf> {
    let marker = dir.join("core.current");
    if !marker.exists() {
        return Ok(seed);
    }
    let hash = fs::read_to_string(marker)?;
    ensure!(
        hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "核心版本记录无效"
    );
    Ok(Path::new(CORE_STORE).join(format!("core-{hash}")))
}

fn wait_authorization(mut child: Child, closing: &AtomicBool) -> Result<std::process::ExitStatus> {
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if closing.load(Ordering::Acquire) || Instant::now() >= deadline {
            // An authorization prompt must not keep the user service alive
            // indefinitely. Kill and reap the child while it is still ours.
            if child.kill().is_ok() {
                child.wait()?;
            } else {
                // The helper may have become root just before cancellation.
                // Do not wait indefinitely for a no-longer-signallable process.
                child.try_wait()?;
            }
            bail!("TUN 授权已取消或超时");
        }
        thread::sleep(Duration::from_millis(50));
    };
    Ok(status)
}

impl Engine {
    pub fn authorize_tun(&mut self) -> Result<()> {
        ensure!(
            !self.deferred_closed.load(Ordering::Acquire),
            "客户端正在退出"
        );
        if self.running() {
            let status = fs::read_to_string(format!(
                "/proc/{}/status",
                self.child.as_ref().unwrap().id()
            ))?;
            let capabilities = status
                .lines()
                .find_map(|line| line.strip_prefix("CapEff:"))
                .context("无法读取核心网络权限")?;
            if u64::from_str_radix(capabilities.trim(), 16)? & 0x3000 == 0x3000 {
                return Ok(());
            }
        }
        let capabilities = Command::new("/usr/sbin/getcap")
            .arg(&self.binary)
            .output()?;
        ensure!(capabilities.status.success(), "无法检查 TUN 权限");
        if !String::from_utf8(capabilities.stdout)?.contains("cap_net_admin,cap_net_raw=ep") {
            let mut stderr = tempfile::tempfile_in(&self.dir)?;
            let child = Command::new("/usr/bin/pkexec")
                .args(["/usr/lib/relay/relay-helper", "tun"])
                .arg(&self.binary)
                .stdout(Stdio::null())
                .stderr(Stdio::from(stderr.try_clone()?))
                .spawn()?;
            let status = wait_authorization(child, &self.deferred_closed)?;
            stderr.seek(SeekFrom::Start(0))?;
            let mut reason = Vec::new();
            stderr.take(8192).read_to_end(&mut reason)?;
            ensure!(
                status.success(),
                "未获得 TUN 授权：{}",
                String::from_utf8_lossy(&reason)
            );
        }
        ensure!(
            !self.deferred_closed.load(Ordering::Acquire),
            "客户端正在退出"
        );
        self.start()
    }

    #[cfg(feature = "legacy-web")]
    pub(super) fn update_binary(&mut self) -> Result<()> {
        let proxy_port = match self.configured() && self.running() {
            true => self.port,
            false => 0,
        };
        let output = Command::new("/usr/bin/pkexec")
            .args([
                "/usr/lib/relay/relay-helper",
                "update",
                &proxy_port.to_string(),
            ])
            .output()?;
        ensure!(
            output.status.success(),
            "核心更新失败：{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let hash = String::from_utf8(output.stdout)?.trim().to_owned();
        ensure!(
            hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "核心更新返回了无效摘要"
        );
        let path = Path::new(CORE_STORE).join(format!("core-{hash}"));
        if self.binary == path {
            return Ok(());
        }
        let previous = std::mem::replace(&mut self.binary, path);
        if let Err(error) = self
            .start()
            .and_then(|_| atomic_write(&self.dir.join("core.current"), hash.as_bytes()))
        {
            self.binary = previous;
            self.start()
                .context(format!("核心更新失败，原核心恢复失败：{error:#}"))?;
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_interrupts_a_pending_authorization_wait() -> Result<()> {
        let child = Command::new("/bin/sleep").arg("60").spawn()?;
        let pid = child.id();
        let closing = Arc::new(AtomicBool::new(false));
        let flag = closing.clone();
        let worker = thread::spawn(move || wait_authorization(child, &flag));
        closing.store(true, Ordering::Release);
        assert!(worker.join().unwrap().is_err());
        assert_eq!(unsafe { libc::kill(pid as i32, 0) }, -1);
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
        Ok(())
    }
}
