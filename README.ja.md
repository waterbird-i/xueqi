# 雪栖

[简体中文](README.md) · [English](README.en.md) · 日本語

このリポジトリは雪栖の Rust 版です。[Electron 版の雪栖](https://github.com/waterbird-i/Frostline) は別のリポジトリで開発しています。

デスクトップや Dock、ウインドウの上端に雪が積もります。ゆっくり横になぞって雪玉を作り、3 個重ねると雪だるまになります。白黒の dodo をウインドウの上で放すと、足元から下にある最初の見える縁に着地し、ウインドウの移動やサイズ変更に合わせて動きます。

[オリジナル版の Frostline](https://github.com/waterbird-i/Frostline) をもとにした独立した Rust 実装です。入力、設定、物理計算とスケジュール管理は Rust、デスクトップ連携は AppKit と Win32、描画は WebKit または WebView2 が担当します。素材は同梱されており、ビルド時も実行時もオリジナル版のディレクトリを参照しません。

## ダウンロードとインストール

[雪栖 v0.3.2](https://github.com/waterbird-i/xueqi/releases/tag/v0.3.2) · [SHA256SUMS](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/SHA256SUMS)

| 環境 | ダウンロード |
| --- | --- |
| macOS · Apple シリコン | [DMG](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-arm64.dmg) · [ZIP](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-arm64.zip) |
| macOS · Intel | [DMG](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-x64.dmg) · [ZIP](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-macOS-x64.zip) |
| Windows x64 | [インストール版 Setup](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-Windows-x64-Setup.exe) · [ポータブル版 Portable](https://github.com/waterbird-i/xueqi/releases/download/v0.3.2/Xueqi-0.3.2-Windows-x64-Portable.exe) |

- **macOS 13 以降** — Apple シリコンは `macOS-arm64`、Intel は `macOS-x64` を選びます。DMG を開き、「雪栖 Rust」を「アプリケーション」にドラッグしてダブルクリックします。ZIP を展開して中のアプリを開くこともできます。
- **Windows x64** — ユーザーごとにインストールする場合は `Setup`、インストールせずに起動する場合は `Portable` を選びます。WebView2 Runtime と WebGL 2 が必要です。ポータブル版でも設定が保存されることがあります。

初回はパネルが開きます。再表示するにはメニューバーや通知領域のアイコンを使うか、もう一度アプリを起動します。終了するにはアイコンを右クリックして「退出雪栖」を選びます。ログイン時の起動を有効にするとログイン項目が変わり、フォルダのアイコンを変更すると選んだフォルダに書き込みます。

macOS 版はアドホック署名のみで、Apple の公証を受けていません。ローカルでの Gatekeeper の評価は不合格でした。ダウンロードしたアプリがブロックされることがあります。Apple シリコン搭載 Mac で起動、終了、再起動を確認しました。Intel と Windows はビルドとパッケージ内容のみ確認済みです。Windows 版に発行元の署名はありません。

### 自動アップデート

v0.3.1 以降、雪栖は起動から約 1 分後にこのリポジトリの最新リリースを確認し、その後は 6 時間ごとに確認します。新しいバージョンがあれば対応するパッケージをバックグラウンドでダウンロードし、同じリリースの SHA256SUMS で検証して、雪栖の終了時にインストールします。パネル下部の「检查更新」か、アイコンの右クリックメニューの「检查更新…」でいつでも確認できます。ダウンロードが終わったら「重启并更新」を選ぶとすぐに更新します。設定の「自动更新」をオフにすると、手動で確認したときだけダウンロードします。

- **macOS** — 新しい ZIP を展開し、バンドル ID、バージョン、署名を確認してから元の場所のアプリと入れ替えます。DMG から直接起動した場合など、アプリのフォルダに書き込めないときはダウンロードページへの案内だけを表示します。
- **Windows** — インストーラー版は終了後に新しいインストーラーを実行します。ポータブル版は実行ファイルをそのまま置き換えます。
- v0.3.0 には更新機能がありません。v0.3.1 を一度手動でインストールすれば、以降のバージョンは自動で更新されます。

## 操作

- 「离开时屏幕结霜」をオンにすると、設定した時間だけ操作がないときに、画面の四隅と縁から霜が広がり、約 10 分で画面全体を覆います。マウスを動かすか、クリックやキー入力をすると、各画面の中央から外側へ霜が解けます。
- マウス操作を有効にすると、ゆっくりなぞって雪玉を作ったり、素早く動かして雪を払ったりできます。速く動かすほど、一度に多くの雪を払えます。薄い雪はひと払いで、厚い雪は数回に分けて払うと、両端がなだらかな斜面になります。除雪車の刃は、放した雪玉や完成した雪だるまに触れるとそれらを崩します。ドラッグ中の雪玉と作りかけの 2 段の雪だるまは残ります。
- Dock の左右と上端、各ウインドウごとに、出発時に最も深く積もった雪に合わせて車高が決まります。薄い雪では約 18 ポイントを確保し、狭い場所では車体が収まるよう縮小します。
- dodo は落下中もつかめます。着地には十分な幅と障害物のない縁が必要です。ウインドウを閉じたり、最小化したり、別のウインドウで覆ったり、画面外に動かしたりすると再び落下します。位置情報を取得できない場合は Dock または地面に着地します。画面をまたぐドラッグには対応していません。

## macOS でのビルド

Rust 1.94 以降、Xcode Command Line Tools、Python 3.11 以降を用意してください。必要な Rust ターゲットを用意し、固定バージョンの依存関係を取得した後、オフラインでパッケージを作成します。

```sh
cargo fetch --locked
cargo test --locked --lib --test home --test slope --test interaction --test surfaces --test update --test installer
cargo run --locked --bin xueqi-rust
```

- `sh tools/mac-package.sh candidate` には `aarch64-apple-darwin` と `x86_64-apple-darwin` が必要です。
- `sh tools/windows-package.sh candidate` は `x86_64-pc-windows-gnu` 向けのクロスビルドです。Zig 0.14.1 と NSIS 3.13 の `zig` と `makensis` に PATH を通してください。

出力先は `dist/candidate/` です。再ビルドには新しい名前を使います。テクスチャとアイコンは生成済みです。[MIT ライセンス](LICENSE)、[クレジットと素材の再配布について](NOTICE.md)、[第三者のライセンス](packaging/ThirdParty.txt)をご確認ください。
