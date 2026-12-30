use anyhow::{ensure, Context, Result};
use serde_json::json;
use serde_yaml::{Mapping, Value};
use std::net::IpAddr;

pub(crate) fn parse_mapping(raw: &str) -> Result<Mapping> {
    let mut doc: Value = serde_yaml::from_str(raw).context("需要 Mihomo YAML 配置或节点列表")?;
    // Resolve aliases' merge sources before their parents. yaml_serde's
    // apply_merge traverses top-down; a nested << source can otherwise leave
    // another unresolved merge key in a managed listener or provider map.
    fn merge(node: &mut Value) -> Result<()> {
        match node {
            Value::Mapping(map) => {
                for value in map.values_mut() {
                    merge(value)?;
                }
                if map.contains_key("<<") {
                    node.apply_merge().context("YAML 合并键无效")?;
                }
            }
            Value::Sequence(items) => {
                for value in items {
                    merge(value)?;
                }
            }
            Value::Tagged(tagged) => merge(&mut tagged.value)?,
            _ => (),
        }
        Ok(())
    }
    merge(&mut doc)?;
    match doc {
        Value::Mapping(doc) => Ok(doc),
        _ => anyhow::bail!("需要 Mihomo YAML 配置或节点列表"),
    }
}

pub fn mixed_port(raw: &str) -> Result<Option<u16>> {
    let doc = parse_mapping(raw)?;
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
    let mut doc = parse_mapping(raw)?;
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
        "external-controller-routing-mark",
        "external-doh-server",
        "external-ui-name",
        "external-ui",
        "external-ui-url",
        "authentication",
        "lan-allowed-ips",
        "lan-disallowed-ips",
        "skip-auth-prefixes",
        // Relay owns the TUN and system routing lifecycle. These independent
        // server/routing modes would otherwise bypass the selected UI state.
        "iptables",
        "ebpf",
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
        "secret":secret,
        "external-controller-cors":{"allow-origins":[],"allow-private-network":false}
    }))?)?;
    doc.extend(managed);
    #[cfg(all(feature = "legacy-web", any(windows, target_os = "linux")))]
    {
        doc.insert("external-ui".into(), "ui".into());
        doc.insert(
            "external-ui-url".into(),
            "https://github.com/Zephyruso/zashboard/releases/latest/download/dist.zip".into(),
        );
    }
    // Relay owns the proxy picker; preserve explicit group selections when the
    // Android CMFA core restarts for a mode or VPN change, without editing YAML.
    let profile = doc
        .entry("profile".into())
        .or_insert_with(|| Value::Mapping(Mapping::new()))
        .as_mapping_mut()
        .context("profile 应为映射")?;
    profile.insert("store-selected".into(), true.into());
    // The Android VPN can replace its interface and core while applications
    // still hold valid fake-IP DNS answers. Respect an explicit privacy opt-out.
    if tun && fd.is_some() {
        profile.entry("store-fake-ip".into()).or_insert(true.into());
    }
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
    local_listeners(&mut doc)?;
    validate_provider_cache_paths(&doc)?;
    Ok(serde_yaml::to_string(&doc)?)
}

// Mihomo's individual listeners do not use the global allow-lan/bind-address
// settings. In particular, an omitted listener address defaults to 0.0.0.0.
fn local_listeners(doc: &mut Mapping) -> Result<()> {
    // Legacy packed server URLs support comma-separated hosts in Mihomo.
    // Keep explicitly loopback-only servers, never a profile-selected public
    // address or wildcard that bypasses Relay's global allow-lan=false.
    for key in ["ss-config", "vmess-config"] {
        let local = doc.get(key).and_then(Value::as_str).is_some_and(|url| {
            let Some((_, authority)) = url.split_once("://") else {
                return false;
            };
            let authority = authority.split(['/', '?', '#']).next().unwrap_or_default();
            let hosts = authority
                .rsplit_once('@')
                .map_or(authority, |(_, hosts)| hosts);
            hosts.split(',').all(|host| {
                host.parse::<std::net::SocketAddr>()
                    .is_ok_and(|addr| addr.ip().is_loopback())
            })
        });
        if !local {
            doc.remove(key);
        }
    }
    if let Some(tuic) = doc.get_mut("tuic-server").and_then(Value::as_mapping_mut) {
        match tuic
            .get_mut("listen")
            .and_then(|listen| listen.as_str().filter(|s| !s.is_empty()).map(str::to_owned))
        {
            Some(listen) => {
                let addresses = listen
                    .split(',')
                    .map(loopback_socket)
                    .collect::<Result<Vec<_>>>()?;
                tuic.insert("listen".into(), addresses.join(",").into());
            }
            None => {
                tuic.insert("enable".into(), false.into());
            }
        }
    }
    if let Some(listeners) = doc.get_mut("listeners").and_then(Value::as_sequence_mut) {
        listeners.retain(|listener| listener.get("type").and_then(Value::as_str) != Some("tun"));
        for listener in listeners {
            let fields = listener.as_mapping_mut().context("监听器应为映射")?;
            let address = fields.entry("listen".into()).or_insert("127.0.0.1".into());
            let host = match address {
                Value::Null => "",
                Value::String(host) => host.as_str(),
                _ => anyhow::bail!("监听地址应为 IP 地址"),
            };
            if host.is_empty() || host == "*" || host.eq_ignore_ascii_case("localhost") {
                *address = "127.0.0.1".into();
                continue;
            }
            let ip: IpAddr = host.parse().context("监听地址应为 IP 地址")?;
            *address = loopback_address(ip).to_string().into();
        }
    }
    if let Some(dns) = doc.get_mut("dns").and_then(Value::as_mapping_mut) {
        if let Some(listen) = dns.get_mut("listen") {
            let address = listen.as_str().context("DNS 监听地址无效")?;
            if !address.is_empty() {
                *listen = loopback_socket(address)?.into();
            }
        }
    }
    if let Some(tunnels) = doc.get_mut("tunnels").and_then(Value::as_sequence_mut) {
        for tunnel in tunnels {
            if let Some(fields) = tunnel.as_mapping_mut() {
                let listen = fields.get_mut("address").context("隧道缺少监听地址")?;
                *listen = loopback_socket(listen.as_str().context("隧道监听地址无效")?)?.into();
                continue;
            }
            let mut parts = tunnel
                .as_str()
                .context("隧道配置无效")?
                .split(',')
                .map(str::trim)
                .map(str::to_owned)
                .collect::<Vec<_>>();
            ensure!(matches!(parts.len(), 3 | 4), "隧道配置无效");
            parts[1] = loopback_socket(&parts[1])?;
            *tunnel = parts.join(",").into();
        }
    }
    Ok(())
}

fn loopback_socket(address: &str) -> Result<String> {
    let (host, port) = address
        .trim()
        .rsplit_once(':')
        .context("监听地址缺少端口")?;
    let port: u16 = port.parse().context("监听端口无效")?;
    let ip = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .unwrap_or(std::net::Ipv4Addr::LOCALHOST.into());
    Ok(std::net::SocketAddr::new(loopback_address(ip), port).to_string())
}

fn loopback_address(ip: IpAddr) -> IpAddr {
    match ip {
        ip if ip.is_loopback() => ip,
        IpAddr::V6(_) => std::net::Ipv6Addr::LOCALHOST.into(),
        IpAddr::V4(_) => std::net::Ipv4Addr::LOCALHOST.into(),
    }
}

// Mihomo's provider decoder looks up struct fields case-insensitively. The
// canonical key wins when present; multiple differently cased aliases without
// it would make the Go map iteration select a nondeterministic value.
fn provider_field<'a>(provider: &'a Mapping, name: &str) -> Result<Option<&'a Value>> {
    if let Some(value) = provider.get(name) {
        return Ok(Some(value));
    }
    let mut matches = provider.iter().filter(|(key, _)| {
        key.as_str()
            .is_some_and(|key| key.eq_ignore_ascii_case(name))
    });
    let value = matches.next().map(|(_, value)| value);
    ensure!(matches.next().is_none(), "提供者字段大小写冲突：{name}");
    Ok(value)
}

fn windows_device_name(part: &str) -> bool {
    let base = part
        .split('.')
        .next()
        .unwrap()
        .trim_end_matches(' ')
        .to_ascii_lowercase();
    matches!(
        base.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
    ) || ["com", "lpt"].iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

// HTTP providers write their responses to path. File rule providers can
// write there too when falling back to the upstream rules bundle. CMFA also
// disables Mihomo's own safe-path check, so enforce this on every platform.
fn validate_provider_cache_paths(doc: &Mapping) -> Result<()> {
    for key in ["proxy-providers", "rule-providers"] {
        let Some(providers) = doc.get(key).and_then(Value::as_mapping) else {
            continue;
        };
        for provider in providers.values() {
            let provider = provider.as_mapping().context("提供者应为映射")?;
            let kind = provider_field(provider, "type")?.and_then(Value::as_str);
            if !matches!(kind, Some("http" | "file")) {
                continue;
            }
            let path = provider_field(provider, "path")?
                .map(|value| value.as_str().context("提供者路径应为字符串"))
                .transpose()?
                .unwrap_or_default();
            if path.is_empty() && kind == Some("http") {
                continue; // mihomo uses its URL-derived cache path by default
            }
            let parts = path
                .split(['/', '\\'])
                .filter(|part| !part.is_empty() && *part != ".")
                .collect::<Vec<_>>();
            ensure!(
                !path.starts_with(['/', '\\'])
                    && !parts.is_empty()
                    && parts.iter().all(|part| {
                        *part != ".."
                            && !part.contains(':')
                            && !part.ends_with(['.', ' '])
                            && !part.chars().any(char::is_control)
                            && !windows_device_name(part)
                    }),
                "提供者文件必须使用安全的相对路径"
            );
            let root = parts[0].to_ascii_lowercase();
            let short_name_alias = root
                .split('.')
                .next()
                .and_then(|part| part.rsplit_once('~'))
                .is_some_and(|(_, suffix)| {
                    !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
                });
            ensure!(
                !(root.starts_with("core-") && root.ends_with(".exe"))
                    && !short_name_alias
                    && !matches!(
                        root.as_str(),
                        "ui" | "client.lock"
                            | "core.current"
                            | ".cache"
                            | "cache.db"
                            | "cache.db-shm"
                            | "cache.db-wal"
                            | "system-dns.txt"
                            | "system-dns.txt.bak"
                            | "system-dns.txt.new"
                            | "mihomo"
                            | "mihomo.exe"
                            | "mihomo.log"
                            | "mihomo-preview.log"
                            | "profile.json"
                            | "profiles.json"
                            | "runtime.yaml"
                            | "preview.yaml"
                            | "config.yaml"
                            | "ports.json"
                            | "network.json"
                            | "dns-overrides.json"
                            | "system-proxy.json"
                            | "sync.json"
                            | "ui-startup.log"
                            | "geoip.dat"
                            | "geosite.dat"
                            | "country.mmdb"
                            | "geoip.db"
                            | "geoip.metadb"
                            | "asn.mmdb"
                            | "geolite2-asn.mmdb"
                            | "bundlemrs.7z"
                            | "bundle.mrs"
                    ),
                "提供者不能访问 Relay 自有文件：{path}"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{mixed_port, render};
    use serde_yaml::Value;

    #[test]
    fn external_ui_is_opt_in_and_cannot_be_reenabled_by_subscription() {
        let raw = "rules: ['MATCH,DIRECT']\nexternal-ui: outside\nexternal-ui-url: https://example.invalid/panel.zip\n";
        let config: Value =
            serde_yaml::from_str(&render(raw, 19090, 17890, "fixture", false, None, None).unwrap())
                .unwrap();
        if cfg!(all(
            feature = "legacy-web",
            any(windows, target_os = "linux")
        )) {
            assert_eq!(config["external-ui"], "ui");
            assert_eq!(
                config["external-ui-url"],
                "https://github.com/Zephyruso/zashboard/releases/latest/download/dist.zip"
            );
            return;
        }
        assert!(config.get("external-ui").is_none());
        assert!(config.get("external-ui-url").is_none());
    }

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
    fn merged_mihomo_config_keeps_types_and_resolves_nested_inheritance_before_security() {
        let raw = r#"# original profile with aliases and inherited settings
x-listener: &listener {type: socks, listen: '0.0.0.0', port: 8090}
x-base: &base
  mixed-port: 17890
  iptables: {enable: true}
  dns: {enable: true, listen: '0.0.0.0:1053', nameserver: [1.1.1.1]}
  listeners: [{<<: *listener, name: extra}]
  rules: ['MATCH,DIRECT']
  experimental: {dialer-ip4p-convert: false}
x-layer: &layer {<<: *base, mode: rule}
x-override: &override {mixed-port: 17891, mode: direct}
<<: [*layer, *override]
x-tag: !fixture value
proxies:
  - {name: direct, type: direct, interface-name: '0012', tfo: false, routing-mark: 12}
"#;
        assert_eq!(mixed_port(raw).unwrap(), Some(17890));
        let config: Value =
            serde_yaml::from_str(&render(raw, 19090, 17890, "fixture", false, None, None).unwrap())
                .unwrap();
        assert!(config.get("<<").is_none());
        assert!(config.get("iptables").is_none());
        assert_eq!(config["mode"], "rule");
        assert_eq!(config["dns"]["enable"].as_bool(), Some(true));
        assert_eq!(config["dns"]["listen"], "127.0.0.1:1053");
        assert_eq!(config["listeners"][0]["listen"], "127.0.0.1");
        assert_eq!(config["listeners"][0]["port"].as_u64(), Some(8090));
        assert_eq!(
            config["proxies"][0]["interface-name"].as_str(),
            Some("0012")
        );
        assert_eq!(config["proxies"][0]["routing-mark"].as_u64(), Some(12));
        assert_eq!(config["proxies"][0]["tfo"].as_bool(), Some(false));
        assert!(matches!(config["x-tag"], Value::Tagged(_)));

        let provider = r#"
x-cache: &cache {type: http, path: runtime.yaml}
x-provider: &provider {<<: *cache, url: 'https://example.invalid/feed'}
rules: ['MATCH,DIRECT']
rule-providers:
  unsafe: {<<: *provider, behavior: domain}
"#;
        assert!(render(provider, 19090, 17890, "fixture", false, None, None).is_err());
        assert!(super::parse_mapping("rules: ['MATCH,DIRECT']\nx: &cycle [*cycle]").is_err());
    }

    #[test]
    fn downloaded_config_cannot_expose_unmanaged_listeners_or_tun() {
        let raw = r#"
rules: ['MATCH,DIRECT']
allow-lan: true
bind-address: '*'
external-controller-unix: /tmp/unprotected.sock
external-controller-pipe: '\\.\pipe\unprotected'
external-controller-cors: { allow-origins: ['*'], allow-private-network: true }
external-doh-server: /dns-query
ss-config: dangerous
vmess-config: dangerous
tuic-server: { enable: true, listen: '0.0.0.0:8096' }
iptables: { enable: true }
listeners:
  - {name: default, type: socks, port: 8090}
  - {name: wildcard, type: http, port: 8091, listen: '0.0.0.0'}
  - {name: ipv6, type: mixed, port: 8092, listen: '::'}
  - {name: explicit, type: socks, port: 8093, listen: '127.0.0.2'}
  - {name: localhost, type: socks, port: 8097, listen: localhost}
  - {name: extraTun, type: tun, auto-route: true}
tunnels:
  - 'tcp,0.0.0.0:8094,example.com:443,DIRECT'
  - {network: [udp], address: '[::]:8095', target: 'example.com:53', proxy: DIRECT}
dns: { enable: true, listen: '0.0.0.0:1053', nameserver: [1.1.1.1] }
"#;
        let config: Value =
            serde_yaml::from_str(&render(raw, 19090, 17890, "fixture", false, None, None).unwrap())
                .unwrap();
        assert_eq!(config["allow-lan"], false);
        assert_eq!(config["bind-address"], "127.0.0.1");
        assert_eq!(config["external-controller"], "127.0.0.1:19090");
        assert_eq!(
            config["external-controller-cors"]["allow-private-network"],
            false
        );
        assert_eq!(
            config["external-controller-cors"]["allow-origins"]
                .as_sequence()
                .unwrap()
                .len(),
            0
        );
        for key in [
            "external-controller-unix",
            "external-controller-pipe",
            "external-doh-server",
            "ss-config",
            "vmess-config",
            "iptables",
        ] {
            assert!(config.get(key).is_none(), "{key}");
        }
        assert_eq!(config["tun"]["enable"], false);
        assert_eq!(config["listeners"].as_sequence().unwrap().len(), 5);
        assert_eq!(config["listeners"][0]["listen"], "127.0.0.1");
        assert_eq!(config["listeners"][1]["listen"], "127.0.0.1");
        assert_eq!(config["listeners"][2]["listen"], "::1");
        assert_eq!(config["listeners"][3]["listen"], "127.0.0.2");
        assert_eq!(config["listeners"][4]["listen"], "127.0.0.1");
        assert_eq!(
            config["tunnels"][0],
            "tcp,127.0.0.1:8094,example.com:443,DIRECT"
        );
        assert_eq!(config["tunnels"][1]["address"], "[::1]:8095");
        assert_eq!(config["dns"]["listen"], "127.0.0.1:1053");
        assert_eq!(config["tuic-server"]["listen"], "127.0.0.1:8096");
        let legacy: Value = serde_yaml::from_str(&render(
            "rules: ['MATCH,DIRECT']\nss-config: 'ss://aes-128-gcm:fixture@127.0.0.1:8090'\nvmess-config: 'vmess://fixture:fixture@127.0.0.1:8091,[::1]:8092'",
            19090, 17890, "fixture", false, None, None).unwrap()).unwrap();
        assert_eq!(
            legacy["ss-config"],
            "ss://aes-128-gcm:fixture@127.0.0.1:8090"
        );
        assert_eq!(
            legacy["vmess-config"],
            "vmess://fixture:fixture@127.0.0.1:8091,[::1]:8092"
        );
    }

    #[test]
    fn http_providers_cannot_overwrite_app_state_or_escape_data_directory() {
        let config_for = |key: &str, path: &str| {
            serde_yaml::to_string(&serde_json::json!({
                "rules": ["MATCH,DIRECT"],
                (key): {"feed": {"type":"http", "url":"https://example.invalid/feed", "path":path}}
            }))
            .unwrap()
        };
        for key in ["proxy-providers", "rule-providers"] {
            for path in [
                "./runtime.yaml",
                "PROFILES.JSON",
                "ui/index.html",
                "core-abc.exe",
                "../other",
                "/tmp/other",
                "C:\\Windows\\other",
                "\\\\server\\share",
                "rules/../../other",
                "network.json.",
                "PROFIL~1.JSO",
            ] {
                assert!(
                    render(
                        &config_for(key, path),
                        19090,
                        17890,
                        "fixture",
                        false,
                        None,
                        None
                    )
                    .is_err(),
                    "{key}: {path}"
                );
            }
            for path in ["", "./rules-one.yaml", "providers/group/list.yaml"] {
                let rendered: Value = serde_yaml::from_str(
                    &render(
                        &config_for(key, path),
                        19090,
                        17890,
                        "fixture",
                        false,
                        None,
                        None,
                    )
                    .unwrap(),
                )
                .unwrap();
                assert_eq!(rendered[key]["feed"]["path"], path);
            }
        }
    }

    #[test]
    fn provider_path_checks_match_mihomo_case_insensitive_decoder_and_guard_file_reads() {
        for key in ["proxy-providers", "rule-providers"] {
            for fields in [
                "{TYPE: http, PATH: profiles.json}",
                "{type: http, PaTh: runtime.yaml}",
                "{Type: http, path: core.current}",
                "{type: http, PATH: first.yml, Path: profiles.json}",
                "{TYPE: http, Type: file, path: profiles.json}",
                "{type: file, path: /dev/zero}",
                "{type: file, path: ../other}",
                "{type: file, path: runtime.yaml, path-in-bundle: fixture.mrs}",
                "{type: http, path: BundleMRS.7z}",
                "{type: http, path: ASN.mmdb}",
                "{type: http, path: geoip.metadb}",
                "{type: http, path: NUL}",
                "{type: file, path: providers/COM1.txt}",
                "{type: file, path: providers/LPT².txt}",
            ] {
                let yaml = format!("rules: ['MATCH,DIRECT']\n{key}:\n  feed: {fields}");
                assert!(
                    render(&yaml, 19090, 17890, "fixture", false, None, None).is_err(),
                    "{yaml}"
                );
            }
            for fields in [
                "{TYPE: http, PATH: ./rules/a.yml}",
                "{type: http, path: safe.yml, PATH: profiles.json}",
                "{type: file, path: providers/local.yaml}",
                "{type: inline, path: ignored}",
            ] {
                let yaml = format!("rules: ['MATCH,DIRECT']\n{key}:\n  feed: {fields}");
                assert!(
                    render(&yaml, 19090, 17890, "fixture", false, None, None).is_ok(),
                    "{yaml}"
                );
            }
        }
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
        assert_eq!(config["profile"]["store-fake-ip"], true);
    }

    #[test]
    fn fake_ip_persistence_defaults_only_for_android_vpn_and_honors_opt_out() {
        let yaml = "profile: {store-fake-ip: false}\nrules: ['MATCH,DIRECT']";
        let android: Value =
            serde_yaml::from_str(&render(yaml, 19090, 17890, "", true, Some(42), None).unwrap())
                .unwrap();
        assert_eq!(android["profile"]["store-fake-ip"], false);
        let yaml = "rules: ['MATCH,DIRECT']";
        for (tun, fd) in [(true, None), (false, None)] {
            let config: Value =
                serde_yaml::from_str(&render(yaml, 19090, 17890, "", tun, fd, None).unwrap())
                    .unwrap();
            assert!(config["profile"].get("store-fake-ip").is_none());
        }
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
