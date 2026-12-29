#![cfg(any(windows, target_os = "linux"))]
use anyhow::Result;
use relay_core::{Engine, NetworkSettings};
use serde_json::json;
use std::{fs, path::Path};
#[test]
#[ignore = "requires official pinned Mihomo"]
fn network_overrides_persist_apply_and_serve_real_pac_without_editing_profile() -> Result<()> {
    let binary = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/testing/mihomo")
        .canonicalize()?;
    let dir = tempfile::tempdir()?;
    let mut core = Engine::open(dir.path().to_owned(), binary.clone())?;
    let raw="mode: rule\nlog-level: warning\nipv6: false\ninterface-name: original-interface\nrules: ['MATCH,DIRECT']\ntun:\n  mtu: 2300\n";
    let created = core.native_command(
        "profile-create",
        json!({"name":"Network test","source":"local","yaml":raw}),
    )?;
    let id = created["profiles"][0]["id"].clone();
    core.native_command("profile-activate", json!({"id":id}))?;
    let initial = core.native_command("network-read", json!({}))?;
    assert!(core
        .native_command("network-save", json!({"mtu":1000}))
        .is_err());
    assert_eq!(core.native_command("network-read", json!({}))?, initial);
    assert!(core
        .native_command("network-save", json!({"inet4Address":"10.0.0.2/30"}))
        .is_err());
    let applied=core.native_command("network-save",json!({"pacMode":true,"interfaceNameMode":"follow","mtu":1800,
        "inet4Address":"10.0.0.1/30","inet6Address":"fd00::2/126","keepAliveIdle":42,
        "keepAliveInterval":28,"disableKeepAlive":false,"bypassPrivateRoute":true,
        "tunOverrides":{"mtu":1720,"route-address":["192.0.2.0/24"],"route-exclude-address":["198.51.100.0/24"],"strict-route":true}}))?;
    assert_eq!(applied["vpnAddresses"]["dns4"], "10.0.0.2");
    assert_eq!(applied["vpnAddresses"]["dns6"], "fd00::3");
    assert!(!core.running());
    core.start()?;
    let runtime: serde_yaml::Value =
        serde_yaml::from_str(&fs::read_to_string(dir.path().join("runtime.yaml"))?)?;
    assert_eq!(runtime["tun"]["mtu"], 1720);
    assert_eq!(runtime["tun"]["strict-route"], true);
    assert_eq!(runtime["tun"]["route-address"][0], "192.0.2.0/24");
    assert!(runtime["tun"]["route-exclude-address"]
        .as_sequence()
        .unwrap()
        .iter()
        .any(|v| v == "192.168.0.0/16"));
    assert_eq!(runtime["interface-name"], "original-interface");
    assert_eq!(runtime["keep-alive-idle"], 42);
    assert_eq!(
        core.native_command("profile-read", json!({"id":id}))?["yaml"],
        raw
    );
    let (_, url) = core.proxy_network()?;
    let url = url.unwrap();
    let agent = ureq::AgentBuilder::new().try_proxy_from_env(false).build();
    let pac = agent.get(&url).call()?.into_string()?;
    assert!(pac.contains(&format!("127.0.0.1:{}", core.port)));
    assert!(!pac.contains("%mixed-port%"));
    let reset = core.native_command(
        "network-save",
        json!({"interfaceNameMode":"clear","tunOverrides":{"mtu":null},"bypassPrivateRoute":false}),
    )?;
    assert_eq!(
        reset["settings"]["tunOverrides"]["mtu"],
        serde_json::Value::Null
    );
    let runtime: serde_yaml::Value =
        serde_yaml::from_str(&fs::read_to_string(dir.path().join("runtime.yaml"))?)?;
    assert_eq!(runtime["tun"]["mtu"], 2300);
    assert!(runtime["interface-name"].is_null());
    drop(core);
    assert_eq!(NetworkSettings::load(dir.path())?.keep_alive_idle, Some(42));
    let mut core = Engine::open(dir.path().to_owned(), binary)?;
    assert_eq!(
        core.native_command("network-read", json!({}))?["settings"]["pacMode"],
        true
    );
    Ok(())
}

#[test]
#[ignore = "requires official pinned Mihomo"]
fn log_level_and_ipv6_overrides_change_runtime_not_subscription() -> Result<()> {
    let binary = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/testing/mihomo")
        .canonicalize()?;
    let dir = tempfile::tempdir()?;
    let mut core = Engine::open(dir.path().to_owned(), binary.clone())?;
    let raw = "mode: rule\nx-settings: &settings {ipv6: true, log-level: warning}\n<<: *settings\nrules: ['MATCH,DIRECT']\n";
    let created = core.native_command(
        "profile-create",
        json!({"name":"Logging test","source":"local","yaml":raw}),
    )?;
    let id = created["profiles"][0]["id"].clone();
    core.native_command("profile-activate", json!({"id":id}))?;
    assert_eq!(
        core.native_command("log-level-read", json!({}))?,
        json!({"level":"warning","inherited":true})
    );
    assert!(core
        .native_command("log-level-save", json!({"level":"invalid"}))
        .is_err());
    assert_eq!(
        core.native_command("network-read", json!({}))?["effectiveIpv6"],
        true
    );
    assert_eq!(
        core.native_command("network-save", json!({"coreIpv6":false}))?["effectiveIpv6"],
        false
    );
    assert_eq!(
        core.native_command("log-level-save", json!({"level":"debug"}))?,
        json!({"level":"debug","inherited":false})
    );
    core.start()?;
    let runtime = || -> Result<serde_yaml::Value> {
        Ok(serde_yaml::from_str(&fs::read_to_string(
            dir.path().join("runtime.yaml"),
        )?)?)
    };
    assert_eq!(runtime()?["ipv6"], false);
    assert_eq!(runtime()?["log-level"], "debug");
    assert_eq!(
        core.native_command("log-level-save", json!({"level":"silent"}))?,
        json!({"level":"silent","inherited":false})
    );
    assert!(core.running());
    assert_eq!(runtime()?["log-level"], "silent");
    assert_eq!(
        core.native_command("network-save", json!({"coreIpv6":null}))?["effectiveIpv6"],
        true
    );
    assert_eq!(runtime()?["ipv6"], true);
    assert_eq!(
        core.native_command("profile-read", json!({"id":id}))?["yaml"],
        raw
    );
    drop(core);
    let mut core = Engine::open(dir.path().to_owned(), binary)?;
    assert_eq!(
        core.native_command("log-level-read", json!({}))?,
        json!({"level":"silent","inherited":false})
    );
    assert_eq!(
        core.native_command("log-level-save", json!({"level":null}))?,
        json!({"level":"warning","inherited":true})
    );
    core.start()?;
    assert_eq!(runtime()?["log-level"], "warning");
    Ok(())
}
