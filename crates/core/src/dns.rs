use crate::{atomic_write, Engine};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use serde_yaml::{Mapping, Value as Yaml};
use std::{collections::BTreeMap, fs, net::SocketAddr, path::Path};

const BUILTIN: &[&str] = &["223.5.5.5", "119.29.29.29", "8.8.4.4", "1.0.0.1"];
const BOOTSTRAP: &[&str] = &["223.5.5.5", "119.29.29.29"];

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Strategy {
    #[default]
    Inherit,
    Enable,
    Builtin,
    Disable,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct Fields {
    prefer_h3: Option<bool>,
    listen: Option<String>,
    ipv6: Option<bool>,
    use_hosts: Option<bool>,
    use_system_hosts: Option<bool>,
    respect_rules: Option<bool>,
    enhanced_mode: Option<String>,
    nameserver: Option<Vec<String>>,
    fallback: Option<Vec<String>>,
    default_nameserver: Option<Vec<String>>,
    proxy_server_nameserver: Option<Vec<String>>,
    direct_nameserver: Option<Vec<String>>,
    direct_nameserver_follow_policy: Option<bool>,
    fake_ip_range: Option<String>,
    fake_ip_range6: Option<String>,
    fake_ip_filter: Option<Vec<String>>,
    fake_ip_filter_mode: Option<String>,
    fallback_filter: Option<Fallback>,
    nameserver_policy: Option<BTreeMap<String, ServerPolicy>>,
    proxy_server_nameserver_policy: Option<BTreeMap<String, ServerPolicy>>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct Fallback {
    geoip: Option<bool>,
    geoip_code: Option<String>,
    ipcidr: Option<Vec<String>>,
    domain: Option<Vec<String>>,
    geosite: Option<Vec<String>>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum ServerPolicy {
    One(String),
    Many(Vec<String>),
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct DnsOverrides {
    strategy: Strategy,
    append_system_dns: Option<bool>,
    dns: Fields,
    #[serde(skip)]
    system_servers: Vec<String>,
}
impl DnsOverrides {
    pub(crate) fn load(dir: &Path) -> Result<Self> {
        let mut value: Self = match fs::read(dir.join("dns-overrides.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => return Err(err.into()),
        };
        if cfg!(target_os = "android") {
            value.system_servers = fs::read_to_string(dir.join("system-dns.txt"))
                .unwrap_or_default()
                .lines()
                .filter(|line| line.parse::<std::net::IpAddr>().is_ok())
                .map(str::to_owned)
                .collect();
        } else {
            value.system_servers = vec!["system://".into()];
        }
        Ok(value)
    }
    fn validate(&self) -> Result<()> {
        if let Some(value) = &self.dns.listen {
            ensure!(
                value.is_empty()
                    || value
                        .parse::<SocketAddr>()
                        .is_ok_and(|addr| addr.ip().is_loopback() && addr.port() > 0),
                "DNS 监听须为回环地址，例如 127.0.0.1:1053"
            );
        }
        if let Some(mode) = &self.dns.enhanced_mode {
            ensure!(
                matches!(mode.as_str(), "normal" | "fake-ip" | "redir-host"),
                "增强模式无效"
            );
        }
        if let Some(mode) = &self.dns.fake_ip_filter_mode {
            ensure!(
                matches!(mode.as_str(), "blacklist" | "whitelist" | "rule"),
                "Fake IP 过滤模式无效"
            );
        }
        for (label, values) in [
            ("DNS 服务器", &self.dns.nameserver),
            ("备用 DNS", &self.dns.fallback),
            ("引导 DNS", &self.dns.default_nameserver),
            ("代理 DNS", &self.dns.proxy_server_nameserver),
            ("直连 DNS", &self.dns.direct_nameserver),
            ("Fake IP 过滤", &self.dns.fake_ip_filter),
        ] {
            if let Some(values) = values {
                ensure!(
                    values.len() <= 256
                        && values.iter().all(|value| !value.is_empty()
                            && value.len() <= 4096
                            && !value.chars().any(char::is_control)),
                    "{label} 包含无效项目"
                );
            }
        }
        if let Some(values) = &self.dns.nameserver {
            ensure!(!values.is_empty(), "主 DNS 服务器不能为空");
        }
        if let Some(values) = &self.dns.default_nameserver {
            ensure!(!values.is_empty(), "引导 DNS 不能为空");
        }
        Ok(())
    }
    pub(crate) fn apply(&self, raw: &str) -> Result<String> {
        let mut doc = crate::config::parse_mapping(raw)?;
        let overrides: Mapping = serde_yaml::from_value(serde_yaml::to_value(&self.dns)?)?;
        let append = self.append_system_dns.unwrap_or_else(|| {
            doc.get("clash-for-android")
                .and_then(|value| value.get("append-system-dns"))
                .and_then(Yaml::as_bool)
                .unwrap_or(false)
        });
        if self.strategy == Strategy::Inherit && !append && overrides.values().all(Yaml::is_null) {
            return Ok(raw.to_owned());
        }
        if self.strategy == Strategy::Builtin {
            doc.insert("dns".into(), serde_yaml::to_value(json!({
                "enable":true,"enhanced-mode":"fake-ip","fake-ip-range":"198.18.0.1/16",
                "nameserver":BUILTIN,"default-nameserver":BOOTSTRAP,
                "fake-ip-filter":["+.lan","+.local","*.msftncsi.com","*.msftconnecttest.com","+.stun.*.*","+.stun.*.*.*"]
            }))?);
        }
        let dns = doc
            .entry("dns".into())
            .or_insert_with(|| Yaml::Mapping(Mapping::new()))
            .as_mapping_mut()
            .context("DNS 应为映射")?;
        for (key, value) in overrides {
            if value.is_null() {
                continue;
            }
            if key == "fallback-filter" {
                let fields = dns
                    .entry(key)
                    .or_insert_with(|| Yaml::Mapping(Mapping::new()))
                    .as_mapping_mut()
                    .context("fallback-filter 应为映射")?;
                for (key, value) in value.as_mapping().unwrap() {
                    if !value.is_null() {
                        fields.insert(key.clone(), value.clone());
                    }
                }
                continue;
            }
            dns.insert(key, value);
        }
        if self.strategy != Strategy::Inherit {
            dns.insert("enable".into(), (self.strategy != Strategy::Disable).into());
        }
        if dns.get("enable").and_then(Yaml::as_bool).unwrap_or(false) {
            dns.entry("nameserver".into())
                .or_insert(serde_yaml::to_value(BUILTIN)?);
        }
        if append {
            let nameservers = dns
                .entry("nameserver".into())
                .or_insert(serde_yaml::to_value(BUILTIN)?)
                .as_sequence_mut()
                .context("DNS 服务器应为列表")?;
            for value in &self.system_servers {
                let value = Yaml::String(value.clone());
                if !nameservers.contains(&value) {
                    nameservers.push(value);
                }
            }
        }
        Ok(serde_yaml::to_string(&doc)?)
    }
}

impl Engine {
    pub(crate) fn dns_read(&self) -> Result<Value> {
        let overrides = DnsOverrides::load(&self.dir)?;
        let doc = crate::config::parse_mapping(&overrides.apply(self.active_yaml())?)?;
        let network = crate::NetworkSettings::load(&self.dir)?;
        let mut effective = doc
            .get("dns")
            .cloned()
            .unwrap_or(Yaml::Mapping(Mapping::new()));
        if self.tun {
            let dns = effective.as_mapping_mut().context("DNS 应为映射")?;
            dns.insert("enable".into(), true.into());
            dns.entry("enhanced-mode".into())
                .or_insert("fake-ip".into());
            dns.entry("nameserver".into())
                .or_insert(serde_yaml::to_value([
                    "https://1.1.1.1/dns-query",
                    "https://223.5.5.5/dns-query",
                ])?);
            if cfg!(target_os = "android") {
                dns.insert("ipv6".into(), network.ipv6.into());
            }
        }
        Ok(
            json!({"overrides":overrides,"effective":effective,"vpnRequired":self.tun,
            "ipv6Managed":cfg!(target_os = "android") && self.tun,
            "systemServers":overrides.system_servers}),
        )
    }
    pub(crate) fn dns_save(&mut self, body: Value) -> Result<Value> {
        let mut next: DnsOverrides = serde_json::from_value(body)?;
        next.validate()?;
        let path = self.dir.join("dns-overrides.json");
        let previous = DnsOverrides::load(&self.dir)?;
        next.system_servers = previous.system_servers.clone();
        let overlay = self
            .profiles
            .active
            .as_ref()
            .map(|profile| &profile.rules_override);
        self.prepare_with_overrides(
            self.active_yaml(),
            self.port,
            self.mode_override.as_deref(),
            overlay,
            &next,
        )?;
        let was_running = self.running();
        atomic_write(&path, &serde_json::to_vec(&next)?)?;
        if !was_running {
            self.stop();
            return self.dns_read();
        }
        // Preserve the active controller port and inherited VPN descriptor.
        // CMFA cannot PATCH settings; restart only its child, not the VPN.
        if let Err(error) = self.start() {
            atomic_write(&path, &serde_json::to_vec(&previous)?)?;
            self.start().context(format!("DNS 恢复失败：{error:#}"))?;
            return Err(error);
        }
        self.dns_read()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_overrides_preserve_inherited_policy_and_dns_fields() {
        let raw = "rules: ['MATCH,DIRECT']\nx-dns: &dns\n  dns:\n    enable: true\n    nameserver: [1.1.1.1]\n    fallback-filter:\n      geoip: true\n      geoip-code: CN\n    nameserver-policy:\n      '+.local': 192.168.1.1\n<<: *dns\n";
        let value: DnsOverrides = serde_json::from_value(
            json!({"dns":{"fallback-filter":{"geoip-code":"US"},"prefer-h3":true}}),
        )
        .unwrap();
        let applied: Yaml = serde_yaml::from_str(&value.apply(raw).unwrap()).unwrap();
        assert_eq!(applied["dns"]["fallback-filter"]["geoip"], true);
        assert_eq!(applied["dns"]["fallback-filter"]["geoip-code"], "US");
        assert_eq!(
            applied["dns"]["nameserver-policy"]["+.local"],
            "192.168.1.1"
        );
        assert_eq!(applied["dns"]["nameserver"][0], "1.1.1.1");
        assert_eq!(applied["dns"]["prefer-h3"], true);
        assert!(
            serde_json::from_value::<DnsOverrides>(json!({"dns":{"listen":"0.0.0.0:53"}}))
                .unwrap()
                .validate()
                .is_err()
        );
    }
}
