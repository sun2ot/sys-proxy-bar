#![cfg(any(windows, target_os = "linux"))]
use anyhow::{Context, Result};
use relay_core::{Engine, Shared};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};

fn local_engine(dir: &Path) -> Result<Shared> {
    Ok(Arc::new(Mutex::new(Engine::open(
        dir.into(),
        "unused-core".into(),
    )?)))
}

fn run(shared: &Shared, command: &str, params: Value) -> Result<Value> {
    Engine::execute_native(shared, command, params)
}

// Hold a real HTTP request pending until the caller releases it.
fn delayed_feed(
    payload: &'static str,
    status: u16,
) -> (
    String,
    mpsc::Receiver<()>,
    mpsc::Sender<()>,
    thread::JoinHandle<()>,
) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/fixture", server.server_addr());
    let (received, waiting) = mpsc::channel();
    let (release, ready) = mpsc::channel();
    let thread = thread::spawn(move || {
        let request = server
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .expect("fixture request");
        received.send(()).unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        request
            .respond(tiny_http::Response::from_string(payload).with_status_code(status))
            .ok();
    });
    (url, waiting, release, thread)
}

#[test]
fn subscription_download_does_not_hold_engine_and_preserves_concurrent_library_edits() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let shared = local_engine(dir.path())?;
    let (url, waiting, release, server) =
        delayed_feed("mode: rule\nrules: ['MATCH,DIRECT']\n", 200);
    let worker_shared = shared.clone();
    let worker = thread::spawn(move || {
        run(
            &worker_shared,
            "profile-create",
            json!({"source":"subscription","name":"Remote","url":url}),
        )
    });
    waiting.recv_timeout(Duration::from_secs(5))?;

    assert!(shared.try_lock().is_ok(), "network wait held Engine mutex");
    let status = run(&shared, "snapshot", json!({"scope":"status"}))?;
    assert_eq!(status["status"]["running"], false);
    assert!(run(
        &shared,
        "profile-create",
        json!({"source":"subscription","name":"Duplicate","url":"http://127.0.0.1:1"})
    )
    .is_err());
    let local = run(
        &shared,
        "profile-create",
        json!({"source":"local","name":"Local","yaml":"mode: rule\nrules: ['MATCH,DIRECT']\n"}),
    )?;
    assert_eq!(local["profiles"].as_array().unwrap().len(), 1);
    release.send(())?;
    let result = worker.join().unwrap()?;
    server.join().unwrap();
    assert_eq!(result["profiles"].as_array().unwrap().len(), 2);
    assert_eq!(result["profiles"][0]["name"], "Local");
    assert_eq!(result["profiles"][1]["name"], "Remote");
    assert!(result.get("panel").is_none());
    Ok(())
}

#[test]
fn pending_refresh_rejects_stale_revision_and_close_prevents_any_late_commit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let shared = local_engine(dir.path())?;
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/fixture", server.server_addr());
    let (received, waiting) = mpsc::channel();
    let (release, ready) = mpsc::channel();
    let producer = thread::spawn(move || {
        let request = server
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        request
            .respond(tiny_http::Response::from_string("mode: rule\n"))
            .unwrap();
        let request = server
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        received.send(()).unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        request
            .respond(tiny_http::Response::from_string("mode: global\n"))
            .unwrap();
    });
    let imported = run(
        &shared,
        "profile-create",
        json!({"source":"subscription","name":"Remote","url":url}),
    )?;
    let id = imported["profiles"][0]["id"].clone();
    let read = run(&shared, "profile-read", json!({"id":id}))?;
    let worker_shared = shared.clone();
    let worker_id = id.clone();
    let refreshing =
        thread::spawn(move || run(&worker_shared, "profile-refresh", json!({"id":worker_id})));
    waiting.recv_timeout(Duration::from_secs(5))?;
    let saved = run(
        &shared,
        "profile-save",
        json!({"id":id,"revision":read["revision"],"yaml":"# locally edited\nmode: direct\n"}),
    )?;
    release.send(())?;
    let error = refreshing
        .join()
        .unwrap()
        .expect_err("stale download should fail");
    assert!(error.to_string().contains("改变"), "{error}");
    producer.join().unwrap();
    assert_eq!(
        run(&shared, "profile-read", json!({"id":id}))?["yaml"],
        saved["yaml"]
    );

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let sink = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/fixture", server.server_addr());
    let location = format!("http://{}/redirect", sink.server_addr());
    let (received, waiting) = mpsc::channel();
    let (release, ready) = mpsc::channel();
    let producer = thread::spawn(move || {
        let request = server
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        received.send(()).unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        request
            .respond(
                tiny_http::Response::empty(302)
                    .with_header(tiny_http::Header::from_bytes("Location", location).unwrap()),
            )
            .unwrap();
    });
    let worker_shared = shared.clone();
    let pending = thread::spawn(move || {
        run(
            &worker_shared,
            "profile-create",
            json!({"source":"subscription","name":"New","url":url}),
        )
    });
    waiting.recv_timeout(Duration::from_secs(5))?;
    let closing = shared.lock().unwrap().shutdown_signal();
    closing.store(true, std::sync::atomic::Ordering::Release);
    shared.lock().unwrap().close_deferred();
    release.send(())?;
    assert!(pending.join().unwrap().is_err());
    producer.join().unwrap();
    assert!(
        sink.try_recv().unwrap().is_none(),
        "redirect issued after shutdown"
    );
    assert!(run(
        &shared,
        "profile-create",
        json!({"source":"local","name":"Closed local","yaml":"mode: rule"})
    )
    .is_err());
    assert!(run(
        &shared,
        "profile-create",
        json!({"source":"subscription","name":"Closed","url":"http://127.0.0.1:1"})
    )
    .is_err());
    assert_eq!(
        run(&shared, "state", json!({}))?["profiles"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    Ok(())
}

#[test]
#[ignore = "requires pinned official desktop Mihomo"]
fn live_preview_delay_runs_off_lock_and_rejects_stale_route() -> Result<()> {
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
    let shared = Arc::new(Mutex::new(Engine::open(dir.path().into(), binary)?));
    let created = run(
        &shared,
        "profile-create",
        json!({"source":"local","name":"Delay","yaml":"mode: rule\nproxy-groups:\n  - {name: pick, type: select, proxies: [REJECT, DIRECT]}\nrules: ['MATCH,pick']\n"}),
    )?;
    run(
        &shared,
        "profile-activate",
        json!({"id":created["profiles"][0]["id"]}),
    )?;
    let (url, waiting, release, producer) = delayed_feed("mode: rule\n", 200);
    let worker_shared = shared.clone();
    let pending = thread::spawn(move || {
        run(
            &worker_shared,
            "profile-create",
            json!({"source":"subscription","name":"Remote","url":url}),
        )
    });
    waiting.recv_timeout(Duration::from_secs(5))?;
    let preview = run(&shared, "snapshot", json!({"scope":"summary"}))?;
    assert_eq!(preview["status"]["running"], false);
    assert_eq!(preview["runtime"]["groupSummaries"][0]["name"], "pick");
    release.send(())?;
    assert_eq!(
        pending.join().unwrap()?["profiles"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    producer.join().unwrap();

    for stale in [false, true] {
        let (url, waiting, release, producer) = delayed_feed("", 204);
        let worker_shared = shared.clone();
        let delay = thread::spawn(move || {
            run(
                &worker_shared,
                "proxy-node-delay",
                json!({"group":"pick","name":"DIRECT","url":url}),
            )
        });
        waiting.recv_timeout(Duration::from_secs(5))?;
        assert!(shared.try_lock().is_ok(), "node delay held Engine mutex");
        assert_eq!(
            run(&shared, "snapshot", json!({"scope":"status"}))?["runtime"]["mode"],
            "rule"
        );
        if stale {
            run(&shared, "mode-set", json!({"mode":"global"}))?;
        }
        release.send(())?;
        let result = delay.join().unwrap();
        producer.join().unwrap();
        if stale {
            assert!(result.is_err(), "stale route returned successful delay");
            assert_eq!(
                run(&shared, "snapshot", json!({"scope":"summary"}))?["runtime"]["mode"],
                "global"
            );
            continue;
        }
        let runtime = result?;
        let value = runtime["proxies"][0]["all"][1]["delay"]
            .as_u64()
            .context("delay missing")?;
        assert!(value > 0);
        assert_eq!(runtime["proxies"][0]["now"], "REJECT");
        assert!(!shared.lock().unwrap().running());
    }
    Ok(())
}
