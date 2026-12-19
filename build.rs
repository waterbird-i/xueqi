#[path = "packaging/resources.rs"]
mod resources;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        resources::build();
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=native/mac.m");
        for file in ["native/metal.h", "native/metal.m", "native/ink.m"] {
            println!("cargo:rerun-if-changed={file}");
        }
        cc::Build::new()
            .files(["native/mac.m", "native/metal.m", "native/ink.m"])
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .flag("-Werror=implicit-function-declaration")
            .compile("xueqi_native");
        for name in [
            "AppKit",
            "Metal",
            "ImageIO",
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
