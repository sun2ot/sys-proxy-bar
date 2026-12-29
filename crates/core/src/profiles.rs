use crate::{atomic_write, Engine};
use anyhow::{anyhow, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub(crate) const YAML_LIMIT: usize = 4_194_304;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Profile {
    pub(crate) id: Uuid,
    pub(crate) revision: Uuid,
    name: String,
    pub yaml: String,
    pub subscription: String,
    #[serde(default)]
    updated_at: Option<u64>,
    #[serde(default)]
    pub(crate) rules_override: crate::rules::RuleOverride,
    #[serde(default)]
    pub(crate) rules_revision: Option<Uuid>,
    #[serde(default)]
    usage: Option<SubscriptionUsage>,
}

#[derive(Clone, Serialize, Deserialize, Default)]
struct SubscriptionUsage {
    upload: Option<u64>,
    download: Option<u64>,
    total: Option<u64>,
    expire: Option<u64>,
}

impl SubscriptionUsage {
    fn parse(header: &str) -> Option<Self> {
        let mut usage = Self::default();
        for field in header.split(';') {
            let Some((key, value)) = field.trim().split_once('=') else {
                continue;
            };
            let value = value.trim().parse::<u64>().ok();
            match key.trim().to_ascii_lowercase().as_str() {
                "upload" => usage.upload = value,
                "download" => usage.download = value,
                "total" => usage.total = value,
                "expire" => usage.expire = value.filter(|value| *value > 0),
                _ => (),
            }
        }
        (usage.upload.is_some()
            || usage.download.is_some()
            || usage.total.is_some()
            || usage.expire.is_some())
        .then_some(usage)
    }
}

fn timestamp() -> Option<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|time| time.as_secs())
}

fn profile_name(body: &Value) -> Result<&str> {
    let name = body["name"].as_str().context("缺少配置名称")?.trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 100,
        "请输入 1–100 个字符的名称"
    );
    Ok(name)
}

impl Profile {
    fn new(name: String, yaml: String, subscription: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            revision: Uuid::new_v4(),
            name,
            yaml,
            subscription,
            updated_at: timestamp(),
            rules_override: Default::default(),
            rules_revision: None,
            usage: None,
        }
    }

    fn set_yaml(&mut self, yaml: String) {
        self.yaml = yaml;
        self.revision = Uuid::new_v4();
        self.updated_at = timestamp();
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Profiles {
    pub active: Option<Profile>,
    pub(crate) items: Vec<Profile>,
}

impl Profiles {
    pub fn open(dir: &Path) -> Result<Self> {
        let library = dir.join("profiles.json");
        match fs::read(&library) {
            Ok(bytes) => return serde_json::from_slice(&bytes).context("无法读取配置库"),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
            Err(err) => return Err(err.into()),
        }
        #[derive(Deserialize)]
        struct Legacy {
            yaml: String,
            subscription: String,
            configured: bool,
        }
        let legacy: Legacy = match fs::read(dir.join("profile.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("无法读取旧版配置")?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    active: None,
                    items: Vec::new(),
                });
            }
            Err(err) => return Err(err.into()),
        };
        let profile = Profile::new("原有配置".into(), legacy.yaml, legacy.subscription);
        let store = Self {
            active: legacy.configured.then(|| profile.clone()),
            items: vec![profile],
        };
        atomic_write(&library, &serde_json::to_vec(&store)?)?;
        Ok(store)
    }

    pub fn summary(&self) -> Vec<Value> {
        self.items
            .iter()
            .map(|item| {
                let active = self.active.as_ref().filter(|active| active.id == item.id);
                json!({
                    "id": item.id, "name": item.name, "remote": !item.subscription.is_empty(),
                    "active": active.is_some(), "updatedAt": item.updated_at, "usage": item.usage,
                    "draft": active.is_some_and(|active| item.yaml != active.yaml || item.subscription != active.subscription)
                })
            })
            .collect()
    }

    fn index(&self, body: &Value) -> Result<usize> {
        let id = Uuid::parse_str(body["id"].as_str().context("缺少配置标识")?)?;
        self.items
            .iter()
            .position(|item| item.id == id)
            .context("找不到这份配置")
    }
}

fn read_yaml(body: &Value) -> Result<String> {
    let yaml = body["yaml"].as_str().context("缺少 YAML 配置")?;
    ensure!(!yaml.trim().is_empty(), "配置内容为空");
    ensure!(yaml.len() <= YAML_LIMIT, "配置超过 4 MiB");
    Ok(yaml.into())
}

impl Engine {
    fn download_yaml(&mut self, url: &str) -> Result<(String, Option<SubscriptionUsage>)> {
        let parsed = url::Url::parse(url).ok();
        ensure!(
            parsed.is_some_and(|url| matches!(url.scheme(), "https" | "http") && url.has_host()),
            "请输入 HTTP(S) 订阅链接"
        );
        let mut yaml = String::new();
        let response = self
            .download(url)?
            .set("User-Agent", "clash.meta/relay")
            .timeout(Duration::from_secs(45))
            .call()
            .map_err(|_| anyhow!("订阅下载失败，请检查地址和网络"))?;
        let usage = response
            .header("subscription-userinfo")
            .and_then(SubscriptionUsage::parse);
        response
            .into_reader()
            .take((YAML_LIMIT + 1) as u64)
            .read_to_string(&mut yaml)?;
        ensure!(yaml.len() <= YAML_LIMIT, "订阅超过 4 MiB");
        ensure!(!yaml.trim().is_empty(), "订阅内容为空");
        Ok((yaml, usage))
    }

    pub(crate) fn apply_sync(&mut self, yaml: String, subscription: String) -> Result<()> {
        let mut next = self.profiles.clone();
        let current = next.active.as_ref().and_then(|active| {
            next.items.iter_mut().find(|item| {
                item.id == active.id
                    && item.yaml == active.yaml
                    && item.subscription == active.subscription
            })
        });
        if let Some(item) = current {
            item.set_yaml(yaml);
            item.subscription = subscription;
            item.usage = None;
            next.active = Some(item.clone());
            return self.activate(next);
        }
        let profile = Profile::new("同步配置".into(), yaml, subscription);
        next.items.push(profile.clone());
        next.active = Some(profile);
        self.activate(next)
    }

    fn tool_config(&self) -> Result<Value> {
        let active = self.profiles.active.as_ref().context("请先选择配置")?;
        let item = self
            .profiles
            .items
            .iter()
            .find(|item| item.id == active.id)
            .context("找不到这份配置")?;
        let doc = serde_yaml::Value::Mapping(crate::config::parse_mapping(&active.yaml)?);
        let dns = &doc["dns"];
        Ok(json!({
            "id":item.id, "revision":item.revision,
            "dnsEnabled":dns["enable"].as_bool().unwrap_or(false),
            "dnsRequired":self.tun,
            "dnsMode":dns["enhanced-mode"].as_str().unwrap_or("fake-ip"),
            "nameserver":dns["nameserver"].as_sequence().map(|values| values.iter().filter_map(|value| value.as_str()).collect::<Vec<_>>()).unwrap_or_default(),
            "ipv6":doc["ipv6"].as_bool().unwrap_or(false),
            "logLevel":doc["log-level"].as_str().unwrap_or("info")
        }))
    }

    fn save_tool_config(&mut self, body: Value) -> Result<Value> {
        let mut next = self.profiles.clone();
        let active = next.active.as_ref().context("请先选择配置")?;
        let index = next.index(&body)?;
        let item = &mut next.items[index];
        ensure!(
            active.id == item.id
                && active.yaml == item.yaml
                && active.subscription == item.subscription
                && body["revision"]
                    .as_str()
                    .is_some_and(|revision| revision == item.revision.to_string()),
            "当前配置已改变或有未启用的修改，请重新打开设置"
        );
        let mut doc: serde_yaml::Value = serde_yaml::from_str(&item.yaml)?;
        let mapping = doc.as_mapping_mut().context("配置应为映射")?;
        if let Some(enabled) = body["ipv6"].as_bool() {
            mapping.insert("ipv6".into(), enabled.into());
        }
        if let Some(level) = body["logLevel"].as_str() {
            ensure!(
                matches!(level, "debug" | "info" | "warning" | "error" | "silent"),
                "日志级别无效"
            );
            mapping.insert("log-level".into(), level.into());
        }
        if body.get("dnsEnabled").is_some()
            || body.get("dnsMode").is_some()
            || body.get("nameserver").is_some()
        {
            let dns = mapping
                .entry("dns".into())
                .or_insert_with(|| serde_yaml::Value::Mapping(serde_yaml::Mapping::new()))
                .as_mapping_mut()
                .context("DNS 配置应为映射")?;
            if let Some(enabled) = body["dnsEnabled"].as_bool() {
                ensure!(enabled || !self.tun, "TUN 使用 DNS 劫持，不能禁用 DNS");
                dns.insert("enable".into(), enabled.into());
            }
            if let Some(mode) = body["dnsMode"].as_str() {
                ensure!(matches!(mode, "fake-ip" | "redir-host"), "DNS 模式无效");
                dns.insert("enhanced-mode".into(), mode.into());
            }
            if let Some(values) = body["nameserver"].as_array() {
                ensure!(
                    !values.is_empty()
                        && values.len() <= 32
                        && values.iter().all(|v| v
                            .as_str()
                            .is_some_and(|s| !s.trim().is_empty() && s.len() < 2048)),
                    "请输入 1–32 个 DNS 服务器"
                );
                dns.insert("nameserver".into(), serde_yaml::to_value(values)?);
            }
        }
        let yaml = serde_yaml::to_string(&doc)?;
        item.set_yaml(yaml);
        next.active = Some(item.clone());
        self.activate_with_mode(next, self.mode_override.clone())?;
        self.tool_config()
    }

    pub(crate) fn profile_action(&mut self, action: &str, body: Value) -> Result<Value> {
        if action == "profile-tool-read" {
            return self.tool_config();
        }
        if action == "profile-tool-save" {
            return self.save_tool_config(body);
        }

        if action == "profile-read" {
            return Ok(serde_json::to_value(
                &self.profiles.items[self.profiles.index(&body)?],
            )?);
        }
        let mut next = self.profiles.clone();
        match action {
            "profile-activate" => {
                next.active = Some(next.items[next.index(&body)?].clone());
                self.activate(next)?;
                return Ok(self.status());
            }
            "profile-create" => {
                let name = profile_name(&body)?;
                let (yaml, subscription, usage) = match body["source"].as_str() {
                    Some("subscription") => {
                        let url = body["url"].as_str().context("缺少订阅地址")?.trim();
                        {
                            let (yaml, usage) = self.download_yaml(url)?;
                            (yaml, url.to_owned(), usage)
                        }
                    }
                    Some("local") => (read_yaml(&body)?, String::new(), None),
                    _ => anyhow::bail!("请选择订阅或本地文件"),
                };
                let mut profile = Profile::new(name.into(), yaml, subscription);
                profile.usage = usage;
                next.items.push(profile);
            }
            "profile-delete" => {
                let index = next.index(&body)?;
                ensure!(
                    !next
                        .active
                        .as_ref()
                        .is_some_and(|active| active.id == next.items[index].id),
                    "请启用其他配置后再删除"
                );
                next.items.remove(index);
            }
            "profile-refresh" => {
                let index = next.index(&body)?;
                let item = &mut next.items[index];
                ensure!(!item.subscription.is_empty(), "本地配置没有订阅地址");
                let (yaml, usage) = self.download_yaml(&item.subscription)?;
                item.set_yaml(yaml);
                item.usage = usage;
            }
            "profile-meta-save" => {
                let index = next.index(&body)?;
                let item = &mut next.items[index];
                let revision = Uuid::parse_str(body["revision"].as_str().context("缺少配置版本")?)?;
                ensure!(
                    revision == item.revision,
                    "配置已在其他页面修改，请重新打开编辑器"
                );
                let name = profile_name(&body)?;
                let url = body["subscription"]
                    .as_str()
                    .unwrap_or(&item.subscription)
                    .trim()
                    .to_owned();
                if !item.subscription.is_empty() && url != item.subscription {
                    let (yaml, usage) = self.download_yaml(&url)?;
                    item.set_yaml(yaml);
                    item.subscription = url;
                    item.usage = usage;
                }
                item.name = name.into();
                item.revision = Uuid::new_v4();
                if let Some(active) = next.active.as_mut().filter(|active| active.id == item.id) {
                    active.name.clone_from(&item.name);
                }
            }
            "profile-reorder" => {
                let ids: Vec<Uuid> =
                    serde_json::from_value(body["ids"].clone()).context("缺少配置顺序")?;
                ensure!(ids.len() == next.items.len(), "配置列表已改变，请重新排序");
                let mut reordered = Vec::with_capacity(ids.len());
                for id in ids {
                    let index = next
                        .items
                        .iter()
                        .position(|item| item.id == id)
                        .context("配置列表已改变，请重新排序")?;
                    reordered.push(next.items.remove(index));
                }
                next.items = reordered;
            }
            "profile-save" => {
                let index = next.index(&body)?;
                let item = &mut next.items[index];
                let revision = Uuid::parse_str(body["revision"].as_str().context("缺少配置版本")?)?;
                ensure!(
                    revision == item.revision,
                    "配置已在其他页面修改，请重新打开编辑器"
                );
                item.set_yaml(read_yaml(&body)?);
                let saved = serde_json::to_value(item)?;
                self.save_profiles(next)?;
                return Ok(saved);
            }
            _ => anyhow::bail!("未知配置操作"),
        }
        self.save_profiles(next)?;
        Ok(self.status())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "linux")]
    fn native_tool_config_validates_and_applies_active_profile() -> Result<()> {
        let seed = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/components/linux");
        let binary = seed.join("mihomo");
        if !binary.is_file() {
            return Ok(());
        }
        let data = tempfile::tempdir()?;
        let mut engine = Engine::open(data.path().into(), binary.canonicalize()?)?;
        let state = engine.native_command("profile-create", json!({
            "name":"Test", "source":"local",
            "yaml":"mode: rule\nrules: ['MATCH,DIRECT']\ndns:\n  enable: false\n  enhanced-mode: redir-host\n  nameserver: ['1.1.1.1']\n"
        }))?;
        let id = &state["profiles"][0]["id"];
        engine.native_command("profile-activate", json!({"id":id}))?;
        engine.native_command("mode-set", json!({"mode":"global"}))?;
        let config = engine.native_command("profile-tool-read", json!({}))?;
        assert_eq!(config["dnsEnabled"], false);
        assert_eq!(config["dnsMode"], "redir-host");
        let applied = engine.native_command("profile-tool-save", json!({
            "id":id,"revision":config["revision"],"logLevel":"warning","dnsMode":"fake-ip","nameserver":["9.9.9.9"]
        }))?;
        assert_eq!(applied["logLevel"], "warning");
        assert_eq!(applied["dnsMode"], "fake-ip");
        assert_eq!(applied["nameserver"], json!(["9.9.9.9"]));
        let runtime: serde_yaml::Value =
            serde_yaml::from_str(&fs::read_to_string(data.path().join("runtime.yaml"))?)?;
        assert_eq!(runtime["mode"], "global");
        assert_eq!(
            engine.native_command("runtime", json!({}))?["mode"],
            "global"
        );
        assert_eq!(runtime["log-level"], "warning");
        assert_eq!(runtime["dns"]["enhanced-mode"], "fake-ip");
        assert!(engine
            .native_command(
                "profile-tool-save",
                json!({"id":id,"revision":config["revision"],"dnsMode":"redir-host"})
            )
            .is_err());
        assert!(engine
            .native_command(
                "profile-tool-save",
                json!({"id":id,"revision":applied["revision"],"dnsMode":"unsupported"})
            )
            .is_err());
        assert_eq!(
            engine.native_command("profile-tool-read", json!({}))?,
            applied
        );
        Ok(())
    }

    #[test]
    fn native_profile_metadata_does_not_expose_url_and_reorders_persistently() -> Result<()> {
        let data = tempfile::tempdir()?;
        let feed = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let subscription = format!("http://{}/secret-fixture", feed.server_addr());
        let replacement = format!("http://{}/new-fixture", feed.server_addr());
        let producer = std::thread::spawn(move || {
            for payload in ["mode: rule\n", "# updated\nmode: rule\n"] {
                let info = tiny_http::Header::from_bytes(
                    "Subscription-Userinfo",
                    "upload=1024; download=2048; total=1048576; expire=1893456000",
                )
                .unwrap();
                feed.recv()
                    .unwrap()
                    .respond(tiny_http::Response::from_string(payload).with_header(info))
                    .unwrap();
            }
        });
        let mut engine = Engine::open(data.path().into(), "unused".into())?;
        let state = engine.native_command(
            "profile-create",
            json!({"name":"Remote","source":"subscription","url":subscription}),
        )?;
        let remote = &state["profiles"][0]["id"];
        assert!(!state.to_string().contains("secret-fixture"));
        assert_eq!(state["profiles"][0]["usage"]["download"], 2048);
        assert!(state["profiles"][0]["updatedAt"].as_u64().is_some());
        let state = engine.native_command(
            "profile-create",
            json!({"name":"Local","source":"local","yaml":"mode: rule"}),
        )?;
        let local = &state["profiles"][1]["id"];
        let original = engine.native_command("profile-read", json!({"id":remote}))?;
        let state = engine.native_command("profile-meta-save", json!({"id":remote,"revision":original["revision"],"name":"Renamed","subscription":replacement}))?;
        assert_eq!(state["profiles"][0]["name"], "Renamed");
        assert!(!state.to_string().contains("new-fixture"));
        let read = engine.native_command("profile-read", json!({"id":remote}))?;
        assert_eq!(read["subscription"], replacement);
        assert!(read["yaml"].as_str().unwrap().starts_with("# updated"));
        assert!(engine
            .native_command(
                "profile-meta-save",
                json!({"id":remote,"revision":original["revision"],"name":"Stale"})
            )
            .is_err());
        assert!(engine
            .native_command("profile-reorder", json!({"ids":[remote,remote]}))
            .is_err());
        engine.native_command("profile-reorder", json!({"ids":[local,remote]}))?;
        drop(engine);
        let mut engine = Engine::open(data.path().into(), "unused".into())?;
        let state = engine.native_command("state", json!({}))?;
        assert_eq!(state["profiles"][0]["id"], *local);
        assert_eq!(state["profiles"][1]["id"], *remote);
        producer.join().unwrap();
        Ok(())
    }
}
