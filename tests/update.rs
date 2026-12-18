use serde_json::{Value, json};
use xueqi_rust::update::*;

const PREFIX: &str = "https://github.com/waterbird-i/xueqi/releases/download/";
const PAGE: &str = "https://github.com/waterbird-i/xueqi/releases/tag/v0.4.0";
fn release(tag: &str) -> Value {
    let names = [
        "Xueqi-0.4.0-macOS-arm64.dmg",
        "Xueqi-0.4.0-macOS-arm64.zip",
        "Xueqi-0.4.0-macOS-x64.zip",
        "Xueqi-0.4.0-Windows-x64-Setup.exe",
        "Xueqi-0.4.0-Windows-x64-Portable.exe",
        "SHA256SUMS",
    ];
    let assets: Vec<Value> = names
        .iter()
        .map(|n| json!({"name":n,"size":10,"browser_download_url":format!("{PREFIX}v0.4.0/{n}")}))
        .collect();
    json!({"tag_name":tag,"html_url":PAGE,"assets":assets})
}
fn mac(release: &Value, current: &str, prefix: Option<&str>) -> Option<Plan> {
    plan_release(release, current, Some(Flavor::MacZip), "arm64", prefix)
}

#[test]
fn only_strictly_newer_release_versions() {
    assert!(is_newer("0.3.1", "0.3.0"));
    assert!(is_newer("v0.10.0", "0.9.9"));
    assert!(!is_newer("0.3.0", "0.3.0"));
    assert!(!is_newer("0.2.9", "0.3.0"));
    assert!(!is_newer("0.4.0-beta.1", "0.3.0"));
    assert!(!is_newer("1.2", "0.3.0"));
    assert!(!is_newer("garbage", "0.3.0"));
}
#[test]
fn picks_package_by_platform_arch_and_form() {
    let r = release("v0.4.0");
    let assets = r["assets"].as_array().unwrap();
    let name = |f, a| pick_asset(assets, f, a).map(|v| v["name"].as_str().unwrap().to_owned());
    assert_eq!(
        name(Flavor::MacZip, "arm64").unwrap(),
        "Xueqi-0.4.0-macOS-arm64.zip"
    );
    assert_eq!(
        name(Flavor::MacZip, "x64").unwrap(),
        "Xueqi-0.4.0-macOS-x64.zip"
    );
    assert_eq!(
        name(Flavor::WinSetup, "x64").unwrap(),
        "Xueqi-0.4.0-Windows-x64-Setup.exe"
    );
    assert_eq!(
        name(Flavor::WinPortable, "x64").unwrap(),
        "Xueqi-0.4.0-Windows-x64-Portable.exe"
    );
    assert_eq!(name(Flavor::WinSetup, "arm64"), None);
}
#[test]
fn reads_both_checksum_formats() {
    let (h, g, upper) = ("a".repeat(64), "b".repeat(64), "A".repeat(64));
    let text =
        format!("{h}  Xueqi-0.4.0-macOS-arm64.zip\r\n{g} *Setup.exe\nnot a line\n{upper}  bad\n");
    let sums = parse_sums(&text);
    assert_eq!(sums.len(), 2);
    assert_eq!(sums["Xueqi-0.4.0-macOS-arm64.zip"], h);
    assert_eq!(sums["Setup.exe"], g);
}
#[test]
fn release_becomes_download_plan() {
    let plan = mac(&release("v0.4.0"), "0.3.1", Some(PREFIX)).unwrap();
    assert_eq!(plan.version, "0.4.0");
    let (asset, sums) = plan.download.unwrap();
    assert_eq!(asset.name, "Xueqi-0.4.0-macOS-arm64.zip");
    assert_eq!(sums, format!("{PREFIX}v0.4.0/SHA256SUMS"));
    assert_eq!(mac(&release("v0.4.0"), "0.4.0", Some(PREFIX)), None);
    let mut pre = release("v0.4.0");
    pre["prerelease"] = json!(true);
    assert_eq!(mac(&pre, "0.3.1", Some(PREFIX)), None);
}
#[test]
fn missing_checksums_or_foreign_urls_fall_back_to_the_page() {
    let mut r = release("v0.4.0");
    r["assets"]
        .as_array_mut()
        .unwrap()
        .retain(|a| a["name"] != "SHA256SUMS");
    assert!(mac(&r, "0.3.1", Some(PREFIX)).unwrap().download.is_none());
    let mut foreign = release("v0.4.0");
    for a in foreign["assets"].as_array_mut().unwrap() {
        let url = format!("https://evil.example/{}", a["name"].as_str().unwrap());
        a["browser_download_url"] = json!(url);
    }
    let plan = mac(&foreign, "0.3.1", Some(PREFIX)).unwrap();
    assert!(plan.download.is_none());
    assert_eq!(plan.page.as_deref(), Some(PAGE));
    let none = plan_release(&release("v0.4.0"), "0.3.1", None, "arm64", Some(PREFIX));
    assert!(none.unwrap().download.is_none());
    assert!(mac(&foreign, "0.3.1", None).unwrap().download.is_some());
}

#[test]
fn page_fallback_rebuilds_the_release_from_its_checksums() {
    let tags = "https://github.com/waterbird-i/xueqi/releases/tag/";
    assert_eq!(tag_from_page(PAGE, tags), Some("v0.4.0"));
    assert_eq!(
        tag_from_page(&format!("{tags}v0.4.0\n"), tags),
        Some("v0.4.0")
    );
    for page in ["https://github.com/waterbird-i/xueqi/releases", "v0.4.0"] {
        assert_eq!(tag_from_page(page, tags), None);
    }
    for tag in ["0.4.0", "v0.4.0-beta", "v0.4"] {
        assert_eq!(tag_from_page(&format!("{tags}{tag}"), tags), None);
    }
    let h = "a".repeat(64);
    let sums = [
        format!("{h}  ../evil-macOS-arm64.zip"),
        format!("{h}  Xueqi-0.4.0-macOS-arm64.zip"),
        format!("{h} *Xueqi-0.4.0-Windows-x64-Setup.exe"),
    ]
    .join("\n");
    let release = release_from_sums("v0.4.0", PAGE, PREFIX, &sums);
    assert_eq!(release["assets"].as_array().unwrap().len(), 3);
    let (asset, sums) = mac(&release, "0.3.1", Some(PREFIX))
        .unwrap()
        .download
        .unwrap();
    assert_eq!(
        asset.url,
        format!("{PREFIX}v0.4.0/Xueqi-0.4.0-macOS-arm64.zip")
    );
    assert_eq!(sums, format!("{PREFIX}v0.4.0/SHA256SUMS"));
    let win = plan_release(
        &release,
        "0.3.1",
        Some(Flavor::WinSetup),
        "x64",
        Some(PREFIX),
    );
    assert!(win.unwrap().download.is_some());
    assert!(mac(&json!({"tag_name": "v0.3.1"}), "0.3.1", Some(PREFIX)).is_none());
}
