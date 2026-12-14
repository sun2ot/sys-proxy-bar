# Relay

Relay 在 Windows、Kubuntu 和 Android 上运行本机 Mihomo，并提供内置设置页和 zashboard。各客户端分别保存自己的订阅和配置，可以独立使用。

## 使用

**Windows x64**　解压完整发行包，运行 `Relay.exe`。首次启动会打开配置管理。启用一份配置后，单击通知区域图标进入 zashboard。右键菜单可重新打开设置、切换系统代理、切换 TUN 或退出。首次以普通权限开启 TUN 时会显示 Windows 提权提示。切换配置时，系统代理随 `mixed-port` 变更。关闭系统代理或正常退出时，客户端恢复启用前的 WinINet 代理设置。Windows 强制结束客户端后，下次启动时会检查并恢复仍由 Relay 接管的设置。

**Kubuntu 26.04 LTS amd64**　在安装包所在目录运行 `sudo apt install ./Relay-0.2.2-kubuntu-26.04-amd64.deb`，然后从应用菜单启动 Relay。首次打开配置管理；托盘单击、右键菜单、系统代理和 TUN 开关与 Windows 一致。设置页、独立编辑窗口和 zashboard 复用同一份界面。支持 Plasma 的 StatusNotifierItem 托盘，无需 X11 托盘兼容层。

Linux 系统代理同时更新 KDE 和 GSettings，切换配置时跟随 `mixed-port`。关闭代理、退出、注销或用户服务异常终止后会恢复 Relay 接管的设置，保留用户另行修改的字段。数据位于 `${XDG_DATA_HOME:-$HOME/.local/share}/relay`。客户端通过 `systemd --user` 管理，停止服务时一并清理核心进程。

首次开启 Linux TUN 通过 KDE 的系统授权窗口，仅给 root 所有的官方 Mihomo 文件授予网络能力；客户端、设置页和浏览器继续使用普通用户权限。更换已授权文件后会重新授权。TUN 使用 `Relay` 网卡，自动设置路由与 DNS 劫持，默认 gVisor 协议栈；已指定的协议栈、DNS 上游和路由排除继续生效。配置仍由真实核心校验，失败时回退。

**Android 10 及以上**　安装 APK，打开 Relay，选择「订阅与配置」。启用配置后点「连接 VPN」并同意系统授权。「打开 zashboard」会在应用内进入本机面板。VPN 通过系统 TUN 路由 IPv4 和 IPv6，Relay 自身排除在 VPN 路由外，以便核心连接上游。「断开 VPN」释放隧道，保留设置页和本机代理入口。支持 arm64-v8a 和 x86_64。

Windows 托盘图标以圆点表示系统代理，以菱形表示 TUN。两种标记同时显示表示两者均已开启。悬停可查看两个开关的状态。

Windows TUN 使用独立的 `Relay` 虚拟网卡，自动设置路由并检测出口网卡。协议栈与 clash-verge-rev、FlClash 一致，统一使用 `mips`，避免 `mixed` 的系统 TCP 转发受 Windows 防火墙影响。开启时启用 Mihomo DNS，接管 TCP、UDP 53 端口；未指定 MTU 时使用 1500。运行配置关闭 `strict-route`，避免其 Windows 过滤规则影响其他应用。已有 DNS 上游、解析策略和路由排除继续生效。原始 YAML 保持不变。

Windows 运行中切换 TUN 时，Relay 先用官方核心校验候选配置，再通过控制器加载并检查实际 TUN 状态，成功后保存运行配置。切换失败会在同一核心进程内恢复上一份运行配置，保持控制端口和本机代理连接可用。首次提权仍需重新启动客户端；Android 更换 VPN 文件描述符时仍重新启动核心以继承新描述符。

Android 13 及以上在安装后首次打开 Relay 时会自动请求添加「Relay VPN」磁贴，在系统弹窗中确认即可。Android 10–12 或跳过提示时，可下拉快捷设置，在编辑面板中添加。首次连接需要系统 VPN 授权，此后点磁贴即可连接或断开。

Android 首页的「分应用代理」可从右上角「更多选项 → 代理设置」切换「全部应用」「仅所选」「绕过所选」，也可以点底部的模式说明打开代理设置。「仅所选」和「绕过所选」各自保存名单。点搜索图标可按应用名称或包名查找，代理设置里可显示系统应用或仅看已选。VPN 已连接时，保存已变更的路由会重新建立隧道。

「更多选项 → 名单操作」可批量勾选当前筛选结果。「智能选择」按包名和应用组件识别常见国内联网应用，将其加入绕过名单，其他候选应用加入代理名单。「从剪贴板导入」替换当前模式的名单，「导出到剪贴板」复制当前模式的整份名单，格式均为每行一个包名。修改后点击底部「保存」生效。

在「新建配置」中选择「订阅」或「本地」，保存 HTTP(S) 链接返回的配置或导入 `.yaml` / `.yml` 文件。Relay 支持多份配置以及带 `proxies` 的节点列表。保存和刷新会更新配置库，点击「启用」时才由 Mihomo 校验并切换运行版本。对已启用的配置做修改后，可在列表里看到「有待启用的修改」。旧版 `profile.json` 会迁移为「原有配置」，保留原始 YAML、订阅地址和启用状态。

管理页面和控制器通过本机回环地址访问。Windows 用户数据位于 `%LOCALAPPDATA%\RelayClient`，Android 用户数据位于应用私有目录。本机代理地址显示在「应用」选项卡。

## 页面操作

Android 设置页和 zashboard 顶部的返回箭头直接返回 Relay 首页。点「连接 VPN」可请求系统授权，连接后可在同一位置断开。「Mihomo 运行中」表示本机核心可用，「TUN 已连接」表示 VPN 已接管设备流量。

Windows 在独立浏览器窗口编辑配置，Android 在应用内打开编辑页。编辑器支持 YAML 高亮、行号和层级折叠。按 Ctrl+F 搜索、Ctrl+H 替换，或点击编辑器工具栏的搜索图标，工具框会出现在编辑区右上角。默认忽略大小写，可打开区分大小写和正则匹配。

在「应用」选项卡分别填写 Relay 设置页和 zashboard 控制器的回环端口。留空时自动分配，保存后重启 Relay 生效。代理监听使用已启用 YAML 的 `mixed-port`（未声明时兼容 `port`），两者都没有时自动分配。指定端口被占用或与其他 Relay 监听端口冲突时，设置页会报出相应端口。

## 多端同步

在两台设备的「同步」选项卡中填写同一个远端文件。S3 使用 SigV4 和路径式寻址，填写服务地址、区域、现有桶和对象路径。WebDAV 填写完整文件 URL、用户名和应用密码，文件所在目录需已存在。保存后可测试连接，在来源设备点「上传本机配置」，在另一台点「拉取并应用」。

同步文件含已启用版本的原始 YAML 和订阅地址。存储密钥保存在各设备私有数据目录的 `sync.json` 中。拉取沿用 Mihomo 配置校验和回退流程。如果本机启用的配置有草稿，拉取会创建新的同步配置并保留草稿。双方分别修改后会提示确认。覆盖已有对象需要服务提供强 ETag 并支持条件写入。

## 组件更新

各端都可在「更新」选项卡更新 zashboard。Windows 和 Linux 客户端从官方 GitHub Release 获取 Mihomo，校验发布资产的 SHA-256，并在新核心启动后切换版本记录。Linux 更新需要系统授权，新核心保存在 root 管理的 `/var/lib/relay/cores`，失败时沿用旧核心。Android 通过安装相同签名的新 APK 更新 Mihomo。初次运行所需的核心和面板均随包提供。

## 从源码构建

CodeMirror 已随源码打包，可离线编辑。修改 `ui/editor.js` 或编辑器依赖后，运行 `npm --prefix ui ci` 和 `npm --prefix ui run build`，将更新的 `ui/editor.bundle.js` 与源码一同构建。

在 Windows 上使用 PowerShell 7、Rust stable 的 `x86_64-pc-windows-msvc` 工具链、Visual Studio C++ Build Tools 和 Windows SDK。从仓库根目录执行命令。首次构建会下载上游组件和依赖，核心与面板的初始版本及摘要位于 `scripts/components.ps1`。

```powershell
./scripts/build-windows.ps1
```

产物为 `build/Relay-windows-x64.zip`。开发时可以直接启动 `build/components/windows/Relay.exe`。

Linux deb 可以直接在 Windows 上构建，**不使用 WSL 或 Docker**。需要 PowerShell 7、Rust stable 和 Python 3.11 以上。脚本在 `build/tooling` 安装固定版本的 Zig 和 cargo-zigbuild，交叉编译到 Linux amd64、glibc 2.35 基线，再生成标准 Debian 包。Linux 主机也可用 PowerShell 7 执行同一脚本，使用本机 Rust 编译器构建。

```powershell
./scripts/build-linux.ps1 -Python python
```

若 Python 不在 PATH 中，`-Python` 传入其完整路径。产物为 `build/Relay-0.2.2-kubuntu-26.04-amd64.deb` 和同名 `.deb.sha256`。包内包含官方 Mihomo、zashboard、应用菜单入口、用户服务和授权策略。安装时由 apt 安装桌面依赖；包升级或移除会先停止用户服务并恢复代理，`apt purge relay` 还会删除系统核心更新缓存，保留各用户的配置。

Android 构建使用 JDK 17、Go、Android SDK Platform 35、Build Tools 35.0.0 和 NDK 27.2.12479018。设置 `JAVA_HOME`、`ANDROID_HOME`，确保 PATH 中有 `go.exe`。脚本校验官方 Mihomo 源码归档，使用 Go 1.26.0 和上游 `cmfa,with_gvisor` 标签构建适用于普通 Android 应用的核心，并用 SDK 自带工具签署 APK。

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
./scripts/build-android.ps1
```

可直接安装的 APK 位于 `build/android/Relay-debug.apk`。`-Release` 将待签名的产物写入 `build/android-signing/Relay-release-unsigned.apk`，使用项目的发布密钥签名后即可安装。升级已安装应用需要使用相同签名。

## 验证

```powershell
cargo fmt --all -- --check
./scripts/components.ps1 windows
cargo test -p relay-core real_subscription_panel_and_proxy_rollback -- --ignored
```

集成测试在临时目录启动发行版 Mihomo，读取嵌入发行包的 zashboard，导入本地 HTTP 订阅，拒绝错误规则，再向本机测试站点发送经过 mixed-port 的 HTTP 请求。

`cargo test -p relay-desktop wininet_request_and_restore -- --ignored` 会短暂切换当前 Windows 用户的系统代理，通过 WinINet 向仅在测试配置中解析的主机发出请求，再恢复并比对原设置。

`cargo test -p relay-core independent_component_updates -- --ignored` 会在临时目录实际更新两个上游组件。需要通过已有 HTTP 代理访问 GitHub 时，可将 `RELAY_TEST_HTTP_PROXY` 设置为该代理的 `IP:端口`。

`cargo test -p relay-core explicit_mixed_port_is_used -- --ignored` 会启动真实 Mihomo，并检查 YAML 中声明的 `mixed-port` 正在监听。

`cargo test -p relay-core tun_failure_preserves_live_controller_and_connections -- --ignored` 使用 Windows 不支持的继承 TUN 文件描述符触发真实创建失败，反复核对回退后的运行配置、控制器地址和切换前建立的 SOCKS 连接。

在管理员 PowerShell 中运行 `cargo test -p relay-core windows_tun_routes_tcp_udp_and_dns -- --ignored`，会反复启停真实 Windows TUN，并通过普通套接字验证 TCP、UDP、TCP DNS 和 UDP DNS。测试仅接管 `198.18.0.0/16`，上游 DNS 和目标服务均位于本机，不需要订阅或外部站点。

Android 设备验证可以通过 `adb install -r build/android/Relay-debug.apk` 安装。打开连接设置、导入配置、授权 VPN 后，用浏览器访问站点，在 zashboard 的「连接」中核对流量，最后断开并检查系统 VPN 状态。

Linux 真实核心验证在 Linux 上执行，先运行 `pwsh ./scripts/components.ps1 linux` 并执行 `chmod +x build/components/linux/mihomo`，再运行：

```sh
cargo test -p relay-core real_subscription_panel_and_proxy_rollback -- --ignored
cargo test -p relay-core explicit_mixed_port_is_used -- --ignored
```

KDE 系统代理恢复测试使用临时配置和隔离的 D-Bus 会话，不修改当前桌面的代理：

```sh
config_dir=$(mktemp -d)
touch "$config_dir/relay-proxy-test"
dbus-run-session -- env XDG_CONFIG_HOME="$config_dir" GSETTINGS_BACKEND=keyfile \
  cargo test -p relay-linux kde_proxy_retargets_and_restores_owned_settings -- --ignored
```

Kubuntu 桌面验收：安装 deb 后从应用菜单启动，导入配置，检查托盘四种状态、编辑窗口和面板；开启系统代理后切换到不同 `mixed-port` 的配置，再退出并核对 KDE 原代理设置。开启 TUN 时确认系统授权，检查网页和 DNS 连通性，关闭后检查路由恢复；拒绝授权时核心和面板应继续可用。开启系统代理后执行 `systemctl --user kill --signal=KILL relay.service`，确认服务清理核心和代理。卸载前无需手工关闭客户端。

Windows 交叉编译和 deb 结构检查不能替代上述 Kubuntu 桌面验收。

验证截图集中放在 `build/qa`，Android 截图位于 `build/qa/android/screenshots`，网页截图位于 `build/qa/web/screenshots`。

## 代码和上游

`crates/core/` 包含共享 Rust 逻辑，`ui/` 提供订阅与配置页，`apps/windows/` 管理 Windows 通知区域和系统代理，`apps/linux/` 管理 Plasma 托盘、系统代理、授权和 deb 安装资源，`apps/android/` 包含 Rust JNI 桥接和 Android `VpnService`。

- Mihomo 源码与发行版：<https://github.com/MetaCubeX/mihomo>
- Windows TUN 配置与运行时更新流程参考 clash-verge-rev 和 FlClash：<https://github.com/clash-verge-rev/clash-verge-rev>、<https://github.com/chen08209/FlClash>。
- zashboard 源码与发行版：<https://github.com/Zephyruso/zashboard>
- Relay 使用 GPL-3.0。zashboard 的 MIT 许可见 `notices/zashboard-LICENSE.txt`。
