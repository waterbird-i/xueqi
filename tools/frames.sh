#!/bin/sh
# 只把仓内授权使用的动画素材解码为静态纹理格。播放顺序与时钟由 Rust 读取 GIF GCE。
set -eu
mkdir -p assets/frames
for name in idle appear drag fall exit; do
  ffmpeg -v error -nostdin -y -i "assets/dodo/$name.gif" -vf 'format=rgba,tile=6x6:color=black@0' -frames:v 1 -compression_level 9 "assets/frames/$name.png"
done
