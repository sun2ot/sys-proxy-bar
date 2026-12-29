use crate::{atomic_write, Engine};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use serde_yaml::{Mapping, Value as Yaml};
use std::{
    fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::Path,
};

pub const DEFAULT_PAC_SCRIPT: &str = "function FindProxyForURL(url, host) {\n  if (isPlainHostName(host)) return \"DIRECT\";\n  return \"PROXY 127.0.0.1:%mixed-port%; SOCKS5 127.0.0.1:%mixed-port%; DIRECT\";\n}\n";
const PRIVATE_ROUTES: &[&str] = &[
    "0.0.0.0/8",
    "10.0.0.0/8",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "224.0.0.0/4",
    "255.255.255.255/32",
    "fc00::/7",
    "fe80::/10",
    "ff00::/8",
];

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct NetworkSettings {
    pub vpn_system_proxy: bool,
    pub bypass_domain: Vec<String>,
    pub allow_bypass: bool,
    pub inet4_address: String,
    pub ipv6: bool,
    pub core_ipv6: Option<bool>,
    pub log_level: Option<String>,
    pub inet6_address: String,
    pub dns_hijacking: bool,
    pub mtu: u32,
    pub congestion_controller: String,
    pub bypass_private_route: bool,
    pub route_address: Vec<String>,
    pub route_exclude_address: Vec<String>,
    pub pac_mode: bool,
    pub pac_script: String,
    pub interface_name_mode: String,
    pub interface_name: String,
    pub tun_overrides: TunOverrides,
    pub disable_keep_alive: Option<bool>,
    pub keep_alive_idle: Option<u32>,
    pub keep_alive_interval: Option<u32>,
    pub routing_mark: Option<u32>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct TunOverrides {
    pub mtu: Option<u32>,
    pub congestion_controller: Option<String>,
    pub strict_route: Option<bool>,
    pub route_address: Option<Vec<String>>,
    pub route_exclude_address: Option<Vec<String>>,
    pub dns_hijack: Option<Vec<String>>,
    pub udp_timeout: Option<u32>,
    pub disable_icmp_forwarding: Option<bool>,
    pub include_interface: Option<Vec<String>>,
    pub exclude_interface: Option<Vec<String>>,
    pub include_uid: Option<Vec<u32>>,
    pub exclude_uid: Option<Vec<u32>>,
    pub exclude_src_port: Option<Vec<u16>>,
    pub exclude_dst_port: Option<Vec<u16>>,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        let mut bypass_domain = vec![
            "localhost".into(),
            "127.*".into(),
            "10.*".into(),
            "192.168.*".into(),
        ];
        bypass_domain.extend((16..=31).map(|octet| format!("172.{octet}.*")));
        if cfg!(windows) {
            bypass_domain.extend(["[::1]".into(), "<local>".into()]);
        }
        Self {
            vpn_system_proxy: false,
            bypass_domain,
            allow_bypass: false,
            inet4_address: String::new(),
            ipv6: true,
            core_ipv6: None,
            log_level: None,
            inet6_address: String::new(),
            dns_hijacking: true,
            mtu: 1500,
            congestion_controller: "cubic".into(),
            bypass_private_route: false,
            route_address: vec![],
            route_exclude_address: vec![],
            pac_mode: false,
            pac_script: DEFAULT_PAC_SCRIPT.into(),
            interface_name_mode: "clear".into(),
            interface_name: String::new(),
            tun_overrides: TunOverrides::default(),
            disable_keep_alive: None,
            keep_alive_idle: None,
            keep_alive_interval: None,
            routing_mark: None,
        }
    }
}

fn cidr(text: &str) -> Result<(IpAddr, u8)> {
    let (host, prefix) = text.split_once('/').context("地址须包含 CIDR 前缀")?;
    let address: IpAddr = host.parse().context("IP 地址无效")?;
    let prefix: u8 = prefix.parse().context("CIDR 前缀无效")?;
    ensure!(
        prefix <= if address.is_ipv4() { 32 } else { 128 },
        "CIDR 前缀无效"
    );
    Ok((address, prefix))
}

fn vpn_peer(text: &str, default: &str, ipv6: bool) -> Result<(String, String)> {
    let address = if text.is_empty() { default } else { text };
    let (ip, prefix) = cidr(address)?;
    ensure!(
        ip.is_ipv6() == ipv6 && !ip.is_unspecified() && !ip.is_loopback() && !ip.is_multicast(),
        "VPN 地址无效"
    );
    let peer = match ip {
        IpAddr::V4(ip) => {
            let n = u32::from(ip);
            ensure!(
                prefix <= 30 && prefix > 0,
                "IPv4 地址需要可用的 DNS 邻接地址"
            );
            let mask = u32::MAX << (32 - prefix);
            let first = n & mask;
            let last = first | !mask;
            ensure!(
                n > first && n < last.saturating_sub(1),
                "VPN 地址需要可用的 DNS 邻接地址"
            );
            IpAddr::V4(Ipv4Addr::from(n + 1))
        }
        IpAddr::V6(ip) => {
            let n = u128::from(ip);
            ensure!(
                ip.to_ipv4_mapped().is_none() && prefix < 128 && prefix > 0,
                "IPv6 地址需要可用的 DNS 邻接地址"
            );
            let last = n | (u128::MAX >> prefix);
            ensure!(n < last, "VPN 地址需要可用的 DNS 邻接地址");
            IpAddr::V6(Ipv6Addr::from(n + 1))
        }
    };
    Ok((address.to_owned(), peer.to_string()))
}

fn validate_cidrs(entries: &[String]) -> Result<()> {
    ensure!(entries.len() <= 256, "最多 256 个路由");
    for entry in entries {
        cidr(entry)?;
    }
    Ok(())
}

fn validate_congestion(value: &str) -> Result<()> {
    ensure!(
        matches!(value, "cubic" | "reno" | "bbr"),
        "拥塞控制算法无效"
    );
    Ok(())
}

fn validate_mtu(value: u32) -> Result<()> {
    ensure!((1280..=65535).contains(&value), "MTU 应为 1280–65535");
    Ok(())
}

impl NetworkSettings {
    pub fn load(dir: &Path) -> Result<Self> {
        match fs::read(dir.join("network.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    fn validate(&self) -> Result<()> {
        vpn_peer(&self.inet4_address, "172.19.0.1/30", false)?;
        vpn_peer(&self.inet6_address, "fdfe:dcba:9876::1/126", true)?;
        if let Some(level) = &self.log_level {
            ensure!(
                matches!(
                    level.as_str(),
                    "debug" | "info" | "warning" | "error" | "silent"
                ),
                "日志级别无效"
            );
        }
        validate_mtu(self.mtu)?;
        validate_congestion(&self.congestion_controller)?;
        validate_cidrs(&self.route_address)?;
        validate_cidrs(&self.route_exclude_address)?;
        ensure!(
            self.bypass_domain.len() <= 256
                && self.bypass_domain.iter().all(|item| !item.is_empty()
                    && item.len() <= 253
                    && item
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ".*_-:[]<>".contains(ch))),
            "绕过域名无效"
        );
        ensure!(
            self.pac_script.len() <= 65_536 && self.pac_script.contains("FindProxyForURL"),
            "PAC 脚本须包含 FindProxyForURL"
        );
        ensure!(
            matches!(
                self.interface_name_mode.as_str(),
                "clear" | "follow" | "custom"
            ),
            "接口名称模式无效"
        );
        ensure!(
            self.interface_name_mode != "custom"
                || (!self.interface_name.is_empty()
                    && self.interface_name.len() <= 128
                    && !self.interface_name.chars().any(char::is_control)),
            "接口名称无效"
        );
        if let Some(value) = self.tun_overrides.mtu {
            validate_mtu(value)?;
        }
        if let Some(value) = &self.tun_overrides.congestion_controller {
            validate_congestion(value)?;
        }
        if let Some(values) = &self.tun_overrides.route_address {
            validate_cidrs(values)?;
        }
        if let Some(values) = &self.tun_overrides.route_exclude_address {
            validate_cidrs(values)?;
        }
        if let Some(value) = self.tun_overrides.udp_timeout {
            ensure!(value > 0, "UDP 超时应大于 0");
        }
        for list in [
            &self.tun_overrides.dns_hijack,
            &self.tun_overrides.include_interface,
            &self.tun_overrides.exclude_interface,
        ]
        .into_iter()
        .flatten()
        {
            ensure!(
                list.len() <= 256
                    && list.iter().all(|value| !value.is_empty()
                        && value.len() <= 255
                        && !value.chars().any(char::is_control)),
                "列表项目无效"
            );
        }
        for list in [
            &self.tun_overrides.include_uid,
            &self.tun_overrides.exclude_uid,
        ]
        .into_iter()
        .flatten()
        {
            ensure!(list.len() <= 256, "最多 256 个 UID");
        }
        for list in [
            &self.tun_overrides.exclude_src_port,
            &self.tun_overrides.exclude_dst_port,
        ]
        .into_iter()
        .flatten()
        {
            ensure!(list.len() <= 256 && !list.contains(&0), "端口应为 1–65535");
        }
        Ok(())
    }

    pub fn pac(&self, port: u16) -> String {
        self.pac_script.replace("%mixed-port%", &port.to_string())
    }

    fn resolved(&self) -> Result<Value> {
        let (ipv4, dns4) = vpn_peer(&self.inet4_address, "172.19.0.1/30", false)?;
        let (ipv6, dns6) = vpn_peer(&self.inet6_address, "fdfe:dcba:9876::1/126", true)?;
        let mut excludes = self.route_exclude_address.clone();
        if self.bypass_private_route {
            excludes.extend(PRIVATE_ROUTES.iter().map(|value| value.to_string()));
        }
        Ok(
            json!({"settings":self,"vpnAddresses":{"ipv4":ipv4,"ipv6":ipv6,"dns4":dns4,"dns6":dns6},"routeExcludes":excludes}),
        )
    }

    pub(crate) fn apply(
        &self,
        doc: &mut Mapping,
        options: &mut Mapping,
        android_vpn: bool,
    ) -> Result<()> {
        if let Some(level) = &self.log_level {
            doc.insert("log-level".into(), level.clone().into());
        }
        if cfg!(target_os = "android") || android_vpn {
            doc.insert("ipv6".into(), self.ipv6.into());
            doc.remove("interface-name");
            if android_vpn {
                let (_, dns4) = vpn_peer(&self.inet4_address, "172.19.0.1/30", false)?;
                let (v6, dns6) = vpn_peer(&self.inet6_address, "fdfe:dcba:9876::1/126", true)?;
                options.insert("mtu".into(), self.mtu.into());
                options.insert(
                    "congestion-controller".into(),
                    self.congestion_controller.clone().into(),
                );
                options.insert(
                    "inet6-address".into(),
                    serde_yaml::to_value(if self.ipv6 { vec![v6] } else { vec![] })?,
                );
                let dns = doc
                    .get_mut("dns")
                    .context("VPN DNS 未启用")?
                    .as_mapping_mut()
                    .context("dns 应为映射")?;
                // The upstream core derives its IPv4 TUN address from fake-ip-range.
                // Keep the configured pool unchanged and explicitly intercept the virtual VPN DNS peer.
                let mut hijack = vec![format!("{dns4}:53"), format!("tcp://{dns4}:53")];
                if self.ipv6 {
                    hijack.extend([format!("[{dns6}]:53"), format!("tcp://[{dns6}]:53")]);
                }
                if self.dns_hijacking {
                    hijack.extend(["any:53".into(), "tcp://any:53".into()]);
                }
                options.insert("dns-hijack".into(), serde_yaml::to_value(hijack)?);
                dns.insert("ipv6".into(), self.ipv6.into());
            }
            return Ok(());
        }
        if let Some(enabled) = self.core_ipv6 {
            doc.insert("ipv6".into(), enabled.into());
        }
        match self.interface_name_mode.as_str() {
            "follow" => (),
            "custom" => {
                doc.insert("interface-name".into(), self.interface_name.clone().into());
            }
            _ => {
                doc.remove("interface-name");
            }
        }
        for (key, value) in [
            (
                "disable-keep-alive",
                serde_yaml::to_value(self.disable_keep_alive)?,
            ),
            (
                "keep-alive-idle",
                serde_yaml::to_value(self.keep_alive_idle)?,
            ),
            (
                "keep-alive-interval",
                serde_yaml::to_value(self.keep_alive_interval)?,
            ),
        ] {
            if value != Yaml::Null {
                doc.insert(key.into(), value);
            }
        }
        if cfg!(target_os = "linux") {
            if let Some(value) = self.routing_mark {
                doc.insert("routing-mark".into(), value.into());
            }
        }
        let overrides: Mapping =
            serde_yaml::from_value(serde_yaml::to_value(&self.tun_overrides)?)?;
        for (key, value) in overrides {
            if value != Yaml::Null
                && (cfg!(target_os = "linux")
                    || !matches!(
                        key.as_str(),
                        Some(
                            "include-interface"
                                | "exclude-interface"
                                | "include-uid"
                                | "exclude-uid"
                                | "exclude-src-port"
                                | "exclude-dst-port"
                        )
                    ))
            {
                options.insert(key, value);
            }
        }
        if self.bypass_private_route {
            let values = options
                .entry("route-exclude-address".into())
                .or_insert(Yaml::Sequence(vec![]))
                .as_sequence_mut()
                .context("route-exclude-address 应为列表")?;
            for route in PRIVATE_ROUTES {
                let value = Yaml::String(route.to_string());
                if !values.contains(&value) {
                    values.push(value);
                }
            }
        }
        Ok(())
    }
}

impl Engine {
    pub(crate) fn network_read(&self) -> Result<Value> {
        let settings = NetworkSettings::load(&self.dir)?;
        let mut data = settings.resolved()?;
        let raw = Yaml::Mapping(crate::config::parse_mapping(self.active_yaml())?);
        data["effectiveIpv6"] = json!(if cfg!(target_os = "android") {
            settings.ipv6
        } else {
            settings
                .core_ipv6
                .unwrap_or(raw["ipv6"].as_bool().unwrap_or(false))
        });
        Ok(data)
    }

    pub(crate) fn log_level_read(&self) -> Result<Value> {
        let settings = NetworkSettings::load(&self.dir)?;
        let raw = Yaml::Mapping(crate::config::parse_mapping(self.active_yaml())?);
        Ok(json!({
            "level":settings.log_level.as_deref().unwrap_or(raw["log-level"].as_str().unwrap_or("info")),
            "inherited":settings.log_level.is_none()
        }))
    }

    pub(crate) fn log_level_save(&mut self, body: Value) -> Result<Value> {
        let mut next = NetworkSettings::load(&self.dir)?;
        let level = serde_json::from_value(body.get("level").context("缺少日志级别")?.clone())?;
        if next.log_level != level {
            next.log_level = level;
            self.apply_network_settings(next)?;
        }
        self.log_level_read()
    }

    pub(crate) fn network_save(&mut self, body: Value) -> Result<Value> {
        #[cfg(target_os = "android")]
        ensure!(!self.tun, "请断开 VPN 后修改网络设置");
        let mut current = serde_json::to_value(NetworkSettings::load(&self.dir)?)?;
        current
            .as_object_mut()
            .unwrap()
            .extend(body.as_object().context("网络设置无效")?.clone());
        let next: NetworkSettings = serde_json::from_value(current)?;
        self.apply_network_settings(next)?;
        self.network_read()
    }

    fn apply_network_settings(&mut self, next: NetworkSettings) -> Result<()> {
        next.validate()?;
        let file = self.dir.join("network.json");
        let previous = NetworkSettings::load(&self.dir)?;
        let was_running = self.running();
        if !was_running {
            self.stop();
        }
        atomic_write(&file, &serde_json::to_vec(&next)?)?;
        let applied = (|| {
            self.prepare(self.active_yaml(), self.port, self.mode_override.as_deref())?;
            if was_running {
                self.start()?;
            }
            Ok::<_, anyhow::Error>(())
        })();
        if let Err(error) = applied {
            atomic_write(&file, &serde_json::to_vec(&previous)?)?;
            if was_running {
                self.start()
                    .context(format!("网络设置恢复失败：{error:#}"))?;
            }
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_ips_and_route_lists() {
        assert_eq!(vpn_peer("10.2.3.5/29", "", false).unwrap().1, "10.2.3.6");
        assert!(vpn_peer("10.2.3.6/29", "", false).is_err());
        assert_eq!(vpn_peer("fd00::ff/64", "", true).unwrap().1, "fd00::100");
        assert!(vpn_peer("::1/64", "", true).is_err());
        assert!(cidr("10.2.3.4/33").is_err());
        assert!(cidr("2001:db8::/128").is_ok());
    }
}

#[cfg(any(windows, target_os = "linux"))]
impl Engine {
    pub fn proxy_network(&mut self) -> Result<(NetworkSettings, Option<String>)> {
        let settings = NetworkSettings::load(&self.dir)?;
        if !settings.pac_mode {
            return Ok((settings, None));
        }
        if self.pac_guard.is_none() {
            use std::{sync::Arc, thread, time::Duration};
            use tiny_http::{Header, Method, Response, Server};
            let listener = self
                .settings_listener
                .take()
                .context("PAC 服务端口已占用")?;
            let server = Server::from_listener(listener, None)
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            let address = server.server_addr().to_string();
            let dir = self.dir.clone();
            let guard = Arc::new(());
            let weak = Arc::downgrade(&guard);
            thread::Builder::new()
                .name("relay-pac".into())
                .spawn(move || {
                    while weak.strong_count() > 0 {
                        let request = match server.recv_timeout(Duration::from_millis(250)) {
                            Ok(Some(request)) => request,
                            Ok(None) => continue,
                            Err(_) => break,
                        };
                        let host = request
                            .headers()
                            .iter()
                            .find(|header| {
                                header.field.as_str().as_str().eq_ignore_ascii_case("Host")
                            })
                            .map(|header| header.value.as_str());
                        let (status, body) = if host == Some(address.as_str())
                            && request.method() == &Method::Get
                            && request.url() == "/proxy.pac"
                        {
                            let body = (|| -> Result<String> {
                                let yaml = fs::read_to_string(dir.join("runtime.yaml"))?;
                                let port =
                                    crate::config::mixed_port(&yaml)?.context("缺少代理端口")?;
                                Ok(NetworkSettings::load(&dir)?.pac(port))
                            })();
                            match body {
                                Ok(script) => (200, script),
                                Err(_) => (503, String::new()),
                            }
                        } else {
                            (404, String::new())
                        };
                        let response = Response::from_string(body)
                            .with_status_code(status)
                            .with_header(
                                Header::from_bytes(
                                    "Content-Type",
                                    "application/x-ns-proxy-autoconfig",
                                )
                                .unwrap(),
                            )
                            .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
                        let _ = request.respond(response);
                    }
                })?;
            self.pac_guard = Some(guard);
        }
        Ok((
            settings,
            Some(format!("http://127.0.0.1:{}/proxy.pac", self.settings_port)),
        ))
    }
}

#[cfg(windows)]
pub(crate) fn loopback_status() -> Result<Value> {
    use std::os::windows::process::CommandExt;
    let output = std::process::Command::new("CheckNetIsolation.exe")
        .args(["LoopbackExempt", "-s"])
        .creation_flags(0x08000000)
        .output()?;
    ensure!(output.status.success(), "无法读取 Windows 回环豁免名单");
    Ok(json!({"output":String::from_utf8_lossy(&output.stdout)}))
}

#[cfg(windows)]
pub(crate) fn loopback_change(body: Value) -> Result<Value> {
    use std::os::windows::process::CommandExt;
    let name = body["packageName"].as_str().context("缺少包系列名称")?;
    ensure!(
        !name.is_empty()
            && name.len() <= 200
            && name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "._-".contains(ch)),
        "包系列名称无效"
    );
    let operation = match body["action"].as_str() {
        Some("add") => "-a",
        Some("remove") => "-d",
        _ => anyhow::bail!("未知回环豁免操作"),
    };
    let script=format!("$p=Start-Process -FilePath CheckNetIsolation.exe -ArgumentList 'LoopbackExempt','{operation}','-n={name}' -Verb RunAs -Wait -PassThru; exit $p.ExitCode");
    let result = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(0x08000000)
        .status()?;
    ensure!(result.success(), "回环豁免修改失败或未授权");
    loopback_status()
}
