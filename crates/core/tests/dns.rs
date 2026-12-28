#![cfg(any(windows, target_os = "linux"))]
use anyhow::Result;
use relay_core::Engine;
use serde_json::json;
use std::{fs, net::UdpSocket, path::Path, thread, time::Duration};

#[test]
#[ignore = "requires official pinned Mihomo"]
fn dns_presets_and_overrides_work_without_profile_and_resolve_through_real_core() -> Result<()> {
    let binary = std::env::var_os("RELAY_TEST_EMBED_CORE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/testing/mihomo"))
        .canonicalize()?;
    let dir = tempfile::tempdir()?;
    let mut core = Engine::open(dir.path().to_owned(), binary.clone())?;
    let empty = core.native_command("dns-read", json!({}))?;
    assert_eq!(empty["overrides"]["strategy"], "inherit");
    let builtin = core.native_command(
        "dns-save",
        json!({"strategy":"builtin","appendSystemDns":true}),
    )?;
    assert_eq!(builtin["effective"]["enable"], true);
    assert!(builtin["effective"]["nameserver"]
        .as_array()
        .unwrap()
        .iter()
        .any(|server| server == "system://"));
    assert!(!core.running());
    let raw = "mode: rule\nrules: ['MATCH,DIRECT']\ndns:\n  enable: true\n  nameserver: [1.1.1.1]\n  nameserver-policy:\n    '+.internal.example': 9.9.9.9\n";
    let created = core.native_command(
        "profile-create",
        json!({"name":"DNS test","source":"local","yaml":raw}),
    )?;
    let id = created["profiles"][0]["id"].clone();
    core.native_command("profile-activate", json!({"id":id}))?;
    let upstream = UdpSocket::bind("127.0.0.1:0")?;
    upstream.set_read_timeout(Some(Duration::from_secs(12)))?;
    let source = upstream.local_addr()?;
    let dns = UdpSocket::bind("127.0.0.1:0")?;
    let dns_addr = dns.local_addr()?;
    drop(dns);
    let updated=core.native_command("dns-save",json!({"strategy":"enable","appendSystemDns":false,
        "dns":{"listen":dns_addr.to_string(),"enhanced-mode":"normal","nameserver":[source.to_string()],
               "default-nameserver":[source.to_string()],"use-hosts":false,"ipv6":false}}))?;
    assert_eq!(updated["effective"]["nameserver"][0], source.to_string());
    assert_eq!(
        updated["effective"]["nameserver-policy"]["+.internal.example"],
        "9.9.9.9"
    );
    assert!(!core.running());
    core.native_command("proxy-prepare", json!({}))?;
    assert!(
        UdpSocket::bind(dns_addr).is_ok(),
        "preview must not listen for DNS"
    );
    assert!(!core.running());
    core.start()?;
    let server = thread::spawn(move || {
        let mut buffer = [0u8; 2048];
        for _ in 0..8 {
            let Ok((length, address)) = upstream.recv_from(&mut buffer) else {
                return false;
            };
            let mut end = 12;
            while end < length && buffer[end] != 0 {
                end += buffer[end] as usize + 1;
            }
            end += 5;
            if end > length {
                continue;
            }
            let mut result = buffer[..end].to_vec();
            // DNS response: preserve the actual question, supply one A RR.
            result[2..4].copy_from_slice(&[0x81, 0x80]);
            result[6..8].copy_from_slice(&[0, 1]);
            result[8..12].fill(0);
            result.extend([0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 203, 0, 113, 42]);
            upstream.send_to(&result, address).unwrap();
            if buffer[12..length].windows(4).any(|w| w == b"test") {
                return true;
            }
        }
        false
    });
    let client = UdpSocket::bind("127.0.0.1:0")?;
    client.set_read_timeout(Some(Duration::from_secs(8)))?;
    let query = [
        0x12, 0x34, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0, 4, b't', b'e', b's', b't', 7, b'e', b'x',
        b'a', b'm', b'p', b'l', b'e', 0, 0, 1, 0, 1,
    ];
    client.send_to(&query, dns_addr)?;
    let mut response = [0u8; 1024];
    let length = client.recv(&mut response)?;
    assert!(response[..length]
        .windows(4)
        .any(|w| w == [203, 0, 113, 42]));
    assert!(server.join().unwrap());
    let before = fs::read(dir.path().join("dns-overrides.json"))?;
    assert!(core
        .native_command(
            "dns-save",
            json!({"strategy":"enable","dns":{"listen":"0.0.0.0:53"}})
        )
        .is_err());
    assert!(core
        .native_command(
            "dns-save",
            json!({"strategy":"enable","dns":{"respect-rules":true,"proxy-server-nameserver":[]}})
        )
        .is_err());
    assert_eq!(fs::read(dir.path().join("dns-overrides.json"))?, before);
    assert!(core.running());
    let changed=core.native_command("dns-save",json!({"strategy":"enable","dns":{"nameserver":["223.5.5.5"],"listen":"","enhanced-mode":"fake-ip","fake-ip-filter-mode":"blacklist","fallback-filter":{"geoip":false}}}))?;
    assert_eq!(changed["effective"]["enhanced-mode"], "fake-ip");
    assert!(core.running());
    let rendered: serde_yaml::Value =
        serde_yaml::from_str(&fs::read_to_string(dir.path().join("runtime.yaml"))?)?;
    assert_eq!(rendered["dns"]["enhanced-mode"], "fake-ip");
    assert_eq!(
        core.native_command("profile-read", json!({"id":id}))?["yaml"],
        raw
    );
    drop(core);
    let mut core = Engine::open(dir.path().to_owned(), binary)?;
    assert_eq!(
        core.native_command("dns-read", json!({}))?["effective"]["enhanced-mode"],
        "fake-ip"
    );
    let reset = core.native_command("dns-save", json!({"strategy":"inherit","dns":{}}))?;
    assert_eq!(reset["effective"]["nameserver"][0], "1.1.1.1");
    assert!(!core.running());
    Ok(())
}
