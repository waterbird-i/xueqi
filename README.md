# 雪栖

简体中文 · [English](README.en.md) · [日本語](README.ja.md)

这里是雪栖的 Rust 版。另有独立的 [Electron 版雪栖](https://github.com/waterbird-i/Frostline)。

雪栖把会累积的雪带到桌面和窗口上。缓慢横划可以滚雪球，快速划过只拨开表层。把雪球叠成雪人，或把黑白 dodo 拖到窗口上方，看它落到最先经过的可见窗沿，随窗口移动和缩放。

这是 [雪栖原版（Frostline）](https://github.com/waterbird-i/Frostline) 的独立 Rust 实现。Rust 负责模拟、输入、设置和调度，AppKit 与 Win32 负责桌面集成。画面由系统 WebKit 或 WebView2 绘制。资源随应用打包，运行和构建均不读取原版目录。

## 下载和安装

[雪栖 v0.3.2](https://github.com/waterbird-i/xueqi/releases/tag/v0.3.2) · [SHA256SUMS](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/SHA256SUMS)

| 设备 | 下载 |
| --- | --- |
| macOS · Apple 芯片 | [DMG](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-arm64.dmg) · [ZIP](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-arm64.zip) |
| macOS · Intel | [DMG](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-x64.dmg) · [ZIP](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-x64.zip) |
| Windows x64 | [安装版 Setup](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-Windows-x64-Setup.exe) · [便携版 Portable](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-Windows-x64-Portable.exe) |

- **macOS 13 或以上** — 打开 DMG，将「雪栖 Rust」拖到「应用程序」，双击打开。也可解压 ZIP 后打开其中的应用。
- **Windows x64** — 安装版仅为当前用户安装。便携版可直接运行。需要 WebView2 Runtime 和可用的 WebGL 2。

首次启动会展开面板。以后从菜单栏或通知区域打开，也可再次启动应用唤起面板。右键单击图标，选择「退出雪栖」。正常模式会保存设置。启用登录时启动、更换文件夹图标会修改真实登录项或选中的文件夹，请先确认目标。便携版也可能写入用户配置。

macOS 版仅有临时签名，未经 Apple 公证。本地 Gatekeeper 评估未通过，从网络下载后可能被系统拦截。已在 Apple 芯片 Mac 本地验证启动、退出、重开。Intel 和 Windows 只核过构建和包内容，未做对应真机验证。Windows 包无发布者签名。

### 自动更新

从 v0.3.1 起，雪栖在启动约 1 分钟后检查本仓库的最新 Release，之后每 6 小时检查一次。发现新版本后，会在后台下载对应的安装包，用同一 Release 的 SHA256SUMS 校验，并在退出雪栖时安装。面板底部的「检查更新」和右键菜单的「检查更新…」可随时手动检查。下载完成后点「重启并更新」即可立即换新。关闭「设置 → 自动更新」后，只有手动检查才会下载。

- **macOS** — 新版 ZIP 解压后先核对包标识、版本和签名，再换入原位置。应用所在目录不可写时（例如直接从 DMG 运行），只提示前往下载页。
- **Windows** — 安装版在退出后运行新的安装程序。便携版直接替换原文件。
- v0.3.0 没有更新入口，需要手动安装一次 v0.3.1，之后的版本就能自动更新了。

## 互动

- 开启「离开时屏幕结霜」后，从设定的离开时间起，霜花从四角沿屏幕边缘向内蔓延，约 10 分钟铺满。移动鼠标、点击或按键后，霜会从每块屏幕的中心向外化开。
- 开启鼠标互动后，慢划取雪，快划每笔最多掠去约 6 个逻辑点。抓起独立雪球可以堆叠，三颗组成雪人。面板的「派出铲雪车」会清掉铲刃碰到的独立球和雪人，正在拖动的球和未完成的两层堆受保护。
- Dock 顶和左右地面各有车道，窗沿单独派车。每趟按本段最高雪深等比定高，极薄雪保留约 18 点的车高，窄道按可用宽度缩小。
- 黑白 dodo 可以在下落途中再抓起。只有脚下、能站稳且未被遮挡的普通窗沿能接住它。窗口消失、最小化、被遮住或移出当前屏幕时会继续下落。取不到窗口几何信息时退回 Dock 或地面。跨屏按各屏处理，不能在不同屏幕间接力拖拽。

## 从源码构建

在 macOS 上准备 Rust 1.94 或更高版本、Xcode 命令行工具和 Python 3.11 或更高版本。打包前准备好所需 Rust 目标，先获取锁定依赖，之后打包使用离线模式。

```sh
cargo fetch --locked
cargo test --locked --lib --test home --test slope --test interaction --test surfaces --test update --test installer
cargo run --locked --bin xueqi-rust
```

- `sh tools/mac-package.sh candidate` 需要 `aarch64-apple-darwin` 和 `x86_64-apple-darwin`。
- `sh tools/windows-package.sh candidate` 从 macOS 交叉构建，需要 `x86_64-pc-windows-gnu`、Zig 0.14.1 和 NSIS 3.13。确保 `zig` 与 `makensis` 在 PATH 中。

产物位于 `dist/candidate/`，每次重建请改用新的目录名。源码中的动画纹理与图标已备齐，无需重新生成。项目沿用 [MIT 许可证](LICENSE)。原作、素材来源和再分发范围见[归属说明](NOTICE.md)，依赖许可见[第三方声明](packaging/ThirdParty.txt)。

## 圣诞装扮与雪地脚印

本机时间 12 月 20 日至 26 日，雪栖会给伙伴和雪人戴上圣诞帽，在有积雪的窗沿和 Dock 顶挂灯。设置里的「节日装扮」可随时关闭。省电画质下彩灯常亮。脚印全年保留，落雪会慢慢覆盖它们。

打开「用鼠标拨雪」，在主屏底部、Dock 两侧的积雪上慢慢横划滚雪球。每天有一份礼物，滚过埋藏点才会露出来。点击它读当天的短句，平安夜还会解锁「抱紧小礼物」。节日期间可从「图鉴 → 圣诞限定」重播。12 月 24 日晚 6 点以后，主屏上方会有一趟约 3 秒的雪橇。

### 在 Apple 芯片 Mac 上隔离试用

把下面的 `candidate` 换成本次打包目录名。预览脚本默认模拟平安夜 18 点 30 分，每次创建一个独立的 `preview.*` 目录。可点击「来场暴风雪」加快积雪。退出请用菜单栏雪栖图标的右键菜单。

```sh
sh tools/mac-festive.command dist/candidate
XQ_FESTIVE_LOCAL=2026-12-25T09:00 sh tools/mac-festive.command dist/candidate
```

`XQ_FESTIVE_LOCAL` 仅在通过目录校验的 `--lab` 模式生效。它固定节日日期与时段，动画、定时清雪和暂停计时仍使用实际经过的时间。直接双击应用使用真实日期与日常配置。节日回归测试用 `cargo test --locked --test christmas`。
