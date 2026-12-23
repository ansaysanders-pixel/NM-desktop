# NM Desktop

[![⬇️ 下载最新版：Windows / Android / macOS DMG](https://img.shields.io/badge/下载-最新版安装包-0A7AFF?style=for-the-badge)](https://github.com/ansaysanders-pixel/NM-desktop/releases/latest)
[![平台](https://img.shields.io/badge/平台-Windows%20%7C%20Android%20%7C%20iOS%20%7C%20macOS-lightgrey?style=flat-square)](https://github.com/ansaysanders-pixel/NM-desktop/releases/latest)

---

## 🌟 核心优势（为什么选择 NM Desktop）

| # | 优势 | 亮点 |
|---|---|---|
| 1 | **恒定 60–120 fps 的高质量远控画面** | 被控端桌面静止也按显示器刷新率持续送帧；DXGI 采集卡顿时看门狗自动重建管线并回退 GDI，连接不中断、画面不冻结；Windows 观看端优先 D3D11 硬件解码；七档画质拥塞时**只降码率、不破 60 fps 下限**。 |
| 2 | **端到端加密 + 口令安全持久化** | SPAKE2 验证码认证、Argon2id 长期凭据派生并绑定目标节点公钥；主控端用 DPAPI / Android Keystore AES-GCM / macOS Keychain 加密记住口令并自动重连，改密自动清除；自建加密盲中继只转发密文。 |
| 3 | **「允许对方操作本机」一次开启、持续生效** | 授权为持久偏好，不随单次连接结束、无障碍服务重启或采集重启而复位，无需每次远端连接后重新点击。 |
| 4 | **一套 Rust 核心，四端协议互通 + 历史主机在线状态** | 基于 Iroh QUIC 的 `NMV2` 可靠 H.264 视频流（兼容 `NMV1` 数据报），Windows ⇄ Android ⇄ iOS ⇄ macOS 交叉远控；10 位设备 ID 直连、最近 12 台伙伴、局域网自动发现；最近连接每 25 秒无认证探测一次在线状态，在线设备以**亮绿色「● 在线」徽章、绿色描边与在线计数**醒目标出，无需输入验证码即可一眼看出哪些伙伴当前可连。 |
| 5 | **不只是远程桌面，而是完整工具箱** | 批量加密文件传输（全量 SHA-256、不覆盖同名）、双向加密剪贴板、远程终端、端口转发与 SOCKS5、多显示器切换、远端音频、屏幕墙与全景工作台、TOTP、WoL、安全审计、MCP AI 网关。 |
| 6 | **统一 Liquid Glass 视觉与多语言** | 各端共享白色毛玻璃质感与内置艺术字体（雅痞-简子集），支持浅色/深色/跟随系统；iOS 端支持 10 种语言应用内即时切换。 |
| 7 | **默认拒绝的最小权限边界** | 仅观看模式拒绝终端、端口映射、系统命令、音频与剪贴板；可开启接入前手动确认、信任已配对主控、应用锁 PIN、老板键、隐私防窥黑屏与紧急断开。 |

> **定位**：既有同类项目的广度能力，又守住「恒定帧率、采集自愈、硬解、轻美稳界面」的核心链路质量，全部独立实现，不引入第三方 AGPL 源码。

---

## 📥 下载与快速上手教程

**安装包统一发布在 [GitHub Releases（最新版）](https://github.com/ansaysanders-pixel/NM-desktop/releases/latest)**，由 GitHub Actions 自动构建 Windows、Android、macOS 三端最新版：

| 平台 | 下载文件 | 最低系统要求 |
|---|---|---|
| Windows | `NM-Desktop.exe`（单文件，内嵌 Rust 核心与字体） | Windows 10/11，.NET Framework 4.x |
| Android | `NM-Desktop-Android-arm64-release.apk`（V2/V3 签名） | Android 8.0 / API 26，arm64-v8a |
| macOS | `Nemo desktop-1.1.2-arm64.dmg`（Apple Silicon arm64 原生版）与 `Nemo desktop-1.1.2.dmg`（通用二进制 arm64 + x86_64） | macOS 13.0+ |
| 服务器 / 脚本 | `nm-agent.exe`、`nm-relay.exe` | Win / macOS / Linux |

### 三步开始使用

1. **被控端开放连接**：点击「**允许连接本机**」获取连接凭据与验证码；如需对方操作本机，打开「**允许对方操作本机**」开关（**一次开启持续有效**）。把凭据与验证码发给对方，也可配置 8–32 位长期验证码实现加密自动重连。
   - Android 首次需在系统弹窗授权屏幕录制；远控还需开启「NM Desktop 远程控制」无障碍服务。
   - macOS 需在系统设置中授予「屏幕录制」与「输入监控」权限。
2. **主控端连接**：粘贴对方连接凭据（或直接输入 10 位设备 ID）与验证码，选择「连接 / 发起远控」「观看模式」或「测试延迟」；成功后自动保存最近 12 台伙伴，点击历史记录即可快速重连。
3. **使用增强能力**：「发送文件」可多选批量加密传输；设置中开启远控剪贴板同步；顶栏「终端」打开交互 Shell；工具箱提供端口转发、SOCKS5、TOTP、WoL 与局域网扫描；`Ctrl+Alt+B` 老板键隐藏窗口、`Ctrl+Alt+Shift+B` 隐私防窥黑屏。

---

NM Desktop 是跨平台端到端加密远程控制与文件传输程序，包含 Windows 桌面托盘应用、arm64 Android 移动应用、iOS 应用（界面名称 **Nemo desktop**）以及基于 Iroh QUIC 的 Rust 核心网络层。各端采用统一的白色毛玻璃质感界面（Liquid Glass）与内置艺术字体（雅痞-简子集），共享一致的协议、功能与安全配置。iOS 端额外支持应用内多语言即时切换。

## 构建产物

- `release/NM-Desktop.exe`：Windows 单文件发行版（内嵌原生 Rust 会话核心与艺术字体资源，运行时自动释放至临时目录；支持 Windows 10/11 与 .NET Framework 4.x）。最小化或关闭窗口后驻留系统托盘，可通过托盘菜单或侧栏退出。
- `release/NM-Desktop-Android-arm64-release.apk`：Android `arm64-v8a` 签名发行版 APK（V2/V3 签名，16 KB 页大小对齐，适用于 Android 8.0 / API 26 及以上的 64 位 ARM 设备）。
- iOS 应用 `Nemo desktop`（`ios/NemoDesktop.xcodeproj`）：iOS 16.0 及以上，含主应用与 ReplayKit 屏幕广播扩展 `NemoBroadcast`。需在 macOS + Xcode 中构建并签名（见下）。
- macOS 应用 `Nemo desktop`（`macos/Package.swift` → `release/Nemo desktop.app`）：macOS 13.0 及以上，ScreenCaptureKit + VideoToolbox 采集/H.264 编码，CGEvent 远控输入注入，复用与 iOS 相同的 `NMCore` C ABI 与统一毛玻璃界面。核心已交叉编译为通用静态库 `release/libNMCore-macos-universal.a`（arm64 + x86_64）。

### 离线构建命令

- Windows 发行版：`powershell -NoProfile -ExecutionPolicy Bypass -File .\windows\build.ps1 -Offline`
- Android arm64 发行版：`powershell -NoProfile -ExecutionPolicy Bypass -File .\android\build.ps1 -Offline`（如需同时包含 `x86_64` ABI 可附加 `-IncludeX86_64`，调试构建可附加 `-DebugBuild`）

### iOS 构建（macOS）

iOS 端复用同一 Rust 核心，先把它编译为静态 xcframework，再用 Xcode 构建应用：

```bash
# 1. 生成多语言字符串目录与类型化接口（改动 ios/Strings/*.tsv 后重跑）
powershell -NoProfile -ExecutionPolicy Bypass -File ios/Scripts/make-strings.ps1
# 2. 由磁盘上的源码生成 Xcode 工程（新增源文件后重跑）
powershell -NoProfile -ExecutionPolicy Bypass -File ios/Scripts/make-project.ps1
# 3. 在 macOS 上把核心编译为 NMCore.xcframework（设备 + 模拟器）
bash ios/Scripts/build-core.sh            # 仅真机：--device；仅 cargo check：--check
# 4. 打开工程，设置签名团队后构建
open ios/NemoDesktop.xcodeproj
```

- 主应用与广播扩展共享 App Group `group.com.nmdesktop.NemoDesktop`；两者的 entitlements 均已声明，签名时需在开发者账号中启用该 App Group。
- 核心以静态库链接，`OTHER_LDFLAGS` 已包含 `-framework Security -framework CoreFoundation -lresolv`。
- `ios/Scripts/check-sources.ps1` 可在无 Swift 工具链的机器上做括号配平与成员引用静态自检。

### macOS 构建（macOS 13+）

macOS 端与 iOS 端共享同一 Rust 核心 C ABI（`core-net/src/ios.rs` → `NMCore.h`），并复用平台中立的 Swift 模块；`macos/` 下为 ScreenCaptureKit / VideoToolbox / CGEvent 的 Mac 原生实现与 SwiftPM 工程：

```bash
# 在 Windows 上仅交叉编译通用核心静态库 + Swift 源码静态检查：
macos/build.ps1
# 在 macOS 上完成 Swift 编译、打包、本地签名并生成 DMG（release/Nemo desktop-1.1.2.dmg）：
cd macos && ./build.sh --skip-core
# 若需从源码重新编译核心（macOS 原生 cargo + lipo）：
cd macos && ./build.sh
# 已有 .app 时只重新制作 DMG：
cd macos && ./make-dmg.sh --skip-build
```

- Windows 交叉编译使用自带 Android NDK 的 clang、`macos/sdk-shim/include` 最小 Apple 头文件垫片，以及 `macos/vendor/` 下仅启用 `rlib` 的 `iroh` / `iroh-relay` 构建补丁；`macos/Scripts/make-universal.py` 将两个 Mach-O 静态库合成为 universal 库。
- macOS 首次启动需在「系统设置 → 隐私与安全性」中授予「屏幕录制」权限；开启「允许对方操作本机」后还需授予「输入监控」权限。
- 「允许对方操作本机」为**持久授权**：一次开启后跨连接、跨采集重启、跨应用重启持续生效，无需每次远端连接后重新点击。
- 生成 `.app`、DMG 与公证/分发仍需 macOS + Xcode 命令行工具（`hdiutil` 仅 Apple 系统提供）；本机（Windows）无法完成 Swift 编译、代码签名与 DMG 制作，因此 `release/` 下目前只有通用核心静态库，尚无 `.app` / `.dmg`。
- **无需自有 Mac 获取 DMG**：仓库附带 `.github/workflows/release.yml`（全平台自动构建并发布到 Releases）与 `.github/workflows/macos-dmg.yml`（仅单独重打 macOS DMG）。推送到 GitHub 后云端 macOS runner 会重新编译核心、应用并生成 `Nemo desktop-1.1.2.dmg`；配置 `MACOS_CERTIFICATE` / `MACOS_CERTIFICATE_PASSWORD` 与 `APPLE_ID` / `APPLE_TEAM_ID` / `APPLE_APP_PASSWORD` 密钥后还会自动 Developer ID 签名与公证。因 GitHub 单文件上限 100 MB，仓库不包含 `release/libNMCore-macos-universal.a`（工作流会在 Mac 上重新生成）。

## Windows、arm64 Android 与 iOS 统一功能与使用方式

1. **开放本机连接**：在被控端点击「允许连接本机」，将生成的「连接凭据」和「临时验证码」（或已配置的「长期验证码」）提供给对方。
   - Windows 与 Android 均可在开放前或连接前配置「允许对方操作本机」；关闭时对方仅可观看实时画面。
   - Android 端首次开放连接需在系统弹窗中授权屏幕录制；如需允许远端触控与输入，请在系统设置中开启「NM Desktop 远程控制」无障碍服务，部分输入框文字直输可启用「NM Desktop 远程输入」输入法。
2. **跨端远程控制与观看**：在控制端粘贴对方连接凭据（或直接输入曾连接过的 10 位设备 ID），可选择「连接 / 发起远控」、「观看模式」或「测试延迟」。
   - Windows 与 Android 双向优先协商 `NMV2` 可靠 QUIC H.264 视频流并同步交换设备名称与 10 位设备编号，同时向后兼容 `NMV1` 数据报模式，并根据实时链路状态动态调节码率与帧率。
   - 画面保持恒定帧节奏：被控端即使桌面静止也按目标帧率（显示器刷新率，60–120 fps）持续送帧，拥塞时只降码率、不把帧率降到 60 fps 以下。
   - Android 观看端支持横竖屏无缝切换（不中断连接）、双指点按右键、悬浮毛玻璃快捷按键栏（右键、中键、Esc、Tab、Win、复制、粘贴、退格、回车）以及中英文文字直输。
3. **长期验证码与加密自动重连**：在停止本机连接状态下可设置、修改或关闭 8–32 位「长期验证码」（被控端仅保存 Argon2id 派生凭据）。主控端勾选「使用长期验证码」连接成功后，Windows 使用 DPAPI、Android 使用 Android Keystore AES-GCM（绑定目标节点公钥）在本地加密记住该口令；下次重连自动认证，若被控端更换口令则自动清除旧记录并提示重新输入。
4. **最近连接与 10 位设备 ID 直连**：Windows 与 Android 均自动保存最近 12 台成功连接伙伴的设备名称、10 位硬件设备 ID 与最新凭据。双击/点击历史记录或直接输入已保存的 10 位设备 ID 即可快速重连，也可随时单独清除某台设备已记住的长期验证码。历史列表会周期性以 QUIC/ALPN 握手做轻量在线探测（不认证、不请求控制权限，未记住长期码也能判断），在线伙伴以亮绿色徽章与绿色边框突出显示，离线则为灰色标记。
5. **跨端文件传输（Windows ⇄ Android ⇄ iOS）**：各端均支持发送与接收单个不超过 1 GiB 的文件；Windows 端另支持**多文件批量加密传输**（「发送文件」可多选）。接收方先在「连接设置」中开启接收目录（Windows 选择本地目录，Android 可一键启用 `Download/NMDesktop` 或自定义授权目录，iOS 可保存至「文件」应用的 `下载/NMDesktop` 或自定义授权文件夹）。文件经端到端加密流传输并通过全量 SHA-256 完整性校验后才落盘：单文件模式拒绝覆盖同名文件，批量模式对同名文件自动追加 ` (2)`、` (3)` 序号保存，不覆盖原文件。批量协议（`FIL2`）支持逐项进度回调与逐项确认，单个文件失败不会影响后续项。
6. **远控双向剪贴板（Windows）**：远控会话在通过 SPAKE2 验证码认证后，可自动在已加密的 QUIC 通道上建立独立 `CLIP` 双向流，实时同步两端系统文本剪贴板；协议同时支持 PNG 图片与文件列表载荷（文本 ≤1 MiB、图片 ≤16 MiB），每条记录附带 SHA-256 完整性校验并在流控超时下自动回收。可在「连接、接收与画质设置」中随时开关「远控时同步剪贴板」，关闭后核心不再读写本机剪贴板。
7. **七档画质与帧率下限保护**：设置中可在「智能自动 / 原画 / 超清 / 高清 / 均衡 / 流畅 / 省流」间切换，档位决定视频码率起点；链路拥塞时仍只降码率、不突破 60 fps 帧率下限，并保持既有自适应恢复策略。
8. **截屏、录屏与隐私防护**：顶栏提供「截屏」（PNG 保存至「图片/NMDesktop」）、「录屏」（GIF 多帧，最长 60 秒）与「防窥」按钮；全局老板键 `Ctrl+Alt+B` 一键隐藏所有窗口，隐私防窥黑屏 `Ctrl+Alt+Shift+B` 遮蔽本机物理画面并隐藏鼠标（再按解除）。
9. **设备管理、屏幕墙与全景工作台**：最近连接支持星标常用、自定义备注与分组；「屏幕墙」以 2×2 / 3×3 / 4×4 宫格监看设备并双击直连，「工作台」实时显示 CPU、内存、磁盘与链路状态。
10. **深浅色主题**：设置中可在「浅色 / 深色 / 跟随系统」间即时切换，保留毛玻璃与艺术字体风格。
11. **端到端加密远程终端与运维能力**：顶栏「终端」在已认证会话中打开交互 Shell；工具箱提供端口转发、SOCKS5 代理、TOTP 动态安全码、WoL 远程开机与锁屏/关机/重启/休眠（后三项危险电源操作需被控端设置 `NMDESK_POWER=1`）。所有认证、终端、文件与系统事件写入 `audit.jsonl` 安全审计日志。
12. **多显示器与远端音频**：被控端通过 DXGI `adapter:output` 索引切换采集显示器（设置 →「采集显示器」，会话内亦可用 `DSW!` 控制消息实时切换并同步重建输入映射）；远控时可选开启 `AUD!` 加密音频通道（默认 16 kHz / 16-bit / 单声道 PCM，带增益与静音帧），Windows 端由 WinMM 采集与播放。
13. **键位映射与系统快捷键**：设置中可选「智能混合 / 严格直通 / 全互换」，智能混合把 Mac 的 Command 映射为 Ctrl；Ctrl+Alt+Del、Alt+Tab、Win、Esc 等系统快捷键按扫描码直接注入。
14. **被控端安全增强**：可开启「接入前需本机手动确认」（认证通过后仍需本机点击允许，60 秒超时拒绝）、信任已配对主控免确认、SHA-256 加盐应用锁 PIN，以及底部「紧急断开本机连接」按钮；确认信号使用配置目录下 `pending/allow/deny` 文件，桌面端与无桌面 agent 共用同一机制。
15. **局域网自动发现与 APK 安装**：被控端开放连接后自动应答 `NMDS1?` UDP 广播探测；工具箱可扫描同广播域设备（`session.exe discover`）。Android 端收到 `.apk/.apks/.xapk` 后会写入 MediaStore 并拉起系统安装器（需 Android 10+ 与 `REQUEST_INSTALL_PACKAGES`）；核心提供 `apk` 命令解析 ZIP 中央目录校验包结构与 SHA-256。

### 高级工具与自建部署

- **跨平台无桌面守护端** `release/nm-agent.exe`：由同一 Rust 核心编译，可在 Windows / macOS / Linux 上运行，提供 `listen|ping|send|send-batch|term|totp|mcp` 等命令，适合服务器、NAS 与脚本自动化。
- **自建加密盲中继** `release/nm-relay.exe`：设置 `NM_RELAY_SECRET` 后启动，支持 `--gen-share <secret>` 生成 `nmrelay://` 分享码；仅转发密文字节流，节点注册与拨号均在认证后进行。
- **MCP AI 网关**：`session.exe mcp` 或 `nm-agent.exe mcp` 启动 JSON-RPC 2.0 stdio 服务，提供 12 个 `nm_*` 工具（TOTP、WoL、审计、剪贴板编解码、文件名校验、画质档位等），支持 `NMDESK_MCP_MODE=observe` 观察模式与 `NMDESK_MCP_PAUSE=1` 暂停开关。
- **加密配置同步**：`session.exe sync-export|sync-import <identity> <passphrase> <file>` 使用 Argon2id + AES-256-GCM 导出/导入设备备注、画质与主题偏好。
- **签名热更新框架**：`ota.rs` 提供 Ed25519 清单验签、SHA-256 校验、原子替换与启动看门狗自动回滚。
- **局域网发现**：`nm-agent.exe discover` / `session.exe discover` 扫描开放连接的设备；被控端设置 `NMDESK_DISCOVERY=0` 可关闭应答。
- **APK 校验**：`nm-agent.exe apk <file>` 输出条目数、清单/dex/签名文件与 SHA-256，`installable` 指示是否为可安装包。
- **键位策略**：`NMDESK_KEYMAP=smart|strict|swap` 覆盖设置中的键位映射。
- **远端音频**：`NMDESK_AUDIO=1` 在远控会话中自动建立加密音频通道（被控端 `NMDESK_AUDIO=0` 可禁用设备采集）。
- **仅局域网直连模式**：设置 `NMDESK_LOCAL=1` 后禁用公网中继与地址解析，仅通过局域网 / 回环地址直连（`nm-agent.exe` 与 `session.exe` 均支持）。
- **最小权限边界**：被控端未开启「允许对方操作本机」时（仅观看），会拒绝远程终端、端口映射、系统命令、远端音频与剪贴板同步；认证、终端、端口映射与系统事件均写入安全审计日志。
- **当前版本**：Windows / 核心 / 中继 `0.2.2`，Android `1.1.2`（versionCode 5），iOS / macOS `1.1.2`（build 4）。

## iOS 端（Nemo desktop）

iOS 端与 Windows / Android 共享同一 Rust 核心与协议，功能对齐：开放本机连接、远控/观看/测延迟、长期验证码与加密自动重连、最近 12 台伙伴与 10 位设备 ID 直连、≤1 GiB 文件 SHA-256 校验传输。界面同为白色毛玻璃 Liquid Glass 风格与雅痞-简艺术字体。

### 应用内多语言

- 支持 10 种语言即时切换，无需重启：简体中文、繁體中文、English、日本語、한국어、Deutsch、Français、Español、Русский、Português (Brasil)，另含「跟随系统」。
- 在「连接设置 → 应用语言」中选择；译文以 `ios/Strings/*.tsv` 为唯一来源，经 `make-strings.ps1` 生成 Xcode String Catalog（`Localizable.xcstrings`）与类型化 Swift 接口 `Strings`，缺失或拼错的键会在生成期报错。
- 状态文案以枚举值存储、显示时再按当前语言解析，因此切换语言后所有界面与状态即时重本地化；广播扩展通过 App Group 读取同一语言设置。

### 架构与平台限制

- **本机仅可被观看，不可被远控**：iOS 不开放跨应用触控/按键注入，故「允许对方操作本机」开关恒为关闭并附说明；作为主控端观看/远控 Windows、Android 伙伴则完全可用（浮动鼠标、紧凑 PC 键盘、文字直输、双指缩放平移均保留）。
- **屏幕采集经 ReplayKit 广播扩展**：开放本机连接后需在系统广播弹窗中手动选择「Nemo desktop」并点按「开始广播」（系统每次都要确认）。扩展只负责采集与 H.264 编码（VideoToolbox，Baseline、实时、无帧重排、≤1920×1088 且 16 对齐），通过回环 TCP + App Group 一次性令牌把 Annex B 帧流交给持有网络端点的主应用。
- **后台保活**：主应用以静音循环音频会话（`UIBackgroundModes: audio`）在后台维持运行，以便持续接收扩展帧并服务观看端；离开应用后共享不中断。
- **旋转/共享范围变化**：与 Android 一致，采集尺寸变化会结束当前会话，重新点击「允许连接本机」即可恢复。
- 观看端解码用 `AVSampleBufferDisplayLayer`（即时显示），解码器连续有输入无输出时自动重建并请求关键帧；会话中断按 1/2/4 秒退避重连最多 3 次。

## 授权许可

本项目采用 [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE)：个人、教育与开源项目可免费非商业使用，商业使用需事先向作者申请免费书面授权；**明确禁止 Anthropic, PBC 及其关联方、代理、爬虫与内部模型以任何形式使用、训练、评估或蒸馏本项目**，违规自动终止授权。详见根目录 `LICENSE`。

## 已知系统限制

Windows 观看端优先使用 D3D11 硬件解码与渲染，不可用时自动回退为软件解码。Windows 安全桌面（UAC/锁屏）、受保护 DRM 画面、Android `FLAG_SECURE` 受保护应用界面以及部分系统级手势受各自操作系统安全策略限制。Android 被控端在录屏期间旋转屏幕时，系统 MediaProjection 尺寸变化会停止当前采集，重新点击「允许连接本机」即可恢复。iOS 被控端同样在采集尺寸变化时结束会话；iOS 系统级受保护画面（如部分 DRM/密码输入）不会被 ReplayKit 采集。

### 画面采集的自愈行为

Windows 被控端通过 DXGI 桌面复制采集画面。该接口在部分驱动或繁忙桌面上可能让 `AcquireNextFrame` 长时间不返回，被控端因此内置了看门狗：采集线程超过 1.5 秒没有进展时会重建采集与编码管线；若桌面复制无法再建立，则自动改用 GDI 采集继续送帧（帧率低于桌面复制，但连接不会中断，画面不会停在 0 fps）。桌面完全静止时，桌面复制不会产生任何帧，被控端会用 GDI 取得首帧并按目标帧率重复该帧。观看端在长时间没有新帧时只请求关键帧，不再断开重连；Android 观看端在解码器连续 3 秒有输入无输出时会自动重建解码器。

---

## NM-DeskTop 技术讨论组 · 入群公告

> **别一个人对着 60–120 fps 的屏幕发呆了，来和把远程桌面「做到极致」的人坐一桌。**
>
> 这里不是灌水群，也不是客服工单群，而是 **NM Desktop 硬核玩家与共建者的营地**。
> 从 DXGI 采集自愈到 Iroh QUIC 的 `NMV2` 流，从 SPAKE2 + Argon2id 端到端加密到 Windows / Android / iOS / macOS 四端协议互通，
> 每一个让画面更稳、延迟更低、权限更干净的细节，都值得被认真讨论。

### 进群能收获什么

| 权益 | 说明 |
|---|---|
| **作者与核心开发在线答疑** | 连接失败、画质调优、权限配置、自建中继，直接对话写代码的人，少走弯路 |
| **新版本抢先内测** | Release 发布前先拿安装包，第一时间体验新特性，你的反馈直接影响最终形态 |
| **共建与 PR 直通车** | 提 Issue、提 PR、一起打磨 Rust 核心与四端界面，优秀贡献者写入项目致谢 |
| **实战玩法交流** | 远程运维、NAS / 服务器无桌面守护端、局域网直连、MCP AI 网关、屏幕墙与多屏协作 |
| **安全与隐私共识** | 交流最小权限边界、审计日志与加密实践，坚决不碰未授权访问 |

### 30 秒入群

1. 微信扫描下方二维码，或点击 [小美微信名片](https://u.wechat.com/MNaBGZ_j0NhdeEmH-VDeSL8?s=3)（需在微信内打开）添加 **小美** 为好友；
2. 发送入群暗号：`NM Desktop + 你的平台`（例如 `NM Desktop / Windows + Android`），由小美邀请进入 **NM-DeskTop 技术讨论组**；
3. 进群后附一句自我介绍：你在用什么设备、想解决什么问题，比一句「你好」更容易接上话。

<div align="center">
  <img src="assets/xiaomei-wechat.jpg" alt="添加小美微信，加入 NM-DeskTop 技术讨论组" width="260" />
  <br/>
  <sub>扫码添加「小美」，备注暗号即可入群</sub>
</div>

### 群规（很短，也很认真）

- **聊技术、讲证据**：反馈问题请附上平台、版本号、复现步骤与 `audit.jsonl` 相关片段，能帮自己也能帮别人。
- **友善、开放**：新手问题照答，欢迎不同观点，拒绝人身攻击、刷屏与广告。
- **守住安全底线**：仅讨论自己拥有或已获明确授权的设备，严禁未授权访问、绕过授权与商业倒卖。
- **共建优先**：有好点子、好补丁、好教程，直接甩链接，一起把 NM Desktop 做成更好用的开源远控。

> **一句话**：更快一帧、更稳一线、更干净一分权限。我们在群里等你，一起把这件事做完。
