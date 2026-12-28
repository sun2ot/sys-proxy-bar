# Relay

Relay 在 Windows、Kubuntu 和 Android 上运行本机 Mihomo。主界面使用 Native Shell（NSH），共享 TSX 原生视图；工具、代理、配置与仪表盘均参考 FlClash，旧 Relay 工具页和浏览器面板入口已移除。各客户端分别保存自己的订阅和配置，可以独立使用。

## 使用

**Windows x64**　运行 `Relay-0.2.9-windows-x64-setup.exe` 安装程序，从开始菜单启动 Relay（可选择创建桌面快捷方式）。默认安装到 `%LOCALAPPDATA%\Programs\Relay`，可在 Windows 设置的「已安装的应用」中卸载。安装、升级和卸载前先从托盘正常退出 Relay，以便恢复代理状态；不会删除 `%LOCALAPPDATA%\RelayClient` 中的订阅和设置。首次启动打开 Relay 原生窗口；在「配置」添加并启用配置。单击通知区域图标或再次从开始菜单启动 Relay，可恢复并聚焦原生窗口。若主界面启动失败，查看 `%LOCALAPPDATA%\RelayClient\ui-startup.log`（Linux 为用户数据目录的同名日志）。右键菜单可打开原生窗口、切换系统代理、切换 TUN 或退出。首次以普通权限开启 TUN 时会显示 Windows 提权提示。切换配置时，系统代理随 `mixed-port` 变更。关闭系统代理或正常退出时，客户端恢复启用前的 WinINet 代理设置。Windows 强制结束客户端后，下次启动时会检查并恢复仍由 Relay 接管的设置。

**Kubuntu 26.04 LTS amd64**　在安装包所在目录运行 `sudo apt install ./Relay-0.2.9-kubuntu-26.04-amd64.deb`，然后从应用菜单启动 Relay。首次打开 Relay 原生窗口；托盘单击、右键菜单、系统代理和 TUN 开关与 Windows 一致。「工具」提供网络、DNS、访问控制、主题、请求、规则和日志设置。支持 Plasma 的 StatusNotifierItem 托盘，无需 X11 托盘兼容层。

Linux 系统代理同时更新 KDE 和 GSettings，切换配置时跟随 `mixed-port`。关闭代理、退出、注销或用户服务异常终止后会恢复 Relay 接管的设置，保留用户另行修改的字段。数据位于 `${XDG_DATA_HOME:-$HOME/.local/share}/relay`。客户端通过 `systemd --user` 管理，停止服务时一并清理核心进程。

首次开启 Linux TUN 通过 KDE 的系统授权窗口，仅给 root 所有的官方 Mihomo 文件授予网络能力；客户端继续使用普通用户权限。更换已授权文件后会重新授权。TUN 使用 `Relay` 网卡，自动设置路由与 DNS 劫持，默认 gVisor 协议栈；已指定的协议栈、DNS 上游和路由排除继续生效。配置仍由真实核心校验，失败时回退。

**Android 10 及以上**　安装 APK，打开 Relay，在底部「配置」添加、启用订阅或本地 YAML；回到「仪表盘」，点状态卡片的启动键并同意系统授权。「工具 → 网络」也可切换 VPN。VPN 通过系统 TUN 路由 IPv4 和 IPv6，Relay 自身排除在 VPN 路由外，以便核心连接上游。「断开 VPN」释放隧道，保留原生界面和本机代理入口。支持 arm64-v8a 和 x86_64。

Windows 托盘图标以圆点表示系统代理，以菱形表示 TUN。两种标记同时显示表示两者均已开启。悬停可查看两个开关的状态。

Windows TUN 使用独立的 `Relay` 虚拟网卡，自动设置路由并检测出口网卡。协议栈与 clash-verge-rev、FlClash 一致，统一使用 `mips`，避免 `mixed` 的系统 TCP 转发受 Windows 防火墙影响。开启时启用 Mihomo DNS，接管 TCP、UDP 53 端口；未指定 MTU 时使用 1500。运行配置关闭 `strict-route`，避免其 Windows 过滤规则影响其他应用。已有 DNS 上游、解析策略和路由排除继续生效。原始 YAML 保持不变。

Android Mihomo 的 CMFA 内嵌构建禁用 PATCH /configs，规则/全局/直连切换遇到 405 时先校验候选运行配置，再保留 VPN 文件描述符重启核心、核实目标模式，失败恢复上一份可用配置；切换可能短暂中断已有连接，原始 YAML 不变。Windows 运行中切换 TUN 时，Relay 先用官方核心校验候选配置，再通过控制器加载并检查实际 TUN 状态，成功后保存运行配置。切换失败会在同一核心进程内恢复上一份运行配置，保持控制端口和本机代理连接可用。首次提权仍需重新启动客户端；Android 更换 VPN 文件描述符时仍重新启动核心以继承新描述符。

Android 13 及以上在安装后首次打开 Relay 时会自动请求添加「Relay VPN」磁贴，在系统弹窗中确认即可。Android 10–12 或跳过提示时，可下拉快捷设置，在编辑面板中添加。首次连接需要系统 VPN 授权，此后点磁贴即可连接或断开。

Android「工具 → 访问控制」可打开原生应用路由管理页；从该页右上角「更多选项 → 代理设置」切换「全部应用」「仅所选」「绕过所选」，也可以点底部的模式说明打开代理设置。「仅所选」和「绕过所选」各自保存名单。点搜索图标可按应用名称或包名查找，代理设置里可显示系统应用或仅看已选。VPN 已连接时，保存已变更的路由会重新建立隧道。

「更多选项 → 名单操作」可批量勾选当前筛选结果。「智能选择」按包名和应用组件识别常见国内联网应用，将其加入绕过名单，其他候选应用加入代理名单。「从剪贴板导入」替换当前模式的名单，「导出到剪贴板」复制当前模式的整份名单，格式均为每行一个包名。修改后点击底部「保存」生效。

在「配置 → ＋」中选择「链接」或「文件」，保存 HTTP(S) 链接返回的配置或导入 `.yaml` / `.yml` 文件。Relay 支持多份配置以及带 `proxies` 的节点列表。保存和刷新会更新配置库，点击「启用」时才由 Mihomo 校验并切换运行版本。对已启用的配置做修改后，可在列表里看到「有待启用的修改」。旧版 `profile.json` 会迁移为「原有配置」，保留原始 YAML、订阅地址和启用状态。

控制器通过本机回环地址访问。Windows 用户数据位于 `%LOCALAPPDATA%\RelayClient`，Android 用户数据位于应用私有目录。本机代理端口显示在「工具 → 网络」。

## 页面操作

原生仪表盘的启动键请求 VPN 系统授权，连接后可在同一位置断开。「核心就绪」表示本机代理可用，「运行中」表示 Android VPN 已连接（桌面表示核心运行）。状态卡显示实际探测出口 IP、国家和组织；运行中的核心通过 mixed-port 访问 ip.sb、ipwho.is 或 GeoJS 的 HTTPS 服务，查询失败不回退为直连。核心停止且没有 VPN/TUN 或系统代理时才可探测直连。本服务将请求出口 IP 暴露给所用查询服务，不上传订阅、控制器令牌或配置内容。点击国旗重新检测；旧结果在重新探测/失败时明确标记。

「配置」卡片的更多菜单可编辑名称、链接及 YAML。规则模式显示全部可见策略组，横向滚动或点击右侧下拉切换；点击节点内容选择节点，点击右下角闪电单独测速。全局模式仅显示 GLOBAL，直连模式不使用代理组。

「工具」按 FlClash 分类：活动连接、规则、日志；核心（网络、DNS、访问控制）；设置（主题、通用）；关于。主题支持系统、浅色、深色，标签页动画可切换。DNS、IPv6 与日志级别修改当前配置，经真实 Mihomo 校验、加载及失败回滚，保留当前代理模式；运行中可能短暂重载核心。没有实现的上游功能不显示。旧 Relay 的多端同步、浏览器设置页、高级面板、独立端口设置和面板更新入口不再提供。

代理监听使用启用配置的 `mixed-port`（未声明时兼容 `port`），两者都没有时自动分配。运行时控制器仍仅监听回环地址，由程序管理。Android 通过相同签名的新版 APK 更新 Mihomo。

## 从源码构建

原生界面使用 Native Shell **0.11.1**，构建时 CLI 与 Android 原生运行库/桌面 runner 保持相同版本。

```sh
nsh build ui --release
nsh check ui
nsh test ui/*.test.tsx
```

旧核心兼容接口和网页测试资源仍在仓库，原生客户端不再暴露此管理界面。

在 Windows 上使用 PowerShell 7、Rust 1.97 以上 stable 的 `x86_64-pc-windows-msvc` 工具链、Visual Studio C++ Build Tools、Windows SDK 和 Inno Setup 6.5+（将 ISCC.exe 加入 PATH，或使用 `-InnoSetupCompiler` 指定完整路径）。从仓库根目录执行命令。首次构建会下载上游组件和依赖，核心与面板的初始版本及摘要位于 `scripts/components.ps1`。

```powershell
./scripts/build-windows.ps1
```

产物为 `build/Relay-0.2.9-windows-x64-setup.exe` 和同名 `.sha256` 校验文件。开发时可以直接启动 `build/components/windows/Relay.exe`；用户发行必须使用安装程序，不再交付便携 ZIP。

Linux deb 的原生窗口 runner 需要在支持 GTK4 4.14+ 的 Linux 构建环境编译。Windows 仍可交叉构建托盘与 Rust 核心，但打包原生窗口时必须传入已在 Linux 编译的 runner（`-LinuxUiBinary`）。需要 PowerShell 7、Rust 1.97 以上和 Python 3.11 以上。脚本在 `build/tooling` 安装固定版本的 Zig 和 cargo-zigbuild，交叉编译到 Linux amd64、glibc 2.35 基线，再生成标准 Debian 包。Linux 主机需 GTK4 4.14+ 开发库，可用 PowerShell 7 执行同一脚本，使用本机 Rust 编译器构建。完整 0.2.9 DEB 发行包的已验证运行库基线为 glibc 2.39（仅交叉编译的托盘程序可使用 2.35 基线），另需 libgcc-s1 与中文字体 fonts-noto-cjk；目标为 Kubuntu 26.04。

```powershell
./scripts/build-linux.ps1 -Python python
```

若 Python 不在 PATH 中，`-Python` 传入其完整路径。产物为 `build/Relay-0.2.9-kubuntu-26.04-amd64.deb` 和同名 `.deb.sha256`。包内包含官方 Mihomo、zashboard、应用菜单入口、用户服务和授权策略。安装时由 apt 安装桌面依赖；包升级或移除会先停止用户服务并恢复代理，`apt purge relay` 还会删除系统核心更新缓存，保留各用户的配置。

Android 构建使用 JDK 17、Go、Android SDK Platform 35、Build Tools 35.0.0 和 NDK 27.2.12479018。设置 `JAVA_HOME`、`ANDROID_HOME`，确保 PATH 中有 `go.exe`。脚本校验官方 Mihomo 源码归档及 NSH Android AAR，使用 Go 1.26.0 和上游 `cmfa,with_gvisor` 标签构建适用于普通 Android 应用的核心，并用 SDK 自带工具签署 APK。在 Linux 主机还需 Python 3、curl、unzip。

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
./scripts/build-android.ps1
```

Linux x86_64 主机可使用同样的 Android SDK/NDK 和工具链：

```sh
rustup target add aarch64-linux-android x86_64-linux-android
./scripts/build-android.sh
```

可直接安装的 APK 位于 `build/android/Relay-debug.apk`。0.2.9 内测可直接覆盖 0.2.4/0.2.5/0.2.6/0.2.7/0.2.8 Beta（相同应用 ID 与签名），构建使用 `RELAY_ANDROID_PACKAGE=net.relay.client.beta RELAY_ANDROID_ABIS=arm64-v8a ./scripts/build-android.sh`（Linux），输出 `build/android/Relay-beta-debug.apk`，独立签名与数据目录；首次创建 beta 测试签名需明确设置 `RELAY_CREATE_BETA_DEBUG_KEY=1`，后续构建必须复用原 signer。从 0.2.3 迁移到独立 Beta 包时先保留旧版与原配置，重新导入同一订阅或原始 YAML；两个应用不能同时接管系统 VPN。`-Release` 将待签名的产物写入 `build/android-signing/Relay-release-unsigned.apk`，使用项目的发布密钥签名后即可安装。升级已安装应用需要使用相同签名。

## 验证

在专用 Windows 测试环境运行 `./scripts/test-windows-launch.ps1 -Setup build/Relay-0.2.9-windows-x64-setup.exe -Disposable`，从已安装的开始菜单入口验证真实可见窗口、实际控制器 IPC、最小化唤醒、重开及故障恢复。不要在日常使用的 Relay 用户会话运行此安装/卸载回归。

Rust 各平台入口互斥选择单一目标 feature（默认不含平台）：Windows 为 `windows`，Linux 为 `linux`，Android 为 `android`。发行脚本自动选择对应 feature 和 target。手动构建须显式使用 `--no-default-features --features <平台> --target <目标架构>`；CI 分别检查 Windows x64 MSVC、Linux amd64 GNU 和 Android ARM64/x86_64 JNI，不使用 `--all-features` 代替跨平台验证。

```powershell
cargo fmt --all -- --check
./scripts/components.ps1 windows
cargo test -p relay-core --no-default-features --features windows --target x86_64-pc-windows-msvc real_subscription_panel_and_proxy_rollback -- --ignored
```

NSH 端到端交互测试使用确定性的 host 边界测试信号、导航和操作指令；真实核心测试独立调用实际控制器，避免将模拟数据当成代理验证。Linux 本机还可运行 `cargo test -p relay-core --no-default-features --features linux --target x86_64-unknown-linux-gnu native_commands_use_real_mihomo -- --ignored`，验证选节点、延迟、模式、TCP/HTTP 请求和连接关闭。

集成测试在临时目录启动发行版 Mihomo，读取嵌入发行包的 zashboard，导入本地 HTTP 订阅，拒绝错误规则，再向本机测试站点发送经过 mixed-port 的 HTTP 请求。

`cargo test -p relay-desktop --no-default-features --features windows --target x86_64-pc-windows-msvc wininet_request_and_restore -- --ignored` 会短暂切换当前 Windows 用户的系统代理，通过 WinINet 向仅在测试配置中解析的主机发出请求，再恢复并比对原设置。

`cargo test -p relay-core --no-default-features --features windows --target x86_64-pc-windows-msvc independent_component_updates -- --ignored` 会在临时目录实际更新两个上游组件。需要通过已有 HTTP 代理访问 GitHub 时，可将 `RELAY_TEST_HTTP_PROXY` 设置为该代理的 `IP:端口`。

`cargo test -p relay-core --no-default-features --features windows --target x86_64-pc-windows-msvc explicit_mixed_port_is_used -- --ignored` 会启动真实 Mihomo，并检查 YAML 中声明的 `mixed-port` 正在监听。

`cargo test -p relay-core --no-default-features --features windows --target x86_64-pc-windows-msvc tun_failure_preserves_live_controller_and_connections -- --ignored` 使用 Windows 不支持的继承 TUN 文件描述符触发真实创建失败，反复核对回退后的运行配置、控制器地址和切换前建立的 SOCKS 连接。

在管理员 PowerShell 中运行 `cargo test -p relay-core --no-default-features --features windows --target x86_64-pc-windows-msvc windows_tun_routes_tcp_udp_and_dns -- --ignored`，会反复启停真实 Windows TUN，并通过普通套接字验证 TCP、UDP、TCP DNS 和 UDP DNS。测试仅接管 `198.18.0.0/16`，上游 DNS 和目标服务均位于本机，不需要订阅或外部站点。

Android 设备验证可以通过 `adb install -r build/android/Relay-debug.apk` 安装。打开连接设置、导入配置、授权 VPN 后，用浏览器访问站点，在原生「工具 → 活动连接」中核对流量，最后断开并检查系统 VPN 状态。

Linux 真实核心验证在 Linux 上执行，先运行 `pwsh ./scripts/components.ps1 linux` 并执行 `chmod +x build/components/linux/mihomo`，再运行：

```sh
cargo test -p relay-core --no-default-features --features linux --target x86_64-unknown-linux-gnu real_subscription_panel_and_proxy_rollback -- --ignored
cargo test -p relay-core --no-default-features --features linux --target x86_64-unknown-linux-gnu explicit_mixed_port_is_used -- --ignored
```

KDE 系统代理恢复测试使用临时配置和隔离的 D-Bus 会话，不修改当前桌面的代理：

```sh
config_dir=$(mktemp -d)
touch "$config_dir/relay-proxy-test"
dbus-run-session -- env XDG_CONFIG_HOME="$config_dir" GSETTINGS_BACKEND=keyfile \
  cargo test -p relay-linux --no-default-features --features linux --target x86_64-unknown-linux-gnu kde_proxy_retargets_and_restores_owned_settings -- --ignored
```

Kubuntu 桌面验收：安装 deb 后从应用菜单启动，导入配置，检查托盘四种状态、编辑窗口和面板；开启系统代理后切换到不同 `mixed-port` 的配置，再退出并核对 KDE 原代理设置。开启 TUN 时确认系统授权，检查网页和 DNS 连通性，关闭后检查路由恢复；拒绝授权时核心和面板应继续可用。开启系统代理后执行 `systemctl --user kill --signal=KILL relay.service`，确认服务清理核心和代理。卸载前无需手工关闭客户端。

Windows 交叉编译和 deb 结构检查不能替代上述 Kubuntu 桌面验收。

验证截图集中放在 `build/qa`，Android 截图位于 `build/qa/android/screenshots`，网页截图位于 `build/qa/web/screenshots`。

## 代码和上游

`crates/core/` 包含共享 Rust 逻辑及经过现有认证的 `/api/native-command`。
共享 NSH 主界面是 `ui/native.tsx`，通过 host 与真实运行状态连接；旧版网页仅供独立核心兼容测试，不再由原生客户端打开；`apps/windows/` 管理 Windows 通知区域和系统代理，`apps/linux/` 管理 Plasma 托盘、系统代理、授权和 deb 安装资源，`apps/android/` 包含 Rust JNI 桥接和 Android `VpnService`。

- Mihomo 源码与发行版：<https://github.com/MetaCubeX/mihomo>
- Windows TUN 配置与运行时更新流程参考 clash-verge-rev 和 FlClash：<https://github.com/clash-verge-rev/clash-verge-rev>、<https://github.com/chen08209/FlClash>。
- zashboard 源码与发行版：<https://github.com/Zephyruso/zashboard>
- NSH 0.11.1 源码与发布包：<https://github.com/longbridge/nsh>（Apache-2.0，见 `notices/nsh-LICENSE-APACHE.txt`）。主界面设计参照 FlClash 主仓库快照及页面结构（DNS 功能参照 Clash Meta for Android，规则操作参照 Clash Verge Rev）（commit `3bd22c4`），使用 Relay 自有代码和图标，不复制 FlClash 品牌素材或其代理引擎。
- 圆形国旗来自 [Circle Flags](https://github.com/HatScripts/circle-flags) 固定 commit `0f94d537e974943ed747e05f9f2c97b4320f85b4`，MIT 许可见 `notices/circle-flags-LICENSE.txt`（离线渲染为 192px PNG）。
- Relay 使用 GPL-3.0。zashboard 的 MIT 许可见 `notices/zashboard-LICENSE.txt`。

- Material Color Utilities 0.3.0（Apache-2.0，`notices/material-color-utilities-LICENSE.txt`）：HCT 动态主题，`ui/theme-palette.mjs` 为入口；更新时在 ui 目录先 npm ci，再运行 `npx esbuild theme-palette.mjs --bundle --format=esm --minify --legal-comments=eof --outfile=theme-palette.bundle.js`。
