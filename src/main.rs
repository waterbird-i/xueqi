#![cfg_attr(windows, windows_subsystem = "windows")]
use std::io;
use xueqi_rust::{
    desktop::Desktop,
    platform::scope,
    profile::{Instance, Options},
    settings::APP_NAME,
};

fn run() -> io::Result<()> {
    let options = Options::parse()?;
    let Some(instance) = Instance::claim(&options.profile)? else {
        return Ok(());
    };
    let app = scope(|| Desktop::start(options, instance))?;
    #[cfg(target_os = "macos")]
    let (app, result) = xueqi_rust::platform::Native::drive(app, Desktop::mac_step);
    #[cfg(windows)]
    let mut app = app;
    #[cfg(windows)]
    let result = loop {
        match scope(|| app.cycle()) {
            Ok(true) => {}
            Ok(false) => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    let stopped = scope(|| app.stop());
    result.and(stopped)
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{APP_NAME}启动或运行失败，{e}");
        std::process::exit(1)
    }
}
