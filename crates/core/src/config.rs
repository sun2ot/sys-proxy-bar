use anyhow::{ensure, Context, Result};
use serde_json::json;
use serde_yaml::{Mapping, Value};

pub fn mixed_port(raw: &str) -> Result<Option<u16>> {
    let doc: Mapping = serde_yaml::from_str(raw).context("需要 Mihomo YAML 配置或节点列表")?;
    let value = doc.get("mixed-port").or_else(|| doc.get("port"));
    let Some(value) = value else {
        return Ok(None);
    };
    let port = value.as_u64().context("mixed-port 应为端口号")?;
    ensure!(
        (1..=u16::MAX as u64).contains(&port),
        "mixed-port 应在 1-65535 之间"
    );
    Ok(Some(port as u16))
}

#[cfg(test)]
pub fn render(
    raw: &str,
    controller: u16,
    port: u16,
    secret: &str,
    tun: bool,
    fd: Option<i32>,
    mode: Option<&str>,
) -> Result<String> {
    render_with_network(
        raw,
        controller,
        port,
        secret,
        tun,
        fd,
        mode,
        &crate::NetworkSettings::default(),
    )
}

pub fn render_with_network(
    raw: &str,
    controller: u16,
    port: u16,
    secret: &str,
    tun: bool,
    fd: Option<i32>,
    mode: Option<&str>,
    network: &crate::NetworkSettings,
) -> Result<String> {
    let mut doc: Mapping = serde_yaml::from_str(raw).context("需要 Mihomo YAML 配置或节点列表")?;
    ensure!(
        [
            "proxies",
            "proxy-providers",
            "rules",
            "listeners",
            "rule-providers"
        ]
        .iter()
        .any(|key| doc.contains_key(*key)),
        "配置缺少节点、规则或提供者"
    );
    for key in [
        "external-controller-unix",
        "external-controller-pipe",
        "external-controller-tls",
        "external-ui-name",
        "authentication",
        "lan-allowed-ips",
        "skip-auth-prefixes",
    ] {
        doc.remove(key);
    }
    if doc.contains_key("proxies")
        && !doc.contains_key("rules")
        && !doc.contains_key("proxy-groups")
    {
        let names = doc["proxies"]
            .as_sequence()
            .context("proxies 应为节点列表")?
            .iter()
            .map(|proxy| proxy["name"].as_str().context("节点缺少名称"))
            .collect::<Result<Vec<_>>>()?;
        ensure!(!names.is_empty(), "节点列表为空");
        let mut group = "Relay".to_string();
        while names.contains(&group.as_str()) {
            group.push('+');
        }
        let groups = serde_yaml::to_value(json!([{"name":group,"type":"select","proxies":names}]))?;
        doc.insert("proxy-groups".into(), groups);
        doc.insert(
            "rules".into(),
            serde_yaml::to_value([format!("MATCH,{group}")])?,
        );
    }
    let managed: Mapping = serde_yaml::from_value(serde_yaml::to_value(json!({
        "mixed-port":port, "port":0, "socks-port":0,"redir-port":0,"tproxy-port":0,
        "allow-lan":false,"bind-address":"127.0.0.1","external-controller":format!("127.0.0.1:{controller}"),
        "secret":secret,"external-ui":"ui",
        "external-ui-url":"https://github.com/Zephyruso/zashboard/releases/latest/download/dist.zip",
        "external-controller-cors":{"allow-origins":[]}
    }))?)?;
    doc.extend(managed);
    #[cfg(target_os = "android")]
    {
        doc.remove("external-ui");
        doc.remove("external-ui-url");
    }
    // Relay owns the proxy picker; preserve explicit group selections when the
    // Android CMFA core restarts for a mode or VPN change, without editing YAML.
    let profile = doc
        .entry("profile".into())
        .or_insert_with(|| Value::Mapping(Mapping::new()))
        .as_mapping_mut()
        .context("profile 应为映射")?;
    profile.insert("store-selected".into(), true.into());
    if let Some(mode) = mode {
        doc.insert("mode".into(), mode.into());
    }
    let mut tunnel = doc
        .remove("tun")
        .unwrap_or_else(|| Value::Mapping(Mapping::new()));
    let options = tunnel.as_mapping_mut().context("tun 应为映射")?;
    for (key, value) in [
        ("enable", tun),
        ("auto-route", !cfg!(target_os = "android")),
        ("auto-detect-interface", !cfg!(target_os = "android")),
    ] {
        options.insert(key.into(), value.into());
    }
    options.remove("file-descriptor");
    #[cfg(windows)]
    {
        options.insert("device".into(), "Relay".into());
        options.insert("strict-route".into(), false.into());
        options.insert("stack".into(), "mips".into());
        options.entry("mtu".into()).or_insert(1500.into());
    }
    #[cfg(target_os = "linux")]
    {
        options.insert("device".into(), "Relay".into());
        options.entry("stack".into()).or_insert("gvisor".into());
        options.entry("mtu".into()).or_insert(1500.into());
    }
    if let Some(fd) = fd {
        options.insert("file-descriptor".into(), fd.into());
        options.insert("stack".into(), "gvisor".into());
        options.insert("mtu".into(), 1500.into());
    }
    if tun {
        options.insert(
            "dns-hijack".into(),
            serde_yaml::to_value(["any:53", "tcp://any:53"])?,
        );
        let dns = doc
            .entry("dns".into())
            .or_insert_with(|| Value::Mapping(Mapping::new()))
            .as_mapping_mut()
            .context("dns 应为映射")?;
        dns.insert("enable".into(), true.into());
        dns.entry("enhanced-mode".into())
            .or_insert("fake-ip".into());
        if dns["enhanced-mode"] == "fake-ip" {
            dns.entry("fake-ip-range".into())
                .or_insert("198.18.0.1/16".into());
        }
        dns.entry("nameserver".into())
            .or_insert(serde_yaml::to_value([
                "https://1.1.1.1/dns-query",
                "https://223.5.5.5/dns-query",
            ])?);
    }
    network.apply(&mut doc, options, fd.is_some())?;
    doc.insert("tun".into(), tunnel);
    Ok(serde_yaml::to_string(&doc)?)
}

#[cfg(test)]
mod tests {
    use super::{mixed_port, render};
    use serde_yaml::Value;

    #[test]
    fn reads_explicit_proxy_port() {
        assert_eq!(
            mixed_port("mixed-port: 7890\nrules: []").unwrap(),
            Some(7890)
        );
        assert_eq!(mixed_port("port: 7891\nrules: []").unwrap(), Some(7891));
        assert_eq!(mixed_port("rules: []").unwrap(), None);
        assert!(mixed_port("mixed-port: 0\nrules: []").is_err());
        assert!(mixed_port("mixed-port: '7890'\nrules: []").is_err());
    }

    #[test]
    fn tun_enables_dns_without_replacing_user_policy() {
        let raw = "rules: ['MATCH,DIRECT']\ndns:\n  enable: false\n  enhanced-mode: redir-host\n  nameserver: [223.5.5.5]\n  nameserver-policy:\n    '+.example.com': 1.1.1.1\ntun:\n  dns-hijack: []\n";
        let config: Value =
            serde_yaml::from_str(&render(raw, 19090, 17890, "", true, None, None).unwrap())
                .unwrap();
        assert_eq!(config["dns"]["enable"], true);
        assert_eq!(config["dns"]["enhanced-mode"], "redir-host");
        assert_eq!(config["dns"]["nameserver"][0], "223.5.5.5");
        assert_eq!(
            config["dns"]["nameserver-policy"]["+.example.com"],
            "1.1.1.1"
        );
        assert_eq!(config["tun"]["dns-hijack"][0], "any:53");
        assert_eq!(config["tun"]["dns-hijack"][1], "tcp://any:53");
    }

    #[test]
    fn android_tun_keeps_the_inherited_descriptor() {
        let config: Value = serde_yaml::from_str(
            &render(
                "rules: ['MATCH,DIRECT']",
                19090,
                17890,
                "",
                true,
                Some(42),
                None,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(config["tun"]["file-descriptor"], 42);
        assert_eq!(config["tun"]["stack"], "gvisor");
        assert_eq!(config["tun"]["mtu"], 1500);
        assert_eq!(config["dns"]["enable"], true);
    }

    #[test]
    fn android_network_controls_change_real_managed_tun_options() {
        let settings = crate::NetworkSettings {
            mtu: 1800,
            congestion_controller: "reno".into(),
            inet4_address: "10.2.3.1/30".into(),
            ipv6: false,
            dns_hijacking: false,
            ..crate::NetworkSettings::default()
        };
        let config: Value = serde_yaml::from_str(
            &super::render_with_network(
                "rules: ['MATCH,DIRECT']",
                19090,
                17890,
                "",
                true,
                Some(42),
                None,
                &settings,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(config["tun"]["mtu"], 1800);
        assert_eq!(config["tun"]["congestion-controller"], "reno");
        assert_eq!(config["ipv6"], false);
        assert_eq!(
            config["tun"]["dns-hijack"],
            serde_yaml::to_value(["10.2.3.2:53", "tcp://10.2.3.2:53"]).unwrap()
        );
        assert_eq!(
            config["tun"]["inet6-address"].as_sequence().unwrap().len(),
            0
        );
    }

    #[test]
    #[cfg(windows)]
    fn windows_tun_has_its_own_adapter_and_dns_defaults() {
        let config: Value = serde_yaml::from_str(
            &render(
                "rules: ['MATCH,DIRECT']\ntun:\n  device: Mihomo\n  stack: mixed\n  strict-route: true",
                19090,
                17890,
                "",
                true,
                None,
                None,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(config["tun"]["device"], "Relay");
        assert_eq!(config["tun"]["stack"], "mips");
        assert_eq!(config["tun"]["auto-route"], true);
        assert_eq!(config["tun"]["auto-detect-interface"], true);
        assert_eq!(config["tun"]["strict-route"], false);
        assert_eq!(config["dns"]["enhanced-mode"], "fake-ip");
        assert_eq!(config["dns"]["fake-ip-range"], "198.18.0.1/16");
        assert!(!config["dns"]["nameserver"]
            .as_sequence()
            .unwrap()
            .is_empty());
    }
}
