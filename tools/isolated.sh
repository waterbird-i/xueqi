#!/bin/sh
# source tools/isolated.sh 前设置 XQ_TMP，所有下载和编译缓存都限定在本次专用目录。
# 默认使用开发者已有的 Cargo 缓存，也可以显式指定离线工具目录。
if [ -z "${XQ_TMP:-}" ]; then
  export XQ_TMP="$PWD/target/package"
  CARGO_HOME=${CARGO_HOME:-"$HOME/.cargo"}
else
  CARGO_HOME="$XQ_TMP/cargo"
fi
export CARGO_HOME TMPDIR="$XQ_TMP/tmp" CLANG_MODULE_CACHE_PATH="$XQ_TMP/modules"
export npm_config_cache="$XQ_TMP/npm" ZIG_GLOBAL_CACHE_DIR="$XQ_TMP/zig-cache" ZIG_LOCAL_CACHE_DIR="$XQ_TMP/zig-local"
export PATH="$XQ_TMP/kit/rust/bin:$PWD/tools:$PATH"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$PWD/tools/windows-link.sh"
export MACOSX_DEPLOYMENT_TARGET=13.0
mkdir -p "$TMPDIR" "$CARGO_HOME"
