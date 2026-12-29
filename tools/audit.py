"""本地候选的最小依赖审计，不访问原工作树或用户安装目录。"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import plistlib
import re
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
ID = 'io.github.waterbird-i.xueqi.rust'
LOADER = '86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5'
FROZEN = {line.split('  ', 1)[1]: line.split('  ', 1)[0]
          for line in (ROOT / 'tools/frozen.sha256').read_text().splitlines()}
# 独立于上游冻结清单的项目资源。服务图标来源见 NOTICE.md。
LOCAL_ASSETS = {
    'assets/wechat-tip.png': 'a04ffde58cb3689a3463a854fc32e588df11b6d7e599a2c03f8189b9b69d3ca4',
    'assets/providers/codex.svg': '1fe07486066ff655cd458ae5195767741d4a23281bb4140ed1bf9b2f7cb3b7ee',
    'assets/providers/antigravity.png': '193ba1805de11c23cd0c7a1df92aa0a886708e57350f6f7766100afe5befed73',
    'assets/providers/pi.svg': 'abd66e7868b2d24f0f0895f9237ee8a6dcb22337583b0dc54aeb595acecb4d6b',
    # Metal 图集和坐标由 tools/metal-atlas.m 生成，当前版本见 950a72f。
    'assets/metal-atlas.png': '9de7a447225274c880098a04dd004bc73cf23fc3b6f679b4754da82ec16705d6',
    'assets/metal-regions.json': '2d2ac5c3ffbb6a51edca75fdef433314466abebff186c612a957dc7c80a7b981',
    # 三语 README 的展示图片由 f01f254 引入。
    'assets/readme/book.webp': 'f6511a142e4b84ad5f2e63a3fa6d1ae70e83db5b1d9aca3bac968640a14297ab',
    'assets/readme/dodo-hat.png': 'efbfdf70db2c0d34af3ce81f79d999289cfca5b9291e258aaa3b649d8d7e9056',
    'assets/readme/dodo-plow.webp': 'bd88645d9fcf8f4a934bc08945316df8222eec3f22b3158599842cfb654d821f',
    'assets/readme/dodo-snowman.webp': '3e484892b797675563e79ae86adbd02022c3ab1c49a3678f8ae64e314e8ad926',
    'assets/readme/stacking.webp': '0a6d7f9100d1611fa841f7dc4a944c04668712e74204db11d33bc718d2600e47',
    'assets/readme/weather.webp': 'eb50a4a200546eba341a42709b29d7c4f5b44b51697e287273f483391c3614be',
}
# 每个编译入应用的展示文件都应有审阅目的和来源。源文件哈希相等只允许用于列出的展示资源。
ART = {
    'atlas.js': ('src/overlay/engine/atlas.js', '纹理图集'),
    'winterArt.js': ('src/overlay/engine/winterArt.js', '渡渡鸟、雪球和雪人绘图'),
    'dodoArt.js': ('src/overlay/engine/dodoArt.js', '黑白 dodo 画笔、透明范围和纹理裁剪'),
    'gl.js': ('src/overlay/engine/gl.js', 'GLSL 着色和混合'),
    'renderer.js': ('src/overlay/engine/renderer.js', '上传顶点和姿态、裁剪合成'),
    'transform.js': ('src/overlay/engine/dodoMotion.js', '仅 local、shoe 两个纯坐标变换'),
    'labels.mjs': ('src/panel/labels.mjs', '中文标签和时间格式'),
    'panel.js': ('src/panel/panel.js', '面板事件绑定、排版和绘图，调用本地消息桥'),
    'panel.html': ('src/panel/index.html', '四页面板骨架和 SVG'),
    'panel.css': ('src/panel/panel.css', '面板样式'),
    'folderArt.js': ('src/panel/folderArt.js', '文件夹图标像素生成'),
    'book.js': ('src/panel/compendium.js', '图鉴列表和预览帧展示'),
    'overlay.js': (None, '透明画布初始化、绘制和回执'),
    'bridge.js': (None, '本地消息收发和计时'),
    'bot.js': (None, '工作台、最近对话和悬停浮窗交互'),
    'bot.css': (None, '工作台和浮窗布局'),
    'composer.js': (None, '项目、附件、输入及临时权限控件'),
    'composer.css': (None, '输入区与菜单样式'),
    'delegate.js': (None, '协作与委派确认'),
    'delegate.css': (None, '委派与协作样式'),
    'effort.js': (None, '思考强度选择、外观设置与波形预览'),
    'effort.css': (None, '思考强度选择器样式'),
    'lab.js': (None, '限隔离模式的 DOM 断言与点击'),
}
FORBIDDEN = (
    '/Users/', 'node_modules/', 'node_modules\\', 'app.asar',
    'Electron Framework.framework', 'electron.exe', 'electron/js2c', 'chrome_elf.dll', 'libnode.',
    'src/overlay/app.js', 'src/main/main.js', 'window.xqFixture', 'window.startReference',
    'reference-preload.cjs', 'src/overlay/engine/snowplay.js', 'src/overlay/engine/dodoEvents.js',
)
BAD_JS = re.compile(
    r"""\b(?:require|eval|import|fetch|setInterval)\s*\(|\b(?:WebSocket|XMLHttpRequest|"""
    r"""SharedWorker|Worker|WebAssembly|Math\.random|ipcRenderer|child_process|process\.env)\b|"""
    r"""\b(?:advanceSnow|advanceDodo|settleSnow|routeJump|onCommand|step|simulate|chooseWalk)\s*\(|"""
    r"""\bclass\s+(?:Particles|Roofs|Ledges|Play|Stroke|Plow|Dodo|DodoEvents|DodoReactions)\b""")
MAC_FILES = {'Info.plist', 'MacOS/xueqi', 'Resources/Xueqi.icns', 'Resources/ThirdParty.txt',
             'Resources/NOTICE.md', 'Resources/LICENSE', '_CodeSignature/CodeResources'}
WIN_FILES = {'XueqiRust.exe', 'WebView2Loader.dll', 'LICENSE', 'NOTICE.md', 'WebView2-LICENSE.txt',
             'ThirdParty.txt'}


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def command(*args):
    return subprocess.check_output(args, text=True, stderr=subprocess.STDOUT).strip()


def inventory(folder):
    result = {}
    for path in sorted(folder.rglob('*')):
        if path.is_symlink():
            raise ValueError('包内含符号链接 ' + str(path))
        if path.is_file():
            result[str(path.relative_to(folder))] = dict(sha256=digest(path), bytes=path.stat().st_size)
    return result


def review_view(root, issues):
    compiled = (root / 'src/view.rs').read_text()
    source = inventory(root / 'view')
    if set(source) != ART.keys():
        issues.append('未审阅的展示文件或展示资源缺失')
    for name, row in source.items():
        code = (root / 'view' / name).read_text()
        original, use = ART.get(name, (None, None))
        row.update(source=original, purpose=use, sourceSha256=FROZEN.get(original),
                   identicalToSource=row['sha256'] == FROZEN.get(original))
        if name not in compiled:
            issues.append('展示资源未接入 ' + name)
        matches = [k for k, v in FROZEN.items() if v == row['sha256'] and k != original]
        if matches:
            issues.append('未声明的原始模块 ' + str(matches))
        if name.endswith(('.js', '.mjs')):
            row['imports'] = re.findall(r"""^import .+? from ['"](.+?)['"];""", code, flags=re.M)
            if any(not path.startswith('./') or path[2:] not in ART for path in row['imports']):
                issues.append('越界模块 ' + name)
            for i, line in enumerate(code.splitlines(), 1):
                # 仅允许已核过的着色器中的 GLSL 内建阈值函数。
                if name == 'gl.js' and (
                    (row['identicalToSource'] and i in (122, 232) and ' = step(' in line) or
                    (row['sha256'] == '9c3a6f56146dfddb0c2d500d24b343e2bf7299acc6a9426da73f5d209180c078'
                     and i in (124, 241) and ' = step(' in line) or
                    (row['sha256'] == '3068af29e205b2f4881bfa9b5d3c3067aebb653266e36f13b1f21f1cd3a47882'
                     and i in (124, 209) and 'step(' in line)
                ):
                    continue
                # 仅放行已审阅的可见波形绘制，隐藏、收起或开启减弱动态效果时停止连续调度。
                waveform = (name == 'effort.js' and i in (39, 107) and
                            row['sha256'] == 'c2c667f19fdc768f08cf676a20fcd13426781b8809650cb446020f557585e06d' and
                            'window.requestAnimationFrame(paint)' in line)
                if BAD_JS.search(line) or (name != 'panel.js' and not waveform and 'requestAnimationFrame(' in line):
                    issues.append(f'禁止的脚本依赖或调度 {name}:{i}')
    if "default-src 'none'" not in compiled or 'script-src \'nonce-' not in compiled:
        issues.append('离线页面 CSP 缺失')
    if not re.search(r'if isolated\s*\{\s*script!\(&mut out, "lab.js"\)', compiled):
        issues.append('隔离专用按钮驱动有误')
    for prefix in ('src', 'native', 'view'):
        for file in sorted((root / prefix).rglob('*')):
            if not file.is_file():
                continue
            code = file.read_text()
            for pattern in FORBIDDEN:
                if pattern in code:
                    issues.append(str(file.relative_to(root)) + ' 引用 ' + pattern)
    return source


def review_assets(root, issues):
    assets = inventory(root / 'assets')
    for name, row in assets.items():
        base = 'assets/' + name
        if name in ('icon-mac.png', 'icon-win.png'):
            base = 'build/' + ('icon.png' if 'mac' in name else 'icon-win.png')
        if name.startswith('frames/'):
            base = 'assets/dodo/' + Path(name).stem + '.gif'
            row['generatedBy'] = 'tools/frames.sh'
        if name.startswith('XueqiRust.'):
            base = 'build/icon.png' if name.endswith('.icns') else 'build/icon-win.png'
            row['generatedBy'] = 'tools/icons.py'
        row.update(source=base, sourceSha256=LOCAL_ASSETS.get(base, FROZEN.get(base)))
        if not row['sourceSha256'] or ('generatedBy' not in row and row['sha256'] != row['sourceSha256']):
            issues.append('资源来源不匹配 ' + name)
    return assets


def inspect_binary(path, source, issues):
    data = path.read_bytes()
    matches = [s for s in FORBIDDEN if any(s.encode(codec) in data for codec in ('utf-8', 'utf-16-le'))]
    # include_str! 以完整 UTF-8 模块编入主程序。单独检查是否夹带旧模拟脚本。
    embedded = [k for k in sorted(ART) if (source / 'view' / k).read_bytes() in data]
    if set(embedded) != ART.keys() or matches:
        issues.append(path.name + ' 编译内容与声明不符')
    return dict(sha256=sha256(data).hexdigest(), forbidden=matches, embedded=embedded)


def macos(directory, arch, src, issues):
    folder = directory / ('macOS-' + arch) / '雪栖.app'
    contents = folder / 'Contents'
    binary = contents / 'MacOS/xueqi'
    result = inspect_binary(binary, src, issues)
    result['files'] = inventory(contents)
    if set(result['files']) != MAC_FILES:
        issues.append(arch + ' 包内条目变化')
    info = plistlib.loads((contents / 'Info.plist').read_bytes())
    if any(info.get(key) != folder.stem for key in ('CFBundleName', 'CFBundleDisplayName')):
        issues.append(arch + ' 应用显示名与包名不一致')
    if info.get('CFBundleExecutable') != binary.name or info.get('CFBundleIconFile') != 'Xueqi.icns':
        issues.append(arch + ' 可执行文件或图标名称有误')
    result['id'] = info['CFBundleIdentifier']
    result['arch'] = command('lipo', '-archs', binary)
    if result['arch'] != {'arm64': 'arm64', 'x64': 'x86_64'}[arch] or result['id'] != ID:
        issues.append(arch + ' 架构或应用标识有误')
    result['signature'] = command('codesign', '--verify', '--strict', folder) or 'valid'
    links = [r.strip().split(' (')[0] for r in command('otool', '-L', binary).splitlines()[1:]]
    if any(not name.startswith(('/System/Library/', '/usr/lib/')) for name in links):
        issues.append(arch + ' 非系统动态依赖')
    if not any('/WebKit.framework/' in item for item in links):
        issues.append(arch + ' WebKit 未链接')
    result['links'] = links
    return result


def windows(directory, src, issues):
    payload = directory / 'Windows-x64'
    binary = payload / 'XueqiRust.exe'
    result = inspect_binary(binary, src, issues)
    result['files'] = inventory(payload)
    if set(result['files']) != WIN_FILES:
        issues.append('Windows 包内条目变化')
    if result['files']['WebView2Loader.dll']['sha256'] != LOADER:
        issues.append('WebView2 加载器不一致')
    result['arch'] = command('file', '-b', binary)
    if 'PE32+' not in result['arch'] or 'x86-64' not in result['arch']:
        issues.append('Windows 架构有误')
    imports = command('xcrun', 'llvm-objdump', '-p', binary)
    links = sorted(set(n.lower() for n in re.findall(r'DLL Name:\s+(\S+)', imports, flags=re.I)))
    if 'webview2loader.dll' not in links or any(re.search('electron|node|chromium|chrome_|koffi|\\\\|/', s) for s in links):
        issues.append('Windows 动态依赖异常')
    result['links'] = links
    result['launchers'] = {p.name: dict(type=command('file', '-b', p), sha256=digest(p))
                           for p in sorted(directory.glob('*.exe'))}
    if len(result['launchers']) != 2:
        issues.append('Windows 安装或便携启动器缺失')
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('label')
    parser.add_argument('--mac-only', action='store_true')
    parser.add_argument('--input-copy', type=Path, default=ROOT)
    args = parser.parse_args()
    if not re.fullmatch('[A-Za-z0-9_-]+', args.label):
        raise ValueError('试包标识')
    directory = ROOT / 'dist' / args.label
    src = args.input_copy.resolve(strict=True)
    issues = []
    locked = tomllib.loads((src / 'Cargo.lock').read_text())
    deps = sorted(f"{p['name']}@{p['version']}" for p in locked['package'])
    if any(re.search(r'electron|nodejs|tauri|deno|quickjs|chromium|napi|boa_engine', p) for p in deps):
        issues.append('未审阅的运行时依赖')
    report = dict(label=args.label, rust=deps, cargoLock=digest(src / 'Cargo.lock'),
                  views=review_view(src, issues), assets=review_assets(src, issues), forbidden=list(FORBIDDEN),
                  mac={arch: macos(directory, arch, src, issues) for arch in ('arm64', 'x64')})
    if not args.mac_only:
        report['windows'] = windows(directory, src, issues)
    report['issues'] = issues
    print(json.dumps(report, indent=2, ensure_ascii=False))
    if issues:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
