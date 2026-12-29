use crate::{atomic_write, Engine};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path, time::Duration};

#[derive(Clone, Copy)]
struct Asset {
    id: &'static str,
    filename: &'static str,
    remote: &'static str,
}

const ASSETS: [Asset; 4] = [
    Asset {
        id: "geoip",
        filename: "GeoIP.dat",
        remote: "geoip.dat",
    },
    Asset {
        id: "geosite",
        filename: "GeoSite.dat",
        remote: "geosite.dat",
    },
    Asset {
        id: "country",
        filename: "Country.mmdb",
        remote: "country.mmdb",
    },
    Asset {
        id: "asn",
        filename: "GeoLite2-ASN.mmdb",
        remote: "GeoLite2-ASN.mmdb",
    },
];

const BASE_URL: &str = "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest";
const MAX_ASSET_SIZE: u64 = 32 * 1024 * 1024;

fn asset(id: &str) -> Result<Asset> {
    ASSETS
        .iter()
        .copied()
        .find(|asset| asset.id == id)
        .with_context(|| format!("未知 Geo 资源：{id}"))
}

fn path(dir: &Path, asset: Asset) -> std::path::PathBuf {
    dir.join(asset.filename)
}

fn read_response(response: ureq::Response) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_ASSET_SIZE + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_ASSET_SIZE, "Geo 资源超过大小限制");
    Ok(bytes)
}

fn checksum(text: &str) -> Result<&str> {
    let value = text.split_whitespace().next().context("Geo 校验文件为空")?;
    ensure!(
        value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "Geo 校验值无效"
    );
    Ok(value)
}

pub fn install_geo_resources(source: &Path, target: &Path) -> Result<()> {
    if !source.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(target)?;
    for asset in ASSETS {
        let destination = path(target, asset);
        if destination.is_file() && fs::metadata(&destination)?.len() > 0 {
            continue;
        }
        let bundled = path(source, asset);
        if !bundled.is_file() {
            continue;
        }
        let bytes = fs::read(bundled)?;
        ensure!(!bytes.is_empty(), "内置 Geo 资源为空：{}", asset.filename);
        atomic_write(&destination, &bytes)?;
    }
    Ok(())
}

impl Engine {
    pub(crate) fn geo_read(&self) -> Result<Value> {
        let resources = ASSETS
            .into_iter()
            .map(|asset| {
                let metadata = fs::metadata(path(&self.dir, asset)).ok();
                json!({
                    "id": asset.id,
                    "file": asset.filename,
                    "present": metadata.as_ref().is_some_and(|metadata| metadata.is_file() && metadata.len() > 0),
                    "size": metadata.as_ref().filter(|metadata| metadata.is_file()).map(|metadata| metadata.len()),
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({"resources": resources}))
    }

    pub(crate) fn geo_update(&mut self, id: Option<&str>) -> Result<Value> {
        let selected = match id {
            Some(id) => vec![asset(id)?],
            None => ASSETS.to_vec(),
        };
        let mut previous = Vec::with_capacity(selected.len());
        let mut downloaded = Vec::with_capacity(selected.len());
        for asset in selected {
            let destination = path(&self.dir, asset);
            let old = match fs::read(&destination) {
                Ok(bytes) => Some(bytes),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.into()),
            };
            let base = format!("{BASE_URL}/{}", asset.remote);
            let expected = checksum(
                &self
                    .download(&format!("{base}.sha256sum"))?
                    .set("User-Agent", "relay-client")
                    .timeout(Duration::from_secs(30))
                    .call()?
                    .into_string()?,
            )?
            .to_owned();
            let bytes = read_response(
                self.download(&base)?
                    .set("User-Agent", "relay-client")
                    .timeout(Duration::from_secs(180))
                    .call()?,
            )?;
            ensure!(
                format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(&expected),
                "Geo 资源校验失败：{}",
                asset.filename
            );
            previous.push((asset, old));
            downloaded.push((asset, bytes));
        }

        let was_running = self.running();
        let applied = (|| -> Result<()> {
            if was_running {
                self.stop();
            }
            for (asset, bytes) in &downloaded {
                atomic_write(&path(&self.dir, *asset), bytes)?;
            }
            if was_running {
                self.start()?;
            }
            Ok(())
        })();
        if let Err(error) = applied {
            let rollback = (|| -> Result<()> {
                for (asset, old) in &previous {
                    let destination = path(&self.dir, *asset);
                    match old {
                        Some(bytes) => atomic_write(&destination, bytes)?,
                        None => match fs::remove_file(destination) {
                            Ok(()) => (),
                            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                            Err(error) => return Err(error.into()),
                        },
                    }
                }
                Ok(())
            })();
            if let Err(rollback_error) = rollback {
                return Err(error).context(format!("Geo 更新失败且回滚失败：{rollback_error:#}"));
            }
            if was_running {
                self.start()
                    .context(format!("Geo 更新失败且核心恢复失败：{error:#}"))?;
            }
            return Err(error);
        }
        self.geo_read()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_names_match_mihomo_defaults() {
        assert_eq!(ASSETS[0].filename, "GeoIP.dat");
        assert_eq!(ASSETS[1].filename, "GeoSite.dat");
        assert_eq!(ASSETS[2].filename, "Country.mmdb");
        assert_eq!(ASSETS[3].filename, "GeoLite2-ASN.mmdb");
    }

    #[test]
    fn parses_sha256_sidecar() {
        let digest = "a".repeat(64);
        assert_eq!(checksum(&format!("{digest}  geoip.dat\n")).unwrap(), digest);
        assert!(checksum("bad").is_err());
    }

    #[test]
    fn copies_bundled_resources_without_replacing_existing_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("bundle");
        let target = root.path().join("data");
        fs::create_dir(&source)?;
        fs::create_dir(&target)?;
        fs::write(source.join("GeoIP.dat"), b"bundled")?;
        fs::write(source.join("GeoSite.dat"), b"bundled geosite")?;
        fs::write(target.join("GeoSite.dat"), b"user")?;

        install_geo_resources(&source, &target)?;

        assert_eq!(fs::read(target.join("GeoIP.dat"))?, b"bundled");
        assert_eq!(fs::read(target.join("GeoSite.dat"))?, b"user");
        Ok(())
    }
}
