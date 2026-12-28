#![cfg(any(target_os = "linux", windows))]
use anyhow::Result;
use relay_core::Engine;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

#[test]
#[ignore = "requires official pinned Mihomo"]
fn profile_rules_overlay_and_actual_provider_updates() -> Result<()> {
    let binary = std::env::var_os("RELAY_TEST_EMBED_CORE")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/testing/mihomo"))
        .canonicalize()?;
    let dir = tempfile::tempdir()?;
    let http = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = http.server_addr();
    let count = Arc::new(AtomicUsize::new(0));
    let received = count.clone();
    let shutdown = Arc::new(AtomicBool::new(false));
    let stopped = shutdown.clone();
    let raw=format!("mode: rule\nrule-providers:\n  one:\n    type: http\n    behavior: domain\n    url: http://{address}/one\n    path: ./rules-one.yaml\n    interval: 86400\n  两号:\n    type: http\n    behavior: domain\n    url: http://{address}/two\n    path: ./rules-two.yaml\n    interval: 86400\nrules:\n - RULE-SET,one,DIRECT\n - RULE-SET,两号,REJECT\n - DOMAIN,original.invalid,DIRECT\n - MATCH,DIRECT\n");
    let subscription = Arc::new(std::sync::Mutex::new(raw.clone()));
    let subscription_data = subscription.clone();
    let fail_two = Arc::new(AtomicBool::new(false));
    let failure = fail_two.clone();
    let server = thread::spawn(move || {
        while !stopped.load(Ordering::SeqCst) {
            if let Some(request) = http.recv_timeout(Duration::from_millis(100)).unwrap() {
                received.fetch_add(1, Ordering::SeqCst);
                let response = if request.url() == "/two" && failure.load(Ordering::SeqCst) {
                    tiny_http::Response::from_string("fixture unavailable").with_status_code(503)
                } else if request.url() == "/subscription" {
                    tiny_http::Response::from_string(subscription_data.lock().unwrap().clone())
                } else if request.url() == "/origin" {
                    tiny_http::Response::from_string("route fixture")
                } else {
                    tiny_http::Response::from_string("payload:\n - example.com\n - relay.invalid\n")
                };
                request.respond(response).ok();
            }
        }
    });
    let mut core = Engine::open(dir.path().to_owned(), binary.clone())?;
    let result = (|| -> Result<()> {
        let created = core.native_command(
            "profile-create",
            json!({"source":"subscription","name":"rules","url":format!("http://{address}/subscription")}),
        )?;
        let id = created["profiles"][0]["id"].clone();
        core.native_command("profile-activate", json!({"id":id}))?;
        let initial = core.native_command("rules-read", json!({}))?;
        assert_eq!(
            initial["providers"].as_array().unwrap().len(),
            2,
            "{initial}"
        );
        assert!(!core.running());
        let overlay = json!({"prepend":["DOMAIN,priority.invalid,REJECT"],"append":["DOMAIN,last.invalid,REJECT"],"replace":{"DOMAIN,original.invalid,DIRECT":"DOMAIN,original.invalid,REJECT"},"delete":[]});
        let saved = core.native_command(
            "rules-save",
            json!({"id":id,"revision":initial["revision"],"overlay":overlay}),
        )?;
        assert_eq!(saved["overlay"], overlay);
        assert_eq!(
            saved["effective"],
            json!([
                "DOMAIN,priority.invalid,REJECT",
                "RULE-SET,one,DIRECT",
                "RULE-SET,两号,REJECT",
                "DOMAIN,original.invalid,REJECT",
                "DOMAIN,last.invalid,REJECT",
                "MATCH,DIRECT"
            ])
        );
        assert!(!core.running());
        let runtime = core.native_command("runtime", json!({}))?;
        let rules = runtime["rules"].as_array().unwrap();
        assert_eq!(rules[0]["payload"], "priority.invalid");
        assert_eq!(rules[4]["payload"], "last.invalid");
        assert_eq!(rules[5]["proxy"], "DIRECT");
        assert_eq!(
            core.native_command("profile-read", json!({"id":id}))?["yaml"],
            raw
        );
        let invalid=core.native_command("rules-save",json!({"id":id,"revision":saved["revision"],"overlay":{"prepend":["BAD-TYPE,wrong,REJECT"]}}));
        assert!(
            invalid.is_err(),
            "bad rule unexpectedly accepted: {invalid:?}"
        );
        assert_eq!(
            core.native_command("rules-read", json!({}))?["overlay"],
            overlay
        );

        let before = count.load(Ordering::SeqCst);
        let single = core.native_command("rules-provider-update", json!({"name":"两号"}))?;
        assert_eq!(single["results"], json!([{"name":"两号","ok":true}]));
        assert!(
            count.load(Ordering::SeqCst) > before,
            "controller update did not fetch rules"
        );
        let before = count.load(Ordering::SeqCst);
        let all = core.native_command("rules-providers-update", json!({}))?;
        assert_eq!(
            all["results"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["ok"] == true)
                .count(),
            2,
            "{all}"
        );
        assert!(count.load(Ordering::SeqCst) >= before + 2);
        fail_two.store(true, Ordering::SeqCst);
        let partial = core.native_command("rules-providers-update", json!({}))?;
        assert_eq!(
            partial["results"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["name"] == "one")
                .unwrap()["ok"],
            true,
            "{partial}"
        );
        assert_eq!(
            partial["results"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["name"] == "两号")
                .unwrap()["ok"],
            false,
            "{partial}"
        );
        assert_eq!(
            partial["providers"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["name"] == "两号")
                .unwrap()["ruleCount"],
            2,
            "{partial}"
        );
        fail_two.store(false, Ordering::SeqCst);
        assert!(!core.running());
        let new_yaml = raw.replace(
            "DOMAIN,original.invalid,DIRECT",
            "DOMAIN,new.invalid,DIRECT",
        );
        *subscription.lock().unwrap() = new_yaml.clone();
        core.native_command("profile-refresh", json!({"id":id}))?;
        assert_eq!(
            core.native_command("profile-read", json!({"id":id}))?["yaml"],
            new_yaml
        );
        core.native_command("profile-activate", json!({"id":id}))?;
        let refreshed = core.native_command("rules-read", json!({}))?;
        assert_eq!(refreshed["overlay"], overlay);
        assert!(refreshed["effective"]
            .as_array()
            .unwrap()
            .contains(&Value::String("DOMAIN,new.invalid,DIRECT".into())));
        core.start()?;
        let origin = format!(
            "http://localhost:{}/origin",
            address.to_ip().unwrap().port()
        );
        let route = |port| -> Result<String> {
            let proxy = ureq::Proxy::new(format!("http://127.0.0.1:{port}"))?;
            let agent = ureq::AgentBuilder::new()
                .try_proxy_from_env(false)
                .proxy(proxy)
                .build();
            Ok(agent
                .get(&origin)
                .timeout(Duration::from_secs(3))
                .call()?
                .into_string()?)
        };
        assert_eq!(route(core.port)?, "route fixture");
        let online = core.native_command("rules-read", json!({}))?;
        let rejected = core.native_command("rules-save", json!({"id":id,"revision":online["revision"],"overlay":{"append":["DOMAIN,localhost,REJECT"]}}))?;
        assert!(
            route(core.port).is_err(),
            "append before terminal MATCH failed to reject a fresh request"
        );
        let precedence = core.native_command("rules-save",json!({"id":id,"revision":rejected["revision"],"overlay":{"prepend":["DOMAIN,localhost,DIRECT"],"append":["DOMAIN,localhost,REJECT"]}}))?;
        assert_eq!(route(core.port)?, "route fixture");
        let updated=core.native_command("rules-save",json!({"id":id,"revision":precedence["revision"],"overlay":{"prepend":["DOMAIN,online.invalid,REJECT"]}}))?;
        assert_eq!(updated["effective"][0], "DOMAIN,online.invalid,REJECT");
        assert!(core.running());
        assert_eq!(
            core.native_command("runtime", json!({}))?["rules"][0]["payload"],
            "online.invalid"
        );
        drop(core);
        let mut reopened = Engine::open(dir.path().to_owned(), binary)?;
        assert_eq!(
            reopened.native_command("rules-read", json!({}))?["effective"][0],
            "DOMAIN,online.invalid,REJECT"
        );
        Ok(())
    })();
    shutdown.store(true, Ordering::SeqCst);
    server.join().unwrap();
    result
}
