# Relay 图标资源

此目录内的 13 个 SVG 为原始图标合集。桌面托盘使用彩色四态资源；浅、深单色版本一并保留，以备系统需要单色图标。Android 状态栏和快捷设置磁贴使用同形的白色矢量图，由系统统一着色。

- Linux 软件菜单和窗口分组使用原始 `relay-app.svg`。
- Windows 资源 `relay.ico` 含 16、24、32、48、64、128、256 px 图标，`relay.res` 为 ID 1 的 Win32 链接资源（主程序、NSH 窗口共用）。
- `tray-*.argb` 为 32×32、逐行排列的 ARGB 原始像素（含透明通道），直接用于 Linux SNI；Windows 转换为其本机 HICON 所需的 BGRA 像素及掩码。
- Android 自适应、单色、状态及磁贴图标位于 `apps/android/app/src/main/res`，保持原始 SVG 的标识路径和配色，缩放至 Android 自适应图标安全区域。

在仓库根目录安装 Inkscape、Python Pillow 和 LLVM 的 `llvm-rc` 后，运行：

```sh
python scripts/generate-icons.py
# 或使用指定的 LLVM Resource Compiler
python scripts/generate-icons.py --rc /path/to/llvm-rc
```

资源可重复生成，正常构建仅使用已提交的派生资源，不要求生成工具。发布时核对各平台软件图标和托盘状态的实际关联。
