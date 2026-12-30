# 工程审计与性能基线

本文记录 0.2.14 整治针对的真实瓶颈、跨平台边界及后续维护重点。基线代码为 0.2.13（`542cced09715e41f1e46154e8fcb7a8066781ec7`）。初始性能基线使用公开 Mihomo v1.19.34 和合成配置；本版升级为 v1.19.36 后逐项做真实核心回归，不使用真实订阅或用户连接记录。

## 跨平台架构

目前适合继续维护 Windows、Linux、Android：共享 NSH 界面和 Rust 业务层没有必要重写。平台差异集中在原生宿主、系统代理、托盘、进程权限和 VPN 文件描述符的生命周期。桌面 NSH 原生宿主使用独立 Cargo 工作区，避免 GTK/Windows 渲染依赖进入 Android。

| 边界 | 职责 |
| --- | --- |
| `ui/` | NSH 页面、交互、主题、按需状态订阅；禁止模拟真实核心数据 |
| `crates/core/` | 原始订阅、配置校验、运行配置、Mihomo 控制器、共享业务 |
| `apps/windows/`、`apps/linux/` | 本机系统代理、托盘、进程/权限生命周期 |
| `apps/desktop-ui/`、`apps/desktop_ipc.rs` | 原生渲染及桌面私有进程通信 |
| `apps/android/` | Android VPN 授权、应用 UID 路由、JNI、NSH 宿主 |

Windows、Linux、Android 均使用互斥的匹配 target Cargo feature；不能使用 `--all-features` 代替平台测试。跨平台公共协议应保持行为一致，平台专属能力不应复制进共享业务层。

## 性能测量

### 核心快照

Linux 主机调试构建，实际运行官方核心；600 节点、1,201 规则、一个通过本地 CONNECT 的活动连接，各 9 次轮询取中位数。同一优化构建的兼容全量接口与按需范围接口对比：

| 快照 | 中位耗时 | JSON 载荷 |
| --- | ---: | ---: |
| 全量 | 291.1 ms | 387,010 B |
| 仪表盘 | 24.0 ms | 1,406 B |
| 连接页 | 4.3 ms | 1,246 B |

复现：`RELAY_TEST_CORE=/path/to/mihomo cargo test -p relay-core --no-default-features --features linux --test snapshot_scope -- --include-ignored --nocapture`，使用已校验的核心；测试见 `crates/core/tests/snapshot_scope.rs`。设备负载影响绝对耗时，结果不是生产设备上的端到端响应时间或 FPS。

快照按可见页面保留必要字段，仍兼容全量接口；连接观察历史不因切页丢失。控制器 HTTP 客户端复用连接，缓存配置解析结果。Geo 更新采用 64 KiB 流式验证、磁盘暂存及失败回滚，避免同时持有整份新旧文件（原上限合计约 256 MiB）。这不是整应用 RSS 降低 256 MiB 的实测值。

### Linux 页面渲染

NSH 0.11.1，无头原生布局 1120×760，700 连接、400 日志、12×120 节点。在请求/日志页访问后，静置关于页 9 秒；另测关于/工具间三次往返。

| 原生渲染计数 | 原版 | 优化后 |
| --- | ---: | ---: |
| 静置额外操作 | 2,677 | 0 |
| 静置额外挂载项 | 1,992 | 0 |
| 静置额外布局 | 1,266 | 0 |
| 往返切页操作 | 2,092 | 843 |
| 往返切页挂载项 | 2,348 | 1,242 |
| 往返切页布局 | 1,420 | 573 |

退出的二、三级页面在动效结束后释放渲染树；快速切换最多同时保留两个过渡层；减少动效仍有效。保留页面必要偏好、筛选与观测历史。测试见 `ui/performance.test.tsx`：`nsh test ui/performance.test.tsx --release`。工作量计数不是物理 GPU 帧率、功耗或 RSS。

### Linux 系统代理

原宿主每次状态读取最多同步执行 8 次 `kreadconfig6` 与 13 次 `gsettings`，在高并发测试负载下 21 次真实查询中位耗时 1.94 秒。新版 UI 查询读取已验证状态，不启动上述子进程；独立观察线程检查外部变化，操作时仍立即进行真实设置读回、恢复与错误处理。批量读取仅限无认证凭据的 GSettings 子 schema，后台核对最多 18 次子进程，正常情况下无系统代理所有权时不执行设置查询。KDE/GSettings 实际读回、设置重定向、保留外部修改和恢复的原生回归在独立 CI 容器中进行。

## 安全边界

- 控制器须直连回环且禁止环境代理、重定向；原生状态不携带旧面板 bearer URL。订阅凭据、令牌不能写入公开日志或测试快照。
- 原始 YAML 保留；运行配置的受管理监听器、TUN 和控制器不得绕过 Relay 的本地监听与路由状态。HTTP provider 缓存不能覆盖 Relay 自有文件。
- Android 应用名单基于实际安装 UID，保存成功前应使用新 VPN 接口和核心完成应用。空白名单不能意外退化为全应用代理；失败回滚必须使用新的授权接口，不能复用已被 Android 撤销的文件描述符。
- 修复 RustSec 已知的 JSON 解析拒绝服务与 D-Bus 断连问题，锁定依赖版本，不进行无关大版本升级。不使用未经校验的下载替换核心或 Geo 数据。Linux 提权辅助程序只允许 root 控制且不可被普通用户写入的路径。

## 异步调度与依赖审计（2026-12-29）

耗时订阅下载、节点/策略组测速、Geo 校验暂存、通过核心的出口 IP 探测采用有界后台任务和准备/执行/提交三阶段；网络等待不持有共享 Engine 锁。配置版本、路由代次和退出取消标志检查防止旧结果覆盖新配置。直接出口探测保留必要的路由串行边界，规则集变更和 VPN/TUN 接管保持安全原子事务。Windows/Linux 私有 IPC 按请求 ID 关联响应并允许快照越过耗时任务；Android 使用有限 IO/包信息队列，VPN 生命周期与应用 UID 策略仍串行。生命周期关闭取消等待中的请求，不向销毁界面发送回调；已开始的原子提交完成或恢复。所有类型检查、短计算保持同步，不引入仅为了 `async` 语法而增加的运行时。

Linux 包和依赖审计使用 Ubuntu 26.04 官方 resolute 软件包元数据及实际 NSH 0.11.1 ELF 的 `DT_NEEDED`。`libgtk-4-1` 在目标发行版实际版本为 4.22.2，它提供 GTK4、Pango/Cairo/GLib/GIO 等真实渲染链，并不是 Chromium/Electron 或 GTK 4.1。`libkf6config-bin` 是 KDE Frameworks 6 工具。保留的直接运行依赖有明确调用方：

| 类别 | 运行时用途 |
| --- | --- |
| libc6、libgcc-s1、libgtk-4-1、fonts-noto-cjk | 原生 launcher/NSH 界面与中文字体 |
| kdialog、libkf6config-bin、libglib2.0-bin、gsettings-desktop-schemas、dbus-bin | 文件选择、错误显示、KDE/GNOME 代理设置与实际 KIO 重载 |
| pkexec、Polkit 认证代理、libcap2-bin、Python、CA 证书 | TUN 授权和受控提权工具，不强推重复 KDE 认证代理 |
| systemd | 用户服务、状态恢复与开机自启动 |

移除直接 `xdg-utils`（NSH URL 使用 GTK/GIO，不使用未配置的传入 URL 关联）及 Ubuntu Essential 的冗余 `util-linux` 声明（仍有系统自带 runuser）。Xvfb/Openbox 和轻量 LXQt Panel（仅启用 SNI）属于一次性原生 CI 测试环境，不属于发行包 Depends；日常 CI 不再安装 ImageMagick、strace 或完整 Plasma workspace。普通包不再包含 zashboard 网页资源、同步旧依赖和备用网页渲染；Linux launcher 有效普通/构建依赖树从用户最新 main 的 147 项（移除 fs2 后 146 项）降至 122 项（含 Rust 构建依赖计数，非 apt 软件包数量）。使用同一批实际 launcher/NSH 二进制、Mihomo/Geo 资源进行 DEB 打包 A/B，单独移除旧网页资源使包从 72,064,586 B 降至 62,524,440 B（约 9.1 MiB），安装空间少 11,895 KiB；不是最终版本的跨版本体积对比。

| 组件 | 此版决策 |
| --- | --- |
| Rust 1.101.0、NSH 0.11.1 | 截至审计日均为上游稳定版本，保持固定 |
| Mihomo 1.19.34 → 1.19.36 | 上游最新稳定版本，官方 Linux/Windows 文件和源提交 SHA 校验，真实核心回归 |
| Go 1.26.0 → 1.26.12 | 当前受支持 1.26 安全补丁，匹配上游 Mihomo 构建；不盲切 1.27 |
| ksni 0.3.9 → 0.4.0、zbus 5.19.1 → 6.9.0、signal-hook 0.3.18 → 0.4.7 | Linux 托盘/D-Bus/信号现代化，清除已废弃传递依赖 |
| serde_yaml → yaml_serde 0.10.7 / libyaml-rs 0.3.0 | 维护中的 YAML Organization fork；修复锚点合并绕过运行配置边界，保留原始 YAML；不宣称解决所有 YAML alias DoS |
| fs2 0.4.3 (2018) | 使用当前 Rust 标准库文件锁，不再依赖旧 crate |
| serde_json、serde、uuid、libc、tiny_http、Tokio、Rustls | 升级到核对的兼容补丁版本；旧网页专用 S3/ZIP 隔离至显式兼容特性 |
| JDK17、NDK r27d、Build Tools 35.0.1 | 使用项目现有 JDK/NDK/SDK 系列最新可验证补丁（NDK r30 是最新 LTS，暂不改换主版本）；保留 Android 系统/API 行为边界 |

`ureq 2.12.1`（上游 3.6.1）、`sha2 0.10.9`（0.11.3）、`windows-sys 0.59`（0.101）、`jni 0.21.1`（0.22.5）等涉及 API/平台兼容的跨版本升级不与本轮异步重构混在一起；其当前兼容分支已核对。旧兼容特性中的 rusty-s3/ZIP 不参与正式二进制构建。成熟但仍承担实际功能的库不因版本号小而删除。版本核对以 [crates.io](https://crates.io/)、[NSH releases](https://github.com/longbridge/nsh/releases)、[Mihomo releases](https://github.com/MetaCubeX/mihomo/releases)、[Go downloads](https://go.dev/dl/)、[RustSec](https://rustsec.org/advisories/) 和目标 Ubuntu 软件包索引为准，不能将一次审计说成永久无漏洞。

## 已识别的技术债（下一阶段按优先级处理）

1. **IPC 协议类型化。** 共享核心 `native_command`、TS 页面和 Android/桌面宿主仍通过字符串与动态 JSON 跨边界交互。应逐域引入有类型的命令/响应及协议回归测试，避免一次性改造所有调用方。
2. **继续缩短原子事务。** 订阅、Geo、测速及代理出口探测的网络 I/O 已在有界工作队列中脱离 Engine 锁；配置切换、路由变更、规则 provider 更新的提交仍串行，保留一致性与回滚。后续针对耗时提交做更细粒度的测量，不拆锁导致流量绕过代理。
3. **历史兼容代码。** 旧 `serve()` 网页设置、S3/WebDAV 和 zashboard 已从普通编译及发行包隔离，留在显式 `legacy-web` 兼容特性及历史测试，不再引入当前代理客户端不使用的编译依赖。PAC 仍保留。
4. **Windows 提权隔离。** 当前 TUN 提权会提升桌面宿主，长期应将最小权限操作迁入经过审核的独立辅助程序，并限制其加载的安装资源；此改造需单独进行管理员/普通用户与升级兼容测试。
5. **Linux 后台观察。** `kreadconfig6` 只提供单键读取；在验证原生订阅机制或 KConfig API 前保留实际读回，不以脆弱的配置文本解析牺牲代理恢复正确性。

统一流水线构建同一份 NSH release bundle，分别编译显式 Win/Linux/Android features，验证真实核心、安装后的原生桌面窗口及成功快照、正常退出和代理恢复，验证 Android APK 版本/签名/ABI/对齐/资源，并产生各平台安装包。日常 CI 不再自动重复窗口最小化、托盘恢复、重装、卸载、截图或全量 IPC 追踪；相关模块变更时专项验证，不增设第二条流水线。性能采样只用于针对性测试。真机 GPU、整应用常驻内存以及实际 Android VPN 应用联网需要目标设备另行量测；不可把无头计数或 APK 签名检查写成真机结果。

### 0.2.15 Linux 页面切换

NSH 0.11.1 GTK 后端在动画祖先缩放时禁用连续圆角阴影和部分裁剪缓存，变换更新还会触发父控件的 `queue_allocate()`。默认 Linux 页面过渡改为静态旧页面上单一新页面的原生淡入（220ms），不绑定祖先 transform；用户主动选择的一级水平滑动仍保留。请求历史保持后台采样，进入请求页的额外快照延至这段淡入结束，正常轮询不变。

使用同一份 700 条连接、400 条日志及 12×120 节点合成 fixture、仅替换 `ui/native.tsx`，对工具→请求入口做 NSH 0.11.1 无头 A/B：

| 动画入口阶段 | 0.2.14 | 0.2.15 |
| --- | ---: | ---: |
| 额外主机快照请求 | 1 | 0 |
| 原生树操作 | 1,832 | 1,657 |
| 挂载项 | 1,429 | 1,290 |
| 布局 | 758 | 686 |

至动画及刷新完成时两版布局总数均为 1,780，即把工作移出动画关键时段，而非省略状态更新。GTK 源码确认默认路由动画由六个属性通道减至一个 opacity 通道；无头计数不包含 GTK/GPU 每帧成本，不代表实机 FPS。手机端不采用此 Linux 路由策略。

### 0.2.16 仪表盘与液态弹窗研判

- 状态与网络速度卡片的宽屏父容器使用顶部/底部拉伸对齐，卡片填充各自列；窄屏保留内容决定的高度。移除状态卡片独有的外部阴影。相同的 NSH 0.11.1 布局测试（仅补充定位 ID，不改变旧版布局）复现旧版卡片高度相差 40dp；新版 Windows/Linux 1120dp 布局的宽、高、顶部偏差均不超过 1dp，320/393dp 手机大字体内容布局也通过。
- FlClash 的 [Prism 弹窗](https://github.com/chen08209/prism_ui/blob/c661c8040033daac613f12e8bedae0f4d061e69f/lib/popup.dart#L757-L929) 使用独立弹簧驱动菜单扩张与圆角，平滑融合锚点液滴和超椭圆面板；菜单内容本身主要做缩放、透明度和短暂模糊。不是简单整体缩放，也不要求逐帧扭曲文字。
- NSH 0.11.1 的[原生 Canvas 动画值](https://github.com/longbridge/nsh/blob/v0.11.1/website/docs/canvas.md#L356-L358)和[裁剪插值](https://github.com/longbridge/nsh/blob/v0.11.1/docs/dev/styles.md#L325-L340)支持后续原生轮廓形变原型。固定最终布局，使用独立形变轨道，避免逐帧 JS 计算、布局及全页捕获；GTK ShaderEffect 有纹理下载/上传开销，Android 内容捕获也可能同步等待，暂不将额外 GPU 着色器引入桌面发行。形变原型需另行评估实际 60/120Hz 呈现帧时间；此轮仅研判，不增加新的液态特效。

#### 0.2.16 弹窗与页面切换全局复审

规则（工具栏、单条规则、策略选择）、日志（筛选、级别、三点菜单）、配置（新增、卡片三点、长按）、代理显示菜单、访问控制和 YAML 编辑选项现统一走共享原生菜单。NSH 0.11.1 的 GTK 装饰实现采用按轮廓和尺寸匹配的 [ClipPath 缓存](https://github.com/longbridge/nsh/blob/v0.11.1/crates/nsh-platform-linux/src/decor.rs#L310-L343)，变化的 48 点轮廓逐帧重建；[空间滤镜](https://github.com/longbridge/nsh/blob/v0.11.1/crates/nsh-platform-linux/src/view.rs#L913-L950)需要额外离屏处理，Windows Direct2D 同样每帧生成路径。桌面小菜单保留锚点缩放和淡入/淡出（180/140ms），移除这两个高开销通道，动画属性组从 4 减到 2；不关闭动效，不增加新的液态实现。Android 保留已有轮廓及条件着色器，并统一根据实际弹出方位选择锚点。

Linux 居中表单/详情采用 GTK 自身的显示及关闭过渡，不再额外缩放整棵表单；Linux 策略组列表切换只淡入，桌面代理选项层轻量淡入。Android 预测返回、手势切页、Windows 原有主导航及用户主动选择的 Linux 水平滑动不变。隐藏仪表盘停止旗帜/开关过渡，离开主题预览释放上一个缩略界面，取消/卸载时终止动画驱动。原生系统确认保持系统交互。

同一 240 条规则/400 条日志 fixture 的七处真实 UI 菜单打开 A/B，Linux、Windows 的无头 JS 树操作数、提交数、挂载数及布局数相同（规则行 53/3/70/56；日志三点 26/3/45/34；配置三点 98/3/101/80），说明减少的是后端逐帧绘制成本而非删减可操作控件。新增重复开关、边界及减少动效回归，静置 3.5 秒无额外 UI 工作。真实 KDE/Wayland、高刷新物理屏幕帧率尚需目标机测量；本地隔离 Xvfb 显示启动受 Unix socket 权限限制，不能把无头结果作为真实 FPS。

#### 0.2.16 安全复审

- 与 Mihomo 1.19.36 的实际 provider 字段解码对齐，HTTP/file provider 使用安全相对路径，拒绝写入/读取 Relay 管理文件和 Windows 特殊设备名；拒绝有歧义的字段大小写。原始 YAML 仍不改写。
- 核心进程不继承会覆盖已验证配置、控制器、密钥、启动钩子及安全路径策略的环境变量。启动日志逐段扫描，保留 64KiB 最近内容，避免网络异常时无界累积，TUN 错误仍即时识别；含跨块回归。
- 复查桌面私有 stdio IPC（固定方法、有限请求和行长度）、Android 导出组件与 VPN 权限、回环控制器、资源下载/摘要、异步队列与退出回收。Linux 的 zbus 更新至 6.10.0 及其必要配套版本，修复 [RUSTSEC-2026-0740](https://rustsec.org/advisories/RUSTSEC-2026-0740.html)；保持 Windows 原有 windows-sys 解析不变。旧兼容网页 ZIP 依赖与默认发行隔离。
- 此次未发现已验证的无认证远程命令执行路径，静态复审及有限回归不等于全量渗透或长时间内存分析。Windows TUN 目前仍在用户批准 UAC 后提升整个桌面宿主和核心；用户可写安装路径在提升前可能被本地同用户进程篡改。后续应单独设计仅承担 TUN 所需操作、安装于管理员保护路径的最小提权辅助进程，并做兼容测试，避免本轮破坏代理功能。

本轮本机回归：30 项共享核心单测；打包内真实 Mihomo 的 runtime、DNS、network（2）、preview、rules 共 6 项；Linux launcher 9 项通过（真实 KDE/GSettings 2 项留给 CI），提权辅助专项 2 项通过、1 项因环境所有权重映射跳过。Win x64、Android arm64 与 Linux x64 明确 feature 的锁定依赖树均检查，只有 Linux 的 ksni 托盘引入修复后的 zbus。单独 NSH desktop lock 未命中当前已知 RustSec 漏洞，bincode/chrono 有停止维护告警；旧网页特性的 ZIP 6 项公告不进入普通发行。

还须区分核心自带限制：持续运行的 Mihomo 日志文件在下次启动截断，UI 读取及启动日志内存已有限制，但长时间不重启的日志磁盘增长仍未轮换；官方 Mihomo 在 debug 级别挂载回环 debug 接口，未发现公网监听，但本机访问并非完全隔离；HTTP provider 的上游大小限制由配置控制。后续应进行长期资源压力测试、独立的核心诊断接口和权限架构评审。本轮无侵入替换官方核心或移除合法日志级别。

从实际随包核心的 Go build-info 作 OSV 模块版本匹配，官方 Mihomo 1.19.36（Go 1.26.12）还有 8 个 Go 模块版本命中公告范围（例如 [GO-2026-6888](https://pkg.go.dev/vuln/GO-2026-6888)、[GO-2026-6940](https://pkg.go.dev/vuln/GO-2026-6940)）；版本匹配不证明调用路径可达或漏洞可利用，且部分协议使用上游 fork。保持官方固定核心，待上游兼容修复与实际调用路径审计，不宣称零漏洞。
