#![cfg(any(windows, target_os = "linux"))]

use anyhow::Result;
use relay_core::Engine;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[test]
fn unconfigured_scopes_keep_the_legacy_contract_and_omit_unrequested_fields() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut engine = Engine::open(dir.path().to_owned(), PathBuf::from("unused-core"))?;
    let full = engine.native_command("snapshot", json!({}))?;
    assert_eq!(full["status"]["running"], false);
    assert!(full["status"].get("panel").is_none());
    assert!(engine
        .native_command("state", json!({}))?
        .get("panel")
        .is_none());
    assert!(engine.panel().contains("&secret="));
    assert_eq!(full["runtime"]["proxies"], json!([]));
    assert_eq!(full["runtime"]["connections"], json!([]));
    assert!(full["runtime"]["memory"].is_null());
    let summary = engine.native_command("snapshot", json!({"scope":"summary"}))?;
    assert_eq!(summary["runtime"]["groupSummaries"], json!([]));
    assert_eq!(summary["runtime"]["connections"], json!([]));
    assert_eq!(summary["runtime"]["connectionCount"], 0);
    for field in ["proxies", "rules", "logs"] {
        assert!(summary["runtime"].get(field).is_none());
    }
    let logs = engine.native_command("snapshot", json!({"scope":"logs"}))?;
    assert_eq!(logs["runtime"]["logs"], json!([]));
    assert_eq!(logs["runtime"]["connections"], json!([]));
    assert!(logs["runtime"].get("groupSummaries").is_none());
    let status = engine.native_command("runtime", json!({"scope":"status"}))?;
    assert!(status.get("connections").is_none());
    assert!(status.get("proxies").is_none());
    assert!(status.get("rules").is_none());
    assert!(status.get("logs").is_none());
    assert!(engine
        .native_command("snapshot", json!({"scope":"unknown"}))
        .is_err());
    Ok(())
}

#[test]
#[ignore = "requires the pinned official desktop Mihomo executable"]
fn scoped_snapshots_reduce_dashboard_payload_without_losing_groups_or_history() -> Result<()> {
    let binary = std::env::var_os("RELAY_TEST_CORE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let platform = if cfg!(windows) {
                "windows/mihomo.exe"
            } else {
                "linux/mihomo"
            };
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../build/components")
                .join(platform)
        })
        .canonicalize()?;
    let dir = tempfile::tempdir()?;
    let mut engine = Engine::open(dir.path().to_owned(), binary)?;
    let nodes = (0..600)
        .map(|index| json!({"name":format!("node-{index}"),"type":"direct"}))
        .collect::<Vec<_>>();
    let rules = (0..1200)
        .map(|index| format!("DOMAIN,example-{index}.invalid,DIRECT"))
        .chain(std::iter::once("MATCH,DIRECT".to_owned()))
        .collect::<Vec<_>>();
    let yaml = serde_yaml::to_string(&json!({
        "mode":"rule",
        "proxy-providers":{"sample":{"type":"inline","payload":nodes}},
        "proxy-groups":[
            {"name":"first","type":"select","use":["sample"]},
            {"name":"second","type":"select","use":["sample"]},
            {"name":"third","type":"select","proxies":["first","second","DIRECT"]}],
        "rules":rules,
    }))?;
    let created = engine.native_command(
        "profile-create",
        json!({"source":"local","name":"scope","yaml":yaml}),
    )?;
    let id = &created["profiles"][0]["id"];
    // A stopped client still exposes actual configured proxy groups via a preview.
    engine.native_command("profile-activate", json!({"id":id}))?;
    let preview = engine.native_command("snapshot", json!({"scope":"summary"}))?;
    assert_eq!(preview["status"]["running"], false);
    assert_eq!(
        preview["runtime"]["groupSummaries"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let full = engine.native_command("snapshot", json!({}))?;
    assert_eq!(
        preview["runtime"]["groupSummaries"],
        full["runtime"]["groupSummaries"]
    );
    engine.start()?;
    // Hold a real local HTTP CONNECT tunnel open through Mihomo, so every
    // scope that feeds request history must see an active connection.
    let target = TcpListener::bind("127.0.0.1:0")?;
    let address = target.local_addr()?;
    let mut proxy = TcpStream::connect(("127.0.0.1", engine.port))?;
    proxy.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(
        proxy,
        "CONNECT {address} HTTP/1.1\r\nHost: {address}\r\n\r\n"
    )?;
    let mut response = BufReader::new(proxy);
    let mut line = String::new();
    response.read_line(&mut line)?;
    assert!(line.contains("200"), "{line}");
    loop {
        line.clear();
        if response.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
    }
    // Make the fixture read/write one byte and flush through the established
    // tunnel; no external traffic is involved.
    target.set_nonblocking(true)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut target = loop {
        match target.accept() {
            Ok((socket, _)) => break socket,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(error.into()),
        }
    };
    target.set_nonblocking(false)?;
    target.set_write_timeout(Some(Duration::from_secs(5)))?;
    target.write_all(b"X")?;
    assert_eq!(response.fill_buf()?, b"X");

    let measure = |engine: &mut Engine, params: Value| -> Result<(Duration, usize, Value)> {
        let mut times = Vec::new();
        let mut value = Value::Null;
        for _ in 0..9 {
            let started = Instant::now();
            value = engine.native_command("snapshot", params.clone())?;
            times.push(started.elapsed());
        }
        times.sort();
        Ok((times[4], serde_json::to_vec(&value)?.len(), value))
    };
    let (full_time, full_bytes, full) = measure(&mut engine, json!({}))?;
    let (summary_time, summary_bytes, summary) = measure(&mut engine, json!({"scope":"summary"}))?;
    let (connection_time, connection_bytes, connections) =
        measure(&mut engine, json!({"scope":"connections"}))?;
    let runtime = &full["runtime"];
    assert_eq!(
        runtime["groupSummaries"],
        summary["runtime"]["groupSummaries"]
    );
    assert!(runtime["connectionCount"]
        .as_u64()
        .is_some_and(|count| count > 0));
    assert_eq!(
        runtime["connections"][0]["id"],
        summary["runtime"]["connections"][0]["id"]
    );
    assert_eq!(
        runtime["connectionCount"],
        summary["runtime"]["connectionCount"]
    );
    assert_eq!(
        runtime["connections"][0]["id"],
        connections["runtime"]["connections"][0]["id"]
    );
    assert!(runtime["proxies"][0]["all"].as_array().unwrap().len() >= 600);
    assert!(runtime["rules"].as_array().unwrap().len() >= 1200);
    assert!(summary_bytes < full_bytes / 10);
    assert!(connection_bytes < full_bytes / 10);
    for field in ["proxies", "rules", "logs"] {
        assert!(summary["runtime"].get(field).is_none());
        assert!(connections["runtime"].get(field).is_none());
    }
    let proxies = engine.native_command("runtime", json!({"scope":"proxies"}))?;
    assert_eq!(runtime["groupSummaries"], proxies["groupSummaries"]);
    assert_eq!(proxies["proxies"][0]["all"].as_array().unwrap().len(), 600);
    assert!(proxies.get("logs").is_none());
    assert_eq!(
        engine.native_command("runtime", json!({"scope":"rules"}))?["rules"],
        runtime["rules"]
    );
    assert!(engine
        .native_command("runtime", json!({"scope":"logs"}))?
        .get("logs")
        .unwrap()
        .is_array());

    drop(response);
    drop(target);
    engine.native_command("mode-set", json!({"mode":"global"}))?;
    let global = engine.native_command("runtime", json!({"scope":"summary"}))?;
    assert_eq!(global["groupSummaries"][0]["name"], "GLOBAL");
    engine.native_command("mode-set", json!({"mode":"direct"}))?;
    assert_eq!(
        engine.native_command("runtime", json!({"scope":"summary"}))?["groupSummaries"],
        json!([])
    );

    println!("600 nodes / 1201 rules, 9 polls median: legacy full {full_time:?}, {full_bytes} B; summary {summary_time:?}, {summary_bytes} B; connections {connection_time:?}, {connection_bytes} B");
    Ok(())
}
