use super::*;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

pub fn active_binary(dir: &Path, seed: PathBuf) -> Result<PathBuf> {
    let marker = dir.join("core.current");
    if marker.exists() {
        let hash = fs::read_to_string(marker)?;
        ensure!(
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "核心版本记录无效"
        );
        return Ok(dir.join(format!("core-{hash}.exe")));
    }
    Ok(seed)
}

impl Engine {
    pub(super) fn update_binary(&mut self) -> Result<()> {
        #[derive(Deserialize)]
        struct Asset {
            name: String,
            browser_download_url: String,
            digest: String,
        }
        #[derive(Deserialize)]
        struct Release {
            tag_name: String,
            assets: Vec<Asset>,
        }
        let release: Release = self
            .download("https://api.github.com/repos/MetaCubeX/mihomo/releases/latest")?
            .set("User-Agent", "relay-client")
            .timeout(Duration::from_secs(30))
            .call()?
            .into_json()?;
        let name = format!("mihomo-windows-amd64-compatible-{}.zip", release.tag_name);
        let asset = release
            .assets
            .iter()
            .find(|a| a.name == name)
            .context("上游缺少 Windows x64 核心")?;
        let expected = asset
            .digest
            .strip_prefix("sha256:")
            .context("上游未提供 SHA-256")?;
        ensure!(
            expected.len() == 64 && expected.bytes().all(|b| b.is_ascii_hexdigit()),
            "无效的核心摘要"
        );
        let path = self.dir.join(format!("core-{expected}.exe"));
        if self.binary == path {
            return Ok(());
        }
        let mut archive = Vec::new();
        self.download(&asset.browser_download_url)?
            .timeout(Duration::from_secs(180))
            .call()?
            .into_reader()
            .take(128 << 20)
            .read_to_end(&mut archive)?;
        ensure!(
            format!("{:x}", Sha256::digest(&archive)) == expected,
            "核心下载校验失败"
        );
        let mut zip = zip::ZipArchive::new(Cursor::new(archive))?;
        let entry = zip
            .file_names()
            .find(|n| n.ends_with(".exe"))
            .context("发布包缺少可执行文件")?
            .to_string();
        let mut bytes = Vec::new();
        zip.by_name(&entry)?.read_to_end(&mut bytes)?;
        atomic_write(&path, &bytes)?;
        let previous = std::mem::replace(&mut self.binary, path);
        if let Err(error) = self
            .start()
            .and_then(|_| atomic_write(&self.dir.join("core.current"), expected.as_bytes()))
        {
            self.binary = previous;
            self.start()
                .context(format!("核心更新失败，原核心恢复失败：{error:#}"))?;
            return Err(error);
        }
        Ok(())
    }
}
