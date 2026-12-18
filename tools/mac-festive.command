#!/bin/sh
# 放到试包根目录后双击，或在仓库中传入试包目录。每次都用全新的隔离配置。
set -eu
here=$(CDPATH= cd "$(dirname "$0")" && pwd -P)
out=$(CDPATH= cd "${1:-$here}" && pwd -P)
app="$out/macOS-arm64/雪栖 Rust.app"
test -x "$app/Contents/MacOS/xueqi-rust" || { echo '请指定包含 macOS-arm64 的试包目录。' >&2; exit 2; }
root=$(mktemp -d "$out/preview.XXXXXXXX")
mkdir "$root/home" "$root/tmp" "$root/profile" "$root/work" "$root/captures"
cd "$root/work"
open -n -g --env HOME="$root/home" --env CFFIXED_USER_HOME="$root/home" \
    --env TMPDIR="$root/tmp" --env XQ_LAB="$root" \
    --env XQ_FESTIVE_LOCAL="${XQ_FESTIVE_LOCAL:-2026-12-24T18:30}" \
    "$app" --args --lab "$root" --show
printf '本次预览配置保存在 %s/profile。请从雪栖菜单退出。\n' "$root"
