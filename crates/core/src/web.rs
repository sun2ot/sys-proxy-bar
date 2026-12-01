use crate::Shared;
use anyhow::Result;
use serde_json::{json, Value};
use std::{io::Read, thread};
use tiny_http::{Header, Method, Response, Server};
use uuid::Uuid;

pub fn serve(engine: Shared) -> Result<String> {
    let server = Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let address = server.server_addr().to_string();
    let key = Uuid::new_v4().simple().to_string();
    let url = format!("http://{address}/#{key}");
    thread::Builder::new().name("settings".into()).spawn(move || {
        for mut req in server.incoming_requests() {
            let header = |name: &str| req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str());
            let (code, mime, data) = match (req.method(),req.url()) {
                _ if header("Host") != Some(&address) => (403,"text/plain","Forbidden".into()),
                (&Method::Get, "/") => (200,"text/html; charset=utf-8",include_str!("../../../ui/index.html").to_owned()),
                (&Method::Get, "/app.js") => (200,"application/javascript",include_str!("../../../ui/app.js").to_owned()),
                (&Method::Get, "/style.css") => (200,"text/css",include_str!("../../../ui/style.css").to_owned()),
                (&Method::Post, path) if path.starts_with("/api/") && header("Authorization") == Some(&format!("Bearer {key}")) => {
                    let action = path[5..].to_owned();
                    let result = (|| -> Result<Value> {
                        let mut bytes = Vec::new();
                        req.as_reader().take(4_300_001).read_to_end(&mut bytes)?;
                        anyhow::ensure!(bytes.len() <= 4_300_000, "请求超过大小限制");
                        engine.lock().unwrap().action(&action, serde_json::from_slice(&bytes)?)
                    })();
                    match result {
                        Ok(v) => (200,"application/json",v.to_string()),
                        Err(e) => (400,"application/json",json!({"error":format!("{e:#}")}).to_string()),
                    }
                }
                _ => (404,"text/plain","Not found".into()),
            };
            let mut response = Response::from_string(data).with_status_code(code);
            for (k,v) in [("Content-Type",mime),("Cache-Control","no-store"),("Referrer-Policy","no-referrer"),("X-Content-Type-Options","nosniff"),("Content-Security-Policy","default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")] {
                response.add_header(Header::from_bytes(k,v).unwrap());
            }
            let _ = req.respond(response);
        }
    })?;
    Ok(url)
}
