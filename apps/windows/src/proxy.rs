use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::GlobalFree, Networking::WinInet::*};

#[derive(Serialize, Deserialize, PartialEq)]
struct Settings {
    flags: u32,
    server: String,
    bypass: String,
    #[serde(default)]
    autoconfig: String,
}
#[derive(Serialize, Deserialize)]
struct Snapshot {
    before: Settings,
    applied: Settings,
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn options(values: &mut [INTERNET_PER_CONN_OPTIONW]) -> INTERNET_PER_CONN_OPTION_LISTW {
    INTERNET_PER_CONN_OPTION_LISTW {
        dwSize: size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
        pszConnection: null_mut(),
        dwOptionCount: values.len() as u32,
        dwOptionError: 0,
        pOptions: values.as_mut_ptr(),
    }
}
fn entries() -> [INTERNET_PER_CONN_OPTIONW; 4] {
    [
        INTERNET_PER_CONN_FLAGS,
        INTERNET_PER_CONN_PROXY_SERVER,
        INTERNET_PER_CONN_PROXY_BYPASS,
        INTERNET_PER_CONN_AUTOCONFIG_URL,
    ]
    .map(|option| INTERNET_PER_CONN_OPTIONW {
        dwOption: option,
        Value: unsafe { zeroed() },
    })
}
impl Settings {
    fn read() -> Result<Self> {
        let mut entries = entries();
        let mut list = options(&mut entries);
        let mut len = list.dwSize;
        unsafe {
            ensure!(
                InternetQueryOptionW(
                    null(),
                    INTERNET_OPTION_PER_CONNECTION_OPTION,
                    (&mut list as *mut INTERNET_PER_CONN_OPTION_LISTW).cast(),
                    &mut len
                ) != 0,
                "无法读取系统代理：{}",
                std::io::Error::last_os_error()
            );
            let string = |i: usize| {
                let p = entries[i].Value.pszValue;
                if p.is_null() {
                    return String::new();
                }
                let mut len = 0;
                while *p.add(len) != 0 {
                    len += 1;
                }
                let value = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
                GlobalFree(p.cast());
                value
            };
            Ok(Self {
                flags: entries[0].Value.dwValue,
                server: string(1),
                bypass: string(2),
                autoconfig: string(3),
            })
        }
    }
    fn write(&self) -> Result<()> {
        let mut entries = entries();
        let mut server = wide(&self.server);
        let mut bypass = wide(&self.bypass);
        let mut autoconfig = wide(&self.autoconfig);
        entries[0].Value.dwValue = self.flags;
        entries[1].Value.pszValue = server.as_mut_ptr();
        entries[2].Value.pszValue = bypass.as_mut_ptr();
        entries[3].Value.pszValue = autoconfig.as_mut_ptr();
        let mut list = options(&mut entries);
        unsafe {
            ensure!(
                InternetSetOptionW(
                    null(),
                    INTERNET_OPTION_PER_CONNECTION_OPTION,
                    (&mut list as *mut INTERNET_PER_CONN_OPTION_LISTW).cast(),
                    list.dwSize
                ) != 0,
                "无法写入系统代理：{}",
                std::io::Error::last_os_error()
            );
            InternetSetOptionW(null(), INTERNET_OPTION_SETTINGS_CHANGED, null(), 0);
            InternetSetOptionW(null(), INTERNET_OPTION_REFRESH, null(), 0);
        }
        Ok(())
    }
}
#[derive(Clone)]
pub struct Proxy(PathBuf);

impl Proxy {
    pub fn new(dir: &Path) -> Self {
        Self(dir.join("system-proxy.json"))
    }
    pub fn active(&self) -> Result<bool> {
        if !self.0.exists() {
            return Ok(false);
        }
        let saved: Snapshot = serde_json::from_slice(&fs::read(&self.0)?)?;
        Ok(Settings::read()? == saved.applied)
    }
    pub fn restore(&self) -> Result<()> {
        if !self.0.exists() {
            return Ok(());
        }
        let saved: Snapshot = serde_json::from_slice(&fs::read(&self.0)?)?;
        if Settings::read()? == saved.applied {
            saved.before.write()?;
        }
        fs::remove_file(&self.0)?;
        Ok(())
    }
    #[cfg(test)]
    pub fn enable(&self, port: u16) -> Result<()> {
        self.enable_with_network(port, &relay_core::NetworkSettings::default(), None)
    }

    pub fn enable_with_network(
        &self,
        port: u16,
        settings: &relay_core::NetworkSettings,
        pac: Option<&str>,
    ) -> Result<()> {
        let saved = Snapshot {
            before: Settings::read()?,
            applied: Settings {
                flags: PROXY_TYPE_DIRECT
                    | if pac.is_some() {
                        PROXY_TYPE_AUTO_PROXY_URL
                    } else {
                        PROXY_TYPE_PROXY
                    },
                server: format!("127.0.0.1:{port}"),
                bypass: settings.bypass_domain.join(";"),
                autoconfig: pac.unwrap_or_default().into(),
            },
        };
        relay_core::atomic_write(&self.0, &serde_json::to_vec(&saved)?)?;
        saved.applied.write()
    }
    pub fn retarget(&self, port: u16) -> Result<()> {
        if !self.0.exists() {
            return Ok(());
        }
        let previous: Snapshot = serde_json::from_slice(&fs::read(&self.0)?)?;
        let server = format!("127.0.0.1:{port}");
        if previous.applied.server == server || Settings::read()? != previous.applied {
            return Ok(());
        }
        let next = Snapshot {
            before: previous.before,
            applied: Settings {
                server,
                ..previous.applied
            },
        };
        next.applied.write()?;
        if let Err(error) = relay_core::atomic_write(&self.0, &serde_json::to_vec(&next)?) {
            let previous: Snapshot = serde_json::from_slice(&fs::read(&self.0)?)?;
            previous.applied.write()?;
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread, time::Duration};

    #[test]
    #[ignore = "briefly switches the current user's WinINet proxy; requires packaged Mihomo"]
    fn wininet_request_and_restore() -> Result<()> {
        let bundle = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../build/components/windows")
            .canonicalize()?;
        let temporary = tempfile::tempdir()?;
        let data = temporary.path().to_path_buf();
        let origin = TcpListener::bind("127.0.0.1:0")?;
        let port = origin.local_addr()?.port();
        thread::spawn(move || {
            use std::io::{BufRead, BufReader, Write};
            if let Ok((mut stream, _)) = origin.accept() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                for line in BufReader::new(&stream).lines() {
                    if !matches!(line,Ok(text) if !text.is_empty()) {
                        break;
                    }
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nrelay",
                );
            }
        });
        fs::write(
            data.join("profile.json"),
            serde_json::to_vec(&serde_json::json!({
                "configured":true,"subscription":"","yaml":"hosts:\n  relay-test.invalid: 127.0.0.1\nrules:\n  - MATCH,DIRECT\n"
            }))?,
        )?;
        let mut engine = relay_core::Engine::open(data.clone(), bundle.join("mihomo.exe"))?;
        engine.start()?;
        let before = Settings::read()?;
        let proxy = Proxy::new(&data);
        proxy.enable(engine.port)?;
        let result = (|| -> Result<()> {
            ensure!(proxy.active()?, "系统未选用 Relay 代理");
            let spare = TcpListener::bind("127.0.0.1:0")?;
            let spare_port = spare.local_addr()?.port();
            proxy.retarget(spare_port)?;
            ensure!(Settings::read()?.server == format!("127.0.0.1:{spare_port}"));
            proxy.retarget(engine.port)?;
            unsafe {
                let session = InternetOpenW(
                    wide("Relay integration test").as_ptr(),
                    INTERNET_OPEN_TYPE_PRECONFIG,
                    null(),
                    null(),
                    0,
                );
                ensure!(!session.is_null(), "无法打开 WinINet 会话");
                let timeout = 3000u32;
                for option in [
                    INTERNET_OPTION_CONNECT_TIMEOUT,
                    INTERNET_OPTION_RECEIVE_TIMEOUT,
                ] {
                    InternetSetOptionW(session, option, (&timeout as *const u32).cast(), 4);
                }
                let url = wide(&format!("http://relay-test.invalid:{port}/"));
                let request = InternetOpenUrlW(
                    session,
                    url.as_ptr(),
                    null(),
                    0,
                    INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE,
                    0,
                );
                let mut body = [0u8; 5];
                let mut read = 0;
                let ok = !request.is_null()
                    && InternetReadFile(request, body.as_mut_ptr().cast(), 5, &mut read) != 0;
                if !request.is_null() {
                    InternetCloseHandle(request);
                }
                InternetCloseHandle(session);
                ensure!(ok && body == *b"relay", "WinINet 请求未到达测试站点");
            }
            Ok(())
        })();
        proxy.restore()?;
        ensure!(Settings::read()? == before, "系统代理未恢复");
        drop(engine);
        result
    }
}
