use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

const KDE_KEYS: [&str; 8] = [
    "ProxyType",
    "Proxy Config Script",
    "httpProxy",
    "httpsProxy",
    "ftpProxy",
    "socksProxy",
    "NoProxyFor",
    "ReversedException",
];
const GNOME_HOST_PORT_SCHEMAS: [&str; 3] = [".https", ".ftp", ".socks"];
const GNOME_KEYS: [(&str, &str); 13] = [
    ("", "mode"),
    ("", "ignore-hosts"),
    ("", "use-same-proxy"),
    (".http", "host"),
    (".http", "port"),
    (".http", "use-authentication"),
    (".https", "host"),
    (".https", "port"),
    (".ftp", "host"),
    (".ftp", "port"),
    (".socks", "host"),
    (".socks", "port"),
    ("", "autoconfig-url"),
];

fn run(program: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("无法执行 {program}"))?;
    ensure!(
        output.status.success(),
        "{program} 失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim_end().to_owned())
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Settings {
    kde: BTreeMap<String, Option<String>>,
    gnome: BTreeMap<String, String>,
}

impl Settings {
    fn read() -> Result<Self> {
        let kde = KDE_KEYS
            .into_iter()
            .map(|key| {
                let value = run(
                    "kreadconfig6",
                    &[
                        "--file",
                        "kioslaverc",
                        "--group",
                        "Proxy Settings",
                        "--key",
                        key,
                        "--default",
                        "__RELAY_UNSET__",
                    ],
                )?;
                Ok((
                    key.to_owned(),
                    (value != "__RELAY_UNSET__").then_some(value),
                ))
            })
            .collect::<Result<_>>()?;
        // Batch only the schemas with host and port. The HTTP and parent
        // recursive queries also expose unrelated proxy authentication keys.
        let mut gnome = GNOME_KEYS
            .into_iter()
            .filter(|(suffix, _)| !GNOME_HOST_PORT_SCHEMAS.contains(suffix))
            .map(|(suffix, key)| {
                let schema = format!("org.gnome.system.proxy{suffix}");
                Ok((
                    format!("{suffix}/{key}"),
                    run("gsettings", &["get", &schema, key])?,
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        for suffix in GNOME_HOST_PORT_SCHEMAS {
            let schema = format!("org.gnome.system.proxy{suffix}");
            let output = run("gsettings", &["list-recursively", &schema])?;
            for key in ["host", "port"] {
                let prefix = format!("{schema} {key} ");
                let value = output
                    .lines()
                    .find_map(|line| line.strip_prefix(&prefix))
                    .with_context(|| format!("缺少 GSettings 配置：{schema}/{key}"))?;
                gnome.insert(format!("{suffix}/{key}"), value.to_owned());
            }
        }
        Ok(Self { kde, gnome })
    }

    fn with_network(
        &self,
        port: u16,
        settings: &relay_core::NetworkSettings,
        pac: Option<&str>,
    ) -> Self {
        let mut next = self.clone();
        for (key, value) in [
            ("ProxyType", if pac.is_some() { "2" } else { "1" }.into()),
            ("Proxy Config Script", pac.unwrap_or_default().into()),
            ("httpProxy", format!("http://127.0.0.1 {port}")),
            ("httpsProxy", format!("http://127.0.0.1 {port}")),
            ("ftpProxy", format!("http://127.0.0.1 {port}")),
            ("socksProxy", format!("socks://127.0.0.1 {port}")),
            ("NoProxyFor", settings.bypass_domain.join(",")),
            ("ReversedException", "false".into()),
        ] {
            next.kde.insert(key.into(), Some(value));
        }
        for (suffix, key) in GNOME_KEYS {
            let value = match key {
                "mode" => if pac.is_some() { "'auto'" } else { "'manual'" }.into(),
                "host" => "'127.0.0.1'".into(),
                "port" => port.to_string(),
                "ignore-hosts" if settings.bypass_domain.is_empty() => "@as []".into(),
                "ignore-hosts" => format!(
                    "[{}]",
                    settings
                        .bypass_domain
                        .iter()
                        .map(|value| format!("'{value}'"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                "autoconfig-url" => format!("'{}'", pac.unwrap_or_default()),
                _ => "false".into(),
            };
            next.gnome.insert(format!("{suffix}/{key}"), value);
        }
        next
    }

    fn write(&self) -> Result<()> {
        for (key, value) in &self.kde {
            let mut args = vec![
                "--file",
                "kioslaverc",
                "--group",
                "Proxy Settings",
                "--key",
                key,
            ];
            args.push(value.as_deref().unwrap_or("--delete"));
            run("kwriteconfig6", &args)?;
        }
        for (suffix, key) in GNOME_KEYS {
            run(
                "gsettings",
                &[
                    "set",
                    &format!("org.gnome.system.proxy{suffix}"),
                    key,
                    &self.gnome[&format!("{suffix}/{key}")],
                ],
            )?;
        }
        run(
            "dbus-send",
            &[
                "--session",
                "--type=signal",
                "/KIO/Scheduler",
                "org.kde.KIO.Scheduler.reparseSlaveConfiguration",
                "string:",
            ],
        )?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    before: Settings,
    applied: Settings,
}

#[derive(Clone)]
pub struct Proxy(Arc<ProxyState>);

struct ProxyState {
    path: PathBuf,
    operation: Mutex<()>,
    active: AtomicBool,
}

impl Proxy {
    pub fn new(dir: &Path) -> Self {
        Self(Arc::new(ProxyState {
            path: dir.join("system-proxy.json"),
            operation: Mutex::new(()),
            active: AtomicBool::new(false),
        }))
    }

    // UI polling reads only the last observed OS state. The independent watcher
    // and proxy mutations refresh it from KDE/GSettings, under the same lock.
    pub fn has_snapshot(&self) -> bool {
        self.0.path.exists()
    }

    pub fn observed_active(&self) -> bool {
        self.0.active.load(Ordering::Acquire)
    }

    pub fn active(&self) -> Result<bool> {
        let _operation = self.0.operation.lock().unwrap();
        self.refresh_active()
    }

    fn refresh_active(&self) -> Result<bool> {
        let active = if self.0.path.exists() {
            let saved: Snapshot = serde_json::from_slice(&fs::read(&self.0.path)?)?;
            Settings::read()? == saved.applied
        } else {
            false
        };
        self.0.active.store(active, Ordering::Release);
        Ok(active)
    }

    fn verify_applied(&self) -> Result<()> {
        ensure!(self.refresh_active()?, "系统代理设置未生效");
        Ok(())
    }

    pub fn restore(&self) -> Result<()> {
        let _operation = self.0.operation.lock().unwrap();
        self.restore_locked()
    }

    fn restore_locked(&self) -> Result<()> {
        if !self.0.path.exists() {
            self.0.active.store(false, Ordering::Release);
            return Ok(());
        }
        let saved: Snapshot = serde_json::from_slice(&fs::read(&self.0.path)?)?;
        let mut current = Settings::read()?;
        for (key, value) in &saved.applied.kde {
            if current.kde[key] == *value {
                current
                    .kde
                    .insert(key.clone(), saved.before.kde.get(key).cloned().flatten());
            }
        }
        for (key, value) in &saved.applied.gnome {
            if current.gnome[key] == *value {
                current
                    .gnome
                    .insert(key.clone(), saved.before.gnome[key].clone());
            }
        }
        current.write()?;
        fs::remove_file(&self.0.path)?;
        self.0.active.store(false, Ordering::Release);
        Ok(())
    }

    #[cfg(test)]
    pub fn enable(&self, port: u16) -> Result<()> {
        self.enable_with_network(port, &relay_core::NetworkSettings::default(), None)
    }

    pub fn enable_with_network(
        &self,
        port: u16,
        settings: &relay_core::NetworkSettings,
        pac: Option<&str>,
    ) -> Result<()> {
        let _operation = self.0.operation.lock().unwrap();
        self.restore_locked()?;
        let before = Settings::read()?;
        let saved = Snapshot {
            applied: before.with_network(port, settings, pac),
            before,
        };
        relay_core::atomic_write(&self.0.path, &serde_json::to_vec(&saved)?)?;
        if let Err(error) = saved.applied.write().and_then(|()| self.verify_applied()) {
            self.restore_locked()
                .context(format!("设置系统代理失败，恢复也失败：{error:#}"))?;
            return Err(error);
        }
        Ok(())
    }

    pub fn retarget(&self, port: u16) -> Result<()> {
        let _operation = self.0.operation.lock().unwrap();
        if !self.refresh_active()? {
            return Ok(());
        }
        let previous: Snapshot = serde_json::from_slice(&fs::read(&self.0.path)?)?;
        let mut applied = previous.applied.clone();
        for (key, value) in [
            ("httpProxy", format!("http://127.0.0.1 {port}")),
            ("httpsProxy", format!("http://127.0.0.1 {port}")),
            ("ftpProxy", format!("http://127.0.0.1 {port}")),
            ("socksProxy", format!("socks://127.0.0.1 {port}")),
        ] {
            applied.kde.insert(key.into(), Some(value));
        }
        for suffix in [".http", ".https", ".ftp", ".socks"] {
            applied
                .gnome
                .insert(format!("{suffix}/port"), port.to_string());
        }
        let next = Snapshot {
            applied,
            before: previous.before.clone(),
        };
        relay_core::atomic_write(&self.0.path, &serde_json::to_vec(&next)?)?;
        if let Err(error) = next.applied.write().and_then(|()| self.verify_applied()) {
            previous.applied.write()?;
            relay_core::atomic_write(&self.0.path, &serde_json::to_vec(&previous)?)?;
            self.refresh_active()?;
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_observation_does_not_block_on_system_settings_io() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let proxy = Proxy::new(dir.path());
        let reader = proxy.clone();
        // Holding the operation lock simulates the expensive KDE/GSettings query.
        let _operation = proxy.0.operation.lock().unwrap();
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || sender.send(reader.observed_active()).unwrap());
        assert!(!receiver.recv_timeout(std::time::Duration::from_millis(500))?);
        Ok(())
    }

    #[test]
    fn gnome_ignore_hosts_uses_gsettings_variant_format() {
        let network = relay_core::NetworkSettings {
            bypass_domain: vec!["localhost".into(), "127.*".into(), "<local>".into()],
            ..Default::default()
        };
        let applied = Settings {
            kde: BTreeMap::new(),
            gnome: BTreeMap::new(),
        }
        .with_network(17890, &network, None);

        assert_eq!(
            applied.gnome["/ignore-hosts"],
            "['localhost', '127.*', '<local>']"
        );
        let no_bypass = relay_core::NetworkSettings {
            bypass_domain: Vec::new(),
            ..Default::default()
        };
        assert_eq!(
            applied.with_network(17890, &no_bypass, None).gnome["/ignore-hosts"],
            "@as []"
        );
    }

    #[test]
    #[ignore = "requires an isolated KDE configuration and GSettings keyfile"]
    fn gnome_batches_preserve_original_gvariant_values() -> Result<()> {
        ensure!(
            std::env::var("GSETTINGS_BACKEND").as_deref() == Ok("keyfile"),
            "请使用隔离的 keyfile 后端"
        );
        let config = std::env::var("XDG_CONFIG_HOME")?;
        ensure!(
            Path::new(&config).join("relay-proxy-test").is_file(),
            "请使用专用临时配置目录"
        );
        for (index, suffix) in GNOME_HOST_PORT_SCHEMAS.into_iter().enumerate() {
            let schema = format!("org.gnome.system.proxy{suffix}");
            let value = ["'host with spaces'", r#"'host\"test\n代理'"#, "''"][index];
            run("gsettings", &["set", &schema, "host", value])?;
            run("gsettings", &["set", &schema, "port", "32567"])?;
        }
        let observed = Settings::read()?.gnome;
        assert_eq!(observed.len(), GNOME_KEYS.len());
        for (suffix, key) in GNOME_KEYS {
            let schema = format!("org.gnome.system.proxy{suffix}");
            assert_eq!(
                observed[&format!("{suffix}/{key}")],
                run("gsettings", &["get", &schema, key])?
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires an isolated KDE configuration and GSettings session"]
    fn kde_proxy_retargets_and_restores_owned_settings() -> Result<()> {
        ensure!(
            std::env::var("GSETTINGS_BACKEND").as_deref() == Ok("keyfile"),
            "请使用隔离的 keyfile 后端"
        );
        let config = std::env::var("XDG_CONFIG_HOME")?;
        ensure!(
            Path::new(&config).join("relay-proxy-test").is_file(),
            "请使用专用临时配置目录"
        );
        let data = tempfile::tempdir()?;
        let proxy = Proxy::new(data.path());
        let before = Settings::read()?;
        proxy.enable(17891)?;
        assert!(proxy.observed_active());
        assert!(proxy.active()?);
        proxy.clone().retarget(17892)?;
        assert!(proxy.observed_active());
        assert_eq!(
            Settings::read()?.kde["httpProxy"].as_deref(),
            Some("http://127.0.0.1 17892")
        );
        proxy.restore()?;
        assert!(Settings::read()? == before);
        assert!(!proxy.observed_active());
        assert!(!proxy.active()?);
        proxy.enable(17893)?;
        assert!(proxy.observed_active());
        run(
            "gsettings",
            &["set", "org.gnome.system.proxy", "mode", "'none'"],
        )?;
        assert!(!proxy.clone().active()?);
        assert!(!proxy.observed_active());
        proxy.restore()?;
        let after = Settings::read()?;
        assert!(after.kde == before.kde);
        assert_eq!(after.gnome["/mode"], "'none'");
        for (key, value) in &before.gnome {
            if key != "/mode" {
                assert_eq!(&after.gnome[key], value);
            }
        }
        let network = relay_core::NetworkSettings {
            bypass_domain: Vec::new(),
            ..Default::default()
        };
        proxy.enable_with_network(17894, &network, None)?;
        assert!(proxy.observed_active());
        proxy.restore()?;
        assert!(Settings::read()? == after);
        Ok(())
    }
}
