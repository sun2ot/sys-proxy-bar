<p align="center">
  <img src="assets/icons/relay-app.svg" alt="Relay" width="104" />
</p>

<h1 align="center">Relay</h1>

<p align="center">
  使用 Mihomo 的跨平台代理客户端
</p>

<p align="center">
  <a href="CHANGELOG.md"><img alt="Development stage" src="https://img.shields.io/badge/stage-beta-orange" /></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-GPL--3.0-blue" /></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20Android-5865F2" />
</p>

Relay 是一个由 Rust 与 [Native Shell（NSH）](https://github.com/longbridge/nsh) 构建的 [Mihomo](https://github.com/MetaCubeX/mihomo) 客户端。三个平台共用原生交互界面，以 [FlClash](https://github.com/chen08209/FlClash) 为主要设计参考，同时采用各自的系统代理、TUN 与 VPN 能力。订阅、配置和核心运行均在本机完成。

**目前处于内测阶段。** 版本与变更参见 [更新记录](CHANGELOG.md)。本项目欢迎真实场景的使用反馈。

## 功能

- **仪表盘**：运行状态、上传下载速率、核心内存、出口 IP、国家/地区及订阅流量。
- **代理**：规则、全局、直连模式；独立策略组、节点选择、搜索与延迟测试。停止代理时仍可通过隔离的核心预览查看并测试节点，不开启系统代理或 VPN。
- **配置**：链接订阅及本地 YAML 导入、刷新、切换、编辑、核心校验；运行配置与原始订阅分离，更新失败保留上一份可用配置。
- **网络管理**：DNS 快速设置及覆写、IPv6、规则编辑和规则集更新、日志级别和请求详情。
- **系统集成**：Windows 系统托盘、KDE Plasma 托盘与原生 TUN；Android VPN、分应用访问控制和快捷设置磁贴。
- **外观**：跟随系统、浅色、深色和纯黑主题，自定义主题色、文字缩放、浮动导航及动画设置。

## 下载与安装

内测安装包随测试版本单独提供，或从通过验证的 [GitHub Actions](https://github.com/sun2ot/sys-proxy-bar/actions) 构建产物取得。现有 [GitHub Releases](https://github.com/sun2ot/sys-proxy-bar/releases) 保留旧版 SysProxyBar，尚不是 Relay 的正式发行入口。

| 平台 | 要求 | 安装方式 |
| --- | --- | --- |
| Windows | x64 | 运行 `Relay-<版本>-windows-x64-setup.exe` |
| Linux | Kubuntu 26.04，amd64 | `sudo apt install ./Relay-<版本>-kubuntu-26.04-amd64.deb` |
| Android | Android 10（API 29）及以上，arm64-v8a / x86_64 | 安装同架构 APK（内测通常提供 ARM64） |

Windows 从开始菜单打开，Linux 从应用菜单打开。Android 更新需要相同应用 ID 与签名；内测版保持使用 `net.relay.client.beta`。CI 产物使用独立测试应用 ID `net.relay.client.ci` 和临时测试签名，可与 Beta 并行安装，不能覆盖升级 Beta，也不是长期发行签名。不要卸载旧版本后再尝试解决签名不一致，先备份订阅和原始配置。桌面端升级或卸载前，通过托盘“退出”正常关闭程序；安装包不会主动清除用户配置。

## 快速开始

1. 在「配置」添加订阅链接或本地 YAML，启用需要使用的配置。
2. 在「代理」选择出站模式、策略组和节点，或点击延迟测试。
3. 在「仪表盘」开启桌面系统代理、TUN 或 Android VPN；初次建立 TUN/VPN 需系统授权。
4. 从「工具」进入请求、规则、日志、网络、DNS、访问控制（Android）和主题设置。

桌面关闭窗口后托盘继续运行；托盘的「退出」停止 Relay 所属 UI 与核心，恢复接管前的代理设置。托盘使用彩色状态图标，悬停或菜单可查看系统代理与 TUN 的各自状态：

| 未连接 | 正在连接 | 已连接 | 连接异常 |
| :---: | :---: | :---: | :---: |
| <img src="assets/icons/tray-disconnected-color.svg" width="28" alt="未连接" /> | <img src="assets/icons/tray-connecting-color.svg" width="28" alt="正在连接" /> | <img src="assets/icons/tray-connected-color.svg" width="28" alt="已连接" /> | <img src="assets/icons/tray-error-color.svg" width="28" alt="连接异常" /> |

Android 的状态栏与快捷设置图标由系统着色。若首次未添加 VPN 磁贴，可从快捷设置的编辑面板手动添加「Relay VPN」。

## 架构与配置

```
ui/                NSH 共享 TSX 界面
crates/core/       Rust 业务层：配置、订阅、核心进程与控制器
apps/windows/      Windows 托盘、系统代理与 TUN
apps/linux/        Linux 托盘、系统代理与 TUN
apps/desktop-ui/   NSH 桌面原生进程
apps/android/      Android VPN、JNI 与 NSH 宿主
scripts/           构建、安装包及平台验证
```

- 每个客户端独立运行官方 Mihomo；控制器仅监听本机回环，运行配置由核心校验后启用。原始 YAML 不因 DNS、规则、模式或端口设置而被覆盖。
- Windows 系统代理与配置的 `mixed-port` 联动；TUN 使用 mips 栈。Linux 在 KDE 与 GSettings 下管理系统代理，TUN 默认使用 gVisor 栈，用户服务退出时恢复代理。Android 使用原生 VPN 接口，CMFA 核心切换模式时可能需要短暂重启。
- 出口 IP 查询会向 HTTPS IP 查询服务公开请求出口 IP，不上传订阅或控制器令牌。运行中通过核心探测，失败时不会降级为直接连接。
- 数据位置：Windows 为 `%LOCALAPPDATA%\RelayClient`；Linux 为 `${XDG_DATA_HOME:-$HOME/.local/share}/relay`；Android 为应用私有目录。

性能实测、跨平台边界及技术债详见 [工程审计与性能基线](docs/ENGINEERING.md)。

## 从源码构建

统一流水线使用 Rust **1.101.0**、Native Shell **0.11.1**、Mihomo **1.19.36**。构建脚本下载并校验固定版本的上游组件，平台按照各自 Cargo feature 与 target 编译。

```sh
nsh check ui
nsh test ui/*.test.tsx
nsh build ui --release
cargo fmt --all -- --check
```

### Windows x64

需要 PowerShell 7、MSVC C++ Build Tools、Windows SDK、Inno Setup 6.5+。

```powershell
rustup target add x86_64-pc-windows-msvc
./scripts/build-windows.ps1
```

生成 `build/Relay-<版本>-windows-x64-setup.exe` 及 SHA-256 校验文件。通过 `-InnoSetupCompiler` 可指定 ISCC.exe 的路径。

### Linux amd64

需要 PowerShell 7、Python 3.11+、GTK4 4.14+ 开发库。在 Linux 宿主编译原生界面并打包（已验证 glibc 2.39 基线；目标系统 Kubuntu 26.04）。

```powershell
rustup target add x86_64-unknown-linux-gnu
./scripts/build-linux.ps1 -Python python3
```

生成 `build/Relay-<版本>-kubuntu-26.04-amd64.deb` 及 SHA-256 校验文件。Windows 交叉打包需要用 `-LinuxUiBinary` 指定已在 Linux 构建的原生界面进程。

### Android

需要 JDK 17、Go 1.26.12、Android SDK Platform 35 / Build Tools 35.0.1、NDK r27d（27.3.13750724）；Linux 还需 Python 3、curl 和 unzip。设置 `JAVA_HOME`、`ANDROID_HOME`。

```sh
rustup target add aarch64-linux-android x86_64-linux-android
RELAY_ANDROID_ABIS=arm64-v8a ./scripts/build-android.sh
```

Windows 宿主也可运行 `./scripts/build-android.ps1`。内测构建需指定现有测试身份与签名后设置 `RELAY_ANDROID_PACKAGE=net.relay.client.beta`（Linux 环境变量），生成 `build/android/Relay-beta-debug.apk`；正式应用的调试构建结果为 `Relay-debug.apk`。使用 `--release`（PowerShell 为 `-Release`）生成待签名 APK。发行测试身份须保留原有签名，首次创建内测签名需明确设置 `RELAY_CREATE_BETA_DEBUG_KEY=1`。

## 测试与贡献

提交修改前阅读 [AGENTS.md](AGENTS.md)，更新 [CHANGELOG.md](CHANGELOG.md)，并运行对应平台测试。Cargo 平台 feature 互斥，不以 `--all-features` 代替跨平台验证。

| 目标 | Feature | Rust target |
| --- | --- | --- |
| Windows | `windows` | `x86_64-pc-windows-msvc` |
| Linux | `linux` | `x86_64-unknown-linux-gnu` |
| Android | `android` | `aarch64-linux-android` / `x86_64-linux-android` |

Linux 使用 NSH 原生 GTK4 渲染、KDE/GSettings 系统代理与 SNI 托盘。普通安装不需要浏览器运行时、构建工具或完整 Plasma 测试组件。详细运行依赖和版本审计见 [工程审计](docs/ENGINEERING.md)。

真实 Mihomo 验证（在对应平台使用已校验核心）：

```sh
cargo test -p relay-core --no-default-features --features linux --target x86_64-unknown-linux-gnu native_commands_use_real_mihomo -- --ignored
```

```powershell
./scripts/components.ps1 windows
cargo test -p relay-core --no-default-features --features windows --target x86_64-pc-windows-msvc native_commands_use_real_mihomo -- --ignored
```

旧网页设置、S3/WebDAV 同步及 zashboard 仅用于明确启用的 `legacy-web` 兼容测试，不包含在当前发行包。对应历史测试可先运行 `./scripts/components.ps1 windows -LegacyWeb`，再使用 `--features windows,legacy-web`；Linux PAC 服务仍为正式功能。

Windows 的 `wininet_request_and_restore` 忽略测试会短暂切换当前用户系统代理，须在独立测试环境执行后确认恢复。统一 CI 在 pull request、main 更新、手动运行时检查 NSH 与 Rust 平台 feature，生成 Windows x64 安装程序、Kubuntu amd64 DEB 及 Android ARM64 测试 APK，并验证实际包内容。`scripts/test-windows-launch.ps1` 和 `scripts/test-linux-launch.sh` 在隔离环境验证实际安装的主窗口、真实 host IPC、核心和正常退出；KDE/GSettings、WinINet 代理恢复保留原生测试。不在每次构建执行截图、最小化/托盘恢复、同版本重装或完整卸载；改动相关实现时再进行专项验证，不在日常代理会话执行。

故障反馈请开 [Issue](https://github.com/sun2ot/sys-proxy-bar/issues)，说明版本、平台、复现步骤。桌面主窗口未出现时，可附用户数据目录的 `ui-startup.log`；分享日志前不要包含订阅地址或控制器密钥。

## 许可与致谢

Relay 使用 [GPL-3.0-only](LICENSE)。第三方组件许可位于 [notices](notices) 与发布包中。

感谢 [Mihomo](https://github.com/MetaCubeX/mihomo)、[Native Shell](https://github.com/longbridge/nsh)、[FlClash](https://github.com/chen08209/FlClash)、[Clash Meta for Android](https://github.com/MetaCubeX/ClashMetaForAndroid)、[Clash Verge Rev](https://github.com/clash-verge-rev/clash-verge-rev)、Circle Flags 和 Material Color Utilities 等开源项目。
