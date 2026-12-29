//! 应用只有一个主控制器。输入先行，每个屏幕独立仿真和回执，共用一次系统窗口枚举。
use crate::{
    companion::{Character, Request},
    folders::{self, Folders, sandbox::Sandbox},
    geometry::{Monitor, Point, Rect, Window},
    hit::{DragEvent, HitGate, HitWindow, Input, TIMEOUT_MS, WATCH_MS},
    lab::{Lab, safe_leaf, save_png},
    panel::Panel,
    platform::{self, Display, Event, Native, PanelSource, nearest, panel_position},
    profile::{Instance, Options, wall_ms},
    runtime::{Effect, Lifecycle, Store, atomic_write},
    scene::{Command, Scene, Stats},
    surface::{Batch, Receipt, Surface},
    update::Updater,
    view,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io, time::Instant};

mod bot;
mod christmas;
mod codex;
mod cycle;
mod events;
mod exercise;
mod recovery;
mod trials;
fn create_sky(native: &mut Native, web: u64, screen: u64, bounds: Rect) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    if platform::metal::open(web, screen, bounds) {
        return Ok(());
    }
    native.create(web, screen, bounds, view::overlay())
}

pub struct Desktop {
    bot: bot::Bot,
    native: Native,
    store: Store,
    instance: Instance,
    isolated: Option<Sandbox>,
    lab: Option<Lab>,
    displays: Vec<Display>,
    screens_ready: bool,
    surfaces: BTreeMap<u64, Surface>,
    serial: u64,
    gate: HitGate,
    panel: Panel,
    #[cfg(target_os = "macos")]
    pending_panel_focus: Option<u64>,
    folders: Folders,
    life: Lifecycle,
    origin: Instant,
    next_watch: u64,
    next_edges: u64,
    #[cfg(windows)]
    next_bar_sample: u64,
    #[cfg(windows)]
    bar_active_until: u64,
    next_displays: u64,
    next_idle: u64,
    next_protection: u64,
    frost_preview: bool,
    next_tick: u64,
    next_instance: u64,
    quit: bool,
    suppress: Option<(Point, u64)>,
    canceled_down: bool,
    probe_pointer: Option<Point>,
    updater: Updater,
}
impl Desktop {
    pub fn start(options: Options, instance: Instance) -> io::Result<Self> {
        let mut store = options.load()?;
        let lab = Lab::start(&options, &mut store)?;
        let updater = Updater::new(&store.root, options.lab.as_deref());
        let isolated = options.lab.map(Sandbox::new);
        let frost_preview = isolated.is_some()
            && lab.is_none()
            && std::env::var("XQ_FROST_PREVIEW").as_deref() == Ok("1");
        let origin = Instant::now();
        let mode = platform::SessionMode::from_options(isolated.is_some(), lab.is_some());
        let native = Native::start(mode, &store.root)?;
        #[cfg(target_os = "macos")]
        if lab.as_ref().is_some_and(|l| l.plan.passive) {
            native.passive();
        }
        let now = wall_ms();
        let mut panel = Panel::default();
        panel.style = folders::load_style(&store);
        let mut app = Self {
            bot: bot::Bot::new(&store.root),
            native,
            store,
            instance,
            isolated,
            lab,
            displays: vec![],
            screens_ready: false,
            surfaces: BTreeMap::new(),
            serial: 0,
            gate: HitGate::default(),
            panel,
            #[cfg(target_os = "macos")]
            pending_panel_focus: None,
            folders: Folders::default(),
            life: Lifecycle::default(),
            origin,
            next_watch: 0,
            next_edges: 0,
            #[cfg(windows)]
            next_bar_sample: 0,
            #[cfg(windows)]
            bar_active_until: 0,
            next_displays: 0,
            next_idle: 0,
            next_protection: 0,
            frost_preview,
            next_tick: 0,
            next_instance: 0,
            quit: false,
            suppress: None,
            canceled_down: false,
            probe_pointer: None,
            updater,
        };
        app.sync(true)?;
        app.native
            .menu(app.store.settings.enabled, app.store.snoozed(now));
        #[cfg(windows)]
        if let Err(error) = app.create_panel() {
            app.panel.disconnected(app.now());
            eprintln!("创建设置面板失败，打开时重试：{error}");
        }
        // 冷启动图形进程消耗的时间不能算入首启等待。
        let armed = app.ms();
        app.life.started = wall_ms();
        app.next_edges = armed + 400;
        app.next_displays = armed + 1000;
        app.next_idle = armed + crate::frost::IDLE_POLL_MS;
        app.next_tick = armed + 1000;
        if app.lab.is_some() {
            app.report(
                "timers",
                json!({"armedAt":app.life.started,"first":app.store.state.first_run,
                "afterNativeMs":armed,"initialScreenCount":app.displays.len()}),
            );
        }
        if options.show {
            app.show(true, PanelSource::StartupFlag)
        }
        Ok(app)
    }
    fn now(&self) -> f64 {
        self.origin.elapsed().as_secs_f64()
    }
    fn ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }
    fn pointer(&self) -> Option<Point> {
        if self.probe_pointer.is_some() {
            return self.probe_pointer;
        }
        // 只要有脚本，就只消费脚本显式给出的指针。即使拿真实屏幕和受控窗口做
        // 遮挡试验，也绝不能误抓当时恰好经过的用户鼠标。无脚本的隔离试用仍可手动交互。
        if let Some(l) = &self.lab {
            return l.pointer;
        }
        self.native.cursor()
    }
    fn fixed(&self) -> bool {
        self.lab.as_ref().is_some_and(|l| l.plan.fixed_desktop)
    }
    fn report(&mut self, what: &str, data: Value) {
        let t = self.now();
        if let Some(l) = &mut self.lab
            && let Err(e) = l.event(t, what, data)
        {
            eprintln!("证据记录失败 {e}");
            self.quit = true;
        }
    }
    fn dispatch_drag(&mut self, evt: Option<DragEvent>) -> bool {
        let Some(evt) = evt else { return false };
        if evt.kind == Input::Cancel {
            self.canceled_down = true;
        }
        let accepted = self
            .surfaces
            .get_mut(&evt.key.owner.screen)
            .filter(|s| s.owner == evt.key.owner)
            .is_some_and(|s| s.scene.drag(evt));
        if accepted && self.surfaces[&evt.key.owner.screen].scene.bot_clicked {
            self.bot.screen = Some(evt.key.owner.screen);
            self.open_bot();
        }
        if self.lab.is_some() {
            self.report(
                "drag",
                json!({"event":format!("{:?}",evt.kind),"key":evt.key,"accepted":accepted}),
            );
        }
        accepted
    }
    fn clear_hit(&mut self) {
        let evt = self.gate.clear(&mut self.native);
        self.dispatch_drag(evt);
    }
    fn clear_screen_hit(&mut self, id: u64) {
        if self.gate.lease.is_some_and(|l| l.key.owner.screen == id) {
            self.clear_hit();
        }
    }
    fn invalidate(&mut self) {
        self.clear_hit();
        let time = self.now();
        for s in self.surfaces.values_mut() {
            s.invalidate(time)
        }
    }
    fn screen_area(&self, m: Monitor) -> crate::geometry::Area {
        if let Some(l) = &self.lab
            && l.plan.fixed_desktop
        {
            l.area(m)
        } else {
            self.native.area(m)
        }
    }
    fn displays_for_run(&self) -> Vec<Display> {
        let mut displays = self.native.displays();
        if !Display::complete(&displays) {
            return vec![];
        }
        // 只有同机对照限制为主屏，普通运行与实屏隔离验收始终逐屏创建。
        if self
            .lab
            .as_ref()
            .is_some_and(|l| l.plan.primary_only && l.plan.fixed_desktop)
        {
            displays.retain(|d| d.monitor.primary);
        }
        displays
    }
    fn revoke_folders(&mut self, menu: bool) {
        self.panel.leave_folders();
        self.folders.revoke();
        self.native.revoke_dialog(menu);
    }
    fn sync(&mut self, first: bool) -> io::Result<()> {
        // 屏幕变更边界先撤授权。枚举可能触发系统回调，旧目标不能跨越这次调用。
        self.invalidate();
        self.revoke_folders(true);
        if !self.life.suspended.is_empty() {
            self.screens_ready = false;
            return Ok(());
        }
        let list = self.displays_for_run();
        self.apply_displays(list, first)?;
        if self.screens_ready && self.panel.shown {
            self.panel_send(json!({"kind":"layout"}));
        }
        Ok(())
    }
    fn apply_displays(&mut self, list: Vec<Display>, first: bool) -> io::Result<()> {
        if list.is_empty() {
            self.screens_ready = false;
            return Ok(());
        }
        let reflow = !self.screens_ready || self.displays != list;
        self.screens_ready = true;
        self.displays = list;
        let gone = self
            .surfaces
            .keys()
            .filter(|id| !self.displays.iter().any(|d| d.monitor.id == **id))
            .copied()
            .collect::<Vec<_>>();
        for id in gone {
            if let Some(s) = self.surfaces.remove(&id) {
                self.native.close(s.web);
            }
            self.life.finished(id);
        }
        if !self.fixed() {
            self.native.refresh_edges();
        }
        let wall = wall_ms();
        let active = self.store.active(wall);
        for (i, display) in self.displays.clone().into_iter().enumerate() {
            let m = display.monitor;
            let area = self.screen_area(m);
            let time = self.now();
            if let Some(s) = self.surfaces.get_mut(&m.id) {
                s.display = display;
                s.area = area;
                self.check_canvas(m.id)?;
            } else {
                self.serial += 1;
                let seed = self
                    .lab
                    .as_ref()
                    .map(|l| l.plan.seed)
                    .filter(|v| *v > 0)
                    .unwrap_or_else(|| wall.wrapping_add(std::process::id() as u64 * 31));
                // 正常运行各屏随机流独立。仅双屏对照明确要求两块屏从同一随机序列开始。
                let seed = if self.lab.as_ref().is_some_and(|l| l.plan.duet) {
                    seed
                } else {
                    seed.wrapping_add(i as u64 * 2654435761)
                };
                let mut scene = Scene::new(area, self.store.settings.clone(), seed, active, first);
                if let Some(lab) = &self.lab {
                    lab.prelude(&mut scene, area, m);
                }
                if !self.life.suspended.is_empty() {
                    scene.suspend(true)
                }
                let mut s = Surface::new(self.serial, display, area, scene, time);
                s.visible = active;
                s.running = active;
                if let Err(error) = create_sky(&mut self.native, s.web, m.id, m.bounds) {
                    // 单屏创建失败不能终止剩余桌面或让局部窗口继续接收点击。
                    eprintln!("无法创建第 {} 屏画布：{error}", m.id);
                    s.defer_rebuild(time);
                } else if s.visible {
                    self.native.show(s.web, m.bounds, true, false);
                }
                self.surfaces.insert(m.id, s);
            }
            self.report(
                "display",
                json!({"display":display,"area":area,"real":!self.fixed()}),
            );
        }
        self.sync_calendar();
        #[cfg(target_os = "macos")]
        if reflow {
            self.reflow_bot();
        }
        if self.panel.shown && self.screens_ready && reflow {
            let bounds = self.panel_bounds();
            if self.native.bounds(0) != Some(bounds) {
                // 换屏只调整位置，不重复打开面板、抢焦点或重置其他屏的时间。
                self.native.show(0, bounds, true, false);
            }
        }
        Ok(())
    }
    fn edges(&mut self) {
        if self.fixed()
            || !self.screens_ready
            || !self.store.settings.enabled
            || !self.life.suspended.is_empty()
        {
            return;
        }
        self.native.refresh_edges();
        let now = self.now();
        for d in self.displays.clone() {
            let m = d.monitor;
            let a = self.native.area(m);
            if self.surfaces.get(&m.id).is_some_and(|s| s.area != a) {
                #[cfg(windows)]
                if let Some(s) = self.surfaces.get_mut(&m.id) {
                    let mut previous = s.area;
                    previous.clip.h = a.clip.h;
                    if previous == a {
                        s.move_floor(a, now);
                        // Retract stale hover targets immediately, but don't cancel a drag.
                        if self.gate.lease.is_some_and(|l| {
                            l.key.owner.screen == m.id
                                && l.since.is_none()
                                && !m.global(a.clip).covers(l.rect)
                        }) {
                            self.clear_screen_hit(m.id);
                        }
                        self.bar_active_until = (now * 1000.) as u64 + 320;
                        continue;
                    }
                }
                self.clear_screen_hit(m.id);
                if let Some(s) = self.surfaces.get_mut(&m.id) {
                    s.invalidate(now);
                    s.area = a;
                }
                #[cfg(target_os = "macos")]
                if self.bot.screen == Some(m.id) {
                    self.reflow_bot();
                }
                self.report("edges", json!({"screen":m.id,"area":a}));
            }
        }
    }
    fn panel_bounds(&self) -> Rect {
        let (tray, pointer) = if self.lab.as_ref().is_some_and(|l| l.plan.passive) {
            (None, None)
        } else {
            (self.native.tray_bounds(), self.pointer())
        };
        panel_position(&self.displays, tray, pointer).unwrap_or(Rect::new(8., 8., 384., 716.))
    }
    fn create_panel(&mut self) -> io::Result<()> {
        self.panel.restart(self.now());
        self.native
            .create(0, 0, self.panel_bounds(), &view::panel(self.lab.is_some()))
    }
    #[cfg(target_os = "macos")]
    fn prepare_panel(&mut self) {
        if self.panel.resident || self.panel.retrying() {
            return;
        }
        if let Err(error) = self.create_panel() {
            self.panel.disconnected(self.now());
            eprintln!("创建设置面板失败，将延迟重试：{error}");
        }
    }
    #[cfg(target_os = "macos")]
    fn prewarm_panel(&mut self) {
        if self.panel.shown
            || self.panel.resident
            || self.panel.retrying()
            || !self.screens_ready
            || !self.life.suspended.is_empty()
            || self.life.farewell.is_some()
            || self.gate.down()
        {
            return;
        }
        self.prepare_panel();
        // 未点击时也只保留一个空闲周期，不刷新已经存在的页面的回收期限。
        self.panel.shown_since = self.ms();
        self.report("panelPrewarm", json!({"resident":self.panel.resident}));
    }
    fn panel_send(&mut self, payload: Value) {
        if self.panel.ready {
            self.native.send(0, &payload.to_string())
        }
    }
    fn update_panel(&mut self) {
        let now = wall_ms();
        if self.panel.ready {
            let mut v = self.store.panel_state(now);
            v["kind"] = json!("state");
            self.panel_send(v);
        }
        self.native
            .menu(self.store.settings.enabled, self.store.snoozed(now));
    }
    fn stats(&mut self) {
        if !self.panel.shown || !self.panel.ready {
            return;
        }
        let mut stats = Stats::sum(self.surfaces.values().filter_map(|s| s.published_stats));
        stats.displays = self.surfaces.len();
        self.panel_send(json!({"kind":"stats","stats":stats}));
    }
    fn show(&mut self, shown: bool, source: PanelSource) {
        let previous = self.panel.shown;
        let at = wall_ms();
        self.invalidate();
        #[cfg(target_os = "macos")]
        if shown {
            self.prepare_panel();
        }
        self.panel.show(shown, self.ms());
        if shown {
            self.life.panel_opened();
        }
        if !shown {
            self.revoke_folders(false);
        }
        let bounds = self.panel_bounds();
        let focus = self.isolated.is_none();
        #[cfg(target_os = "macos")]
        self.native.show_panel(
            bounds,
            shown && self.screens_ready,
            focus,
            shown.then_some(source),
        );
        #[cfg(windows)]
        self.native
            .show(0, bounds, shown && self.screens_ready, focus);
        if shown {
            self.update_panel();
            self.stats();
        }
        self.panel_send(json!({"kind":"shown","value":shown}));
        self.report(
            "panel",
            json!({"shown":shown,"previous":previous,"source":source,"requested":at,
                "focusedOnShow":shown && focus,"bounds":self.native.bounds(0)}),
        );
    }
    fn notice(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.panel_send(json!({"kind":"notice","text":text}));
        self.report("notice", json!(text));
    }
    fn broadcast(&mut self, c: Command) {
        if matches!(
            c,
            Command::Clear | Command::Snooze | Command::Wake | Command::Resume | Command::Farewell
        ) {
            self.invalidate();
        }
        let time = self.now();
        if c == Command::Wake {
            self.edges();
        }
        if c == Command::Bury {
            self.panel.burst();
        }
        for surface in self.surfaces.values_mut() {
            let scene = &mut surface.scene;
            scene.command(c);
            if !surface.visible && scene.active {
                surface.visible = true;
                if self.screens_ready && surface.ready && !surface.recovery.blocked {
                    self.native
                        .show(surface.web, surface.display.monitor.bounds, true, false);
                } else {
                    self.next_displays = 0;
                }
            }
            surface.activate(time);
        }
        self.report("command", json!(c));
    }
    fn effects(&mut self, list: Vec<Effect>) {
        for effect in list {
            match effect {
                Effect::Show => self.show(true, PanelSource::FirstRun),
                Effect::Panel => self.update_panel(),
                Effect::Settings => {
                    if self.surfaces.values().any(|s| {
                        let previous = &s.scene.settings;
                        previous.frost != self.store.settings.frost
                            || previous.idle_threshold_min != self.store.settings.idle_threshold_min
                    }) {
                        self.next_idle = 0;
                        self.next_protection = 0;
                    }
                    let now = self.now();
                    for s in self.surfaces.values_mut() {
                        s.scene.apply(&self.store.settings);
                        s.activate(now);
                    }
                }
                Effect::Login(enabled) => {
                    if self.isolated.is_some() {
                        self.report(
                            "loginIntent",
                            json!({"enabled":enabled,"systemWrite":false}),
                        );
                    } else if !self.native.login(enabled) {
                        self.store.settings.launch_at_login = !enabled;
                        self.notice("无法更改登录启动，请检查系统设置。");
                    }
                }
                Effect::Reset => self.invalidate(),
                Effect::Send(c) => self.broadcast(c),
                Effect::Notice(text) => self.notice(text),
                Effect::Throw(screen) => {
                    let result = self
                        .surfaces
                        .get_mut(&screen)
                        .and_then(|s| s.scene.command(Command::Dodo));
                    let name = if self.store.settings.dodo_character == Character::Bird {
                        "渡渡鸟"
                    } else {
                        "dodo"
                    };
                    match result {
                        Some(Request::Ready) => {
                            self.notice(format!("看屏幕底部，{name} 要出手了！"))
                        }
                        Some(Request::Perched) => self.notice("把 dodo 拖回地面，就能取雪了"),
                        Some(Request::Busy) => self.notice(format!("{name} 正在扔雪球")),
                        _ => self.notice("底部的雪还不够，试试「来场暴风雪」"),
                    }
                    self.report("throw", json!({"screen":screen,"result":result}));
                }
            }
        }
    }
    fn setting(&mut self, key: &str, value: &Value) {
        let effects = self.store.setting(key, value, wall_ms());
        self.effects(effects);
        self.report("setting", json!({"key":key,"value":value}));
    }
    fn action(&mut self, name: &str, arg: &Value) {
        let screen = nearest(&self.displays, self.pointer()).map_or(0, |m| m.id);
        let tomorrow = if arg == "tomorrow" {
            self.native.tomorrow()
        } else {
            0
        };
        let actions = self.store.action(name, arg, wall_ms(), tomorrow, screen);
        self.effects(actions);
    }
    fn command(&mut self, name: &str, source: PanelSource) -> io::Result<()> {
        if self.life.farewell.is_some() && name != "quit" {
            return Ok(());
        }
        match name {
            "show" => self.show(true, source),
            "toggle" => self.show(!self.panel.shown, source),
            "hide" => self.show(false, source),
            "enabled" => self.setting("enabled", &json!(!self.store.settings.enabled)),
            "15" | "60" | "tomorrow" => self.action("snooze", &json!(name)),
            "update-check" => {
                if !self.panel.shown {
                    self.show(true, source)
                }
                if self.updater.check(true) {
                    self.send_update()
                }
            }
            "update-install" => {
                if self.updater.restart() {
                    return self.command("quit", source);
                }
            }
            "update-page" => self.updater.open_page(),
            "quit" => {
                // 真实入口已经请求退出。试跑的自动结束时间不能冒充第二次退出，
                // 否则它会跳过正常告别，也无法证明第一次点击是否成功。
                if let Some(lab) = &mut self.lab {
                    lab.plan.duration = 0.;
                }
                self.invalidate();
                // Windows 在接受退出时就停止异步登记，告别期间也不能被任务栏广播重新唤起。
                #[cfg(windows)]
                self.native.stop_tray();
                self.revoke_folders(true);
                self.store.flush()?;
                let screens = self
                    .surfaces
                    .values()
                    .filter(|s| s.visible && s.ready && !s.stalled)
                    .map(|s| s.owner.screen);
                self.quit = self.life.quit(&self.store, screens, wall_ms());
                if !self.quit {
                    self.show(false, source);
                    self.broadcast(Command::Farewell)
                }
                self.report(
                    "quitting",
                    json!({"immediate":self.quit,"pending":self.life.farewell,"source":source}),
                );
            }
            _ => self.action(name, &Value::Null),
        }
        Ok(())
    }
    pub fn stop(mut self) -> io::Result<()> {
        self.clear_hit();
        self.native.disarm(true);
        self.revoke_folders(true);
        let now = self.now();
        if let Some(lab) = &mut self.lab {
            lab.finish(now)?
        }
        self.store.flush()?;
        self.updater.finish().map(|_| ())
    }
    fn send_update(&mut self) {
        if !self.panel.ready {
            // 手动检查可能在冷启动挂载前完成，初始化时补发一次提示。
            self.panel.announce_update = self.panel.shown;
            return;
        }
        let mut v = self.updater.status();
        v["kind"] = json!("update");
        self.panel_send(v);
    }
}
