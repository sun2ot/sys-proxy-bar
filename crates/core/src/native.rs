use crate::{atomic_write, Engine, Shared};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    time::{Duration, Instant},
};

const DEFAULT_TEST_URL: &str = "https://www.gstatic.com/generate_204";

pub(super) struct TrafficSample {
    at: Instant,
    upload: u64,
    download: u64,
    up: Option<u64>,
    down: Option<u64>,
}

pub(crate) fn route_segment(name: &str) -> Result<String> {
    ensure!(
        !name.is_empty() && !matches!(name, "." | ".."),
        "代理名称无效"
    );
    Ok(url::form_urlencoded::byte_serialize(name.as_bytes())
        .collect::<String>()
        .replace('+', "%20"))
}

fn group_test_url(group: &Value) -> &str {
    group["testUrl"]
        .as_str()
        .filter(|url| !url.is_empty())
        .unwrap_or(DEFAULT_TEST_URL)
}

fn node_delay(node: &Value, test_url: &str) -> Option<u64> {
    node["extra"][test_url]["history"]
        .as_array()
        .and_then(|history| history.last())
        .or_else(|| {
            node["history"]
                .as_array()
                .and_then(|history| history.last())
        })?["delay"]
        .as_u64()
}

fn selectable(group: &Value) -> bool {
    matches!(
        group["type"].as_str(),
        Some("Selector" | "URLTest" | "Fallback")
    )
}

fn provider_node<'a>(
    all: &'a serde_json::Map<String, Value>,
    providers: &'a serde_json::Map<String, Value>,
    group: &str,
    name: &str,
    config: Option<&serde_yaml::Value>,
    candidates: &[(&'a str, &'a Value)],
) -> Option<(Option<&'a str>, &'a Value)> {
    if candidates.is_empty() {
        return all.get(name).map(|node| (None, node));
    }
    if candidates.len() == 1 && !all.contains_key(name) {
        return Some((Some(candidates[0].0), candidates[0].1));
    }
    let member = |provider: &'a Value| {
        provider["proxies"]
            .as_array()?
            .iter()
            .find(|node| node["name"] == name)
    };
    if let Some(node) = providers
        .get(group)
        .filter(|provider| provider["vehicleType"] == "Compatible")
        .and_then(member)
    {
        return Some((None, node));
    }
    // Names can repeat across providers. Scope the lookup to the effective
    // group's configured use list rather than testing an unrelated provider.
    let definition = config
        .and_then(|config| config["proxy-groups"].as_sequence())
        .and_then(|groups| {
            groups
                .iter()
                .find(|value| value["name"].as_str() == Some(group))
        });
    if definition.is_none() && group == "GLOBAL" {
        return all.get(name).map(|node| (None, node));
    }
    let definition = definition?;
    if definition["include-all"].as_bool() == Some(true)
        || definition["include-all-providers"].as_bool() == Some(true)
    {
        return (candidates.len() == 1).then(|| (Some(candidates[0].0), candidates[0].1));
    }
    let used = definition["use"].as_sequence()?;
    let mut matches = candidates
        .iter()
        .filter(|(provider, _)| used.iter().any(|value| value.as_str() == Some(*provider)));
    let first = matches.next()?;
    matches.next().is_none().then_some((Some(first.0), first.1))
}

fn provider_index(
    providers: &serde_json::Map<String, Value>,
) -> BTreeMap<&str, Vec<(&str, &Value)>> {
    let mut index = BTreeMap::<&str, Vec<(&str, &Value)>>::new();
    for (provider, value) in providers
        .iter()
        .filter(|(_, value)| value["vehicleType"] != "Compatible")
    {
        for node in value["proxies"].as_array().into_iter().flatten() {
            if let Some(name) = node["name"].as_str() {
                index
                    .entry(name)
                    .or_default()
                    .push((provider.as_str(), node));
            }
        }
    }
    index
}

fn ordered_groups<'a>(
    all: &'a serde_json::Map<String, Value>,
    default_provider: &'a Value,
    mode: &Value,
) -> Vec<(&'a str, &'a Value)> {
    // Mihomo’s reserved compatible provider preserves the YAML group order.
    // Preserve that order without doing quadratic searches for existing names.
    let mut seen = BTreeSet::new();
    let mut order = default_provider["proxies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| node["name"].as_str())
        .filter(|name| seen.insert(*name))
        .filter_map(|name| all.get_key_value(name))
        .filter(|(_, group)| group["all"].is_array())
        .collect::<Vec<_>>();
    for (name, group) in all {
        if group["all"].is_array() && seen.insert(name) {
            order.push((name, group));
        }
    }
    order
        .into_iter()
        .filter(|(name, group)| {
            mode != "direct"
                && (mode != "global" || *name == "GLOBAL")
                && (mode != "rule" || (*name != "GLOBAL" && group["hidden"] != true))
        })
        .map(|(name, group)| (name.as_str(), group))
        .collect()
}

fn group_summaries<'a>(groups: impl IntoIterator<Item = (&'a str, &'a Value)>) -> Vec<Value> {
    groups
        .into_iter()
        .map(|(name, group)| json!({"name":name,"now":group["now"],"hidden":group["hidden"]}))
        .collect()
}

fn groups(proxies: &Value, providers: &Value, mode: &Value, yaml: &str) -> Result<Vec<Value>> {
    let all = proxies["proxies"].as_object().context("无法读取策略组")?;
    if mode == "direct" {
        return Ok(Vec::new());
    }
    let provider_map = providers["providers"]
        .as_object()
        .context("无法读取代理提供者")?;
    let provider_nodes = provider_index(provider_map);
    let config: Option<serde_yaml::Value> = provider_nodes
        .iter()
        .any(|(name, nodes)| nodes.len() > 1 || all.contains_key(*name))
        .then(|| {
            crate::config::parse_mapping(yaml)
                .ok()
                .map(serde_yaml::Value::Mapping)
        })
        .flatten();
    let mut result = Vec::new();
    for (name, group) in ordered_groups(all, &providers["providers"]["default"], mode) {
        let Some(members) = group["all"].as_array() else {
            continue;
        };
        let test_url = group_test_url(group);
        let mut seen = BTreeSet::new();
        let nodes = members
            .iter()
            .filter_map(Value::as_str)
            .filter(|name| seen.insert(*name))
            .map(|name| {
                let node = provider_node(
                    all,
                    provider_map,
                    group["name"].as_str().unwrap_or(""),
                    name,
                    config.as_ref(),
                    provider_nodes
                        .get(name)
                        .map(Vec::as_slice)
                        .unwrap_or_default(),
                );
                json!({
                    "name": name,
                    "type": node.and_then(|(_,node)| node["type"].as_str()),
                    "delay": node.and_then(|(_,node)| node_delay(node, test_url)),
                    "alive": node.and_then(|(_,node)| node["alive"].as_bool()),
                    "provider": node.and_then(|(provider,_)|provider),
                    "now": node.and_then(|(_,node)| node["now"].as_str()),
                })
            })
            .collect::<Vec<_>>();
        result.push(json!({
            "name": name, "type": group["type"], "now": group["now"],
            "all": nodes, "hidden": group["hidden"], "testUrl": test_url,
            "fixed":group["fixed"], "icon":group["icon"], "selectable":selectable(group),
        }));
    }
    Ok(result)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RuntimeScope {
    Full,
    Summary,
    Proxies,
    Connections,
    Logs,
    Rules,
    Status,
}

impl RuntimeScope {
    fn parse(params: &Value) -> Result<Self> {
        Ok(match params.get("scope") {
            None => Self::Full,
            Some(scope) => match scope.as_str() {
                Some("summary") => Self::Summary,
                Some("proxies") => Self::Proxies,
                Some("connections") => Self::Connections,
                Some("logs") => Self::Logs,
                Some("rules") => Self::Rules,
                Some("status") => Self::Status,
                _ => anyhow::bail!("未知运行状态范围"),
            },
        })
    }

    fn needs_proxy_groups(self) -> bool {
        matches!(self, Self::Full | Self::Summary | Self::Proxies)
    }

    fn includes_connections(self) -> bool {
        matches!(
            self,
            Self::Full | Self::Summary | Self::Proxies | Self::Connections | Self::Logs
        )
    }
}

struct DelayQuery {
    group: String,
    node: Option<String>,
    request: ureq::Request,
}

impl DelayQuery {
    fn fetch(self) -> Result<DelayResult> {
        let value = if self.node.is_some() {
            let delay = match self.request.call() {
                Ok(response) => {
                    let result: Value = response.into_json()?;
                    result["delay"]
                        .as_u64()
                        .filter(|delay| *delay > 0 && *delay <= u16::MAX.into())
                        .context("测速响应无效")?
                }
                Err(ureq::Error::Status(503 | 504, _)) => 0,
                Err(error) => return Err(error.into()),
            };
            json!(delay)
        } else {
            self.request.call()?.into_json()?
        };
        Ok(DelayResult {
            group: self.group,
            node: self.node,
            value,
        })
    }
}

struct DelayResult {
    group: String,
    node: Option<String>,
    value: Value,
}

fn shared_lock(shared: &Shared) -> Result<std::sync::MutexGuard<'_, Engine>> {
    shared.lock().map_err(|_| anyhow::anyhow!("运行状态不可用"))
}

impl Engine {
    fn core_json(&self, route: &str) -> Result<Value> {
        Ok(self.api("GET", route).call()?.into_json()?)
    }

    // Mihomo /connections returns memory cached by the streaming /memory API.
    // Read the owned core process directly instead of blocking the snapshot
    // on that stream (whose first value is deliberately zero).
    #[cfg(windows)]
    fn core_memory(&self) -> Option<u64> {
        use std::{mem::size_of, os::windows::io::AsRawHandle};
        use windows_sys::Win32::System::ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        let child = self.child.as_ref()?;
        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: size,
            ..unsafe { std::mem::zeroed() }
        };
        let success = unsafe { GetProcessMemoryInfo(child.as_raw_handle(), &mut counters, size) };
        (success != 0 && counters.WorkingSetSize != 0).then_some(counters.WorkingSetSize as u64)
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn core_memory(&self) -> Option<u64> {
        let child = self.child.as_ref()?;
        let statm = fs::read_to_string(format!("/proc/{}/statm", child.id())).ok()?;
        let resident_pages = statm.split_whitespace().nth(1)?.parse::<u64>().ok()?;
        let page_size = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
        resident_pages
            .checked_mul(page_size)
            .filter(|bytes| *bytes != 0)
    }

    fn runtime_logs(&self) -> Result<Vec<Value>> {
        let mut file = match File::open(self.dir.join("mihomo.log")) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(error) => return Err(error.into()),
        };
        let offset = file.metadata()?.len().saturating_sub(65_536);
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        file.take(65_536).read_to_end(&mut bytes)?;
        let content = String::from_utf8_lossy(&bytes);
        let lines = content
            .lines()
            .skip(usize::from(offset != 0))
            .collect::<Vec<_>>();
        Ok(lines[lines.len().saturating_sub(200)..]
            .iter()
            .map(|line| {
                let level = ["error", "warning", "debug", "info"]
                    .into_iter()
                    .find(|level| line.contains(&format!("level={level}")));
                json!({"text":line,"type":level})
            })
            .collect())
    }

    fn traffic(&mut self, connections: &Value) -> Result<Value> {
        let upload = connections["uploadTotal"].as_u64().context("上传量无效")?;
        let download = connections["downloadTotal"]
            .as_u64()
            .context("下载量无效")?;
        let now = Instant::now();
        let (up, down) = match &self.traffic_sample {
            Some(previous) if upload >= previous.upload && download >= previous.download => {
                let seconds = now.duration_since(previous.at).as_secs_f64();
                if seconds < 0.25 {
                    return Ok(json!({"up":previous.up,"down":previous.down,
                        "uploadTotal":upload,"downloadTotal":download}));
                }
                (
                    Some(((upload - previous.upload) as f64 / seconds).round() as u64),
                    Some(((download - previous.download) as f64 / seconds).round() as u64),
                )
            }
            _ => (None, None),
        };
        self.traffic_sample = Some(TrafficSample {
            at: now,
            upload,
            download,
            up,
            down,
        });
        Ok(json!({"up":up,"down":down,"uploadTotal":upload,"downloadTotal":download}))
    }

    fn native_runtime(&mut self) -> Result<Value> {
        self.runtime_for(RuntimeScope::Full)
    }

    fn runtime_for(&mut self, scope: RuntimeScope) -> Result<Value> {
        let running = self.running();
        if !running {
            self.traffic_sample = None;
            if (scope.needs_proxy_groups() || scope == RuntimeScope::Rules)
                && self.configured()
                && self.preview_error.is_none()
            {
                if let Err(error) = self.ensure_preview() {
                    self.preview_error = Some(format!("{error:#}"));
                }
            }
        }
        let ready = running || (self.preview && self.core_alive());
        let mode = if ready {
            self.core_json("/configs")?["mode"].clone()
        } else {
            json!(self.mode_override.as_deref().unwrap_or("rule"))
        };
        let version = if ready {
            self.core_json("/version")?["version"].clone()
        } else {
            Value::Null
        };
        let mut runtime = json!({
            "mode":mode,"version":version,"memory":ready.then(|| self.core_memory()).flatten(),
            "uptimeSeconds":self.started_at.filter(|_| running).map(|start|start.elapsed().as_secs()),
            "proxyError":self.preview_error,
        });
        if scope.includes_connections() {
            let (connections, traffic) = if running {
                let data = self.core_json("/connections")?;
                let traffic = self.traffic(&data)?;
                (data, traffic)
            } else {
                (
                    json!({"connections":[]}),
                    json!({"up":null,"down":null,"uploadTotal":null,"downloadTotal":null}),
                )
            };
            let mut connections = connections;
            let list = connections["connections"].take();
            let count = list.as_array().map_or(0, Vec::len);
            // Move the actual connection list rather than clone every element.
            runtime["connections"] = if list.is_array() { list } else { json!([]) };
            runtime["connectionCount"] = json!(count);
            runtime["traffic"] = traffic;
        }
        if scope.needs_proxy_groups() {
            if ready && mode != "direct" {
                let proxies = self.core_json("/proxies")?;
                if scope == RuntimeScope::Summary {
                    // Only the compatible provider is needed to preserve group order;
                    // downloading every provider would materialize thousands of nodes.
                    let default = self.core_json("/providers/proxies/default")?;
                    let all = proxies["proxies"].as_object().context("无法读取策略组")?;
                    runtime["groupSummaries"] =
                        Value::Array(group_summaries(ordered_groups(all, &default, &mode)));
                } else {
                    let providers = self.core_json("/providers/proxies")?;
                    let groups = groups(&proxies, &providers, &mode, self.active_yaml())?;
                    runtime["groupSummaries"] =
                        Value::Array(group_summaries(groups.iter().filter_map(|group| {
                            group["name"].as_str().map(|name| (name, group))
                        })));
                    runtime["proxies"] = Value::Array(groups);
                }
            } else {
                runtime["groupSummaries"] = json!([]);
                if scope != RuntimeScope::Summary {
                    runtime["proxies"] = json!([]);
                }
            }
        }
        if matches!(scope, RuntimeScope::Full | RuntimeScope::Rules) {
            runtime["rules"] = if ready {
                self.core_json("/rules")?["rules"].take()
            } else {
                json!([])
            };
        }
        if matches!(scope, RuntimeScope::Full | RuntimeScope::Logs) {
            runtime["logs"] = Value::Array(self.runtime_logs()?);
        }
        Ok(runtime)
    }

    fn native_snapshot(&mut self) -> Result<Value> {
        self.snapshot_for(RuntimeScope::Full)
    }

    fn snapshot_for(&mut self, scope: RuntimeScope) -> Result<Value> {
        let mut status = self.status();
        status.as_object_mut().unwrap().remove("panel");
        let mut snapshot = json!({"status":status});
        snapshot["runtime"] = self.runtime_for(scope)?;
        Ok(snapshot)
    }

    /// Deferred work runs on a bounded host worker lane rather than holding
    /// the engine mutex during network I/O. Pure computations remain synchronous.
    pub fn is_deferred_native(command: &str, params: &Value) -> bool {
        matches!(
            command,
            "profile-refresh"
                | "profile-meta-save"
                | "geo-update"
                | "proxy-delay"
                | "proxy-node-delay"
                | "exit-ip"
        ) || (command == "profile-create" && params["source"] == "subscription")
    }

    pub fn execute_native(shared: &Shared, command: &str, params: Value) -> Result<Value> {
        if !Self::is_deferred_native(command, &params) {
            let mut engine = shared_lock(shared)?;
            ensure!(
                !engine
                    .deferred_closed
                    .load(std::sync::atomic::Ordering::Acquire)
                    || matches!(command, "state" | "health"),
                "客户端正在退出"
            );
            return engine.native_command(command, params);
        }
        let gate = {
            let engine = shared_lock(shared)?;
            ensure!(
                !engine
                    .deferred_closed
                    .load(std::sync::atomic::Ordering::Acquire),
                "客户端正在退出"
            );
            if command == "exit-ip" {
                engine.exit_probe_gate.clone()
            } else {
                engine.deferred_gate.clone()
            }
        };
        let _slot = gate
            .try_lock()
            .map_err(|_| anyhow::anyhow!("另一个在线任务正在进行"))?;
        match command {
            "profile-create" | "profile-refresh" | "profile-meta-save" => {
                let (pending, plan) = {
                    let mut engine = shared_lock(shared)?;
                    ensure!(
                        !engine
                            .deferred_closed
                            .load(std::sync::atomic::Ordering::Acquire),
                        "客户端正在退出"
                    );
                    let Some(pending) = engine.prepare_profile_download(command, &params)? else {
                        let mut result = engine.profile_action(command, params)?;
                        result.as_object_mut().unwrap().remove("panel");
                        return Ok(result);
                    };
                    let plan = engine.download_plan()?;
                    (pending, plan)
                };
                let data = pending.fetch(&plan)?;
                let mut engine = shared_lock(shared)?;
                engine.validate_download(&plan)?;
                let mut result = engine.commit_profile_download(pending, data)?;
                result.as_object_mut().unwrap().remove("panel");
                Ok(result)
            }
            "geo-update" => {
                let (pending, plan) = {
                    let mut engine = shared_lock(shared)?;
                    let pending =
                        engine.prepare_geo_download(params.get("id").and_then(Value::as_str))?;
                    let plan = engine.download_plan()?;
                    (pending, plan)
                };
                let data = pending.fetch(&plan)?;
                let mut engine = shared_lock(shared)?;
                engine.validate_download(&plan)?;
                engine.commit_geo_download(data)
            }
            "proxy-delay" | "proxy-node-delay" => {
                let (query, fence) = {
                    let mut engine = shared_lock(shared)?;
                    ensure!(
                        !engine
                            .deferred_closed
                            .load(std::sync::atomic::Ordering::Acquire),
                        "客户端正在退出"
                    );
                    let query = engine.prepare_delay_query(command, &params)?;
                    (query, engine.route_fence())
                };
                fence.check()?;
                let result = query.fetch()?;
                let mut engine = shared_lock(shared)?;
                fence.check()?;
                ensure!(engine.core_alive(), "Mihomo 已停止，请重新测速");
                let runtime = engine.complete_delay(result)?;
                fence.check()?;
                Ok(runtime)
            }
            "exit-ip" => {
                let (port, fence) = {
                    let mut engine = shared_lock(shared)?;
                    ensure!(
                        !engine
                            .deferred_closed
                            .load(std::sync::atomic::Ordering::Acquire),
                        "客户端正在退出"
                    );
                    if !engine.running() {
                        // A direct IP probe must not race enabling VPN/TUN or
                        // system proxy. Preserve its original route serialization.
                        return engine.exit_ip(params["allowDirect"].as_bool().unwrap_or(false));
                    }
                    (engine.port, engine.route_fence())
                };
                let info = crate::exit_ip::lookup_fenced(Some(port), Some(&fence))?;
                let mut engine = shared_lock(shared)?;
                fence.check()?;
                ensure!(
                    engine.running() && engine.port == port,
                    "代理已改变，请重新查询"
                );
                Ok(info)
            }
            _ => unreachable!("deferred command classification"),
        }
    }

    fn prepare_delay_query(&mut self, command: &str, params: &Value) -> Result<DelayQuery> {
        self.ensure_preview()?;
        let group_name = params["group"].as_str().context("缺少策略组")?;
        let group = route_segment(group_name)?;
        let info = self.core_json(&format!("/group/{group}"))?;
        let test_url = params["url"]
            .as_str()
            .unwrap_or_else(|| group_test_url(&info));
        let parsed = url::Url::parse(test_url).context("测速地址无效")?;
        ensure!(
            matches!(parsed.scheme(), "https" | "http") && parsed.has_host(),
            "测速地址无效"
        );
        let node_name = if command == "proxy-node-delay" {
            Some(params["name"].as_str().context("缺少节点名称")?)
        } else {
            None
        };
        let route = if let Some(name) = node_name {
            ensure!(
                info["all"]
                    .as_array()
                    .is_some_and(|nodes| nodes.iter().any(|item| item == name)),
                "该节点不属于此策略组"
            );
            let node = route_segment(name)?;
            let proxies = self.core_json("/proxies")?;
            let providers = self.core_json("/providers/proxies")?;
            let all = proxies["proxies"].as_object().context("无法读取节点")?;
            let provider_map = providers["providers"]
                .as_object()
                .context("无法读取代理提供者")?;
            let index = provider_index(provider_map);
            let config: Option<serde_yaml::Value> =
                crate::config::parse_mapping(self.active_yaml())
                    .ok()
                    .map(serde_yaml::Value::Mapping);
            let (provider, _) = provider_node(
                all,
                provider_map,
                group_name,
                name,
                config.as_ref(),
                index.get(name).map(Vec::as_slice).unwrap_or_default(),
            )
            .context("此节点的提供者无法唯一识别")?;
            match provider {
                Some(provider) => format!(
                    "/providers/proxies/{}/{node}/healthcheck",
                    route_segment(provider)?
                ),
                None => format!("/proxies/{node}/delay"),
            }
        } else {
            format!("/group/{group}/delay")
        };
        let request = self
            .api("GET", &route)
            .query("url", test_url)
            .query("timeout", "5000")
            .timeout(Duration::from_secs(8));
        Ok(DelayQuery {
            group: group_name.to_owned(),
            node: node_name.map(str::to_owned),
            request,
        })
    }

    fn complete_delay(&mut self, result: DelayResult) -> Result<Value> {
        let mut runtime = self.native_runtime()?;
        if let Some(nodes) = runtime["proxies"]
            .as_array_mut()
            .and_then(|groups| {
                groups
                    .iter_mut()
                    .find(|group| group["name"] == result.group)
            })
            .and_then(|group| group["all"].as_array_mut())
        {
            if let Some(name) = result.node {
                if let Some(node) = nodes.iter_mut().find(|node| node["name"] == name) {
                    node["delay"] = result.value;
                }
            } else {
                for node in nodes {
                    node["delay"] = node["name"]
                        .as_str()
                        .and_then(|name| result.value.get(name))
                        .cloned()
                        .unwrap_or(json!(0));
                }
            }
        }
        Ok(runtime)
    }

    /// Commands shared by the in-process native host and authenticated loopback UI.
    /// Platform-owned VPN authorization, TUN descriptors and system proxy are not
    /// controlled here.
    pub fn native_command(&mut self, command: &str, params: Value) -> Result<Value> {
        match command {
            #[cfg(windows)]
            "network-loopback-read" => return crate::network::loopback_status(),
            #[cfg(windows)]
            "network-loopback-change" => return crate::network::loopback_change(params),
            "network-read" => return self.network_read(),
            "dns-read" => return self.dns_read(),
            "dns-save" => return self.dns_save(params),
            "network-save" => return self.network_save(params),
            "log-level-read" => return self.log_level_read(),
            "log-level-save" => return self.log_level_save(params),
            "rules-read" => return self.rules_read(),
            "rules-save" => return self.rules_save(params),
            "rules-provider-update" => {
                return self.rules_provider_update(Some(
                    params["name"].as_str().context("缺少规则集名称")?,
                ))
            }
            "rules-providers-update" => return self.rules_provider_update(None),
            #[cfg(target_os = "linux")]
            "startup-read" => return self.startup_read(),
            #[cfg(target_os = "linux")]
            "startup-save" => return self.startup_save(params),
            "geo-read" => return self.geo_read(),
            "geo-update" => return self.geo_update(params.get("id").and_then(Value::as_str)),
            "exit-ip" => {
                let gate = self.exit_probe_gate.clone();
                let _slot = gate
                    .try_lock()
                    .map_err(|_| anyhow::anyhow!("另一个在线任务正在进行"))?;
                ensure!(
                    !self
                        .deferred_closed
                        .load(std::sync::atomic::Ordering::Acquire),
                    "客户端正在退出"
                );
                return self.exit_ip(params["allowDirect"].as_bool().unwrap_or(false));
            }
            "snapshot" => return self.snapshot_for(RuntimeScope::parse(&params)?),
            "runtime" => return self.runtime_for(RuntimeScope::parse(&params)?),
            "proxy-prepare" => {
                self.preview_error = None;
                self.ensure_preview()?;
                return self.native_runtime();
            }
            "start" => {
                if !self.running() {
                    self.start()?;
                }
                return self.native_snapshot();
            }
            "stop" => {
                ensure!(!self.tun, "请先断开 VPN/TUN");
                self.stop();
                return self.native_snapshot();
            }
            "state" | "health" | "profile-create" | "profile-read" | "profile-save"
            | "profile-activate" | "profile-delete" | "profile-refresh" | "profile-meta-save"
            | "profile-tool-read" | "profile-tool-save" | "profile-reorder" => {
                let mut result = self.action(command, params)?;
                // Legacy browser settings use the panel URL, but the native
                // host never needs the controller bearer token.
                if let Some(result) = result.as_object_mut() {
                    result.remove("panel");
                }
                return Ok(result);
            }
            _ => (),
        }
        if matches!(
            command,
            "mode-set" | "proxy-select" | "proxy-unfix" | "proxy-delay" | "proxy-node-delay"
        ) {
            self.ensure_preview()?;
        } else {
            ensure!(self.running(), "Mihomo 未运行");
        }
        match command {
            "mode-set" => {
                let mode = params["mode"].as_str().context("缺少代理模式")?;
                ensure!(matches!(mode, "rule" | "global" | "direct"), "代理模式无效");
                let path = self.dir.join(if self.preview {
                    "preview.yaml"
                } else {
                    "runtime.yaml"
                });
                let mut yaml: serde_yaml::Mapping = serde_yaml::from_slice(&fs::read(&path)?)?;
                let previous = self.core_json("/configs")?;
                if previous["mode"] == mode {
                    return self.native_runtime();
                }
                yaml.insert("mode".into(), mode.into());
                let rendered = serde_yaml::to_string(&yaml)?;
                self.cancel_deferred();
                match self
                    .api("PATCH", "/configs")
                    .send_json(json!({"mode":mode}))
                {
                    Ok(_) => (),
                    // The Android CMFA build runs in embed mode, which deliberately
                    // omits PATCH/PUT /configs. Keep the original inherited VPN fd.
                    Err(ureq::Error::Status(405, _)) => {
                        self.restart_for_mode(mode, &path)?;
                        return self.native_runtime();
                    }
                    Err(error) => return Err(error.into()),
                }
                if let Err(error) = atomic_write(&path, rendered.as_bytes()) {
                    self.api("PATCH", "/configs")
                        .send_json(json!({"mode":previous["mode"]}))
                        .context(format!("保存运行模式失败且恢复失败：{error:#}"))?;
                    return Err(error);
                }
                self.mode_override = Some(mode.to_owned());
            }
            "proxy-select" => {
                let group = route_segment(params["group"].as_str().context("缺少策略组")?)?;
                let name = params["name"].as_str().context("缺少节点名称")?;
                let info = self.core_json(&format!("/group/{group}"))?;
                ensure!(selectable(&info), "此策略组自动选择节点，不支持手动指定");
                ensure!(
                    info["all"]
                        .as_array()
                        .is_some_and(|nodes| nodes.iter().any(|node| node == name)),
                    "该节点不属于此策略组"
                );
                self.cancel_deferred();
                self.api("PUT", &format!("/proxies/{group}"))
                    .send_json(json!({"name":name}))?;
            }
            "proxy-unfix" => {
                let group = route_segment(params["group"].as_str().context("缺少策略组")?)?;
                let info = self.core_json(&format!("/group/{group}"))?;
                ensure!(
                    matches!(info["type"].as_str(), Some("URLTest" | "Fallback")),
                    "此策略组不支持取消固定节点"
                );
                self.cancel_deferred();
                self.api("DELETE", &format!("/proxies/{group}")).call()?;
            }
            "proxy-delay" | "proxy-node-delay" => {
                let gate = self.deferred_gate.clone();
                let _slot = gate
                    .try_lock()
                    .map_err(|_| anyhow::anyhow!("另一个在线任务正在进行"))?;
                ensure!(
                    !self
                        .deferred_closed
                        .load(std::sync::atomic::Ordering::Acquire),
                    "客户端正在退出"
                );
                let query = self.prepare_delay_query(command, &params)?;
                return self.complete_delay(query.fetch()?);
            }
            "connection-close" => {
                let id = route_segment(params["id"].as_str().context("缺少连接标识")?)?;
                self.api("DELETE", &format!("/connections/{id}")).call()?;
            }
            "connections-close" => {
                self.api("DELETE", "/connections").call()?;
            }
            _ => anyhow::bail!("未知客户端操作"),
        }
        self.native_runtime()
    }

    fn restart_for_mode(&mut self, mode: &str, path: &std::path::Path) -> Result<()> {
        let previous = fs::read(path)?;
        let preview = self.preview;
        let candidate = if preview {
            self.prepare_preview(Some(mode))?
        } else {
            self.prepare(self.active_yaml(), self.port, Some(mode))?
        };
        candidate.persist(path)?;
        self.stop();
        let applied = (|| {
            self.launch_core(preview)?;
            ensure!(
                self.core_json("/configs")?["mode"] == mode,
                "Mihomo 未应用代理模式"
            );
            Ok(())
        })();
        if let Err(error) = applied {
            self.stop();
            let restored = atomic_write(path, &previous).and_then(|_| self.launch_core(preview));
            restored.context(format!("切换代理模式失败，恢复原模式也失败：{error:#}"))?;
            return Err(error);
        }
        self.mode_override = Some(mode.to_owned());
        self.start_error = None;
        Ok(())
    }
}
