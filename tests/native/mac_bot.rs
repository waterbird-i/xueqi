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
        refreshes: usize,
        picker_packets: Vec<Value>,
        echo_composer: bool,
        minimizing: Option<Instant>,
        restoring: bool,
    }
    impl Check {
        fn reopen(&mut self) -> io::Result<Option<f64>> {
            let id = self.id;
            self.native.show(id, self.rect, false, false);
            assert!(self.native.bounds(id).is_none());
            self.native.show(id, self.rect, true, id == CHAT);
            assert_eq!(self.native.bounds(id), Some(self.rect));
            assert_eq!(self.native.window_status(id)["focused"], id == CHAT);
            self.native.close(id);
            assert!(self.native.bounds(id).is_none());
            Ok(None)
        }
        fn step(&mut self, _: Option<u64>) -> io::Result<Option<f64>> {
            assert!(
                self.started.elapsed().as_secs() < 15,
                "WKWebView timeout: {:?}, minimized={}, restoring={}",
                self.native.window_status(self.id),
                self.native.chat_minimized(),
                self.restoring
            );
            if self.restoring {
                if self.native.chat_minimized()
                    || self.native.window_status(CHAT)["focused"] != true
                {
                    return Ok(Some(0.01));
                }
                assert_eq!(self.native.bounds(CHAT), Some(self.rect));
                return self.reopen();
            }
            if let Some(since) = self.minimizing {
                if !self.native.chat_minimized() {
                    assert!(since.elapsed().as_secs() < 3, "minimize timeout");
                    return Ok(Some(0.01));
                }
                self.native.show(CHAT, self.rect, true, true);
                self.restoring = true;
                return Ok(Some(0.01));
            }
            while let Some(event) = platform::next() {
                if let Event::Lost(id) = event {
                    panic!("lost {id}");
                }
                let Event::Web(id, raw) = event else { continue };
                if self.id == TIP && id == CHAT {
                    assert_eq!(serde_json::from_str::<Value>(&raw)?["kind"], "ready");
                    continue;
                }
                assert_eq!(id, self.id);
                let packet: Value = serde_json::from_str(&raw)?;
                match packet["kind"].as_str() {
                    Some("composerBegin" | "composerEnd") if id == CHAT => {
                        self.echo_composer = packet["kind"] == "composerBegin";
                        continue;
                    }
                    Some(kind) if self.echo_composer && kind != "error" => {
                        self.native.send(id, &raw);
                        continue;
                    }
                    Some("ready") => {
                        let state = self.native.window_status(id);
                        assert_eq!(state["visible"], true);
                        assert_eq!(state["passThrough"], false);
                        assert_eq!(state["focused"], id == CHAT);
                    }
                    Some("refresh") if id == TIP => {
                        assert_eq!(packet, json!({"kind":"refresh","route":2,"action":7}));
                        assert_eq!(self.native.window_status(TIP)["focused"], false);
                        self.refreshes += 1;
                        continue;
                    }
                    Some("openRecent") if id == TIP => {
                        assert_eq!(packet, json!({"kind":"openRecent","route":2,"action":7,"id":12}));
                        assert_eq!(self.refreshes, 1);
                        assert_eq!(self.native.window_status(CHAT)["focused"], true);
                        assert_eq!(self.native.window_status(TIP)["focused"], false);
                        self.native.close(CHAT);
                        self.rect.h = 311.;
                        self.native.show(TIP, self.rect, true, false);
                    }
                    Some("compose") if id == TIP => {
                        assert_eq!(self.refreshes, 2);
                        self.editing = true;
                        self.rect.h = 364.;
                        self.native.show(TIP, self.rect, true, true);
                    }
                    Some("send") => {
                        assert_eq!(packet["text"], "雪栖测试");
                        assert_eq!(packet["action"], 7);
                        assert_eq!(packet["route"], 2);
                        assert_eq!(self.native.window_status(id)["focused"], true);
                        if id == CHAT {
                            let mut compact = self.rect;
                            compact.w = 560.;
                            compact.h = 410.;
                            self.native.show(id, compact, true, false);
                            assert_eq!(self.native.bounds(id), Some(compact));
                            self.native.minimize_chat();
                            self.minimizing = Some(Instant::now());
                            return Ok(Some(0.01));
                        }
                        return self.reopen();
                    }
                    Some("picker" | "models" | "piLevels" | "loginAgy" | "selectModel") if id == CHAT => {
                        self.picker_packets.push(packet);
                        continue;
                    }
                    Some("pickerChecked") if id == CHAT => {
                        assert_eq!(json!(self.picker_packets), packet["expected"]);
                        continue;
                    }
                    Some("error") => panic!("WebKit: {packet}"),
                    _ => continue,
                }
                let mut state = json!({
                    "ready":true, "provider":"Codex", "status":"就绪", "route":2,
                    "action":7, "editing":self.editing, "busy":false, "messages":[],
                    "picker":{"locked":false,"codex":{"models":[]},"antigravity":{"models":[]}},
                    "access":{"verified":false,"path":"/example"}
                });
                if id == TIP && !self.editing {
                    state["previewOnly"] = json!(self.native.bounds(CHAT).is_some());
                    state["recent"] = json!([
                        {"id":13,"user":"第一问","workspace":"xueqi"},
                        {"id":12,"user":"雪".repeat(96),"workspace":"很长的项目名称".repeat(5)},
                        {"id":11,"user":"第三问","workspace":null}
                    ]);
                    let reset = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 580_500;
                    state["limits"] = json!({"planLabel":"Pro 200",
                        "primary":{"usedPercent":23,"windowDurationMins":300},
                        "secondary":{"usedPercent":36,"windowDurationMins":10080,"resetsAt":reset}});
                }
                self.native.send(id, &state.to_string());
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
                if id == TIP { 225. } else { 760_f64.min(m.work.h - 16.) });
            let probe = concat!(include_str!("progress.js"), include_str!("stream.js"), include_str!("picker.js"), include_str!("composer.js"), include_str!("decisions.js"), r#"
                const receiveTest = window.xqPacket;
                window.xqPacket = async raw => {
                    if (document.body.classList.contains('chat')) {
                        await checkProgress(receiveTest, EXPECT_REACT);
                        await checkStream(receiveTest, EXPECT_REACT);
                        post({kind:'pickerChecked', expected:await checkPicker(receiveTest, EXPECT_REACT)});
                        await checkComposer(receiveTest, EXPECT_REACT);
                    }
                    receiveTest(raw);
                    const checkFrame = () => {
                        const prompt = document.getElementById('prompt');
                        if (prompt && !prompt.hidden) {
                            const recent = document.getElementById('recent');
                            const usage = document.getElementById('usage');
                            if (document.querySelector('header').offsetHeight || document.body.scrollHeight > innerHeight ||
                                recent.children.length !== 3 || recent.scrollHeight > recent.clientHeight + 1 ||
                                recent.scrollWidth > recent.clientWidth + 1 || !recent.innerText.includes('第三问') ||
                                !recent.innerText.includes('无项目') || recent.querySelector('b') ||
                                usage.querySelectorAll('meter').length !== 1 || usage.getBoundingClientRect().bottom > innerHeight)
                                throw Error('preview layout '+[innerHeight,document.body.scrollHeight,recent.clientHeight,recent.scrollHeight,usage.innerText]);
                            for (const item of recent.children) {
                                const workspace = item.querySelector('small');
                                if (item.offsetHeight !== 33 || workspace.offsetWidth > 82 ||
                                    Math.abs(workspace.getBoundingClientRect().right - item.getBoundingClientRect().right) > 2)
                                    throw Error('workspace alignment');
                            }
                            const waves = usage.querySelectorAll('.quota-wave');
                            const toggle = usage.querySelector('.quota-percent');
                            const bar = usage.querySelector('.quota-bar');
                            const fill = usage.querySelector('.quota-fill');
                            if (waves.length !== 2 || bar.offsetHeight !== 50 ||
                                Math.abs(fill.offsetWidth / bar.clientWidth - .64) > .01 ||
                                recent.getBoundingClientRect().bottom > usage.getBoundingClientRect().top ||
                                !usage.innerText.includes('ChatGPT Pro 200') || !usage.innerText.includes('6 天 17 小时') ||
                                toggle.textContent !== '64%' || usage.innerText.includes('77%'))
                                throw Error('quota wave '+usage.innerText);
                            if (!matchMedia('(prefers-reduced-motion: reduce)').matches &&
                                !matchMedia('(forced-colors: active)').matches &&
                                [...waves].some(w => getComputedStyle(w).animationName === 'none'))
                                throw Error('quota wave animation');
                            toggle.click();
                            if (toggle.textContent !== '已用 36%' || fill.style.width !== '36%')
                                throw Error('quota toggle');
                            toggle.click();
                            receiveTest({kind:'tipHidden'});
                            if (usage.childElementCount) throw Error('hidden quota still active');
                            receiveTest(raw);
                            if (usage.querySelector('.quota-percent')?.textContent !== '64%')
                                throw Error('quota did not resume');
                            const state = JSON.parse(raw);
                            const refresh = usage.querySelector('.quota-reset');
                            const rect = refresh.getBoundingClientRect();
                            if (document.elementFromPoint(rect.left+8, rect.top+rect.height/2) !== refresh)
                                throw Error('refresh icon not clickable');
                            refresh.click();
                            refresh.click();
                            receiveTest({...state,limitsRefreshing:true});
                            const pending = usage.querySelector('.quota-reset.refreshing:disabled');
                            if (!pending || (!matchMedia('(prefers-reduced-motion: reduce)').matches &&
                                getComputedStyle(pending,'::before').animationName !== 'quota-refresh'))
                                throw Error('refresh pending');
                            state.limits.secondary.usedPercent = 42;
                            state.limits.secondary.resetsAt += 86400;
                            receiveTest({...state,limitsRefreshing:false});
                            if (!usage.innerText.includes('7 天 17 小时') || !usage.innerText.includes('已更新') ||
                                usage.querySelector('.quota-percent')?.textContent !== '58%')
                                throw Error('quota refresh '+usage.innerText);
                            if (state.previewOnly) {
                                if (prompt.offsetWidth || document.getElementById('open').offsetWidth)
                                    throw Error('preview exposes controls');
                                const row = recent.querySelectorAll('button')[1];
                                const pos = row.getBoundingClientRect();
                                if (!row.contains(document.elementFromPoint(pos.left+10, pos.top+12)))
                                    throw Error('recent row not clickable');
                                return row.click();
                            }
                            if (!prompt.offsetWidth || !document.getElementById('open').offsetWidth ||
                                !document.getElementById('close').offsetWidth) throw Error('missing composer controls');
                            return prompt.click();
                        }
                        const input = document.querySelector('textarea');
                        input.focus();
                        input.value = '雪栖测试';
                        input.dispatchEvent(new Event('input'));
                        input.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',isComposing:true}));
                        if (document.getElementById('send').disabled) throw Error('IME submitted');
                        document.getElementById('send').click();
                    };
                    requestAnimationFrame(() => {
                        try { checkFrame(); } catch (error) {
                            post({kind:'error',message:String(error),stack:error.stack});
                        }
                    });
                };
            </script>"#).replace("EXPECT_REACT", &cfg!(feature = "dodo-react").to_string());
            let html = super::view::bot(id == TIP).replace("</script>", &probe);
            scope(|| {
                if id == TIP {
                    let chat = Rect::new(rect.x, rect.y, 640., 480.);
                    native.create(CHAT, 0, chat, &super::view::bot(false)).unwrap();
                    native.show(CHAT, chat, true, true);
                }
                native.create(id, 0, rect, &html).unwrap();
                native.show(id, rect, true, id == CHAT);
                assert_eq!(native.bounds(id), Some(rect));
            });
            let (check, result) = Native::drive(
                Check {
                    native,
                    id,
                    rect,
                    started: Instant::now(),
                    editing: false,
                    refreshes: 0,
                    picker_packets: Vec::new(),
                    echo_composer: false,
                    minimizing: None,
                    restoring: false,
                },
                Check::step,
            );
            result.unwrap();
            native = check.native;
        }
        scope(|| drop(native));
        println!(
            "mac_bot passed: simultaneous preview, quota refresh, recent queries, workspace, bubble, compose, chat, picker, effort, focus, IME, send, resize, minimize, restore, hide, reopen, recreate"
        );
    }
}
