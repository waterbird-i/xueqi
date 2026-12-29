//! cargo test --locked --test mac_bot -- --native-dodo
//! 直接驱动 AppKit 主循环和离线页面，不访问 CLI、账号或用户配置。
#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../../src/view.rs"]
mod view;

fn main() {
    #[cfg(target_os = "macos")]
    if std::env::args().any(|a| a == "--native-dodo") {
        mac::run();
        return;
    }
    println!("mac_bot skipped (requires macOS desktop and --native-dodo)");
}

#[cfg(target_os = "macos")]
mod mac {
    use serde_json::{Value, json};
    use std::{io, path::Path, time::Instant};
    use xueqi_rust::{
        geometry::Rect,
        platform::{self, Event, Native, SessionMode, scope},
    };

    const CHAT: u64 = 0x7fff_fff0;
    const TIP: u64 = CHAT + 1;

    struct Check {
        native: Native,
        id: u64,
        rect: Rect,
        started: Instant,
        editing: bool,
        checked_recent: bool,
    }
    impl Check {
        fn step(&mut self, _: Option<u64>) -> io::Result<Option<f64>> {
            assert!(self.started.elapsed().as_secs() < 15, "WKWebView timeout");
            while let Some(event) = platform::next() {
                if let Event::Lost(id) = event {
                    panic!("lost {id}");
                }
                let Event::Web(id, raw) = event else { continue };
                assert_eq!(id, self.id);
                let packet: Value = serde_json::from_str(&raw)?;
                match packet["kind"].as_str() {
                    Some("ready") => {
                        let state = self.native.window_status(id);
                        assert_eq!(state["visible"], true);
                        assert_eq!(state["passThrough"], false);
                        assert_eq!(state["focused"], id == CHAT);
                    }
                    Some("openRecent") if id == TIP => {
                        assert_eq!(packet, json!({"kind":"openRecent","route":2,"action":7,"id":12}));
                        assert!(!self.checked_recent);
                        self.checked_recent = true;
                        assert_eq!(self.native.window_status(TIP)["focused"], false);
                    }
                    Some("compose") if id == TIP => {
                        assert!(self.checked_recent);
                        self.editing = true;
                        self.rect.h = 364.;
                        self.native.show(TIP, self.rect, true, true);
                    }
                    Some("send") => {
                        assert_eq!(packet["text"], "雪栖测试");
                        assert_eq!(packet["action"], 7);
                        assert_eq!(packet["route"], 2);
                        assert_eq!(self.native.window_status(id)["focused"], true);
                        self.native.show(id, self.rect, false, false);
                        assert!(self.native.bounds(id).is_none());
                        self.native.show(id, self.rect, true, id == CHAT);
                        assert_eq!(self.native.bounds(id), Some(self.rect));
                        assert_eq!(self.native.window_status(id)["focused"], id == CHAT);
                        self.native.close(id);
                        assert!(self.native.bounds(id).is_none());
                        return Ok(None);
                    }
                    Some("error") => panic!("WebKit: {packet}"),
                    _ => continue,
                }
                self.native.send(id, &json!({
                    "ready":true, "provider":"Codex", "status":"就绪", "route":2,
                    "action":7, "editing":self.editing, "busy":false, "messages":[],
                    "chatId":13, "previewOnly":id == TIP && !self.checked_recent,
                    "recent":[{"id":13,"user":"同名提问","workspace":"雪栖"},
                        {"id":12,"user":"同名提问","workspace":null},
                        {"id":11,"user":"第三问".repeat(32),"workspace":"工作区".repeat(13)}],
                    "limits":{"primary":{"usedPercent":10},"secondary":{"usedPercent":20}},
                    "picker":{"locked":false,"codex":{"models":[]},"antigravity":{"models":[]}},
                    "access":{"verified":false,"path":"/example"}
                }).to_string());
            }
            Ok(Some(0.01))
        }
    }

    pub fn run() {
        let native = scope(|| Native::start(SessionMode::Scripted, Path::new("."))).unwrap();
        // AppKit 启动时可能正在发布新一代显示布局，等待完整枚举后再开窗。
        let ((mut native, screen, _), result) = Native::drive(
            (native, None, Instant::now()),
            |(native, screen, started), _| {
                *screen = platform::nearest(&native.displays(), None);
                if screen.is_some() {
                    return Ok(None);
                }
                assert!(started.elapsed().as_secs() < 8, "需要可用的 macOS 桌面");
                Ok(Some(0.05))
            },
        );
        result.unwrap();
        let m = screen.unwrap();
        for id in [TIP, CHAT, CHAT, TIP] {
            let rect = Rect::new(m.work.x + 8., m.work.y + 8.,
                if id == TIP { 338. } else { 1040. },
                if id == TIP { 333. } else { 760_f64.min(m.work.h - 16.) });
            let html = super::view::bot(id == TIP).replace("</script>", r#"
                const receiveTest = window.xqPacket;
                window.xqPacket = raw => {
                    receiveTest(raw);
                    requestAnimationFrame(() => {
                        const prompt = document.getElementById('prompt');
                        if (prompt && !prompt.hidden) {
                            const recent = document.getElementById('recent');
                            const usage = document.getElementById('usage');
                            if (recent.children.length !== 3 || recent.scrollWidth > recent.clientWidth + 1 ||
                                recent.getBoundingClientRect().bottom > usage.getBoundingClientRect().top ||
                                !recent.innerText.includes('无项目') || document.body.scrollHeight > innerHeight)
                                throw Error('recent layout '+[innerHeight,document.body.scrollHeight,recent.scrollWidth]);
                            if (document.getElementById('composer').hidden) return recent.children[1].click();
                            return prompt.click();
                        }
                        const input = document.querySelector('textarea');
                        input.focus();
                        input.value = '雪栖测试';
                        input.dispatchEvent(new Event('input'));
                        input.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',isComposing:true}));
                        if (document.getElementById('send').disabled) throw Error('IME submitted');
                        document.getElementById('send').click();
                    });
                };
            </script>"#);
            scope(|| {
                native.create(id, 0, rect, &html).unwrap();
                native.show(id, rect, true, id == CHAT);
                assert_eq!(native.bounds(id), Some(rect));
            });
            let (check, result) = Native::drive(
                Check { native, id, rect, started: Instant::now(), editing: false, checked_recent: false },
                Check::step,
            );
            result.unwrap();
            native = check.native;
        }
        scope(|| drop(native));
        println!("mac_bot passed: recent, bubble, compose, chat, focus, IME, send, hide, reopen, recreate");
    }
}
