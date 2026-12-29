# 雪栖 · Xueqi

[简体中文](README.md) · **English** · [日本語](README.ja.md)

Snow settles on your windows and desktop on macOS and Windows. Roll a snowball along a window ledge, or build a snowman at the bottom of your screen and wait for dodo to pose beside it.

[Download Xueqi](#download-and-install) · [Build a snowman](#build-a-snowman) · [Play with dodo](#play-with-dodo) · [Build on macOS](#build-on-macos)

![A red plow clears a music player window while dodo poses beside a snowman in a blue hat and a red scarf](assets/readme/dodo-snowman.webp)

**For a photo together**, build on the same stretch of snow as dodo. Leave a clear path between them. A stray snowball or the step up to the Dock can get in the way.

## Build a snowman

1. **Roll.** Wait for snow to settle on a ledge or at the bottom of the screen. Move the pointer slowly sideways through it, without pressing a button. The ball grows as it picks up snow.
2. **Grab.** Roll two more balls in fresh snow. Hover over the center of one until a blue dashed ring appears, then drag it above another with the left mouse button.
3. **Stack.** Release when the landing guide appears. The third ball completes the snowman, right down to the hat, twig arms and red scarf.

![A dashed ring marks a draggable snowball, a guide shows where the third ball will land, and the finished snowman gets a scarf](assets/readme/stacking.webp)

To sweep snow away, move faster. One stroke clears a thin layer and leaves a shallow slope in deep snow. Pause briefly and sweep the same spot again within three seconds to dig deeper. A quick shake of a window can dislodge the snow on top.

## Play with dodo

**Chat with dodo.** Xueqi v0.3.10 supports Codex, Antigravity and Pi on Windows and macOS. Click the black-and-white dodo’s body to open the chat window or drag the top of its head to move it. Pick a model beside Send. If you confirm a switch to another service, your next message shares recent exchanges with it. Start a new chat first to keep that context separate.

Hover over dodo to see up to three recent chats from this session. Click one to continue in the chat window. Each message you send from the pop-up starts a new chat.

Switch projects and check Git branches and changes in the chat window. Codex supports attachments and file references. It starts in read-only mode. Temporary permissions require a verified CLI and reset when you switch projects or start a new chat. Install the corresponding CLI and sign in first. Messages use your account quota. [Chat, permissions and collaboration guide (Chinese)](BOT.md)

**Roll a ball past dodo.** Sometimes dodo watches it go by. Sometimes you get a kick back. Choose **天气 → 让 dodo 扔雪球** to see dodo scoop snow up with a foot, bounce a ball off its forehead or flick it away with its antenna.

**Give dodo a window seat.** Drag the black-and-white dodo above a window and let go. It lands on the first visible ledge wide enough for its feet and follows the window as you move or resize it, even without snow. Close or minimize the window, or cover the landing spot, and dodo falls. You can catch it again in midair.

<p align="center">
  <img src="assets/readme/dodo-hat.png" width="150" alt="Black-and-white dodo wearing a red Santa hat in the snow">
</p>

Footprints slowly disappear under fresh snow. From December 20 through 26, only the black-and-white dodo wears a Santa hat. It follows your local calendar. To turn it off, open **设置 → 黑白 dodo 的圣诞帽**.

## Here comes the plow

<p align="center">
  <img src="assets/readme/dodo-plow.webp" alt="Dodo jumps over the plow, then turns to see the snowman break apart">
</p>

Choose **天气 → 派出铲雪车**. Dodo jumps over the roof, but the blade breaks up loose snowballs and finished snowmen. A ball in your hand and a two-ball stack survive the pass.

For a quick blanket of snow, choose **来场暴风雪**. The storm lasts about 20 seconds. A few seconds later, plows head out along the windows, the top of the Dock and the ground on either side.

## Open the panel

The panel opens on first launch. Press Esc to hide it and leave the snow falling. Click the snowflake in the menu bar or notification area, or launch Xueqi again, to reopen it. Right-click the snowflake to clear snow, pause or quit.

<p align="center">
  <img src="assets/readme/weather.webp" width="360" alt="Weather panel with snow depth, flake count, next plow and controls for snowfall, accumulation, wind and plow timing">
  <img src="assets/readme/book.webp" width="360" alt="The action gallery shows dodo kicking a ball back and lists 14 actions">
</p>

- **Weather (天气)** adjusts snowfall, accumulation, wind and the plow schedule. Pause for 15 minutes, an hour or until 8 a.m. tomorrow.
- **Gallery (图鉴)** lets you replay actions offline without using desktop snow. Pick **雪球靠近** to see both reactions to a passing ball, or switch to the blue bird in a green scarf.
- **Settings (设置)** can limit snowfall to idle time. With **离开时屏幕结霜** enabled, frost starts at the corners after the idle timeout and fills the screen in about ten minutes. Move the pointer, click or press a key to thaw each display from the center out.
- **Folders (文件夹)** offers eight icon designs. Choose one and drop a folder into the panel. This changes the actual folder icon. Restore it before moving the folder or clearing Xueqi’s data.

<details>
<summary>Click-through, multiple displays and snow removal</summary>

- Clicks pass through the snow except on draggable ball centers and parts of the black-and-white dodo. Turning off **用鼠标拨雪** disables rolling, sweeping and dragging.
- Each display has its own snow. Drags cannot cross displays. If window positions are unavailable or a window leaves the display, dodo falls toward the Dock or the ground.
- Clearing or pausing snow removes snowballs, snowmen and footprints. Press Esc to hide the panel and keep the scene.
- Plows size themselves to the deepest snow along each route. They stay about 18 points tall on very thin snow and shrink to fit narrow lanes.

</details>

## Download and install

[雪栖 v0.3.10](https://github.com/waterbird-i/xueqi/releases/tag/v0.3.10) · [SHA256SUMS](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/SHA256SUMS)

| Device | Download |
| --- | --- |
| macOS · Apple silicon | [DMG](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-macOS-arm64.dmg) · [ZIP](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-macOS-arm64.zip) |
| macOS · Intel | [DMG](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-macOS-x64.dmg) · [ZIP](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-macOS-x64.zip) |
| Windows x64 | [Setup](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-Windows-x64-Setup.exe) · [Portable](https://github.com/waterbird-i/xueqi/releases/download/v0.3.10/Xueqi-0.3.10-Windows-x64-Portable.exe) |

- **macOS 13 or later** — Choose `macOS-arm64` on Apple silicon or `macOS-x64` on Intel. Open the DMG, drag the app to Applications and double-click the app. You can also open the app extracted from the ZIP.
- **Windows x64** — Choose `Setup` for a per-user installation or `Portable` to run without installing. WebView2 Runtime and WebGL 2 are required. The portable app can still save preferences.

Enabling launch at login changes your login settings.

The macOS builds are ad hoc signed and have no Apple notarization. Downloaded copies may be blocked by Gatekeeper. The Windows executables have no publisher signature. The packages have been checked, but installation and startup have not been tested on every target device.

<details>
<summary>Automatic updates and manual checks</summary>

Starting with v0.3.1, Xueqi checks this repository's latest release about a minute after launch and every 6 hours after that. When a newer version is available, it downloads the matching package in the background, verifies it against the release's SHA256SUMS, and installs it when you quit. To check at any time, use **检查更新** at the bottom of the panel or **检查更新…** in the icon's right-click menu. Once the download finishes, choose **重启并更新** to update right away. If you turn off **自动更新** in settings, downloads happen only when you check manually.

- **macOS** — The new ZIP is unpacked and its bundle ID, version and signature are checked before it replaces the app in place. If the app's folder is not writable, for example when running straight from the DMG, Xueqi only offers a link to the download page.
- **Windows** — The installer build runs the new installer after quitting. The portable build replaces its own executable.
- v0.3.0 has no updater. Install v0.3.1 or later manually once, and later versions will update automatically.

</details>

## Build on macOS

Use Rust 1.94 or later, Xcode Command Line Tools and Python 3.11 or later. Set up the targets listed below and fetch the locked dependencies before packaging offline.

```sh
cargo fetch --locked
cargo test --locked --lib --tests
cargo run --locked
```

- `sh tools/mac-package.sh candidate` requires `aarch64-apple-darwin` and `x86_64-apple-darwin`.
- `sh tools/windows-package.sh candidate` cross-compiles for `x86_64-pc-windows-gnu` with Zig 0.14.1 and NSIS 3.13. Put `zig` and `makensis` on PATH.

Look in `dist/candidate/`. Choose a fresh label for each rebuild. Textures and icons are included.

On macOS, Xueqi renders snow with Metal and falls back to WebKit if the device is unavailable. Windows uses WebView2 and WebGL 2.

## Screenshots and credits

The panel and Santa hat screenshots come from an isolated run of the current source. The snowman, stacking guide and plow animation were captured on a [simulated desktop in an earlier Xueqi release](https://github.com/waterbird-i/Frostline/tree/57347c13b297eee6da10d085f6c4dab70ad2dd0b/docs).

[waterbird-i](https://github.com/waterbird-i/Frostline) adapted Xueqi from Yorben Vander Sleyen’s [Frostline](https://github.com/Yvsleyen00941/Frostline). See the [MIT license](LICENSE), [credits and asset redistribution notes](NOTICE.md) and [third-party notices](packaging/ThirdParty.txt).
