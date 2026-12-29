# 归属与使用范围

雪栖（Xueqi）是 [waterbird-i/雪栖](https://github.com/waterbird-i/Frostline/tree/57347c13b297eee6da10d085f6c4dab70ad2dd0b) 的独立实现。原作 [Frostline](https://github.com/Yvsleyen00941/Frostline) 由 Yorben Vander Sleyen 开发。沿用上游 MIT 许可证和版权声明，见 LICENSE。未获原作者背书。

本项目沿用雪栖 v0.3.0 的画笔、界面、图标和托盘图，并重新实现了积雪、手势、角色与调度逻辑。应用多尺寸图标由上游的 build/icon.png 和 build/icon-win.png 转换，在本仓对应 assets/icon-mac.png 和 assets/icon-win.png。Dock 衔接和窗沿停留参考同一项目的后续实现。

[上游公开提交 747172f 中的 dodo 图稿](https://github.com/waterbird-i/Frostline/tree/747172fc125554884bf55da07377b62f73112452/assets/dodo) 包含 5 组 GIF、PNG 和 folio.svg。本仓 assets/dodo 原样保留这 11 件图稿，assets/frames 由其中的 GIF 离线解码生成。图标和托盘图也来自同一公开仓库。上游标注为 [MIT](https://github.com/waterbird-i/Frostline/blob/747172fc125554884bf55da07377b62f73112452/LICENSE)，未附单独的素材许可声明。

若要复现派生资源，在 macOS 上准备 FFmpeg、Python 3 和 iconutil，在仓库根目录执行以下命令。命令会重新生成仓内对应纹理和图标。

```sh
mkdir -p target
sh tools/frames.sh
XQ_TMP="$(mktemp -d "$PWD/target/icons.XXXXXXXX")" python3 tools/icons.py
```

dodo 浮窗使用的服务图标保存在 `assets/providers/`，仅用于识别对应服务。Codex 使用 [ChatGPT 官方图标集](https://chatgpt.com/cdn/assets/startup-v2/optimized/assets/icons-14c5398605fb2ba6.svg)中 `codex-icon-codex-fill-light-16` 的原始路径，浮窗渐变配色参考 [Codex 彩色图标](https://chatgpt.com/cdn/assets/startup-v2/optimized/assets/codex-app-ga-logo.dfddfb85d7.png)。其余原图取自 [Google Antigravity 官网](https://antigravity.google/assets/image/antigravity-logo.png)和 [Pi 官网](https://pi.dev/logo-auto.svg)。

依赖声明见 ThirdParty.txt（源码中位于 packaging/）。Windows 包另附 WebView2-LICENSE.txt。没有随包分发浏览器运行时。
