# 雪栖

**简体中文** · [English](README.en.md) · [日本語](README.ja.md)

让 macOS 和 Windows 桌面下起雪。沿着窗沿滚一颗雪球，或者在屏幕底部堆个雪人，等 dodo 过来合影。

[下载雪栖](#下载和安装) · [堆第一个雪人](#堆第一个雪人) · [和 dodo 玩](#和-dodo-玩) · [从源码构建](#从源码构建)

![红色铲雪车正在清扫音乐窗口，黑白 dodo 翘起一只脚，站在戴蓝帽子、系红围巾的雪人身旁](assets/readme/dodo-snowman.webp)

**合影有个小窍门。** 把雪人堆在 dodo 脚下的同一段雪面上，给它留一条路。隔着另一颗雪球或 Dock 的台阶，它就走不过来了。

## 堆第一个雪人

1. **慢慢划。** 等窗沿或屏幕底部积起一层雪，沿着雪面横向移动鼠标，不用按键。雪球会越滚越大，身后的雪也会变薄。
2. **抓住球心。** 换两处再各滚一颗。把指针移到球心，等蓝色虚线圈出现，按住左键拖到另一颗雪球上方。
3. **对准再松手。** 看到落点提示就松开。第三颗叠稳，雪人就有了帽子、树枝手和红围巾。

![从左到右依次是球心的蓝色虚线圈、第三颗雪球的落点提示和堆好的雪人](assets/readme/stacking.webp)

想扫雪，就把鼠标划快一点。薄雪一笔就能扫开，厚雪上会留下一道缓坡。稍停一下，3 秒内再扫过同一处，第二、三笔会挖得更深。也可以快速晃动窗口，把窗沿的雪抖落。

## 和 dodo 玩

**和 dodo 聊天。** 雪栖 v0.3.10 在 Windows 和 macOS 上都支持 Codex、Antigravity 和 Pi。点击黑白 dodo 的身体打开工作台，拖动头顶可以移动它。在「发送」旁选择模型。跨服务续聊时，确认切换后，下次发送会把近期问答一并交给新服务。要分开上下文，请先点「新对话」。

悬停在 dodo 上，浮窗顶部会列出本次运行中最近的 3 个对话。点一条记录可回到工作台续聊。直接在浮窗发送消息，每次都会开启新对话。

在工作台里可以切换项目、查看 Git 分支和改动。Codex 支持添加附件和引用文件，默认只读。临时权限仅向通过校验的 CLI 开放，换项目或新建对话后重置。请先安装并登录对应的 CLI，发送消息会使用相应账号的额度。[查看对话、权限与协作指南](BOT.md)

**滚一颗球过去。** dodo 会低头目送，偶尔还会把球踢回来。想看它主动出手，点「天气 → 让 dodo 扔雪球」。它会从脚边取雪，用脚背挑、脑门顶，或拿天线把球弹出去。

**把 dodo 放到窗沿上。** 按住黑白 dodo，拖到窗口上方松手。它会落在脚下第一处能站稳的窗沿，跟着窗口移动、缩放。没下雪也能玩。关掉窗口、最小化或遮住落脚处，它就会掉下去。趁它还在半空，可以再抓住它，换一扇窗。

<p align="center">
  <img src="assets/readme/dodo-hat.png" width="150" alt="黑白 dodo 戴着红色圣诞帽站在雪上">
</p>

走过积雪，dodo 会留下一串小脚印，后来落下的雪会慢慢盖住它们。每年 12 月 20 日至 26 日，只有黑白 dodo 会戴上圣诞帽。按本地日期自动切换，也可以在「设置 → 黑白 dodo 的圣诞帽」里关闭。

## 铲雪车来了

<p align="center">
  <img src="assets/readme/dodo-plow.webp" alt="铲雪车从左侧开来，dodo 跳过车顶，雪人被铲刃撞散，dodo 落地回头看">
</p>

点「天气 → 派出铲雪车」，看看谁能躲过铲刃。dodo 会跳过车顶，独立雪球和雪人会被撞散。正在手里拖的球、只堆了两层的雪人都能留下。

等不及自然积雪？点「来场暴风雪」，大雪会持续约 20 秒。风雪停下几秒后，铲雪车就会自动出发，分别清扫窗沿、Dock 顶和两侧的地面。

## 从菜单栏或托盘打开面板

首次启动时面板会自动打开。按 Esc 收起，雪照下。点 macOS 菜单栏或 Windows 通知区域的雪花，或再次启动雪栖，就能找回面板。右键点雪花可以清雪、暂停或退出。

<p align="center">
  <img src="assets/readme/weather.webp" width="360" alt="天气页显示雪深、雪花数和下次清雪时间，下方可调降雪量、积雪速度、风力和清雪间隔">
  <img src="assets/readme/book.webp" width="360" alt="图鉴选中了「雪球靠近」，dodo 抬脚准备回踢，下面列出了 14 个动作">
</p>

- **天气**　调节风力、雪量、积雪速度和自动清雪间隔。想歇一会儿，可以暂停 15 分钟、1 小时或到明早 8 点。
- **图鉴**　错过了回踢？选「雪球靠近」，看 dodo 先目送、再回踢。图鉴里的动作可以离线重播，不消耗桌面积雪。还可以换成围着绿围巾的渡渡鸟。
- **设置**　打开「仅在离开时下雪」，用电脑时就会停雪。开启「离开时屏幕结霜」后，超过设定的离开时间，霜花会从四角向内长，约 10 分钟铺满屏幕。回来动一下鼠标，霜就从每块屏幕的中心化开。
- **文件夹**　在雪顶、小木屋、霜花等 8 款图标里选一款，再拖入文件夹。这里会更改实际图标。移动文件夹或清理雪栖数据前，请先在这里还原。

<details>
<summary>鼠标穿透、多屏和清雪规则</summary>

- 雪景默认允许点击穿透，只有可拖动的球心和黑白 dodo 的局部区域会接住鼠标。关闭「设置 → 用鼠标拨雪」会一并停用滚雪、扫雪和拖动。
- 每块屏幕独立积雪，拖动不能跨屏接力。取不到窗口位置，或窗口移出当前屏幕时，dodo 会落向 Dock 或地面。
- 「清空积雪」和「暂停降雪」都会清除雪球、雪人和脚印。想保留它们，只需按 Esc 收起面板。
- 铲雪车按各自路线上最深的积雪确定车高。雪很薄时车高约 18 点，车道太窄时会缩小。

</details>

## 下载和安装

[雪栖 v0.3.10](https://github.com/waterbird-i/xueqi/releases/tag/v0.3.10) · [SHA256SUMS](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/SHA256SUMS)

| 设备 | 下载 |
| --- | --- |
| macOS · Apple 芯片 | [DMG](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-macOS-arm64.dmg) · [ZIP](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-macOS-arm64.zip) |
| macOS · Intel | [DMG](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-macOS-x64.dmg) · [ZIP](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-macOS-x64.zip) |
| Windows x64 | [安装版 Setup](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-Windows-x64-Setup.exe) · [便携版 Portable](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-Windows-x64-Portable.exe) |

- **macOS 13 或以上** — 打开 DMG，将其中的应用拖到「应用程序」，双击打开。也可解压 ZIP 后打开其中的应用。
- **Windows x64** — 安装版仅为当前用户安装。便携版可直接运行。需要 WebView2 Runtime 和可用的 WebGL 2。

雪栖会保存偏好，Windows 便携版也会写入用户配置。开启「登录时启动」会修改系统登录项。

macOS 版使用临时签名，未经 Apple 公证，下载后可能被系统拦截。Windows 版没有发布者签名。此版本已检查安装包，尚未在各目标设备上完成安装和启动测试。

<details>
<summary>自动更新与手动检查</summary>

从 v0.3.1 起，雪栖在启动约 1 分钟后检查本仓库的最新 Release，之后每 6 小时检查一次。发现新版本后，会在后台下载对应的安装包，用同一 Release 的 SHA256SUMS 校验，并在退出雪栖时安装。面板底部的「检查更新」和右键菜单的「检查更新…」可随时手动检查。下载完成后点「重启并更新」即可立即换新。关闭「设置 → 自动更新」后，只有手动检查才会下载。

- **macOS** — 新版 ZIP 解压后先核对包标识、版本和签名，再换入原位置。应用所在目录不可写时（例如直接从 DMG 运行），只提示前往下载页。
- **Windows** — 安装版在退出后运行新的安装程序。便携版直接替换原文件。
- v0.3.0 没有更新入口，需要手动安装一次 v0.3.1 或更高版本，之后的版本就能自动更新了。

</details>

## 从源码构建

在 macOS 上准备 Rust 1.94 或更高版本、Xcode 命令行工具和 Python 3.11 或更高版本。按下方说明准备目标平台，提前下载锁定的依赖，打包时可离线操作。

```sh
cargo fetch --locked
cargo test --locked --lib --tests
cargo run --locked
```

- `sh tools/mac-package.sh candidate` 需要 `aarch64-apple-darwin` 和 `x86_64-apple-darwin`。
- `sh tools/windows-package.sh candidate` 从 macOS 交叉构建，需要 `x86_64-pc-windows-gnu`、Zig 0.14.1 和 NSIS 3.13。确保 `zig` 与 `makensis` 在 PATH 中。

产物位于 `dist/candidate/`，每次重建请改用新的目录名。源码中的动画纹理与图标已备齐，无需重新生成。

macOS 优先使用 Metal 绘制雪景，设备不可用时回退到 WebKit。Windows 使用 WebView2 和 WebGL 2。

## 画面与来源

天气、图鉴和圣诞帽截自当前源码的隔离演示。合影、堆雪人步骤和铲雪车动图来自[早期雪栖的模拟桌面](https://github.com/waterbird-i/Frostline/tree/57347c13b297eee6da10d085f6c4dab70ad2dd0b/docs)。

雪栖由 [waterbird-i](https://github.com/waterbird-i/Frostline) 基于 Yorben Vander Sleyen 的 [Frostline](https://github.com/Yvsleyen00941/Frostline) 改编，沿用 [MIT 许可证](LICENSE)。素材与再分发范围见[归属说明](NOTICE.md)，依赖许可见[第三方声明](packaging/ThirdParty.txt)。
