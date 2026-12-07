use super::{atomic_write, profiles::YAML_LIMIT, Engine};
use anyhow::{anyhow, bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path, time::Duration};
use url::Url;

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Provider {
    S3,
    Webdav,
}

#[derive(Serialize, Deserialize)]
struct Destination {
    provider: Provider,
    endpoint: String,
    #[serde(default)]
    region: String,
    #[serde(default)]
    bucket: String,
    #[serde(default)]
    key: String,
    account: String,
    #[serde(default)]
    secret: String,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    destination: Destination,
    baseline: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    version: u8,
    yaml: String,
    subscription: String,
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

impl Saved {
    fn read(path: &Path) -> Result<Option<Self>> {
        match fs::read(path) {
            Ok(bytes) => Ok(Some(
                serde_json::from_slice(&bytes).context("无法读取同步设置")?,
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    fn save(&self, path: &Path) -> Result<()> {
        atomic_write(path, &serde_json::to_vec(self)?)
    }
}

impl Destination {
    fn identity(&self) -> Value {
        json!({"provider":self.provider,"endpoint":self.endpoint,"region":self.region,
            "bucket":self.bucket,"key":self.key,"account":self.account})
    }
    fn url(&self) -> Result<Url> {
        let url = Url::parse(self.endpoint.trim()).context("服务地址无效")?;
        ensure!(
            matches!(url.scheme(), "http" | "https")
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "请填写不含账号、查询参数或片段的 HTTP(S) 地址"
        );
        match self.provider {
            Provider::S3 => ensure!(
                !self.region.is_empty()
                    && !self.bucket.is_empty()
                    && !self.bucket.contains('/')
                    && !self.key.trim_matches('/').is_empty()
                    && !self.account.is_empty()
                    && !self.secret.is_empty(),
                "请填写 S3 区域、桶、对象路径和密钥"
            ),
            Provider::Webdav => ensure!(!url.path().ends_with('/'), "WebDAV 地址应含远端文件名"),
        }
        Ok(url)
    }

    fn request(
        &self,
        method: &str,
        condition: Option<(&str, &str)>,
        parent: bool,
    ) -> Result<ureq::Request> {
        let url = self.url()?;
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(40))
            .build();
        let mut request = match self.provider {
            Provider::Webdav => {
                let target = if parent { url.join(".")? } else { url };
                let mut req = agent.request(method, target.as_str());
                if !self.account.is_empty() {
                    req = req.set(
                        "Authorization",
                        &format!(
                            "Basic {}",
                            STANDARD.encode(format!("{}:{}", self.account, self.secret))
                        ),
                    );
                }
                req.set("Depth", "0")
            }
            Provider::S3 => {
                let bucket = Bucket::new(
                    url,
                    UrlStyle::Path,
                    self.bucket.clone(),
                    self.region.clone(),
                )?;
                let credentials = Credentials::new(&self.account, &self.secret);
                let auth = Some(&credentials);
                let key = self.key.trim_start_matches('/');
                let expiry = Duration::from_secs(120);
                let signed = match method {
                    "HEAD" => bucket.head_bucket(auth).sign(expiry),
                    "GET" => bucket.get_object(auth, key).sign(expiry),
                    "PUT" => {
                        let mut action = bucket.put_object(auth, key);
                        if let Some((name, value)) = condition {
                            action.headers_mut().insert(name, value);
                        }
                        action.sign(expiry)
                    }
                    _ => bail!("不支持的 S3 操作"),
                };
                agent.request(method, signed.as_str())
            }
        };
        if let Some((name, value)) = condition {
            request = request.set(name, value);
        }
        Ok(request)
    }
}

fn checked(result: Result<ureq::Response, ureq::Error>) -> Result<ureq::Response> {
    match result {
        Ok(response) if (200..300).contains(&response.status()) => Ok(response),
        Err(ureq::Error::Status(409 | 412, _)) => bail!("远端文件刚发生变化，请重新比较后再同步"),
        Err(ureq::Error::Status(code, _)) => {
            bail!("存储服务返回 HTTP {code}，请检查地址、权限和凭据")
        }
        Ok(response) => bail!(
            "存储服务返回 HTTP {}，请使用最终服务地址",
            response.status()
        ),
        Err(ureq::Error::Transport(error)) => Err(anyhow!("无法连接存储服务（{}）", error.kind())),
    }
}

impl Engine {
    pub(super) fn sync(&mut self, operation: &str, body: Value) -> Result<Value> {
        let path = self.dir.join("sync.json");
        let saved = Saved::read(&path)?;
        if operation == "settings" {
            return Ok(
                json!({"destination":saved.as_ref().map(|s|s.destination.identity()),
                "hasSecret":saved.as_ref().is_some_and(|s|!s.destination.secret.is_empty())}),
            );
        }
        if operation == "configure" {
            let mut destination: Destination = serde_json::from_value(body)?;
            let same = saved
                .as_ref()
                .filter(|s| s.destination.identity() == destination.identity());
            if destination.secret.is_empty() {
                if let Some(previous) = same {
                    destination.secret.clone_from(&previous.destination.secret);
                }
            }
            destination.url()?;
            Saved {
                destination,
                baseline: same.and_then(|s| s.baseline.clone()),
            }
            .save(&path)?;
            return Ok(json!({}));
        }
        let mut saved = saved.context("请先保存同步设置")?;
        let destination = &saved.destination;
        if operation == "test" {
            let method = match destination.provider {
                Provider::Webdav => "PROPFIND",
                Provider::S3 => "HEAD",
            };
            checked(destination.request(method, None, true)?.call())?;
            return Ok(json!({}));
        }
        ensure!(matches!(operation, "upload" | "pull"), "未知同步操作");
        if operation == "upload" {
            ensure!(self.configured(), "请先启用要上传的配置");
        }
        let local = Snapshot {
            version: 1,
            yaml: self.active_yaml().to_owned(),
            subscription: self
                .profiles
                .active
                .as_ref()
                .map(|item| item.subscription.clone())
                .unwrap_or_default(),
        };
        let local_bytes = serde_json::to_vec(&local)?;
        let local_hash = digest(&local_bytes);
        let response = destination.request("GET", None, false)?.call();
        let remote = match response {
            Err(ureq::Error::Status(404, _)) => None,
            result => {
                let response = checked(result)?;
                let etag = response.header("ETag").map(str::to_owned);
                let mut bytes = Vec::new();
                response
                    .into_reader()
                    .take(26_000_001)
                    .read_to_end(&mut bytes)?;
                ensure!(bytes.len() <= 26_000_000, "远端文件过大");
                Some((bytes, etag))
            }
        };
        let remote_hash = remote.as_ref().map(|(bytes, _)| digest(bytes));
        let confirmed = body["confirm"].as_str();
        let revision = digest(
            format!(
                "{operation}:{local_hash}:{}",
                remote_hash.as_deref().unwrap_or("")
            )
            .as_bytes(),
        );
        let differs = remote_hash.as_ref() != Some(&local_hash);
        match operation {
            "upload" if differs => {
                if remote.is_some() && remote_hash != saved.baseline && confirmed != Some(&revision)
                {
                    return Ok(
                        json!({"conflict":"远端已有其他版本。用本机已应用配置覆盖远端？","revision":revision}),
                    );
                }
                let condition = match &remote {
                    None => ("if-none-match", "*"),
                    Some((_, tag)) => (
                        "if-match",
                        tag.as_deref()
                            .filter(|v| v.starts_with('"'))
                            .context("服务未返回强 ETag，无法安全覆盖远端文件")?,
                    ),
                };
                checked(
                    destination
                        .request("PUT", Some(condition), false)?
                        .set("Content-Type", "application/json")
                        .send_bytes(&local_bytes),
                )?;
                saved.baseline = Some(local_hash);
            }
            "pull" => {
                let (bytes, _) = remote.context("远端尚无配置，请先在来源设备上传")?;
                if differs
                    && self.configured()
                    && Some(&local_hash) != saved.baseline.as_ref()
                    && confirmed != Some(&revision)
                {
                    return Ok(
                        json!({"conflict":"本机已有其他配置。用远端版本替换并应用？","revision":revision}),
                    );
                }
                let snapshot: Snapshot =
                    serde_json::from_slice(&bytes).context("远端文件不是 Relay 配置")?;
                ensure!(
                    snapshot.version == 1 && snapshot.yaml.len() <= YAML_LIMIT,
                    "远端配置版本或大小不受支持"
                );
                if differs || !self.configured() {
                    self.apply_sync(snapshot.yaml, snapshot.subscription)?;
                }
                saved.baseline = remote_hash;
            }
            _ => saved.baseline = Some(local_hash),
        }
        saved.save(&path)?;
        Ok(json!({}))
    }
}
