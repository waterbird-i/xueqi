//! 离线展示层。仅拼接编译时列举的资源，页面不能读取磁盘、访问网络或跳转。
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::OnceLock;

const CSP: &str = r#"<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-xueqiLocalOnly'; style-src 'unsafe-inline'; img-src data: blob:; base-uri 'none'; form-action 'none'">"#;
const START: &str = r#"<script nonce="xueqiLocalOnly">"use strict";"#;
fn image(mime: &str, bytes: &[u8]) -> String {
    format!("data:image/{mime};base64,{}", STANDARD.encode(bytes))
}

/// 每个模块放入私有作用域。原始文件保留 ES import，开发时也能直接做语法和依赖检查。
fn module(source: &str, html: &mut String) {
    use std::fmt::Write;
    let mut names = Vec::new();
    let mut body = String::new();
    for line in source.lines() {
        if line.starts_with("import ") {
            assert!(line.ends_with(';'), "画笔只允许单行静态 import");
            continue;
        }
        if let Some(list) = line.strip_prefix("export {") {
            names.push(list.split('}').next().unwrap());
            continue;
        }
        if let Some(def) = line.strip_prefix("export ") {
            let mut words = def.split_whitespace();
            let first = words.next().unwrap();
            if first == "async" {
                words.next();
            }
            let name = words.next().unwrap().split('(').next().unwrap();
            names.push(name);
            body.push_str(def);
        } else {
            body.push_str(line);
        }
        body.push('\n');
    }
    assert!(!body.contains("</script>"));
    let names = names.join(",");
    if names.is_empty() {
        writeln!(html, "(() => {{\n{body}\n}})();").unwrap();
    } else {
        writeln!(
            html,
            "const {{{names}}} = (() => {{\n{body}\nreturn {{{names}}};\n}})();"
        )
        .unwrap();
    }
}

macro_rules! script {
    ($out:expr, $($name:literal),+ $(,)?) => {
        $(module(include_str!(concat!("../view/", $name)), $out);)+
    };
}
fn common(out: &mut String) {
    script!(
        out,
        "bridge.js",
        "transform.js",
        "dodoArt.js",
        "winterArt.js",
        "atlas.js"
    );
}
macro_rules! frame {
    ($name:literal) => {
        image(
            "png",
            include_bytes!(concat!("../assets/frames/", $name, ".png")),
        )
    };
}
pub fn overlay() -> &'static str {
    static PAGE: OnceLock<String> = OnceLock::new();
    PAGE.get_or_init(|| {
        let mut out = format!(r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">{CSP}<style>
html, body, canvas {{ margin:0; padding:0; width:100%; height:100%; overflow:hidden; background:transparent; pointer-events:none; display:block }}
</style></head><body><canvas></canvas>{START}"#);
        common(&mut out);
        let textures = serde_json::json!({"appear":frame!("appear"),"idle":frame!("idle"),
            "drag":frame!("drag"),"fall":frame!("fall"),"exit":frame!("exit")});
        out.push_str("window.xqTextures=");
        out.push_str(&textures.to_string());
        out.push_str(";\n");
        script!(&mut out, "gl.js", "renderer.js", "overlay.js");
        out.push_str("</script></body></html>");
        assert!(out.len() < 2 * 1024 * 1024);
        out
    })
}

macro_rules! original {
    ($name:literal) => {
        serde_json::json!({
            "gif":image("gif",include_bytes!(concat!("../assets/dodo/", $name, ".gif"))),
            "png":image("png",include_bytes!(concat!("../assets/dodo/", $name, ".png")))
        })
    };
}
pub(crate) fn bot(bubble: bool) -> String {
    let css = concat!(
        include_str!("../view/bot.css"),
        include_str!("../view/effort.css"),
        include_str!("../view/delegate.css"),
        include_str!("../view/composer.css")
    );
    let icon = image("png", include_bytes!("../assets/dodo/idle.png"));
    let provider_icons = if bubble {
        format!(
            ".bubble{{--codex-icon:url({});--antigravity-icon:url({});--pi-icon:url({})}}",
            image("svg+xml", include_bytes!("../assets/providers/codex.svg")),
            image("png", include_bytes!("../assets/providers/antigravity.png")),
            image("svg+xml", include_bytes!("../assets/providers/pi.svg")),
        )
    } else {
        String::new()
    };
    let mode = if bubble { "bubble" } else { "chat" };
    let mut out = format!(
        r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">{CSP}<style>{css}{provider_icons}</style></head><body class="{mode}"><header><img alt="dodo" src="{icon}"><div id="title">雪栖 · dodo</div><button id="close" title="收起">×</button></header>{START}"#
    );
    // 先运行 npm --prefix ui/dodo run build。产物已打包，不能再按源码行处理。
    #[cfg(feature = "dodo-react")]
    if !bubble {
        out.push_str(include_str!("../target/dodo-ui/progress.js"));
    }
    script!(
        &mut out,
        "bridge.js",
        "effort.js",
        "delegate.js",
        "composer.js",
        "bot.js"
    );
    out.push_str("</script></body></html>");
    out
}

#[test]
fn bot_pages_are_offline_and_only_chat_can_load_react() {
    for bubble in [false, true] {
        let html = bot(bubble);
        let bytes = (html.encode_utf16().count() + 1) * 2;
        eprintln!("bubble={bubble}, HTML: {bytes} bytes including UTF-16 terminator");
        assert!(bytes < 2 * 1024 * 1024);
        assert_eq!(html.matches(CSP).count(), 1);
        assert_eq!(html.matches(START).count(), 1);
        assert_eq!(html.matches("<script ").count(), 1);
        assert_eq!(html.to_ascii_lowercase().matches("</script").count(), 1);
        assert_eq!(
            html.contains("var xqProgress="),
            cfg!(feature = "dodo-react") && !bubble
        );
        for forbidden in [
            "unsafe-eval", "eval(", "fetch(", "XMLHttpRequest", "require(", "import ",
            "src=\"http", "src=\"./",
        ] {
            assert!(!html.contains(forbidden), "外部依赖或动态执行: {forbidden}");
        }
    }
}

#[test]
fn bot_bubble_embeds_provider_icons_offline() {
    let bubble = bot(true);
    let chat = bot(false);
    for (provider, icon) in [
        (
            "codex",
            image("svg+xml", include_bytes!("../assets/providers/codex.svg")),
        ),
        (
            "antigravity",
            image("png", include_bytes!("../assets/providers/antigravity.png")),
        ),
        (
            "pi",
            image("svg+xml", include_bytes!("../assets/providers/pi.svg")),
        ),
    ] {
        assert!(bubble.contains(&format!("--{provider}-icon:url({icon})")));
        assert!(bubble.contains(&format!("var(--{provider}-icon)")));
        assert!(!chat.contains(&icon));
    }
    assert!((bubble.encode_utf16().count() + 1) * 2 < 2 * 1024 * 1024);
}

pub fn panel(isolated: bool) -> String {
    let css = include_str!("../view/panel.css").replace(
        "../../assets/dodo/folio.svg",
        &image("svg+xml", include_bytes!("../assets/dodo/folio.svg")),
    );
    let html = include_str!("../view/panel.html");
    let mut out = String::with_capacity(680000);
    for line in html.lines() {
        if line.starts_with("<meta http-equiv=") {
            out.push_str(CSP)
        } else if line.starts_with("<link rel=") {
            out.push_str("<style>");
            out.push_str(if line.contains("./effort.css") {
                include_str!("../view/effort.css")
            } else {
                &css
            });
            out.push_str("</style>");
        } else if line.starts_with("<script ") {
            out.push_str(START);
            common(&mut out);
            let images = serde_json::json!({"idle":original!("idle"),"appear":original!("appear"),
                "drag":original!("drag"),"fall":original!("fall"),"exit":original!("exit")});
            out.push_str("window.xqOriginals=");
            out.push_str(&images.to_string());
            out.push_str(";\n");
            script!(&mut out, "labels.mjs", "folderArt.js", "book.js", "effort.js");
            if isolated {
                script!(&mut out, "lab.js");
            }
            script!(&mut out, "panel.js");
            out.push_str("</script>");
        } else if line.contains("../../assets/dodo/idle.png") {
            out.push_str(&line.replace(
                "../../assets/dodo/idle.png",
                &image("png", include_bytes!("../assets/dodo/idle.png")),
            ));
        } else if line.contains("../assets/wechat-tip.png") {
            out.push_str(&line.replace(
                "../assets/wechat-tip.png",
                &image("png", include_bytes!("../assets/wechat-tip.png")),
            ));
        } else {
            out.push_str(line)
        }
        out.push('\n');
    }
    assert!(out.len() < 2 * 1024 * 1024);
    out
}
