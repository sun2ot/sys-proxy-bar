use crate::{DownloadPlan, Engine};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;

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

fn stage_copy(mut source: impl Read, dir: &Path) -> Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(dir)?;
    std::io::copy(&mut source, &mut file)?;
    file.as_file().sync_all()?;
    Ok(file)
}

fn stage_verified(source: impl Read, expected: &str, dir: &Path) -> Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(dir)?;
    let mut source = source.take(MAX_ASSET_SIZE + 1);
    let mut digest = Sha256::new();
    let mut size = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let bytes = source.read(&mut buffer)?;
        if bytes == 0 {
            break;
        }
        size += bytes as u64;
        ensure!(size <= MAX_ASSET_SIZE, "Geo 资源超过大小限制");
        digest.update(&buffer[..bytes]);
        file.write_all(&buffer[..bytes])?;
    }
    ensure!(size > 0, "Geo 资源为空");
    ensure!(
        format!("{:x}", digest.finalize()).eq_ignore_ascii_case(expected),
        "Geo 资源校验失败"
    );
    file.as_file().sync_all()?;
    Ok(file)
}

fn read_checksum(response: impl Read) -> Result<String> {
    let mut text = String::new();
    response.take(4097).read_to_string(&mut text)?;
    ensure!(text.len() <= 4096, "Geo 校验文件超过大小限制");
    Ok(checksum(&text)?.to_owned())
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
        let bundled = fs::File::open(bundled)?;
        ensure!(
            bundled.metadata()?.len() > 0,
            "内置 Geo 资源为空：{}",
            asset.filename
        );
        stage_copy(bundled, target)?.persist(destination)?;
    }
    Ok(())
}

pub(super) struct GeoDownload {
    selected: Vec<Asset>,
    dir: PathBuf,
}

pub(super) struct StagedGeo(Vec<(Asset, NamedTempFile)>);

impl GeoDownload {
    pub(super) fn fetch(self, plan: &DownloadPlan) -> Result<StagedGeo> {
        let mut downloaded = Vec::with_capacity(self.selected.len());
        for asset in self.selected {
            let base = format!("{BASE_URL}/{}", asset.remote);
            let response = plan.fetch(
                &format!("{base}.sha256sum"),
                "relay-client",
                Duration::from_secs(30),
            )?;
            let expected = read_checksum(plan.reader(response.into_reader()))?;
            let response = plan.fetch(&base, "relay-client", Duration::from_secs(180))?;
            let file = stage_verified(plan.reader(response.into_reader()), &expected, &self.dir)
                .with_context(|| format!("Geo 资源更新失败：{}", asset.filename))?;
            downloaded.push((asset, file));
        }
        Ok(StagedGeo(downloaded))
    }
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

    pub(super) fn prepare_geo_download(&self, id: Option<&str>) -> Result<GeoDownload> {
        let selected = match id {
            Some(id) => vec![asset(id)?],
            None => ASSETS.to_vec(),
        };
        Ok(GeoDownload {
            selected,
            dir: self.dir.clone(),
        })
    }

    pub(crate) fn geo_update(&mut self, id: Option<&str>) -> Result<Value> {
        let gate = self.deferred_gate.clone();
        let _slot = gate
            .try_lock()
            .map_err(|_| anyhow::anyhow!("另一个在线任务正在进行"))?;
        let pending = self.prepare_geo_download(id)?;
        let plan = self.download_plan()?;
        let downloaded = pending.fetch(&plan)?;
        self.validate_download(&plan)?;
        self.commit_geo_download(downloaded)
    }

    pub(super) fn commit_geo_download(&mut self, downloaded: StagedGeo) -> Result<Value> {
        let mut previous = Vec::with_capacity(downloaded.0.len());
        // Capture the immediately preceding resource set, only after all downloads
        // have succeeded and the calling route has been revalidated.
        for (asset, _) in &downloaded.0 {
            let destination = path(&self.dir, *asset);
            let old = match fs::File::open(&destination) {
                Ok(file) => Some(stage_copy(file, &self.dir)?),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.into()),
            };
            previous.push((*asset, old));
        }
        let was_running = self.running();
        let applied = (|| -> Result<()> {
            if was_running {
                self.stop();
            }
            for (asset, file) in downloaded.0 {
                file.persist(path(&self.dir, asset))?;
            }
            if was_running {
                self.start()?;
            }
            Ok(())
        })();
        if let Err(error) = applied {
            let rollback = (|| -> Result<()> {
                for (asset, old) in previous {
                    let destination = path(&self.dir, asset);
                    match old {
                        Some(file) => {
                            file.persist(destination)?;
                        }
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
    fn stages_large_verified_streams_and_rejects_invalid_or_oversized_data() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let length = 2 * 1024 * 1024;
        let digest = format!("{:x}", Sha256::digest(vec![0x42; length]));
        let file = stage_verified(
            std::io::repeat(0x42).take(length as u64),
            &digest,
            dir.path(),
        )?;
        assert_eq!(file.as_file().metadata()?.len(), length as u64);
        assert!(
            stage_verified(std::io::repeat(0x42).take(length as u64), "bad", dir.path()).is_err()
        );
        assert!(stage_verified(
            std::io::repeat(0).take(MAX_ASSET_SIZE + 1),
            &digest,
            dir.path()
        )
        .is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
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
