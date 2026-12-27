//! 两个页面共用一个会话。桌面雪景始终穿透，仅在原生小窗接收交互。
use super::codex::Router;
use super::*;
use platform::{BOT_BUBBLE as TIP, BOT_CHAT as CHAT};

#[derive(Default)]
struct Page {
    created: bool,
    ready: bool,
    picking: bool,
    rect: Option<Rect>,
}
pub(super) struct Bot {
    pub screen: Option<u64>,
    session: Router,
    editing: bool,
    resize: bool,
    chat: Page,
    tip: Page,
    hover: Option<(u64, u64)>,
    until: u64,
    next: u64,
    last_notice: u64,
    pinned: bool,
}
impl Bot {
    pub fn new(root: &std::path::Path) -> Self {
        Self {
            screen: None,
            session: Router::new(root),
            editing: false,
            resize: false,
            chat: Page::default(),
            tip: Page::default(),
            hover: None,
            until: 0,
            next: 0,
            last_notice: 0,
            pinned: false,
        }
    }
    fn page(&mut self, id: u64) -> &mut Page {
        if id == CHAT {
            &mut self.chat
        } else {
            &mut self.tip
        }
    }
    pub fn rect(&self, id: u64) -> Option<Rect> {
        if id == CHAT {
            self.chat.rect
        } else {
            self.tip.rect
        }
    }
}
fn place(m: Monitor, anchor: Option<Rect>, height: f64) -> Rect {
    let area = m.work;
    let s = m.ratio();
    let w = (if anchor.is_some() { 338. } else { 640. } * s)
        .round()
        .min(area.w);
    let h = (height * s).round().min(area.h);
    let (x, y) = if let Some(r) = anchor {
        let above = r.y - h - 6. * s;
        let below = r.bottom() + 6. * s;
        if above >= area.y || below + h <= area.bottom() {
            (
                r.x + (r.w - w) / 2.,
                if above >= area.y { above } else { below },
            )
        } else {
            (
                if r.x - w >= area.x {
                    r.x - w
                } else {
                    r.right()
                },
                r.y - h / 2.,
            )
        }
    } else {
        (area.x + (area.w - w) / 2., area.y + (area.h - h) / 2.)
    };
    Rect::new(
        x.clamp(area.x, (area.right() - w).max(area.x)).round(),
        y.clamp(area.y, (area.bottom() - h).max(area.y)).round(),
        w.round(),
        h.round(),
    )
}
impl Desktop {
    fn show_bot(&mut self, id: u64, r: Rect) {
        if !self.bot.page(id).created {
            if let Err(e) = self.native.create(id, 0, r, &view::bot(id == TIP)) {
                eprintln!("无法创建 dodo 窗口 {e}");
                return;
            }
            self.bot.page(id).created = true;
        }
        self.native.show(id, r, true, id == CHAT);
        self.bot.page(id).rect = Some(r);
        self.bot.session.start();
        self.sync_bot();
    }
    pub(super) fn open_bot(&mut self) {
        let Some(m) = nearest(&self.displays, self.pointer()) else {
            return;
        };
        self.hide_bot(TIP);
        self.bot.screen = Some(m.id);
        self.show_bot(CHAT, place(m, None, 680.));
    }
    pub(super) fn hide_bot(&mut self, id: u64) {
        if let Some(r) = self.bot.page(id).rect.take() {
            self.native.show(id, r, false, false);
        }
        self.bot.editing = false;
        self.bot.page(id).picking = false;
        self.bot.resize = false;
        self.bot.pinned = id == CHAT && self.bot.session.waiting();
        self.bot.hover = None;
        self.bot.until = 0;
    }
    pub(super) fn bot_lost(&mut self, id: u64) {
        self.native.close(id);
        *self.bot.page(id) = Page::default();
        self.bot.hover = None;
        self.bot.pinned = false;
        self.bot.editing = false;
        self.bot.resize = false;
    }
    fn sync_bot(&mut self) {
        for id in [CHAT, TIP] {
            if self.bot.rect(id).is_some() && self.bot.page(id).ready {
                let picking = self.bot.page(id).picking;
                let mut data = self
                    .bot
                    .session
                    .snapshot(id == TIP && !self.bot.editing, picking);
                if id == TIP {
                    data["editing"] = json!(self.bot.editing);
                }
                self.native.send(id, &data.to_string());
            }
        }
    }
    pub(super) fn bot_message(&mut self, id: u64, text: &str) {
        if !self.bot.page(id).created || text.len() > 65536 {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let kind = v["kind"].as_str().unwrap_or("");
        if kind == "ready" {
            self.bot.page(id).ready = true;
            self.sync_bot();
            return;
        }
        if self.bot.rect(id).is_none() || !self.bot.page(id).ready {
            return;
        }
        match kind {
            "hide" => self.hide_bot(id),
            "open" if id == TIP => self.open_bot(),
            "move" if id == CHAT => self.native.move_chat(),
            "compose" if id == TIP && !self.bot.tip.picking && !self.bot.session.waiting() => {
                self.bot.editing = true;
                self.bot.resize = true;
                if let Some(r) = self.bot.tip.rect {
                    self.native.show(TIP, r, true, true);
                }
                self.sync_bot();
            }
            "blur" if id == TIP && self.bot.editing => {
                self.bot.editing = false;
                self.bot.resize = true;
                self.bot.until = self.ms() + 520;
                self.sync_bot();
            }
            "picker" => {
                self.bot.session.poll();
                let open = v["open"] == true && !self.bot.session.busy();
                self.picker(id, open);
                self.sync_bot();
            }
            "models" | "loginAgy" | "selectModel" | "appearance" if self.bot.page(id).picking => {
                self.bot.session.poll();
                let prev = self.bot.session.revision();
                self.bot.session.picker_command(&v);
                if self.bot.session.revision() != prev || self.bot.session.busy() {
                    self.picker(id, false);
                }
                self.sync_bot();
            }
            _ if self.bot.page(id).picking => {}
            "answer" | "send" | "stop" | "retry" | "new" | "refresh" | "delegate"
                if id == CHAT
                    || kind == "answer"
                    || (self.bot.editing && matches!(kind, "send" | "stop" | "retry")) =>
            {
                // Apply queued server changes before acting on a WebView snapshot.
                self.bot.session.poll();
                // Only the explicitly focused editor may send or stop from the bubble.
                self.bot.session.command(&v, id == TIP && kind == "answer");
                self.sync_bot();
            }
            _ => {}
        }
    }
    fn picker(&mut self, id: u64, open: bool) {
        self.bot.page(id).picking = open;
        if id == TIP {
            self.bot.resize = true;
            self.bot.until = self.ms() + 900;
        }
    }
    pub(super) fn bot_tick(&mut self) {
        let now = self.ms();
        if now < self.bot.next {
            return;
        }
        self.bot.next = now + 45;
        for s in self.surfaces.values_mut() {
            s.scene.bot_enabled = true;
            s.scene.bot_hover = (self.bot.tip.rect.is_some()
                && self.bot.screen == Some(s.display.monitor.id))
                || self
                    .bot
                    .hover
                    .is_some_and(|(id, _)| id == s.display.monitor.id);
        }
        let changed = self.bot.session.poll();
        if changed {
            if self.bot.session.busy() {
                for id in [CHAT, TIP] {
                    if self.bot.page(id).picking {
                        self.picker(id, false);
                    }
                }
            }
            self.sync_bot()
        }
        let notice = self.bot.session.notice;
        let fresh = notice != self.bot.last_notice;
        if self.bot.chat.rect.is_some() {
            self.bot.last_notice = notice;
            self.bot.chat.rect = self.native.bounds(CHAT).or(self.bot.chat.rect);
            return;
        }
        if !self.screens_ready
            || !self.life.suspended.is_empty()
            || self.gate.down()
            || self.life.farewell.is_some()
        {
            let pending = self.bot.session.waiting() && (self.bot.pinned || fresh);
            self.hide_bot(TIP);
            self.bot.pinned = pending;
            return;
        }
        self.bot.last_notice = notice;
        let pointer = self.pointer();
        let over = self
            .gate
            .lease
            .filter(|l| l.key.id == crate::hit::DODO && pointer.is_some_and(|p| l.rect.contains(p)))
            .map(|l| l.key.owner.screen);
        if self.bot.hover.map(|v| v.0) != over {
            self.bot.hover = over.map(|id| (id, now))
        }
        if fresh {
            self.bot.pinned = self.bot.session.waiting();
            self.bot.until = now + if self.bot.pinned { 0 } else { 4000 };
        }
        if !self.bot.session.waiting() && self.bot.pinned {
            self.bot.pinned = false;
            self.bot.resize = true;
            self.bot.until = now + 900;
        }
        if pointer.is_some_and(|p| self.bot.tip.rect.is_some_and(|r| r.contains(p)))
            || over.is_some() && self.bot.tip.rect.is_some()
        {
            self.bot.until = now + if self.bot.tip.picking { 1500 } else { 520 };
        }
        let hovered = self
            .bot
            .hover
            .filter(|(_, at)| now >= at + 350)
            .map(|v| v.0);
        if !self.bot.pinned && !self.bot.editing && now >= self.bot.until && hovered.is_none() {
            if self.bot.tip.rect.is_some() {
                self.hide_bot(TIP)
            }
            return;
        }
        if self.bot.tip.rect.is_some() && !fresh && !self.bot.resize {
            let still_visible = self
                .bot
                .screen
                .and_then(|id| self.surfaces.get(&id))
                .is_some_and(|s| s.visible && s.scene.dodo.visible && !s.scene.dodo.bird());
            if !still_visible {
                self.hide_bot(TIP);
            }
            return;
        }
        let chosen = hovered.or(self.bot.screen);
        let Some((id, s)) = self
            .surfaces
            .iter()
            .filter(|(_, s)| s.visible && s.scene.dodo.visible && !s.scene.dodo.bird())
            .max_by_key(|(id, s)| (Some(**id) == chosen, s.display.monitor.primary))
        else {
            return;
        };
        let m = s.display.monitor;
        let Some(bounds) = s.scene.dodo.bounds(&s.scene.ledges.ground) else {
            return;
        };
        self.bot.screen = Some(*id);
        self.bot.resize = false;
        let height = if self.bot.tip.picking {
            414.
        } else if self.bot.session.waiting() {
            398.
        } else if self.bot.editing {
            364.
        } else {
            234.
        };
        // Reserve the fully raised position once; never move choices under the mouse.
        let mut safe = m;
        let clearance = self.native.bottom_tray_height(m);
        safe.work.h = (safe.work.h - clearance).max(1.);
        let mut anchor = m.global(bounds);
        if (self.bot.session.waiting() || self.bot.tip.picking || self.bot.editing)
            && s.scene.dodo.events.perch.is_none()
        {
            let raised = (s.area.ground.bottom() - s.scene.ledges.ground.y) * m.ratio();
            anchor.y -= (clearance - raised).max(0.);
        }
        self.show_bot(TIP, place(safe, Some(anchor), height));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn popup_stays_inside_scaled_work_area() {
        for left in [-1920., 0.] {
            let area = Rect::new(left, -110., 1920., 980.);
            let monitor = Monitor {
                id: 2,
                bounds: area,
                work: area,
                dpi: 1.5,
                windows: true,
                primary: false,
            };
            for x in [area.x, area.right() - 85.] {
                for y in [area.y, area.bottom() - 85.] {
                    let pet = Rect::new(x, y, 85., 85.);
                    for dpi in [1., 1.25, 1.5, 1.75, 2.] {
                        let card = place(Monitor { dpi, ..monitor }, Some(pet), 368.);
                        assert!(area.covers(card) && !card.overlaps(pet));
                        assert_eq!(card.w, (338. * dpi).round());
                    }
                }
            }
        }
    }
    #[test]
    #[ignore = "requires interactive Windows desktop and WebView2"]
    fn native_bot_windows() {
        let root = std::env::current_dir()
            .unwrap()
            .join("target")
            .join("bot-preview");
        std::fs::create_dir_all(&root).unwrap();
        let mut native = Native::start(platform::SessionMode::Scripted, &root).unwrap();
        let m = nearest(&native.displays(), None).unwrap();
        for id in [CHAT, TIP] {
            let area = m.work;
            let anchor = Rect::new(area.x + area.w * 0.5, area.bottom() - 100., 64., 64.);
            let r = if id == CHAT {
                place(m, None, 680.)
            } else {
                place(m, Some(anchor), 368.)
            };
            let html = view::bot(id == TIP).replace(
                "</script>",
                r#"
                window.chrome.webview.addEventListener('message',()=>{
                    const el=document.querySelector('#question button');
                    if(el)el.click()
                });
            </script>"#,
            );
            native.create(id, 0, r, &html).unwrap();
            native.show(id, r, true, false);
            let now = Instant::now();
            let mut answered = false;
            while now.elapsed().as_secs() < 12 && !answered {
                native.pump(0.02);
                while let Some(event) = platform::next() {
                    match event {
                        Event::Lost(page) if page == id => panic!("lost webview {page}"),
                        Event::Web(page, raw) if page == id => {
                            let v: Value = serde_json::from_str(&raw).unwrap();
                            match v["kind"].as_str(){
                                Some("ready")=>native.send(id,&json!({"ready":true,"status":"测试","busy":true,"messages":[],"question":{"key":19,"text":"测试选项","options":[{"label":"蓝色"}]},"plan":[]}).to_string()),
                                Some("answer")=>{assert_eq!(v["text"],"蓝色");assert_eq!(v["key"],19);answered=true}
                                Some("error")=>panic!("web error {v}"),
                                _=>{}
                            }
                        }
                        _ => {}
                    }
                }
            }
            assert!(answered && native.bounds(id).is_some());
            native.close(id);
        }
    }

    #[test]
    #[ignore = "requires interactive Windows desktop and WebView2"]
    fn native_window_pickers() {
        let root = std::env::current_dir().unwrap().join("target/bot-preview");
        std::fs::create_dir_all(&root).unwrap();
        let mut native = Native::start(platform::SessionMode::Scripted, &root).unwrap();
        let m = nearest(&native.displays(), None).unwrap();
        let anchor = Rect::new(m.work.x + m.work.w / 2., m.work.bottom() - 94., 64., 64.);
        for id in [CHAT, TIP] {
            let card = |height| {
                if id == TIP {
                    place(m, Some(anchor), height)
                } else {
                    place(m, None, 680.)
                }
            };
            let html=view::bot(id == TIP).replace("</script>", r#"
            window.chrome.webview.addEventListener('message',e=>{
              const s=typeof e.data==='string'?JSON.parse(e.data):e.data;
              const $=s=>document.querySelector(s);
              const deadline=performance.now()+1500;
              requestAnimationFrame(function check(){
                // WebView2 can deliver the message one frame before the host resize.
                if (s.picking && $('#prompt') && innerHeight < 350 && performance.now()<deadline) {
                  requestAnimationFrame(check);
                  return;
                }
                if(document.body.scrollWidth>innerWidth+1 || document.body.scrollHeight>innerHeight+1) throw Error('window overflow');
                if(s.delegation){
                  if(!$('#delegateReview').open || !$('#delegateApprove').getBoundingClientRect().width) throw Error('missing review');
                  $('#delegateText').value='edited task';
                  $('#delegateApprove').click();
                }else if(s.picking){
                  $('#effortSettings').click();
                  if(!$('#effortStyle-wave').getBoundingClientRect().width) throw Error('missing style menu');
                  $('#effortDone').click();
                  const apply = $('#applyModel').getBoundingClientRect();
                  if (apply.width === 0 || apply.bottom > innerHeight || apply.right > innerWidth) throw Error('apply out of bounds '+document.body.className+' '+innerWidth+'x'+innerHeight+' '+JSON.stringify(apply));
                  $('#modelList button').click();
                  $('#tiers button:last-child').click();
                  $('#applyModel').click();
                }else if(!s.route){
                  if(!$('#prompt')){
                    const model = $('#modelTrigger').getBoundingClientRect();
                    const send = $('#send').getBoundingClientRect();
                    if(model.right > send.left || send.left - model.right > 14 || Math.abs(model.top - send.top) > 5) throw Error('model button misplaced');
                    if($('.row').innerText.includes('换行')) throw Error('unexpected shortcut hint');
                  }
                  $('#modelTrigger').click();
                }else if($('#prompt') && !s.editing){
                  $('#prompt').click();
                }else{
                  if(document.activeElement!==$('textarea'))throw Error('no editor focus');
                  if($('#collaborate')) $('#collaborate').click();
                  $('textarea').value='local verification';
                  $('textarea').dispatchEvent(new Event('input'));
                  $('#send').click();
                }
              });
            });
        </script>"#);
            native.create(id, 0, card(234.), &html).unwrap();
            native.show(id, card(234.), true, id == CHAT);
            let mut state = json!({"ready":true,"status":"就绪","title":"雪栖","provider":"Codex","route":0,"action":3,"busy":false,"messages":[],"canCollaborate":true,
            "picker":{"selected":null,"locked":false,"codex":{"models":[{"id":"model","name":"A","efforts":["low","high"],"default":"low"}]},"antigravity":{"models":[]}}});
            let now = Instant::now();
            let mut sent = false;
            while now.elapsed().as_secs() < 12 && !sent {
                native.pump(0.01);
                while let Some(event) = platform::next() {
                    if let Event::Web(page, raw) = event
                        && page == id
                    {
                        let v: Value = serde_json::from_str(&raw).unwrap();
                        match v["kind"].as_str() {
                            Some("ready") => {}
                            Some("picker") => {
                                assert_eq!(v["open"], true);
                                state["picking"] = json!(true);
                                if id == TIP {
                                    native.show(id, card(414.), true, false);
                                }
                            }
                            Some("selectModel") => {
                                assert_eq!(
                                    v["choice"],
                                    json!({"provider":"codex","model":"model","effort":"high"})
                                );
                                state["route"] = json!(1);
                                state["picking"] = json!(false);
                                state["picker"]["selected"] = v["choice"].clone();
                                if id == TIP {
                                    native.show(id, card(234.), true, false);
                                }
                            }
                            Some("compose") => {
                                state["editing"] = json!(true);
                                native.show(TIP, card(364.), true, true);
                            }
                            Some("send") => {
                                assert_eq!(v["route"], 1);
                                assert_eq!(v["action"], 3);
                                assert_eq!(v["text"], "local verification");
                                if id == TIP {
                                    sent = true;
                                    break;
                                }
                                assert_eq!(v["collaborate"], true);
                                state["busy"] = json!(true);
                                state["action"] = json!(4);
                                state["delegation"] = json!({"id":9,"target":"antigravity","name":"Antigravity",
                                    "task":"test task","models":[{"id":"other","name":"B","efforts":["low","high"],"default":"high"}]});
                            }
                            Some("delegate") => {
                                assert_eq!(
                                    v,
                                    json!({"kind":"delegate","action":4,"route":1,"id":9,"decision":"approve",
                                    "text":"edited task","choice":{"provider":"antigravity","model":"other","effort":"high"}})
                                );
                                sent = true;
                                break;
                            }
                            Some("error") => panic!("page error {v}"),
                            _ => continue,
                        }
                        native.send(id, &state.to_string());
                    }
                }
            }
            native.close(id);
            assert!(sent, "did not receive a prompt in the selected route");
        }
    }
}
