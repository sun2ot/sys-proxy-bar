use crate::{Engine, RouteFence};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    io::{self, Read},
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const MAX_BODY: u64 = 64 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(6);
const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(3);

// FlClash also uses these caller-IP endpoints. Each can return the address and
// its country/organization together, so no second service needs the address.
const SOURCES: [Source; 3] = [
    Source {
        url: "https://api.ip.sb/geoip",
        name: "ip.sb",
    },
    Source {
        url: "https://ipwho.is/",
        name: "ipwho.is",
    },
    Source {
        url: "https://get.geojs.io/v1/ip/geo.json",
        name: "geojs.io",
    },
];

#[derive(Clone, Copy)]
struct Source {
    url: &'static str,
    name: &'static str,
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|value| {
        !value.is_empty()
            && !value.eq_ignore_ascii_case("unknown")
            && value.chars().count() <= 256
            && !value.chars().any(char::is_control)
    })
}

fn parse(source: Source, body: &[u8], route: &str) -> Result<Value> {
    let value: Value = serde_json::from_slice(body).context("出口查询返回格式无效")?;
    if source.name == "ipwho.is" {
        ensure!(value["success"] == true, "出口查询失败");
    }
    let ip: IpAddr = value["ip"]
        .as_str()
        .context("出口查询没有地址")?
        .parse()
        .context("出口查询地址无效")?;
    ensure!(
        match ip {
            IpAddr::V4(ip) => {
                let [first, second, _, _] = ip.octets();
                first > 0
                    && first < 224
                    && !ip.is_private()
                    && !ip.is_loopback()
                    && !ip.is_link_local()
                    && !ip.is_documentation()
                    && !matches!((first, second), (100, 64..=127) | (198, 18..=19))
            }
            IpAddr::V6(ip) => {
                let [first, second, ..] = ip.segments();
                first & 0xe000 == 0x2000
                    && (first, second) != (0x2001, 0x0db8)
                    && (first, second) != (0x2001, 0x0002)
                    && !(first == 0x3fff && second < 0x1000)
            }
        },
        "出口查询未返回公网地址"
    );
    let code = text(&value["country_code"])
        .map(str::to_ascii_uppercase)
        .filter(|code| {
            code.len() == 2
                && code.bytes().all(|byte| byte.is_ascii_uppercase())
                && !matches!(code.as_str(), "XX" | "ZZ")
        });
    let organization = match source.name {
        "ip.sb" => text(&value["organization"])
            .or_else(|| text(&value["asn_organization"]))
            .or_else(|| text(&value["isp"])),
        "ipwho.is" => {
            text(&value["connection"]["org"]).or_else(|| text(&value["connection"]["isp"]))
        }
        _ => text(&value["organization_name"]).or_else(|| text(&value["organization"])),
    };
    Ok(json!({
        "ip":ip.to_string(),
        "countryCode":code,
        "country":text(&value["country"]),
        "organization":organization,
        "source":source.name,
        "route":route,
    }))
}

fn agent(proxy_port: Option<u16>, timeout: Duration) -> Result<ureq::Agent> {
    let deadline = Instant::now() + timeout;
    let mut builder = ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .https_only(true)
        .redirects(0)
        .timeout_connect(timeout)
        .timeout(timeout)
        .user_agent("Relay/exit-ip")
        .resolver(move |address: &str| -> io::Result<Vec<SocketAddr>> {
            // Proxied lookups resolve only the numeric mixed-port endpoint;
            // Mihomo sees the HTTPS CONNECT hostname and chooses its route.
            if let Ok(address) = address.parse::<SocketAddr>() {
                return Ok(vec![address]);
            }
            if proxy_port.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "出口查询代理地址无效",
                ));
            }
            // ureq's default system resolver cannot be interrupted. Bound
            // direct DNS waiting too, without starting a late HTTP request.
            let address = address.to_owned();
            let (send, receive) = mpsc::sync_channel(1);
            thread::Builder::new()
                .name("exit-ip-dns".into())
                .spawn(move || {
                    let _ = send.send(address.to_socket_addrs().map(|iter| iter.collect()));
                })?;
            receive
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "出口查询 DNS 超时"))?
        });
    if let Some(port) = proxy_port {
        builder = builder.proxy(ureq::Proxy::new(format!("http://127.0.0.1:{port}"))?);
    }
    Ok(builder.build())
}

fn probe(agent: &ureq::Agent, source: Source, route: &str) -> Result<Value> {
    let response = agent
        .get(source.url)
        .set("Accept", "application/json")
        .call()?;
    ensure!(response.status() == 200, "出口查询失败");
    let mut body = Vec::new();
    response
        .into_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut body)?;
    ensure!(body.len() as u64 <= MAX_BODY, "出口查询结果过大");
    parse(source, &body, route)
}

#[cfg(test)]
fn lookup(proxy_port: Option<u16>) -> Result<Value> {
    lookup_fenced(proxy_port, None)
}

pub(super) fn lookup_fenced(proxy_port: Option<u16>, fence: Option<&RouteFence>) -> Result<Value> {
    let route = if proxy_port.is_some() {
        "mihomo"
    } else {
        "direct"
    };
    let deadline = Instant::now() + PROBE_TIMEOUT;
    let mut partial = None;
    for source in SOURCES {
        if let Some(fence) = fence {
            fence.check()?;
        }
        let timeout = deadline
            .saturating_duration_since(Instant::now())
            .min(ATTEMPT_TIMEOUT);
        if timeout.is_zero() {
            break;
        }
        // All fallback requests use the same route. Never retry a failed
        // proxied probe on the device's direct connection.
        let agent = agent(proxy_port, timeout)?;
        let Ok(info) = probe(&agent, source, route) else {
            continue;
        };
        if let Some(fence) = fence {
            fence.check()?;
        }
        if !info["countryCode"].is_null() && !info["organization"].is_null() {
            return Ok(info);
        }
        // Under rule mode, different domains can have different exits. Never
        // merge an address from one response with metadata from another.
        let completeness = |value: &Value| {
            ["countryCode", "country", "organization"]
                .iter()
                .filter(|key| !value[**key].is_null())
                .count()
        };
        if partial
            .as_ref()
            .is_none_or(|previous| completeness(&info) > completeness(previous))
        {
            partial = Some(info);
        }
    }
    if let Some(fence) = fence {
        fence.check()?;
    }
    partial.context("无法获取出口 IP，请检查网络后重试")
}

impl Engine {
    pub(super) fn exit_ip(&mut self, allow_direct: bool) -> Result<Value> {
        let fence = self.route_fence();
        if self.running() {
            let info = lookup_fenced(Some(self.port), Some(&fence))?;
            ensure!(self.running(), "代理已停止，请重新查询");
            return Ok(info);
        }
        // A stopped or crashed core must not expose the device address when
        // the caller still intends to use VPN/TUN or a local proxy.
        ensure!(allow_direct && !self.tun, "代理未运行，未进行直连出口查询");
        lookup_fenced(None, Some(&fence))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn parse_provider_fields_without_fabrication() -> Result<()> {
        let sb = parse(SOURCES[0], br#"{"ip":"1.1.1.1","country_code":"au","country":"Australia","organization":"Fixture network"}"#, "mihomo")?;
        assert_eq!(
            sb,
            json!({"ip":"1.1.1.1","countryCode":"AU","country":"Australia","organization":"Fixture network","source":"ip.sb","route":"mihomo"})
        );
        let who = parse(SOURCES[1], br#"{"success":true,"ip":"2606:4700:4700::1111","country_code":"US","connection":{"org":"Fixture org"}}"#, "direct")?;
        assert_eq!(who["ip"], "2606:4700:4700::1111");
        assert_eq!(who["organization"], "Fixture org");
        assert_eq!(who["countryCode"], "US");
        assert!(who["country"].is_null());
        let geo = parse(
            SOURCES[2],
            br#"{"ip":"8.8.8.8","country_code":"XX","organization_name":"Unknown"}"#,
            "mihomo",
        )?;
        assert!(geo["countryCode"].is_null());
        assert!(geo["organization"].is_null());
        assert!(parse(SOURCES[1], br#"{"success":false,"ip":"1.1.1.1"}"#, "mihomo").is_err());
        for ip in [
            "127.0.0.1",
            "100.64.1.1",
            "198.18.0.1",
            "203.0.113.1",
            "::1",
            "2001:db8::1",
        ] {
            assert!(parse(
                SOURCES[0],
                json!({"ip":ip}).to_string().as_bytes(),
                "mihomo"
            )
            .is_err());
        }
        assert!(parse(SOURCES[2], br#"{"ip":"not-an-address"}"#, "mihomo").is_err());
        Ok(())
    }

    #[test]
    fn failed_https_probes_use_only_the_explicit_mixed_port() -> Result<()> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let server = thread::spawn(move || -> Result<Vec<String>> {
            let mut requests = Vec::new();
            listener.set_nonblocking(true)?;
            let deadline = Instant::now() + Duration::from_secs(8);
            while requests.len() < SOURCES.len() && Instant::now() < deadline {
                let mut stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(error) => return Err(error.into()),
                };
                stream.set_nonblocking(false)?;
                stream.set_read_timeout(Some(Duration::from_secs(2)))?;
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line)?;
                requests.push(line);
                stream.write_all(
                    b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )?;
            }
            Ok(requests)
        });
        let start = Instant::now();
        assert!(lookup(Some(port)).is_err());
        assert!(start.elapsed() < Duration::from_secs(8));
        let requests = server.join().unwrap()?;
        assert_eq!(requests.len(), SOURCES.len());
        for (line, host) in requests
            .iter()
            .zip(["api.ip.sb", "ipwho.is", "get.geojs.io"])
        {
            assert!(
                line.starts_with(&format!("CONNECT {host}:443 ")),
                "unexpected proxy request: {line}"
            );
        }
        Ok(())
    }

    #[test]
    fn unresponsive_proxy_cannot_stall_the_probe_beyond_its_budget() -> Result<()> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let (stop, stopped) = mpsc::channel::<()>();
        let server = thread::spawn(move || {
            // Keep every connection open without a CONNECT response.
            let mut pending = Vec::new();
            while stopped.try_recv().is_err() {
                if let Ok((stream, _)) = listener.accept() {
                    pending.push(stream);
                }
                thread::sleep(Duration::from_millis(5));
            }
            pending.len()
        });
        let start = Instant::now();
        let result = lookup(Some(port));
        let elapsed = start.elapsed();
        let _ = stop.send(());
        assert!(server.join().unwrap() >= 1);
        assert!(result.is_err());
        assert!(
            elapsed < Duration::from_secs(8),
            "probe exceeded timeout: {elapsed:?}"
        );
        Ok(())
    }

    #[test]
    fn inactive_core_requires_permission_before_any_direct_lookup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut engine = Engine::open(dir.path().into(), dir.path().join("no-core"))?;
        assert!(engine.native_command("exit-ip", json!({})).is_err());
        engine.tun = true;
        assert!(engine
            .native_command("exit-ip", json!({"allowDirect":true}))
            .is_err());
        Ok(())
    }
}
