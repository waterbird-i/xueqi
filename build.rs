#[path = "packaging/resources.rs"]
mod resources;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        resources::build();
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=native/mac.m");
        cc::Build::new()
            .file("native/mac.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .flag("-Werror=implicit-function-declaration")
            .compile("xueqi_native");
        for name in [
            "AppKit",
            "IOKit",
            "CoreGraphics",
            "QuartzCore",
            "WebKit",
            "ServiceManagement",
            "Foundation",
        ] {
            println!("cargo:rustc-link-lib=framework={name}");
        }
    }
}
