# 雪栖

[简体中文](README.md) · English · [日本語](README.ja.md)

This repository contains the Rust version of Xueqi. The [Electron version of Xueqi](https://github.com/waterbird-i/Frostline) lives in a separate repository.

Snow builds up on the desktop, the Dock and window edges. Roll a snowball with a slow horizontal stroke, stack three to make a snowman, or carry the black-and-white dodo above a window. It lands on the first visible ledge below its feet and follows the window when you move or resize it.

Xueqi uses AppKit and Win32 for desktop integration, WebKit or WebView2 for rendering, and Rust for simulation, scheduling, input and settings. The application and build include their own assets and do not read the original repository.

## Download and install

[雪栖 v0.3.2](https://github.com/waterbird-i/xueqi/releases/tag/v0.3.2) · [SHA256SUMS](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/SHA256SUMS)

| Device | Download |
| --- | --- |
| macOS · Apple silicon | [DMG](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-arm64.dmg) · [ZIP](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-arm64.zip) |
| macOS · Intel | [DMG](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-x64.dmg) · [ZIP](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-x64.zip) |
| Windows x64 | [Setup](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-Windows-x64-Setup.exe) · [Portable](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-Windows-x64-Portable.exe) |

- **macOS 13 or later** — Choose `macOS-arm64` on Apple silicon or `macOS-x64` on Intel. Open the DMG, drag **雪栖 Rust** to Applications and double-click the app. You can also open the app extracted from the ZIP.
- **Windows x64** — Choose `Setup` for a per-user installation or `Portable` to run without installing. WebView2 Runtime and WebGL 2 are required. The portable app can still save preferences.

The panel opens on first launch. Use the menu bar or notification area icon, or launch the app again to reopen it. Right-click the icon and choose **退出雪栖** to quit. Enabling launch at login changes your login settings. Applying a folder icon changes the selected folder.

The macOS builds are ad hoc signed and have no Apple notarization. The local Gatekeeper assessment failed, so downloaded copies may be blocked. Local startup, quit and relaunch were tested on Apple silicon. Intel and Windows packages were built and inspected, with native runtime testing still pending. The Windows executables have no publisher signature.

### Automatic updates

Starting with v0.3.1, Xueqi checks this repository's latest release about a minute after launch and every 6 hours after that. When a newer version is available, it downloads the matching package in the background, verifies it against the release's SHA256SUMS, and installs it when you quit. To check at any time, use **检查更新** at the bottom of the panel or **检查更新…** in the icon's right-click menu. Once the download finishes, choose **重启并更新** to update right away. If you turn off **自动更新** in settings, downloads happen only when you check manually.

- **macOS** — The new ZIP is unpacked and its bundle ID, version and signature are checked before it replaces the app in place. If the app's folder is not writable, for example when running straight from the DMG, Xueqi only offers a link to the download page.
- **Windows** — The installer build runs the new installer after quitting. The portable build replaces its own executable.
- v0.3.0 has no updater. Install v0.3.1 manually once, and later versions will update automatically.

## Interaction

- With desktop frost enabled, frost grows inward from the corners and edges after the idle timeout. It covers the display in about 10 minutes. Move the pointer, click or press a key to thaw each display from the center outward.
- With pointer interaction enabled, move slowly to roll a snowball or sweep quickly to clear snow. Faster strokes clear more snow per pass. One pass clears thin snow and leaves a gentle slope in deep snow. Pause briefly between strokes and sweep the same spot again within 3 seconds. The second and third passes dig deeper. After a pause of more than 3 seconds, the next stroke is gentle again. The plow breaks loose balls and complete snowmen on contact. It leaves held balls and unfinished two-ball stacks alone.
- Each plow uses the maximum snow depth on its route for the entire pass. Separate routes cover the two sides of the Dock, its top and individual windows. A minimum height of about 18 points keeps the vehicle visible on bare ground. Narrow routes scale the vehicle to fit.
- Grab dodo again in midair to change its path. It needs a clear, supported landing spot. If a window disappears, becomes covered, is minimized or moves off the display, dodo keeps falling. When window geometry is unavailable, the Dock or ground catches it. Displays are independent and drags do not transfer between them.

## Build on macOS

Use Rust 1.94 or later, Xcode Command Line Tools and Python 3.11 or later. Prepare the required Rust targets and fetch the locked dependencies before packaging offline.

```sh
cargo fetch --locked
cargo test --locked --lib --test home --test slope --test interaction --test surfaces --test update --test installer
cargo run --locked --bin xueqi-rust
```

- `sh tools/mac-package.sh candidate` requires `aarch64-apple-darwin` and `x86_64-apple-darwin`.
- `sh tools/windows-package.sh candidate` cross-compiles for `x86_64-pc-windows-gnu` with Zig 0.14.1 and NSIS 3.13. Put `zig` and `makensis` on PATH.

Look in `dist/candidate/`. Choose a fresh label for each rebuild. Textures and icons are included. See the [MIT license](LICENSE), [credits and asset redistribution notes](NOTICE.md) and [third-party notices](packaging/ThirdParty.txt).
