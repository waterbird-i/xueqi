"""从冻结图标生成两个平台的多分辨率资源。仅依赖本地 ffmpeg 和系统 iconutil。"""
import os
from pathlib import Path
from struct import pack
import subprocess

assets = Path("assets")
iconset = Path(os.environ["XQ_TMP"]) / "XueqiRust.iconset"
iconset.mkdir(exist_ok=True)


def resize(src, size, raw=False):
    output = ["-f", "rawvideo", "-pix_fmt", "bgra"] if raw else ["-f", "image2pipe", "-vcodec", "png"]
    return subprocess.check_output([
        "ffmpeg", "-nostdin", "-loglevel", "error", "-i", assets / src,
        "-vf", f"scale={size}:{size}:flags=lanczos", "-frames:v", "1", *output, "pipe:1",
    ])


for dim in [16, 32, 128, 256, 512]:
    for scale in [1, 2]:
        name = f"icon_{dim}x{dim}" + ("@2x" if scale == 2 else "") + ".png"
        (iconset / name).write_bytes(resize("icon-mac.png", dim * scale))
subprocess.run(["iconutil", "-c", "icns", "-o", assets / "XueqiRust.icns", iconset], check=True)


def dib(dim):
    # NSIS 的旧系统图标需要无压缩、底端开始的 BGRA 和四字节对齐的透明掩码。
    original = resize("icon-win.png", dim, True)
    stride = dim * 4
    rows = [original[k:k + stride] for k in range(0, len(original), stride)][::-1]
    mask = bytearray(((dim + 31) // 32) * 4 * dim)
    for y, row in enumerate(rows):
        for x in range(dim):
            if row[4 * x + 3] == 0:
                mask[y * (len(mask) // dim) + x // 8] |= 128 >> (x % 8)
    return pack("<IIIHHIIIIII", 40, dim, dim * 2, 1, 32, 0, len(original), 0, 0, 0, 0) + b"".join(rows) + mask


sizes = [16, 24, 32, 48, 64, 128, 256]
headers = bytearray(pack("<HHH", 0, 1, len(sizes)))
images = bytearray()
for n in sizes:
    image = resize("icon-win.png", n) if n == 256 else dib(n)
    headers.extend(pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(image),
                        6 + 16 * len(sizes) + len(images)))
    images.extend(image)
(assets / "XueqiRust.ico").write_bytes(headers + images)
