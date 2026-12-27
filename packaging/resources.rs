//! 生成 Win32 二进制资源，Windows 本机 GNU 构建再将其转换为 COFF 对象。
use std::{env, fs, path::PathBuf};

fn push(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    for n in [0xffff, kind, 0xffff, id, 0, 0, 0x1030, 0x0804, 0, 0, 0, 0] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

pub fn build() {
    for path in [
        "packaging/resources.rs",
        "packaging/app.manifest",
        "assets/XueqiRust.ico",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    let icon = include_bytes!("../assets/XueqiRust.ico");
    let mut out = Vec::new();
    push(&mut out, 0, 0, &[]);
    out[16..32].fill(0);
    let count = u16::from_le_bytes([icon[4], icon[5]]);
    let mut group = icon[..6].to_vec();
    for id in 1..=count {
        let head = 6 + (id as usize - 1) * 16;
        let entry = &icon[head..head + 16];
        let size = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(entry[12..].try_into().unwrap()) as usize;
        push(&mut out, 3, id, &icon[start..start + size]);
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    push(&mut out, 14, 1, &group);
    push(&mut out, 24, 1, include_bytes!("app.manifest"));
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("xueqi.res");
    fs::write(&path, out).expect("写入 Win32 图标与 DPI 清单");
    // Native GNU ld needs a COFF object. The cross-build uses Zig's linker directly.
    #[cfg(windows)]
    let path = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        let object = path.with_extension("o");
        let status = std::process::Command::new("windres")
            .args(["-J", "res", "-O", "coff", "-i"])
            .arg(&path)
            .arg("-o")
            .arg(&object)
            .status()
            .expect("Windows GNU 构建需要 windres");
        assert!(status.success(), "转换 Win32 资源失败");
        object
    } else {
        path
    };
    println!("cargo:rustc-link-arg-bin=xueqi-rust={}", path.display());
}
