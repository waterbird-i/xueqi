#!/bin/sh
# 用与当前编译器一致的 Windows GNU std。只在当前进程使用隔离的 Zig/MinGW。
set -eu
: "${XQ_TMP:?Missing private tool directory}"
for arg in "$@"; do
  shift
  case "$arg" in
    -lgcc_eh|-lgcc|-lmsvcrt|-lmingwex|-lmingw32|-l:libpthread.a|-nodefaultlibs|-fno-use-linker-plugin|-Wl,--disable-auto-image-base) ;;
    -lWebView2Loader.dll)
      # Zig 的 GNU 搜索会再加一次 .dll，直接使用 Cargo.lock 对应的官方 x64 导入库。
      for loader in "$CARGO_HOME"/registry/src/*/webview2-com-sys-0.39.1/x64/WebView2Loader.dll.lib; do
        test -f "$loader" || exit 3
        set -- "$@" "$loader"
        break
      done ;;
    *) set -- "$@" "$arg" ;;
  esac
done
zig="$XQ_TMP/kit/zig-aarch64-macos-0.14.1/zig"
if [ ! -x "$zig" ]; then zig=$(command -v zig); fi
exec "$zig" cc -target x86_64-windows-gnu -fno-sanitize=all "$@" -lc -lunwind
