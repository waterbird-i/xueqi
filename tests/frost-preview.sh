#!/bin/sh
# 只在隔离模式加速结霜。使用真实输入和保护检测，退出后保留独立试用目录。
set -eu
base=$(cd "$(dirname "$0")/.." && pwd -P)
app="${1:-$base/dist/frost-local-01/macOS-arm64/雪栖 Rust.app}"
exe="$app/Contents/MacOS/xueqi-rust"
test -x "$exe" || { echo "未找到试用包 $app" >&2; exit 1; }
mkdir -p "$base/.verify"
root=$(mktemp -d "$base/.verify/frost-preview.XXXXXXXX")
mkdir "$root/home" "$root/work" "$root/tmp" "$root/profile" "$root/captures"
printf '%s\n' '{"firstRun":false}' > "$root/profile/state.json"
printf '%s\n' '{"autoUpdate":false,"cursorInteraction":false}' > "$root/profile/settings.json"
export XQ_LAB="$root" HOME="$root/home" CFFIXED_USER_HOME="$root/home" TMPDIR="$root/tmp"
export XQ_FROST_PREVIEW=1
cd "$root/work"
exec "$exe" --lab "$root"
