#![cfg(any(windows, target_os = "linux"))]
#[cfg(any(windows, feature = "legacy-web"))]
use anyhow::ensure;
use anyhow::{Context, Result};
use relay_core::Engine;
#[cfg(feature = "legacy-web")]
use relay_core::{install_ui, serve};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

#[cfg(feature = "legacy-web")]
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
#[cfg(feature = "legacy-web")]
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
#[cfg(feature = "legacy-web")]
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
#[cfg(feature = "legacy-web")]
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
fn native_commands_use_real_mihomo() -> Result<()> {
    use std::io::Read;
    let (platform, executable) = if cfg!(windows) {
        ("windows", "mihomo.exe")
    } else {
        ("linux", "mihomo")
    };
    let embed_binary = std::env::var_os("RELAY_TEST_EMBED_CORE");
    let binary = embed_binary
        .as_ref()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../build/components/{platform}/{executable}"))
        })
        .canonicalize()?;
    let data = tempfile::tempdir()?;
    let mut engine = Engine::open(data.path().to_owned(), binary)?;
    let empty = engine.native_command("snapshot", json!({}))?;
    assert_eq!(empty["status"]["running"], false);
    assert!(empty["runtime"]["memory"].is_null());
    engine.start()?;
    if embed_binary.is_some() {
        let panel = engine.panel();
        let (base, query) = panel.split_once("/ui/#/setup?").unwrap();
        let secret = query
            .split('&')
            .find_map(|value| value.strip_prefix("secret="))
            .unwrap();
        assert!(matches!(
            ureq::request("PATCH", &format!("{base}/configs"))
                .set("Authorization", &format!("Bearer {secret}"))
                .send_json(json!({"mode":"global"})),
            Err(ureq::Error::Status(405, _))
        ));
    }
    let shared = Arc::new(Mutex::new(engine));
    #[cfg(feature = "legacy-web")]
    {
        let url = serve(shared.clone())?;
        let (base, _) = url.split_once('#').unwrap();
        assert!(ureq::post(&format!("{base}api/native-command"))
            .send_json(json!({"command":"snapshot","params":{}}))
            .is_err());
    }
    let native = |command: &str, params| Engine::execute_native(&shared, command, params);
    let initial = native("snapshot", json!({}))?;
    assert_eq!(initial["status"]["running"], true);
    let memory = initial["runtime"]["memory"]
        .as_u64()
        .context("核心内存读取失败")?;
    assert!(memory > 0);
    println!("running core RSS: {memory} bytes");
    assert!(native("sync-settings", json!({})).is_err());
    let group = "测试组 / #+";
    let other = "A independent";
    let nested = "AI 服务";
    let provided = "油管视频";
    let reject_provider = "🚀节点选择";
    let provider_node = "共享/节点 #+";
    let mut config = json!({"mode":"rule", "profile":{"store-selected":false}, "proxy-providers":{
        "provider A":{"type":"inline","payload":[{"name":provider_node,"type":"direct"}]},
        "provider B":{"type":"inline","payload":[{"name":provider_node,"type":"reject"}]}}, "proxy-groups":[
        {"name":group,"type":"select","proxies":["DIRECT","REJECT"]},
        {"name":other,"type":"select","proxies":["DIRECT","REJECT"]},
        {"name":nested,"type":"select","proxies":[group,other]},
        {"name":provided,"type":"select","use":["provider A"]},
        {"name":reject_provider,"type":"select","use":["provider B"]},
        {"name":"Hidden","type":"select","hidden":true,"proxies":["DIRECT"]}],
        "rules":[format!("DOMAIN,localhost,{other}"),format!("MATCH,{group}")]});
    let mut expected_order = vec![
        group.to_owned(),
        other.to_owned(),
        nested.to_owned(),
        provided.to_owned(),
        reject_provider.to_owned(),
    ];
    for i in 0..25 {
        let name = format!("策略组 {i:02}");
        config["proxy-groups"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":name,"type":"select","proxies":["DIRECT","REJECT"]}));
        expected_order.push(name);
    }
    // Both providers contain the same node name. Their inherited use lists
    // must scope individual selections and delay tests to different providers.
    for index in [3, 4] {
        let group = config["proxy-groups"][index].as_object_mut().unwrap();
        let providers = group.remove("use").unwrap();
        group.insert("<<".into(), json!({"<<":{"use":providers}}));
    }
    let yaml = serde_yaml::to_string(&config)?;
    let created = native(
        "profile-create",
        json!({"name":"Native test","source":"local","yaml":yaml}),
    )?;
    let id = &created["profiles"][0]["id"];
    assert_eq!(
        native("profile-activate", json!({"id":id}))?["running"],
        true
    );
    let read = native("profile-read", json!({"id":id}))?;
    assert_eq!(read["yaml"], yaml);
    let group_info = |runtime: &Value| -> Value {
        runtime["proxies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["name"] == group)
            .unwrap()
            .clone()
    };
    let runtime = native("runtime", json!({}))?;
    assert_eq!(
        runtime["proxies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        expected_order
    );
    assert_eq!(runtime["proxies"][2]["all"][0]["name"], group);
    assert_eq!(runtime["proxies"][3]["all"][0]["provider"], "provider A");
    assert_eq!(runtime["proxies"][4]["all"][0]["provider"], "provider B");
    assert_eq!(runtime["proxies"][1]["all"][1]["name"], "REJECT");
    assert_eq!(runtime["proxies"][1]["selectable"], true);
    assert!(runtime["version"].is_string());
    assert_eq!(runtime["mode"], "rule");
    assert!(!runtime["rules"].as_array().unwrap().is_empty());
    assert_eq!(group_info(&runtime)["all"][0]["name"], "DIRECT");
    assert_eq!(
        group_info(&native(
            "proxy-select",
            json!({"group":group,"name":"REJECT"})
        )?)["now"],
        "REJECT"
    );
    assert_eq!(
        group_info(&native(
            "proxy-select",
            json!({"group":group,"name":"DIRECT"})
        )?)["now"],
        "DIRECT"
    );
    let selected = native("proxy-select", json!({"group":other,"name":"DIRECT"}))?;
    assert_eq!(selected["proxies"][1]["now"], "DIRECT");
    assert_eq!(group_info(&selected)["now"], "DIRECT");
    let selected = native("proxy-select", json!({"group":other,"name":"REJECT"}))?;
    assert_eq!(selected["proxies"][1]["now"], "REJECT");
    assert_eq!(group_info(&selected)["now"], "DIRECT");
    assert!(native("proxy-select", json!({"group":other,"name":group})).is_err());

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_string();
    let (done, stop) = std::sync::mpsc::channel();
    let website = thread::spawn(move || {
        while matches!(stop.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
            if let Some(req) = server.recv_timeout(Duration::from_millis(50)).unwrap() {
                if req.method() == &tiny_http::Method::Head {
                    req.respond(tiny_http::Response::empty(204)).unwrap();
                    continue;
                }
                req.respond(tiny_http::Response::from_string("native-proxy-response"))
                    .unwrap();
            }
        }
    });
    let tested = native(
        "proxy-delay",
        json!({"group":group,"url":format!("http://{address}/health")}),
    )?;
    let direct = &group_info(&tested)["all"][0];
    assert!(direct["delay"].as_u64().is_some_and(|delay| delay > 0));
    let url = format!("http://{address}/health");
    let tested = native(
        "proxy-node-delay",
        json!({"group":group,"name":"DIRECT","url":url}),
    )?;
    assert!(tested["proxies"][0]["all"][0]["delay"]
        .as_u64()
        .is_some_and(|delay| delay > 0));
    let tested = native(
        "proxy-node-delay",
        json!({"group":nested,"name":group,"url":url}),
    )?;
    assert!(tested["proxies"][2]["all"][0]["delay"]
        .as_u64()
        .is_some_and(|delay| delay > 0));
    assert_eq!(tested["proxies"][2]["now"], group);
    assert!(native(
        "proxy-node-delay",
        json!({"group":group,"name":provider_node,"url":url})
    )
    .is_err());
    let tested = native(
        "proxy-node-delay",
        json!({"group":provided,"name":provider_node,"url":url}),
    )?;
    assert!(tested["proxies"][3]["all"][0]["delay"]
        .as_u64()
        .is_some_and(|delay| delay > 0));
    let tested = native(
        "proxy-node-delay",
        json!({"group":reject_provider,"name":provider_node,"url":url}),
    )?;
    assert_eq!(tested["proxies"][4]["all"][0]["delay"], 0);
    assert_eq!(tested["proxies"][1]["now"], "REJECT");
    let snapshot = native("snapshot", json!({}))?;
    let proxy = snapshot["status"]["port"].as_u64().unwrap() as u16;
    let mut socket = TcpStream::connect(("127.0.0.1", proxy))?;
    socket.set_read_timeout(Some(Duration::from_secs(8)))?;
    write!(
        socket,
        "GET http://{address}/ HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )?;
    let mut received = String::new();
    socket.read_to_string(&mut received)?;
    assert!(received.ends_with("native-proxy-response"), "{received}");
    let mut rejected = TcpStream::connect(("127.0.0.1", proxy))?;
    rejected.set_read_timeout(Some(Duration::from_secs(8)))?;
    let port = address.rsplit_once(':').unwrap().1;
    write!(rejected,"GET http://localhost:{port}/ HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n")?;
    let mut denied = String::new();
    let _ = rejected.read_to_string(&mut denied);
    assert!(!denied.contains("native-proxy-response"), "{denied}");

    let target = TcpListener::bind("127.0.0.1:0")?;
    let target_address = target.local_addr()?;
    let mut connection = TcpStream::connect(("127.0.0.1", proxy))?;
    connection.set_read_timeout(Some(Duration::from_secs(8)))?;
    write!(
        connection,
        "CONNECT {target_address} HTTP/1.1\r\nHost: {target_address}\r\n\r\n"
    )?;
    let mut response = BufReader::new(connection.try_clone()?);
    let mut status = String::new();
    response.read_line(&mut status)?;
    assert!(status.contains("200"), "{status}");
    for line in response.lines() {
        if line?.is_empty() {
            break;
        }
    }
    let received = target.accept()?.0;
    let runtime = native("runtime", json!({}))?;
    let id = runtime["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|connection| {
            connection["metadata"]["destinationPort"].as_str()
                == Some(&target_address.port().to_string())
        })
        .context("未发现真实代理连接")?["id"]
        .clone();
    assert!(runtime["traffic"]["downloadTotal"].as_u64().unwrap() > 0);
    native("connection-close", json!({"id":id}))?;
    let mut received = received;
    received.set_read_timeout(Some(Duration::from_secs(8)))?;
    assert_eq!(received.read(&mut [0u8])?, 0);
    let global = native("mode-set", json!({"mode":"global"}))?;
    assert_eq!(global["mode"], "global");
    assert_eq!(global["proxies"].as_array().unwrap().len(), 1);
    assert_eq!(global["proxies"][0]["name"], "GLOBAL");
    assert_eq!(
        native("proxy-select", json!({"group":"GLOBAL","name":other}))?["proxies"][0]["now"],
        other
    );
    let direct = native("mode-set", json!({"mode":"direct"}))?;
    assert_eq!(direct["mode"], "direct");
    assert_eq!(direct["proxies"], json!([]));
    assert_eq!(
        native("profile-read", json!({"id":created["profiles"][0]["id"]}))?["yaml"],
        yaml
    );
    let stopped = native("stop", json!({}))?;
    assert_eq!(stopped["status"]["running"], false);
    let memory = stopped["runtime"]["memory"]
        .as_u64()
        .context("预览核心内存读取失败")?;
    assert!(memory > 0);
    println!("preview core RSS: {memory} bytes");
    assert_eq!(native("start", json!({}))?["runtime"]["mode"], "direct");
    assert_eq!(native("mode-set", json!({"mode":"rule"}))?["mode"], "rule");
    assert!(native("mode-set", json!({"mode":"invalid"})).is_err());
    let after = native("snapshot", json!({}))?;
    assert_eq!(after["status"]["port"], snapshot["status"]["port"]);
    assert_eq!(
        after["status"]["controllerPort"],
        snapshot["status"]["controllerPort"]
    );
    assert_eq!(group_info(&after["runtime"])["now"], "DIRECT");
    assert_eq!(after["runtime"]["proxies"][1]["now"], "REJECT");
    let global = native("mode-set", json!({"mode":"global"}))?;
    assert_eq!(global["proxies"][0]["now"], other);
    assert_eq!(
        native("mode-set", json!({"mode":"rule"}))?["proxies"][1]["now"],
        "REJECT"
    );
    let mut socket = TcpStream::connect(("127.0.0.1", proxy))?;
    socket.set_read_timeout(Some(Duration::from_secs(8)))?;
    write!(
        socket,
        "GET http://{address}/ HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )?;
    let mut received = String::new();
    socket.read_to_string(&mut received)?;
    assert!(received.ends_with("native-proxy-response"), "{received}");
    done.send(())?;
    website.join().unwrap();
    native("connections-close", json!({}))?;
    shared.lock().unwrap().stop();
    Ok(())
}

#[test]
#[ignore = "requires the packaged desktop core"]
#[cfg(feature = "legacy-web")]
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
    #[cfg(feature = "legacy-web")]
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
    #[cfg(feature = "legacy-web")]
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
