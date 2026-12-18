#!/bin/sh
# macOS 交叉打包。输出本机试用候选，不调用安装器，也不写注册表。
set -eu
. ./tools/isolated.sh
if [ -z "${RUSTFLAGS:-}${CARGO_ENCODED_RUSTFLAGS:-}" ]; then
  export CARGO_ENCODED_RUSTFLAGS="$(printf '%s\037%s' "--remap-path-prefix=$PWD=." "--remap-path-prefix=$HOME=~")"
fi
name=${1:?请指定本次试包目录名}
case "$name" in *[!a-zA-Z0-9_-]*|'') exit 2;; esac
out="$PWD/dist/$name"
payload="$out/Windows-x64"
target=x86_64-pc-windows-gnu
bin="${CARGO_TARGET_DIR:-$PWD/target}/$target/release"
nsis="$XQ_TMP/kit/makensis/3.13"
if [ -x "$nsis/bin/makensis" ]; then
  export NSISDIR="$nsis/share/nsis"
  compiler="$nsis/bin/makensis"
else
  compiler=$(command -v makensis)
fi
mkdir -p "$out"
mkdir "$payload"
python3 tools/licenses.py
cargo build --locked --offline --target "$target" --release --bin xueqi-rust
cp "$bin/xueqi-rust.exe" "$payload/XueqiRust.exe"
cp "$CARGO_HOME"/registry/src/*/webview2-com-sys-0.39.1/x64/WebView2Loader.dll "$payload/"
printf '86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5  %s\n' "$payload/WebView2Loader.dll" | shasum -a 256 -c -
cp LICENSE NOTICE.md packaging/WebView2-LICENSE.txt packaging/ThirdParty.txt "$payload/"
# 先固定六个文件，编译仅卸载的管理器。NSIS 在编译时交出独立卸载器，绝不需要运行 PE。
work=$(mktemp -d "$XQ_TMP/nsis-$name.XXXXXXXX")
python3 -B -c 'import sys; sys.exit(any(c in sys.argv[1] for c in (chr(34),chr(36),chr(92),chr(96),chr(10))))' "$work"
XQ_PAYLOAD_SHA256=$(python3 -B -c 'import hashlib,json,sys;from pathlib import Path;print(json.dumps({p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(Path(sys.argv[1]).iterdir())},sort_keys=True,separators=(",",":")))' "$payload")
export XQ_PAYLOAD_SHA256
unset XQ_UNINSTALLER_SHA256 XQ_RETIRE_SHA256
cargo build --locked --offline --target "$target" --release --example retire
cp "$bin/examples/retire.exe" "$work/retire.exe"
LC_ALL=C.UTF-8 "$compiler" -V3 -DBUILD_REMOVER "-DROOT=$PWD" "-DRETIRE=$work/retire.exe" \
  "-DREMOVER=$work/Uninstall.exe" "-DOUTPUT=$work/not-distributed.exe" packaging/windows.nsi
test -s "$work/Uninstall.exe"
XQ_UNINSTALLER_SHA256=$(shasum -a 256 "$work/Uninstall.exe" | cut -d' ' -f1)
XQ_RETIRE_SHA256=$(shasum -a 256 "$work/retire.exe" | cut -d' ' -f1)
export XQ_UNINSTALLER_SHA256 XQ_RETIRE_SHA256
cargo build --locked --offline --target "$target" --release --example retire
cp "$bin/examples/retire.exe" "$work/setup-manager.exe"
for mode in Setup Portable; do
  exe="$out/雪栖-Rust-Windows-x64-$mode-v0.3.0.exe"
  test ! -e "$exe"
  set -- -V3 "-DROOT=$PWD" "-DPAYLOAD=$payload" "-DOUTPUT=$exe" "-DREMOVER=$work/Uninstall.exe" "-DINSTALLER=$work/setup-manager.exe"
  test "$mode" = Setup || set -- "$@" -DPORTABLE
  # 仅设置编译器子进程，空环境下 NSIS 在读到中文品牌和路径时会按 C locale 转码失败。
  LC_ALL=C.UTF-8 "$compiler" "$@" packaging/windows.nsi
  file "$exe"
  shasum -a 256 "$exe"
done
shasum -a 256 "$payload"/* "$work/retire.exe" "$work/Uninstall.exe" "$work/setup-manager.exe"
printf 'NSIS_STAGE=%s\n' "$work"
