#![cfg(windows)]
use anyhow::{ensure, Result};
use relay_core::{install_ui, serve, Engine};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

#[test]
#[ignore = "downloads the official releases; requires packaged Windows assets"]
fn independent_component_updates() -> Result<()> {
    let seed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/components/windows")
        .canonicalize()?;
    let data = tempfile::tempdir()?;
    install_ui(&seed.join("ui"), &data.path().join("ui"))?;
    if let Ok(upstream) = std::env::var("RELAY_TEST_HTTP_PROXY") {
        let endpoint: std::net::SocketAddr = upstream.parse()?;
        let yaml = serde_yaml::to_string(&json!({
            "proxies":[{"name":"upstream","type":"http","server":endpoint.ip(),"port":endpoint.port()}],
            "rules":["MATCH,upstream"]
        }))?;
        std::fs::write(
            data.path().join("profile.json"),
            serde_json::to_vec(&json!({
                "configured":true, "subscription":"", "yaml":yaml
            }))?,
        )?;
    }
    let mut engine = Engine::open(data.path().to_owned(), seed.join("mihomo.exe"))?;
    engine.start()?;
    let shared = Arc::new(Mutex::new(engine));
    let url = serve(shared.clone())?;
    let (base, token) = url.split_once('#').unwrap();
    for component in ["update-ui", "update-core"] {
        let result = ureq::post(&format!("{base}api/{component}"))
            .set("Authorization", &format!("Bearer {token}"))
            .timeout(Duration::from_secs(240))
            .send_json(json!({}));
        if let Err(ureq::Error::Status(_, response)) = result {
            anyhow::bail!("{component}: {}", response.into_string()?);
        }
        ensure!(result?.into_json::<Value>()?["running"] == true);
    }
    ensure!(data.path().join("ui/index.html").is_file());
    ensure!(
        relay_core::active_binary(data.path(), seed.join("mihomo.exe"))?.starts_with(data.path())
    );
    shared.lock().unwrap().stop();
    Ok(())
}

// Run against the official distribution staged by scripts/components.ps1 windows.
#[test]
#[ignore = "requires official Mihomo and zashboard release assets"]
fn real_subscription_panel_and_proxy_rollback() -> Result<()> {
    let seed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/components/windows")
        .canonicalize()?;
    let data = tempfile::tempdir()?;
    install_ui(&seed.join("ui"), &data.path().join("ui"))?;
    let mut engine = Engine::open(data.path().to_owned(), seed.join("mihomo.exe"))?;
    engine.start()?;
    let proxy = engine.port;
    let panel = engine.panel();
    let page = ureq::get(panel.split('#').next().unwrap())
        .call()?
        .into_string()?;
    ensure!(
        page.to_lowercase().contains("zashboard"),
        "missing dashboard HTML"
    );
    let shared = Arc::new(Mutex::new(engine));
    let url = serve(shared.clone())?;
    let (base, token) = url.split_once('#').unwrap();
    let api = |action: &str, body: Value| {
        ureq::post(&format!("{base}api/{action}"))
            .set("Authorization", &format!("Bearer {token}"))
            .send_json(body)
            .map_err(anyhow::Error::from)
    };
    assert!(ureq::post(&format!("{base}api/state"))
        .send_json(json!({}))
        .is_err());
    let feed = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let subscription = format!("http://{}/profile", feed.server_addr());
    let yaml = "mode: rule\nrules: ['MATCH,DIRECT']\n".to_owned();
    let contents = yaml.clone();
    thread::spawn(move || {
        feed.recv()
            .unwrap()
            .respond(tiny_http::Response::from_string(contents))
            .unwrap();
    });
    let state: Value = api("subscribe", json!({"url":subscription}))?.into_json()?;
    assert_eq!(state["yaml"], yaml);
    assert!(api("save", json!({"yaml":"rules: ['INVALID,RULE']"})).is_err());
    let state: Value = api("state", json!({}))?.into_json()?;
    assert_eq!(state["running"], true);
    assert_eq!(state["subscription"], subscription);
    assert_eq!(state["yaml"], yaml);
    let target = TcpListener::bind("127.0.0.1:0")?;
    let address = target.local_addr()?;
    thread::spawn(move || {
        let (mut peer, _) = target.accept().unwrap();
        let mut request = BufReader::new(peer.try_clone().unwrap());
        for line in request.by_ref().lines() {
            if line.unwrap().is_empty() {
                break;
            }
        }
        peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nrelay")
            .unwrap();
    });
    use std::io::Read;
    let mut socket = TcpStream::connect(("127.0.0.1", proxy))?;
    socket.set_read_timeout(Some(Duration::from_secs(8)))?;
    write!(
        socket,
        "GET http://{address}/ HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )?;
    let mut received = String::new();
    socket.read_to_string(&mut received)?;
    assert!(received.ends_with("relay"), "{received}");
    shared.lock().unwrap().stop();
    Ok(())
}
