#![cfg(any(windows, target_os = "linux"))]

use anyhow::Result;
use relay_core::Engine;
use serde_json::json;
use std::{
    net::{TcpListener, TcpStream, UdpSocket},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

#[test]
#[ignore = "requires the pinned official or embedded Mihomo executable"]
fn stopped_proxy_preview_has_real_nodes_and_delay_without_traffic_listeners() -> Result<()> {
    let binary = std::env::var_os("RELAY_TEST_EMBED_CORE")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/testing/mihomo"))
        .canonicalize()?;
    let dir = tempfile::tempdir()?;
    let mixed_probe = TcpListener::bind("127.0.0.1:0")?;
    let mixed = mixed_probe.local_addr()?.port();
    drop(mixed_probe);
    let extra_probe = TcpListener::bind("127.0.0.1:0")?;
    let extra = extra_probe.local_addr()?.port();
    drop(extra_probe);
    let dns_probe = UdpSocket::bind("127.0.0.1:0")?;
    let dns_port = dns_probe.local_addr()?.port();
    drop(dns_probe);
    let tunnel_probe = TcpListener::bind("127.0.0.1:0")?;
    let tunnel_port = tunnel_probe.local_addr()?.port();
    drop(tunnel_probe);
    let website = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let website_addr = website.server_addr().to_string();

    let yaml = format!(
        r#"# preserve this exact source, including comments and anchors
x-listener: &listener {{type: socks, port: {extra}}}
x-base: &base
  mixed-port: {mixed}
  allow-lan: true
  dns: {{enable: true, listen: '0.0.0.0:{dns_port}', nameserver: [223.5.5.5]}}
  listeners: [{{<<: *listener, name: extra}}]
  tunnels: ['tcp,0.0.0.0:{tunnel_port},{website_addr},DIRECT']
x-layer: &layer {{<<: *base, mode: rule}}
<<: *layer
proxy-providers:
  sample: {{type: inline, payload: [{{name: provider direct, type: direct}}]}}
proxy-groups:
  - {{name: primary, type: select, proxies: [REJECT, DIRECT]}}
  - {{name: secondary, type: select, use: [sample]}}
  - {{name: nested, type: select, proxies: [primary, secondary]}}
rules: ['MATCH,primary']
"#
    );
    let mut engine = Engine::open(dir.path().to_owned(), binary)?;
    let created = engine.native_command(
        "profile-create",
        json!({"source":"local","name":"offline","yaml":yaml}),
    )?;
    let id = &created["profiles"][0]["id"];
    assert_eq!(
        engine.native_command("profile-activate", json!({"id":id}))?["running"],
        false
    );
    let snapshot = engine.native_command("snapshot", json!({}))?;
    assert_eq!(snapshot["status"]["running"], false);
    assert_eq!(snapshot["status"]["tun"], false);
    assert_eq!(snapshot["runtime"]["mode"], "rule");
    assert_eq!(snapshot["runtime"]["proxies"].as_array().unwrap().len(), 3);
    assert_eq!(snapshot["runtime"]["proxies"][0]["now"], "REJECT");
    assert_eq!(
        snapshot["runtime"]["proxies"][1]["all"][0]["name"],
        "provider direct"
    );
    let no_takeover = || {
        assert!(TcpStream::connect(("127.0.0.1", mixed)).is_err());
        assert!(TcpStream::connect(("127.0.0.1", extra)).is_err());
        assert!(TcpStream::connect(("127.0.0.1", tunnel_port)).is_err());
        assert!(UdpSocket::bind(("127.0.0.1", dns_port)).is_ok());
    };
    no_takeover();

    let url = format!("http://{website_addr}/probe");
    let (done, stop) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let mut requests = 0;
        while stop.try_recv().is_err() {
            if let Some(request) = website.recv_timeout(Duration::from_millis(50)).unwrap() {
                requests += 1;
                thread::sleep(Duration::from_millis(8));
                request.respond(tiny_http::Response::empty(204)).unwrap();
            }
        }
        requests
    });
    let checked = engine.native_command(
        "proxy-node-delay",
        json!({"group":"primary","name":"DIRECT","url":url}),
    )?;
    assert!(checked["proxies"][0]["all"][1]["delay"]
        .as_u64()
        .is_some_and(|value| value > 0));
    assert_eq!(checked["proxies"][0]["now"], "REJECT");
    let provider = engine.native_command(
        "proxy-node-delay",
        json!({"group":"secondary","name":"provider direct","url":url}),
    )?;
    assert!(provider["proxies"][1]["all"][0]["delay"]
        .as_u64()
        .is_some_and(|value| value > 0));
    no_takeover();

    let selected =
        engine.native_command("proxy-select", json!({"group":"primary","name":"DIRECT"}))?;
    assert_eq!(selected["proxies"][0]["now"], "DIRECT");
    let global = engine.native_command("mode-set", json!({"mode":"global"}))?;
    assert_eq!(global["proxies"][0]["name"], "GLOBAL");
    assert_eq!(
        engine.native_command("mode-set", json!({"mode":"rule"}))?["proxies"][0]["now"],
        "DIRECT"
    );
    assert!(!engine.running());
    no_takeover();

    let running = engine.native_command("start", json!({}))?;
    assert_eq!(running["status"]["running"], true);
    assert_eq!(running["runtime"]["proxies"][0]["now"], "DIRECT");
    assert!(TcpStream::connect(("127.0.0.1", mixed)).is_ok());
    // The actual Mihomo listener and DNS remain usable locally; the profile's
    // wildcard/omitted addresses must not expose them on other interfaces.
    assert!(TcpStream::connect(("127.0.0.1", extra)).is_ok());
    assert!(TcpStream::connect(("127.0.0.2", extra)).is_err());
    assert!(UdpSocket::bind(("127.0.0.1", dns_port)).is_err());
    assert!(UdpSocket::bind(("127.0.0.2", dns_port)).is_ok());
    assert!(TcpStream::connect(("127.0.0.2", tunnel_port)).is_err());
    let response = ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .build()
        .get(&format!("http://127.0.0.1:{tunnel_port}/probe"))
        .timeout(Duration::from_secs(3))
        .call()?;
    assert_eq!(response.status(), 204);

    let stopped = engine.native_command("stop", json!({}))?;
    assert_eq!(stopped["status"]["running"], false);
    assert_eq!(stopped["runtime"]["proxies"][0]["now"], "DIRECT");
    no_takeover();
    let original = engine.native_command("profile-read", json!({"id":id}))?;
    assert_eq!(original["yaml"], yaml);
    done.send(())?;
    assert!(server.join().unwrap() >= 3);
    Ok(())
}
