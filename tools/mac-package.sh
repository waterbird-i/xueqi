#!/bin/sh
# 每个构建使用新目录，拒绝覆盖已有试包或 /Applications 下的应用。
set -eu
. ./tools/isolated.sh
if [ -z "${RUSTFLAGS:-}${CARGO_ENCODED_RUSTFLAGS:-}" ]; then
  export CARGO_ENCODED_RUSTFLAGS="$(printf '%s\037%s' "--remap-path-prefix=$PWD=." "--remap-path-prefix=$HOME=~")"
fi
name=${1:?请指定本次试包目录名}
case "$name" in *[!a-zA-Z0-9_-]*|'') exit 2;; esac
out="$PWD/dist/$name"
mkdir -p "$out"
python3 tools/licenses.py
for arch in arm64 x64; do
  case "$arch" in
    arm64) target=aarch64-apple-darwin ;;
    x64) target=x86_64-apple-darwin ;;
  esac
  cargo build --locked --offline --release --target "$target" --bin xueqi-rust
  stage="$out/macOS-$arch"
  mkdir "$stage"
  app="$stage/雪栖.app"
  binary="$app/Contents/MacOS/xueqi"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  cp packaging/Info.plist "$app/Contents/"
  cp "${CARGO_TARGET_DIR:-target}/$target/release/xueqi-rust" "$binary"
  strip -S -x "$binary"
  cp assets/XueqiRust.icns "$app/Contents/Resources/Xueqi.icns"
  cp NOTICE.md LICENSE packaging/ThirdParty.txt "$app/Contents/Resources/"
  plutil -lint "$app/Contents/Info.plist"
  codesign --force --sign - --timestamp=none "$app"
  codesign --verify --strict --verbose=2 "$app"
  lipo "$binary" -archs
  otool -L "$binary"
  # 仅在镜像输入目录放 Applications 链接，不在输出目录留下指向系统的可写入口。
  image=$(mktemp -d "$XQ_TMP/image.XXXXXXXX")
  ditto "$app" "$image/${app##*/}"
  ln -s /Applications "$image/Applications"
  dmg="$out/Xueqi-0.3.10-macOS-$arch.dmg"
  hdiutil create -quiet -volname "雪栖" -fs HFS+ -format UDZO -srcfolder "$image" "$dmg"
  hdiutil verify -quiet "$dmg"
  zip="${dmg%.dmg}.zip"
  # zipfile 会为中文路径写入 UTF-8 标记，避免解压工具误用本地编码。
  python3 -m zipfile -c "$zip" "$app"
  unzip -tq "$zip"
  shasum -a 256 "$binary" "$dmg" "$zip"
done
