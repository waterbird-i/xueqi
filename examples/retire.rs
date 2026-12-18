//! Windows 当前用户安装和卸载管理器，所有目标由 Known Folder 和本包清单导出。
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
#[path = "../packaging/install.rs"]
mod install;
#[cfg(windows)]
#[path = "../packaging/manager.rs"]
mod win;

#[cfg(windows)]
fn main() {
    if let Err(code) = win::run() {
        std::process::exit(code);
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("此工具仅供雪栖 Rust Windows 当前用户安装向导调用。");
    std::process::exit(2);
}
