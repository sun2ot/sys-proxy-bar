use super::*;
#[cfg(feature = "legacy-web")]
use sha2::{Digest, Sha256};
#[cfg(feature = "legacy-web")]
use std::io::{Cursor, Read};

#[cfg(feature = "legacy-web")]
const ARCHIVE_LIMIT: u64 = 128 << 20;
#[cfg(feature = "legacy-web")]
const EXECUTABLE_LIMIT: u64 = 256 << 20;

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

#[cfg(feature = "legacy-web")]
impl Engine {
    pub(super) fn update_binary(&mut self) -> Result<()> {
        #[derive(Deserialize)]
        struct Asset {
            name: String,
            digest: String,
        }
        #[derive(Deserialize)]
        struct Release {
            tag_name: String,
            assets: Vec<Asset>,
        }
        let response = self
            .download("https://api.github.com/repos/MetaCubeX/mihomo/releases/latest")?
            .set("User-Agent", "relay-client")
            .timeout(Duration::from_secs(30))
            .call()?;
        let mut metadata = Vec::new();
        response
            .into_reader()
            .take(2_000_001)
            .read_to_end(&mut metadata)?;
        ensure!(metadata.len() <= 2_000_000, "核心发布信息过大");
        let release: Release = serde_json::from_slice(&metadata)?;
        let tag = release
            .tag_name
            .strip_prefix('v')
            .context("上游核心版本无效")?;
        ensure!(
            tag.split('.').count() == 3
                && tag
                    .split('.')
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())),
            "上游核心版本无效"
        );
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
        let url = format!(
            "https://github.com/MetaCubeX/mihomo/releases/download/{}/{name}",
            release.tag_name
        );
        self.download(&url)?
            .timeout(Duration::from_secs(180))
            .call()?
            .into_reader()
            .take(ARCHIVE_LIMIT + 1)
            .read_to_end(&mut archive)?;
        ensure!(
            archive.len() as u64 <= ARCHIVE_LIMIT
                && format!("{:x}", Sha256::digest(&archive)).eq_ignore_ascii_case(expected),
            "核心下载校验失败"
        );
        let mut zip = zip::ZipArchive::new(Cursor::new(archive))?;
        let entry = {
            let mut entries = zip
                .file_names()
                .filter(|name| name.to_ascii_lowercase().ends_with(".exe"));
            let entry = entries.next().context("发布包缺少可执行文件")?.to_owned();
            ensure!(entries.next().is_none(), "发布包含多个可执行文件");
            entry
        };
        let executable = zip.by_name(&entry)?;
        ensure!(
            executable.is_file() && executable.size() <= EXECUTABLE_LIMIT,
            "核心解压后超过大小限制"
        );
        let mut bytes = Vec::new();
        executable
            .take(EXECUTABLE_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= EXECUTABLE_LIMIT && bytes.starts_with(b"MZ"),
            "核心发布包无效"
        );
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
