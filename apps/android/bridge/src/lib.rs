use anyhow::{Context, Result};
use jni::{
    objects::{JClass, JString},
    sys::{jint, jstring},
    JNIEnv,
};
use relay_core::{Engine, Shared};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};

static CLIENT: OnceLock<Shared> = OnceLock::new();

#[no_mangle]
pub extern "system" fn Java_net_relay_client_Client_command(
    mut env: JNIEnv,
    _class: JClass,
    dir: JString,
    binary: JString,
    operation: jint,
    fd: jint,
) -> jstring {
    let result = (|| -> Result<String> {
        if CLIENT.get().is_none() {
            let dir: String = env.get_string(&dir)?.into();
            let bin: String = env.get_string(&binary)?.into();
            // The snapshot prepares an isolated controller without activating VPN.
            // A cold VPN connect starts Mihomo with the tunnel FD in set_tun below.
            let engine = Engine::open(PathBuf::from(dir), PathBuf::from(bin))?;
            let shared = Arc::new(Mutex::new(engine));
            CLIENT
                .set(shared)
                .map_err(|_| anyhow::anyhow!("客户端重复初始化"))?;
        }
        if operation == 0 {
            return Ok(String::new());
        }
        let shared = CLIENT.get().unwrap();
        let mut engine = shared
            .lock()
            .map_err(|_| anyhow::anyhow!("运行状态不可用"))?;
        match operation {
            2 => {
                anyhow::ensure!(fd >= 0, "VPN 文件描述符无效");
                engine.attach_vpn(fd)?;
                Ok(String::new())
            }
            3 => {
                engine.detach_vpn()?;
                Ok(String::new())
            }
            4 => {
                engine.cancel_deferred();
                Ok(String::new())
            }
            5 if engine.tun_active() => Ok(format!("VPN 已连接  127.0.0.1:{}", engine.port)),
            5 if engine.running() => Ok(format!("本机代理  127.0.0.1:{}", engine.port)),
            5 => Ok("Mihomo 已停止".into()),
            _ => anyhow::bail!("未知操作"),
        }
    })()
    .and_then(|text| env.new_string(text).context("无法返回客户端状态"));
    match result {
        Ok(s) => s.into_raw(),
        Err(e) => {
            let _ = env.throw_new("java/lang/IllegalStateException", format!("{e:#}"));
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_net_relay_client_Client_nativeCommand(
    mut env: JNIEnv,
    _class: JClass,
    request: JString,
) -> jstring {
    let result = (|| -> Result<String> {
        let request: String = env.get_string(&request)?.into();
        let request: serde_json::Value = serde_json::from_str(&request)?;
        let command = request["command"].as_str().context("缺少操作名称")?;
        let shared = CLIENT.get().context("客户端未初始化")?;
        let response = Engine::execute_native(shared, command, request["params"].clone())?;
        Ok(serde_json::to_string(&response)?)
    })()
    .and_then(|text| env.new_string(text).context("无法返回客户端状态"));
    match result {
        Ok(value) => value.into_raw(),
        Err(error) => {
            let _ = env.throw_new("java/lang/IllegalStateException", format!("{error:#}"));
            std::ptr::null_mut()
        }
    }
}
