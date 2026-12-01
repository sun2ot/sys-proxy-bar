use anyhow::{ensure, Context, Result};
use serde_json::json;
use serde_yaml::{Mapping, Value};

pub fn render(
    raw: &str,
    controller: u16,
    port: u16,
    secret: &str,
    tun: bool,
    fd: Option<i32>,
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
        "interface-name",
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
    if let Some(fd) = fd {
        options.insert("file-descriptor".into(), fd.into());
        options.insert("stack".into(), "gvisor".into());
        options.insert("mtu".into(), 1500.into());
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
        dns.entry("nameserver".into())
            .or_insert(serde_yaml::to_value([
                "https://1.1.1.1/dns-query",
                "https://223.5.5.5/dns-query",
            ])?);
    }
    doc.insert("tun".into(), tunnel);
    Ok(serde_yaml::to_string(&doc)?)
}
