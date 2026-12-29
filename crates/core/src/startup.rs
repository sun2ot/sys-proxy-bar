use super::*;

const SERVICE: &str = "relay.service";

impl Engine {
    pub(crate) fn startup_read(&self) -> Result<Value> {
        let output = Command::new("systemctl")
            .args(["--user", "is-enabled", SERVICE])
            .output()
            .context("无法读取 Relay 开机自启动设置")?;
        let state = String::from_utf8(output.stdout)?.trim().to_owned();
        if state == "enabled" {
            return Ok(json!({"enabled":true}));
        }
        if state == "disabled" {
            return Ok(json!({"enabled":false}));
        }
        bail!(
            "无法读取 Relay 开机自启动设置：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
    }

    pub(crate) fn startup_save(&self, params: Value) -> Result<Value> {
        let enabled = params["enabled"].as_bool().context("缺少开机自启动状态")?;
        let action = if enabled { "enable" } else { "disable" };
        let output = Command::new("systemctl")
            .args(["--user", action, SERVICE])
            .output()
            .context("无法修改 Relay 开机自启动设置")?;
        ensure!(
            output.status.success(),
            "无法修改 Relay 开机自启动设置：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        self.startup_read()
    }
}
