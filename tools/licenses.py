"""从已锁定的离线依赖收集声明。仅作打包工具，不参与应用运行。"""
import json
from pathlib import Path
import subprocess

build = subprocess.check_output(["cargo", "metadata", "--locked", "--offline", "--format-version=1"])
sections = {}
for package in json.loads(build)["packages"]:
    name = package["name"]
    if not package["source"]:
        continue
    directory = Path(package["manifest_path"]).parent
    files = {p.name.lower(): p for p in directory.iterdir() if p.is_file()}
    if name.startswith("webview2-com"):
        license_file = Path("packaging/webview2-rs-LICENSE.txt")
    else:
        license_file = next(files[k] for k in ["license-mit", "license-mit.md", "license", "license.md"] if k in files)
    selected = [license_file]
    if "license-unicode" in files:
        selected.append(files["license-unicode"])
    body = "\n\n".join(p.read_text().strip() for p in selected)
    label = f'{name} {package["version"]} ({package["license"]})'
    sections.setdefault(body, []).append(label)

out = ["雪栖 Rust · Cargo.lock 第三方声明", "以下含构建工具和各目标平台的依赖。多选许可采用 MIT 分支，如有附加条款一并保留。"]
for body, labels in sections.items():
    out.append("\n".join(labels) + "\n\n" + body)
text = "\n\n".join(out)
Path("packaging/ThirdParty.txt").write_text("\n".join(line.rstrip() for line in text.splitlines()) + "\n")
