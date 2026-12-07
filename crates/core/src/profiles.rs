use crate::{atomic_write, Engine};
use anyhow::{anyhow, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, io::Read, path::Path, time::Duration};
use uuid::Uuid;

pub(crate) const YAML_LIMIT: usize = 4_194_304;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Profile {
    id: Uuid,
    revision: Uuid,
    name: String,
    pub yaml: String,
    pub subscription: String,
}

impl Profile {
    fn new(name: String, yaml: String, subscription: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            revision: Uuid::new_v4(),
            name,
            yaml,
            subscription,
        }
    }

    fn set_yaml(&mut self, yaml: String) {
        self.yaml = yaml;
        self.revision = Uuid::new_v4();
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Profiles {
    pub active: Option<Profile>,
    items: Vec<Profile>,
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
                    "active": active.is_some(),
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
    fn download_yaml(&mut self, url: &str) -> Result<String> {
        let parsed = url::Url::parse(url).ok();
        ensure!(
            parsed.is_some_and(|url| matches!(url.scheme(), "https" | "http") && url.has_host()),
            "请输入 HTTP(S) 订阅链接"
        );
        let mut yaml = String::new();
        self.download(url)?
            .set("User-Agent", "clash.meta/relay")
            .timeout(Duration::from_secs(45))
            .call()
            .map_err(|_| anyhow!("订阅下载失败，请检查地址和网络"))?
            .into_reader()
            .take((YAML_LIMIT + 1) as u64)
            .read_to_string(&mut yaml)?;
        ensure!(yaml.len() <= YAML_LIMIT, "订阅超过 4 MiB");
        ensure!(!yaml.trim().is_empty(), "订阅内容为空");
        Ok(yaml)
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
            next.active = Some(item.clone());
            return self.activate(next);
        }
        let profile = Profile::new("同步配置".into(), yaml, subscription);
        next.items.push(profile.clone());
        next.active = Some(profile);
        self.activate(next)
    }

    pub(crate) fn profile_action(&mut self, action: &str, body: Value) -> Result<Value> {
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
                let name = body["name"].as_str().context("缺少配置名称")?.trim();
                ensure!(
                    !name.is_empty() && name.chars().count() <= 100,
                    "请输入 1–100 个字符的名称"
                );
                let (yaml, subscription) = match body["source"].as_str() {
                    Some("subscription") => {
                        let url = body["url"].as_str().context("缺少订阅地址")?.trim();
                        (self.download_yaml(url)?, url.to_owned())
                    }
                    Some("local") => (read_yaml(&body)?, String::new()),
                    _ => anyhow::bail!("请选择订阅或本地文件"),
                };
                next.items
                    .push(Profile::new(name.into(), yaml, subscription));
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
                let yaml = self.download_yaml(&item.subscription)?;
                item.set_yaml(yaml);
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
