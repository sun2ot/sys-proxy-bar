#![cfg(any(windows, target_os = "linux"))]
#[cfg(windows)]
use anyhow::Context;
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

fn request(url: &str, action: &str, body: Value) -> Result<Value> {
    let (base, token) = url.split_once('#').unwrap();
    match ureq::post(&format!("{base}api/{action}"))
        .set("Authorization", &format!("Bearer {token}"))
        .send_json(body)
    {
        Ok(response) => Ok(response.into_json()?),
        Err(ureq::Error::Status(_, response)) => anyhow::bail!("{}", response.into_string()?),
        Err(error) => Err(error.into()),
    }
}

#[test]
#[cfg(windows)]
#[ignore = "requires local S3 and WebDAV servers and the packaged Windows core"]
fn two_devices_sync_with_conflicts() -> Result<()> {
    let seed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/components/windows")
        .canonicalize()?;
    let mut devices = Vec::new();
    for _ in 0..2 {
        let data = tempfile::tempdir()?;
        install_ui(&seed.join("ui"), &data.path().join("ui"))?;
        let mut engine = Engine::open(data.path().to_owned(), seed.join("mihomo.exe"))?;
        engine.start()?;
        let shared = Arc::new(Mutex::new(engine));
        let url = serve(shared.clone())?;
        devices.push((data, shared, url));
    }
    let action = |device: usize, name: &str, body: Value| request(&devices[device].2, name, body);
    let apply = |device, yaml: String| -> Result<Value> {
        let state = action(
            device,
            "profile-create",
            json!({"source":"local","name":"Sync test","yaml":yaml}),
        )?;
        let id = state["profiles"].as_array().unwrap().last().unwrap()["id"].clone();
        action(device, "profile-activate", json!({"id":id}))?;
        Ok(id)
    };
    let enabled = |device| -> Result<Value> {
        let state = action(device, "state", json!({}))?;
        let id = &state["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["active"] == true)
            .unwrap()["id"];
        action(device, "profile-read", json!({"id":id}))
    };
    let password = std::env::var("RELAY_SYNC_TEST_PASSWORD")?;
    for provider in ["s3", "webdav"] {
        let key = format!("{}.json", uuid::Uuid::new_v4());
        let endpoint = match provider {
            "s3" => "http://127.0.0.1:18836".into(),
            _ => format!("http://127.0.0.1:18837/{key}"),
        };
        for device in 0..2 {
            action(
                device,
                "sync-configure",
                json!({"provider":provider,"endpoint":endpoint,"bucket":"relay-bucket","key":key,"region":"us-east-1","account":"relay","secret":password}),
            )?;
            action(device, "sync-test", json!({}))?;
            assert!(!action(device, "sync-settings", json!({}))?
                .to_string()
                .contains(&password));
        }
        let yaml = |suffix: &str| format!("# {provider} {suffix}\nrules: ['MATCH,DIRECT']\n");
        let id = apply(0, yaml("first"))?;
        let revision = action(0, "profile-read", json!({"id":id}))?["revision"].clone();
        action(
            0,
            "profile-save",
            json!({"id":id,"revision":revision,"yaml":yaml("draft")}),
        )?;
        action(0, "sync-upload", json!({}))?;
        let pull = action(1, "sync-pull", json!({}))?;
        if let Some(revision) = pull["revision"].as_str() {
            action(1, "sync-pull", json!({"confirm":revision}))?;
        }
        assert_eq!(enabled(1)?["yaml"], yaml("first"));
        apply(0, yaml("second"))?;
        action(0, "sync-upload", json!({}))?;
        let id = apply(1, yaml("third"))?;
        let revision = action(1, "profile-read", json!({"id":id}))?["revision"].clone();
        action(
            1,
            "profile-save",
            json!({"id":id,"revision":revision,"yaml":yaml("local draft")}),
        )?;
        let conflict = action(1, "sync-upload", json!({}))?;
        ensure!(conflict["revision"].is_string());
        let conflict = action(1, "sync-pull", json!({}))?;
        ensure!(conflict["revision"].is_string());
        action(1, "sync-pull", json!({"confirm":conflict["revision"]}))?;
        assert_eq!(enabled(1)?["yaml"], yaml("second"));
        assert_eq!(
            action(1, "profile-read", json!({"id":id}))?["yaml"],
            yaml("local draft")
        );
        println!("{provider}: upload, download, remote overwrite and local conflict checks passed");
    }
    for (_, engine, _) in devices {
        engine.lock().unwrap().stop();
    }
    Ok(())
}

#[test]
#[cfg(windows)]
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

#[test]
#[ignore = "requires official Mihomo and zashboard release assets"]
fn real_subscription_panel_and_proxy_rollback() -> Result<()> {
    let (platform, executable) = match cfg!(windows) {
        true => ("windows", "mihomo.exe"),
        false => ("linux", "mihomo"),
    };
    let seed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../build/components/{platform}"))
        .canonicalize()?;
    let data = tempfile::tempdir()?;
    install_ui(&seed.join("ui"), &data.path().join("ui"))?;
    let mut engine = Engine::open(data.path().to_owned(), seed.join(executable))?;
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
    let (base, _) = url.split_once('#').unwrap();
    let api = |action: &str, body: Value| request(&url, action, body);
    assert!(ureq::post(&format!("{base}api/state"))
        .send_json(json!({}))
        .is_err());
    let feed = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let subscription = format!("http://{}/profile", feed.server_addr());
    let yaml = "mode: rule\nrules: ['MATCH,DIRECT']\n".to_owned();
    let refreshed = format!("# refreshed\n{yaml}");
    let feeds = [yaml.clone(), refreshed.clone()];
    thread::spawn(move || {
        for contents in feeds {
            feed.recv()
                .unwrap()
                .respond(tiny_http::Response::from_string(contents))
                .unwrap();
        }
    });
    let state = api(
        "profile-create",
        json!({"source":"subscription","name":"Remote","url":subscription}),
    )?;
    let remote = &state["profiles"][0]["id"];
    assert_eq!(state["profiles"][0]["active"], false);
    assert!(
        ureq::get(&format!("{base}editor?id={}", remote.as_str().unwrap()))
            .call()?
            .into_string()?
            .contains("search-template")
    );
    let original = api("profile-read", json!({"id":remote}))?;
    assert_eq!(original["yaml"], yaml);
    assert_eq!(original["subscription"], subscription);
    api("profile-activate", json!({"id":remote}))?;
    let state = api("profile-refresh", json!({"id":remote}))?;
    assert_eq!(state["profiles"][0]["draft"], true);
    let draft = api("profile-read", json!({"id":remote}))?;
    assert_eq!(draft["yaml"], refreshed);
    assert!(api(
        "profile-save",
        json!({"id":remote,"revision":original["revision"],"yaml":yaml})
    )
    .is_err());
    let active_before = std::fs::read(data.path().join("runtime.yaml"))?;
    let state = api(
        "profile-create",
        json!({"source":"local","name":"Draft","yaml":"rules: ['INVALID,RULE']"}),
    )?;
    let local = &state["profiles"][1]["id"];
    assert!(api("profile-activate", json!({"id":local})).is_err());
    let state = api("state", json!({}))?;
    assert_eq!(state["running"], true);
    assert_eq!(state["profiles"][0]["active"], true);
    assert_eq!(state["profiles"][1]["active"], false);
    assert_eq!(
        std::fs::read(data.path().join("runtime.yaml"))?,
        active_before
    );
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
    assert_eq!(api("health", json!({}))?["running"], true);
    shared.lock().unwrap().stop();
    assert_eq!(api("health", json!({}))?["running"], false);
    Ok(())
}

#[test]
#[ignore = "requires the packaged desktop core"]
fn explicit_mixed_port_is_used() -> Result<()> {
    let (platform, executable) = match cfg!(windows) {
        true => ("windows", "mihomo.exe"),
        false => ("linux", "mihomo"),
    };
    let seed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../build/components/{platform}"))
        .canonicalize()?;
    let probe = TcpListener::bind("127.0.0.1:0")?;
    let port = probe.local_addr()?.port();
    drop(probe);
    let data = tempfile::tempdir()?;
    std::fs::write(
        data.path().join("profile.json"),
        serde_json::to_vec(&json!({
            "configured":true,
            "subscription":"",
            "yaml":format!("mixed-port: {port}\nrules: ['MATCH,DIRECT']\n")
        }))?,
    )?;
    let binary = seed.join(executable);
    let mut engine = Engine::open(data.path().to_owned(), binary.clone())?;
    assert_eq!(engine.port, port);
    engine.start()?;
    let shared = Arc::new(Mutex::new(engine));
    let url = serve(shared.clone())?;
    let state = request(&url, "state", json!({}))?;
    let settings = state["settingsPort"].as_u64().unwrap();
    let controller = state["controllerPort"].as_u64().unwrap();
    assert_ne!(settings, controller);
    assert_eq!(state["profiles"][0]["active"], true);
    assert_eq!(state["profiles"][0]["name"], "原有配置");
    ensure!(TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}").parse()?,
        Duration::from_secs(2)
    )
    .is_ok());
    let occupied = TcpListener::bind("127.0.0.1:0")?;
    let conflict = request(
        &url,
        "ports-save",
        json!({"settings":occupied.local_addr()?.port(),"controller":controller}),
    )
    .unwrap_err();
    assert!(conflict.to_string().contains("被占用"));
    assert!(request(
        &url,
        "ports-save",
        json!({"settings":port,"controller":controller})
    )
    .is_err());
    let next_settings = occupied.local_addr()?.port();
    drop(occupied);
    request(
        &url,
        "ports-save",
        json!({"settings":next_settings,"controller":controller}),
    )?;
    drop(shared);
    let mut engine = Engine::open(data.path().to_owned(), binary)?;
    engine.start()?;
    let shared = Arc::new(Mutex::new(engine));
    let url = serve(shared.clone())?;
    let state = request(&url, "state", json!({}))?;
    assert_eq!(state["settingsPort"], next_settings);
    assert_eq!(state["controllerPort"], controller);
    assert_eq!(state["port"], port);
    assert_eq!(state["profiles"][0]["active"], true);
    Ok(())
}

#[test]
#[cfg(windows)]
#[ignore = "requires the packaged Windows core"]
fn tun_failure_preserves_live_controller_and_connections() -> Result<()> {
    use std::io::Read;

    let seed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/components/windows")
        .canonicalize()?;
    let data = tempfile::tempdir()?;
    install_ui(&seed.join("ui"), &data.path().join("ui"))?;
    let mut engine = Engine::open(data.path().to_owned(), seed.join("mihomo.exe"))?;
    engine.start()?;
    let panel = engine.panel();
    let runtime = std::fs::read(data.path().join("runtime.yaml"))?;
    let mut socket = TcpStream::connect(("127.0.0.1", engine.port))?;
    socket.set_read_timeout(Some(Duration::from_secs(5)))?;
    socket.write_all(&[5, 1, 0])?;
    let mut greeting = [0; 2];
    socket.read_exact(&mut greeting)?;
    assert_eq!(greeting, [5, 0]);
    for _ in 0..3 {
        // Windows rejects inherited TUN descriptors at runtime, after YAML validation.
        let error = engine.set_tun(true, Some(42)).unwrap_err();
        ensure!(
            error.to_string().contains("Start TUN listening error"),
            "未报告 TUN 创建失败：{error:#}"
        );
        ensure!(engine.running() && !engine.tun_active());
        ensure!(engine.panel() == panel, "回退改变了控制器地址");
        assert_eq!(std::fs::read(data.path().join("runtime.yaml"))?, runtime);
        engine.set_tun(false, None)?;
    }
    let origin = TcpListener::bind("127.0.0.1:0")?;
    let port = origin.local_addr()?.port().to_be_bytes();
    thread::spawn(move || {
        let (mut peer, _) = origin.accept().unwrap();
        let mut request = BufReader::new(peer.try_clone().unwrap());
        for line in request.by_ref().lines() {
            if line.unwrap().is_empty() {
                break;
            }
        }
        peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nrelay")
            .unwrap();
    });
    socket.write_all(&[5, 1, 0, 1, 127, 0, 0, 1, port[0], port[1]])?;
    let mut connected = [0; 10];
    socket.read_exact(&mut connected)?;
    assert_eq!(&connected[..2], &[5, 0]);
    socket.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    socket.read_to_string(&mut response)?;
    ensure!(
        response.ends_with("relay"),
        "切换前建立的 SOCKS 连接未能继续转发"
    );
    Ok(())
}

#[test]
#[cfg(windows)]
#[ignore = "requires Administrator privileges and the packaged Windows core"]
fn windows_tun_routes_tcp_udp_and_dns() -> Result<()> {
    use std::io::Read;
    use std::net::{Ipv4Addr, UdpSocket};

    let seed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/components/windows")
        .canonicalize()?;
    let data = tempfile::tempdir()?;
    install_ui(&seed.join("ui"), &data.path().join("ui"))?;
    let dns = UdpSocket::bind("127.0.0.1:0")?;
    let dns_port = dns.local_addr()?.port();
    dns.set_read_timeout(Some(Duration::from_secs(10)))?;
    thread::spawn(move || {
        let mut packet = [0; 512];
        while let Ok((size, peer)) = dns.recv_from(&mut packet) {
            let mut reply = packet[..size].to_vec();
            reply[2..4].copy_from_slice(&[0x81, 0x80]);
            if reply[size - 4..size - 2] == [0, 1] {
                reply[6..8].copy_from_slice(&[0, 1]);
                reply.extend_from_slice(&[0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 127, 0, 0, 1]);
            }
            dns.send_to(&reply, peer).unwrap();
        }
    });
    let origin = TcpListener::bind("127.0.0.1:0")?;
    let origin_port = origin.local_addr()?.port();
    thread::spawn(move || {
        for _ in 0..2 {
            let (mut peer, _) = origin.accept().unwrap();
            let mut request = BufReader::new(peer.try_clone().unwrap());
            for line in request.by_ref().lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            peer.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nrelay",
            )
            .unwrap();
        }
    });
    let echo = UdpSocket::bind("127.0.0.1:0")?;
    let echo_port = echo.local_addr()?.port();
    echo.set_read_timeout(Some(Duration::from_secs(10)))?;
    thread::spawn(move || {
        for _ in 0..2 {
            let mut bytes = [0; 32];
            let Ok((size, peer)) = echo.recv_from(&mut bytes) else {
                return;
            };
            echo.send_to(&bytes[..size], peer).unwrap();
        }
    });
    std::fs::write(
        data.path().join("profile.json"),
        serde_json::to_vec(&json!({
            "configured":true,"subscription":"",
            "yaml":format!("ipv6: false\nrules: ['MATCH,DIRECT']\ndns:\n  nameserver: ['127.0.0.1:{dns_port}']\ntun:\n  route-address: ['198.18.0.0/16']\n")
        }))?,
    )?;
    let mut engine = Engine::open(data.path().to_owned(), seed.join("mihomo.exe"))?;
    engine.start()?;
    let panel = engine.panel();
    for _ in 0..2 {
        engine.set_tun(true, None)?;
        let traffic = (|| -> Result<()> {
            let mut query = vec![0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
            for label in ["relay-tun", "invalid"] {
                query.push(label.len() as u8);
                query.extend_from_slice(label.as_bytes());
            }
            query.extend_from_slice(&[0, 0, 1, 0, 1]);
            let client = UdpSocket::bind("0.0.0.0:0")?;
            client.set_read_timeout(Some(Duration::from_secs(5)))?;
            client.send_to(&query, "198.18.0.2:53")?;
            let mut answer = [0; 512];
            let size = client.recv(&mut answer).context("UDP DNS 未收到回复")?;
            ensure!(size > 16 && answer[3] & 0x0f == 0 && answer[7] == 1);
            let ip = Ipv4Addr::new(
                answer[size - 4],
                answer[size - 3],
                answer[size - 2],
                answer[size - 1],
            );
            ensure!(ip.octets()[..2] == [198, 18], "DNS 未返回 fake-ip");
            let mut tcp_dns =
                TcpStream::connect_timeout(&"198.18.0.2:53".parse()?, Duration::from_secs(5))
                    .context("TCP DNS 无法建立连接")?;
            tcp_dns.set_read_timeout(Some(Duration::from_secs(5)))?;
            tcp_dns.write_all(&(query.len() as u16).to_be_bytes())?;
            tcp_dns.write_all(&query)?;
            let mut length = [0; 2];
            tcp_dns.read_exact(&mut length)?;
            let mut tcp_answer = vec![0; u16::from_be_bytes(length) as usize];
            tcp_dns.read_exact(&mut tcp_answer)?;
            assert_eq!(&tcp_answer[tcp_answer.len() - 4..], &ip.octets());
            let mut tcp =
                TcpStream::connect_timeout(&(ip, origin_port).into(), Duration::from_secs(5))
                    .context("普通 TCP 无法建立连接")?;
            tcp.set_read_timeout(Some(Duration::from_secs(5)))?;
            tcp.write_all(
                b"GET / HTTP/1.1\r\nHost: relay-tun.invalid\r\nConnection: close\r\n\r\n",
            )?;
            let mut response = String::new();
            tcp.read_to_string(&mut response)?;
            ensure!(response.ends_with("relay"), "普通 TCP 未经 TUN 到达站点");
            client.send_to(b"relay-udp", (ip, echo_port))?;
            let size = client.recv(&mut answer).context("普通 UDP 未收到回复")?;
            assert_eq!(&answer[..size], b"relay-udp");
            ensure!(engine.tun_active() && engine.panel() == panel);
            Ok(())
        })();
        if traffic.is_err() {
            eprintln!(
                "{}",
                std::fs::read_to_string(data.path().join("mihomo.log"))?
            );
        }
        engine.set_tun(false, None)?;
        traffic?;
    }
    Ok(())
}
