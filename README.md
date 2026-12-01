# Relay

Relay 在 Windows 和 Android 上运行本机 Mihomo，使用浏览器打开 zashboard。两个客户端分别保存自己的订阅和配置，可以独立使用。

## 使用

**Windows x64**　解压完整发行包，运行 `Relay.exe`。首次启动会打开连接设置。导入订阅或应用 YAML 后，单击通知区域图标进入 zashboard。右键菜单可重新打开设置、切换系统代理、切换 TUN 或退出。首次以普通权限开启 TUN 时会显示 Windows 提权提示。关闭系统代理或正常退出时，客户端恢复启用前的 WinINet 代理设置。Windows 强制结束客户端后，下次启动时会检查并恢复仍由 Relay 接管的设置。

**Android 10 及以上**　安装 APK，打开 Relay，选择「订阅与配置」。应用配置后点「连接 VPN」并同意系统授权。「打开面板」会在浏览器中进入本机 zashboard。VPN 通过系统 TUN 路由 IPv4 和 IPv6，同时向支持 Android 网络代理设置的应用公布本机 HTTP 代理。Relay 自身排除在 VPN 路由外，以便核心连接上游。「断开 VPN」释放隧道，保留设置页和本机代理入口。支持 arm64-v8a 和 x86_64。

设置页接受 HTTP(S) 链接返回的 Mihomo YAML、带 `proxies` 的节点列表，以及本机 `.yaml` / `.yml` 文件。节点列表会生成一个可在 zashboard 中切换的选择组。导入文件后点「校验并应用」。刷新订阅会用下载的内容替换编辑器中的配置。原始 YAML 单独保存，运行时按设备生成代理端口、控制器凭据和 TUN 参数。

管理页面和控制器通过本机回环地址访问。Windows 用户数据位于 `%LOCALAPPDATA%\RelayClient`，Android 用户数据位于应用私有目录。本机代理地址显示在连接设置中。

## 更新

两端都可在连接设置中更新 zashboard。Windows 客户端从官方 GitHub Release 获取 Mihomo，校验发布资产的 SHA-256，并在新核心启动后切换版本记录。Android 通过安装相同签名的新 APK 更新 Mihomo。初次运行所需的核心和面板均随包提供。

## 从源码构建

在 Windows 上使用 PowerShell 7、Rust stable 的 `x86_64-pc-windows-msvc` 工具链、Visual Studio C++ Build Tools 和 Windows SDK。从仓库根目录执行命令。首次构建会下载上游组件和依赖，核心与面板的初始版本及摘要位于 `scripts/components.ps1`。

```powershell
./scripts/build-windows.ps1
```

产物为 `build/Relay-windows-x64.zip`。开发时可以直接启动 `build/components/windows/Relay.exe`。

Android 构建使用 JDK 17、Go、Android SDK Platform 35、Build Tools 35.0.0 和 NDK 27.2.12479018。设置 `JAVA_HOME`、`ANDROID_HOME`，确保 PATH 中有 `go.exe`。脚本校验官方 Mihomo 源码归档，使用 Go 1.26.0 和上游 `cmfa,with_gvisor` 标签构建适用于普通 Android 应用的核心，并用 SDK 自带工具签署 APK。

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
./scripts/build-android.ps1
```

可安装的调试包位于 `build/android/Relay-debug.apk`。`-Release` 生成 `build/android/Relay-release-unsigned.apk`，正式发布时使用项目自己的发布密钥签名。升级已安装应用需要使用相同签名。

## 验证

```powershell
cargo fmt --all -- --check
./scripts/components.ps1 windows
cargo test -p relay-core real_subscription_panel_and_proxy_rollback -- --ignored
```

集成测试在临时目录启动发行版 Mihomo，读取嵌入发行包的 zashboard，导入本地 HTTP 订阅，拒绝错误规则，再向本机测试站点发送经过 mixed-port 的 HTTP 请求。

`cargo test -p relay-desktop wininet_request_and_restore -- --ignored` 会短暂切换当前 Windows 用户的系统代理，通过 WinINet 向仅在测试配置中解析的主机发出请求，再恢复并比对原设置。

`cargo test -p relay-core independent_component_updates -- --ignored` 会在临时目录实际更新两个上游组件。需要通过已有 HTTP 代理访问 GitHub 时，可将 `RELAY_TEST_HTTP_PROXY` 设置为该代理的 `IP:端口`。

Android 设备验证可以通过 `adb install -r build/android/Relay-debug.apk` 安装。打开连接设置、导入配置、授权 VPN 后，用浏览器访问站点，在 zashboard 的「连接」中核对流量，最后断开并检查系统 VPN 状态。

## 代码和上游

`crates/core/` 包含共享 Rust 逻辑，`ui/` 提供订阅与配置页，`apps/windows/` 管理通知区域和系统代理，`apps/android/` 包含 Rust JNI 桥接和 Android `VpnService`。

- Mihomo 源码与发行版：<https://github.com/MetaCubeX/mihomo>
- zashboard 源码与发行版：<https://github.com/Zephyruso/zashboard>
- Relay 使用 GPL-3.0。zashboard 的 MIT 许可见 `notices/zashboard-LICENSE.txt`。
