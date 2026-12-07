use crate::Shared;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::{io::Read, sync::Arc, thread, time::Duration};
use tiny_http::{Header, Method, Response, Server};
use uuid::Uuid;

pub fn serve(engine: Shared) -> Result<String> {
    let listener = engine
        .lock()
        .unwrap()
        .settings_listener
        .take()
        .context("设置页已启动")?;
    let server = Server::from_listener(listener, None).map_err(|e| anyhow::anyhow!("{e}"))?;
    let engine = Arc::downgrade(&engine);
    let address = server.server_addr().to_string();
    let key = Uuid::new_v4().simple().to_string();
    let url = format!("http://{address}/#{key}");
    thread::Builder::new().name("settings".into()).spawn(move || {
        while engine.strong_count() > 0 {
            let mut req = match server.recv_timeout(Duration::from_millis(250)) {
                Ok(Some(request)) => request,
                Ok(None) => continue,
                Err(_) => break,
            };
            let nonce = Uuid::new_v4().simple().to_string();
            let header = |name: &str| req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str());
            let (code, mime, data) = match (req.method(),req.url()) {
                _ if header("Host") != Some(&address) => (403,"text/plain","Forbidden".into()),
                (&Method::Get, "/") => (200,"text/html; charset=utf-8",include_str!("../../../ui/index.html").to_owned()),
                (&Method::Get, path) if path == "/editor" || path.starts_with("/editor?id=") => (200,"text/html; charset=utf-8",include_str!("../../../ui/editor.html").replace("RELAY_STYLE_NONCE",&nonce).replace("RELAY_BACK_VISIBILITY", if cfg!(target_os = "android") { "hidden" } else { "" })),
                (&Method::Get, "/common.js") => (200,"application/javascript",include_str!("../../../ui/common.js").to_owned()),
                (&Method::Get, "/app.js") => (200,"application/javascript",include_str!("../../../ui/app.js").to_owned()),
                (&Method::Get, "/editor-page.js") => (200,"application/javascript",include_str!("../../../ui/editor-page.js").to_owned()),
                (&Method::Get, "/editor.bundle.js") => (200,"application/javascript",include_str!("../../../ui/editor.bundle.js").to_owned()),
                (&Method::Get, "/style.css") => (200,"text/css",include_str!("../../../ui/style.css").to_owned()),
                (&Method::Post, path) if path.starts_with("/api/") && header("Authorization") == Some(&format!("Bearer {key}")) => {
                    let action = path[5..].to_owned();
                    let result = (|| -> Result<Value> {
                        let mut bytes = Vec::new();
                        req.as_reader().take(26_000_001).read_to_end(&mut bytes)?;
                        anyhow::ensure!(bytes.len() <= 26_000_000, "请求超过大小限制");
                        let engine = engine.upgrade().context("Relay 已退出")?;
                        let result = engine.lock().unwrap().action(&action, serde_json::from_slice(&bytes)?);
                        result
                    })();
                    match result {
                        Ok(v) => (200,"application/json",v.to_string()),
                        Err(e) => (400,"application/json",json!({"error":format!("{e:#}")}).to_string()),
                    }
                }
                _ => (404,"text/plain","Not found".into()),
            };
            let mut response = Response::from_string(data).with_status_code(code);
            let policy = format!("default-src 'self'; style-src 'self' 'nonce-{nonce}'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'");
            for (k,v) in [("Content-Type",mime),("Cache-Control","no-store"),("Referrer-Policy","no-referrer"),("X-Content-Type-Options","nosniff"),("Content-Security-Policy",policy.as_str())] {
                response.add_header(Header::from_bytes(k,v).unwrap());
            }
            let _ = req.respond(response);
        }
    })?;
    Ok(url)
}
