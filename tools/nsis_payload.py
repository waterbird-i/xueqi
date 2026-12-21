"""只解包本项目锁定的 NSIS 3.13 Unicode /SOLID zlib 候选。不加载或运行 PE。"""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import zlib

NAMES = ('XueqiRust.exe', 'WebView2Loader.dll', 'LICENSE', 'NOTICE.md', 'ThirdParty.txt',
         'WebView2-LICENSE.txt')
SYSTEM = 'afe032f942e2ed0bf7494ec08ba813f5739fb522c640bde81d30ecaf9f894432'
LOADER = '86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5'
LIMIT = 64 * 1024 * 1024
MARK = bytes.fromhex('efbeadde') + b'NullsoftInst'


def require(cond, name):
    if not cond:
        raise ValueError('安装包核验失败 ' + name)


def digest(blob):
    return hashlib.sha256(blob).hexdigest()


def entry(blob):
    return dict(bytes=len(blob), sha256=digest(blob))


def pe(blob, machine=0x8664):
    require(blob[:2] == b'MZ', 'DOS')
    peoff, = struct.unpack_from('<I', blob, 0x3c)
    require(blob[peoff:peoff + 4] == b'PE\0\0', 'PE')
    arch, count, size = struct.unpack_from('<HH12xH', blob, peoff + 4)
    optional = peoff + 24
    magic, = struct.unpack_from('<H', blob, optional)
    require(arch == machine and magic == (0x20b if arch == 0x8664 else 0x10b), '架构')
    require(1 <= count <= 96, '节数')
    sections = [struct.unpack_from('<8xIIII', blob, optional + size + i * 40) for i in range(count)]

    def physical(rva, length):
        match = [base + rva - va for _, va, n, base in sections if va <= rva and rva + length <= va + n]
        require(len(match) == 1 and match[0] + length <= len(blob), 'RVA')
        return match[0]

    rva, length = struct.unpack_from('<II', blob, optional + (120 if arch == 0x8664 else 104))
    require(20 <= length <= 1 << 20, '导入目录')
    table = physical(rva, length)
    imports = []
    for offset in range(table, table + length - 19, 20):
        descriptor = struct.unpack_from('<5I', blob, offset)
        if not any(descriptor):
            break
        start = physical(descriptor[3], 1)
        end = blob.find(b'\0', start, start + 256)
        require(end > start, '导入项')
        name = blob[start:end].decode('ascii').lower()
        require(name.endswith('.dll') and '/' not in name and '\\' not in name and
                not any(s in name for s in ('electron', 'node.', 'chrome_elf', 'libgcc', 'libwinpthread')),
                '外部运行时 ' + name)
        imports.append(name)
    else:
        raise ValueError('导入目录缺少终止项')
    require(imports, '空导入目录')
    return dict(**entry(blob), machine=hex(arch), imports=sorted(imports))


def blocks(data, flags):
    require(len(data) <= LIMIT and data.count(MARK) == 1, 'NSIS 签名')
    off = data.index(MARK) - 4
    require(off >= 512 and off % 512 == 0, 'NSIS 起点')
    actual, header, total = struct.unpack_from('<I16xII', data, off)
    require(actual == flags and total == len(data) - off, 'NSIS 长度或模式')
    require(zlib.crc32(data[512:-4]) == int.from_bytes(data[-4:], 'little'), 'CRC32')
    inflater = zlib.decompressobj(-15)
    raw = inflater.decompress(data[off + 28:-4], LIMIT)
    require(inflater.eof and not inflater.unused_data and len(raw) < LIMIT, '压缩流')
    entries = []
    while raw:
        length, = struct.unpack_from('<I', raw)
        require(0 < length <= len(raw) - 4 and len(entries) < 10, '数据块')
        entries.append(raw[4:4 + length])
        raw = raw[4 + length:]
    require(entries and len(entries[0]) == header, '头部长度')
    return entries


def inspect(folder):
    payload = folder / 'Windows-x64'
    require(not payload.is_symlink() and {p.name for p in payload.iterdir()} == set(NAMES), '载荷文件名')

    def read(p):
        require(not p.is_symlink() and p.is_file() and p.stat().st_size < LIMIT, '文件 ' + p.name)
        return p.read_bytes()

    files = {n: read(payload / n) for n in NAMES}
    require(digest(files[NAMES[1]]) == LOADER, 'WebView2Loader')
    result = dict(payload={n: pe(v) if n in NAMES[:2] else entry(v) for n, v in files.items()})
    for mode, flag in [('Setup', 0), ('Portable', 2)]:
        exe = read(folder / ('雪栖-Rust-Windows-x64-' + mode + '-v0.3.3.exe'))
        parts = blocks(exe, flag)
        require(len(parts) == (10 if mode == 'Setup' else 8), '块数量')
        require(digest(parts[1]) == SYSTEM and parts[2:8] == list(files.values()), mode + ' 载荷逐字核对')
        result[mode] = dict(**pe(exe, 0x14c), header=entry(parts[0]), system=entry(parts[1]),
                            payload={n: digest(v) for n, v in zip(NAMES, parts[2:8], strict=True)})
        if mode == 'Setup':
            uninstall, manager = parts[8:]
            nested = blocks(uninstall, 1)
            require(len(nested) == 2, '卸载器块数量')
            retire = nested[1]
            for v in files.values():
                expected = digest(v).encode()
                require(expected in retire and expected in manager, '载荷内嵌摘要')
            require(digest(uninstall).encode() in manager and digest(retire).encode() in manager,
                    '卸载器及回收管理器内嵌摘要')
            result[mode].update(uninstaller=pe(uninstall, 0x14c), retire=pe(retire), installer=pe(manager),
                                nestedHeader=entry(nested[0]))
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('folder', type=Path)
    print(json.dumps(inspect(parser.parse_args().folder), sort_keys=True, ensure_ascii=False, indent=2))
