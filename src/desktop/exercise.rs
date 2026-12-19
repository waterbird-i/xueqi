//! 仅在 --lab 和 --scenario 同时启用时进入。数据通道只接受固定操作，不能执行代码。
use super::*;
impl Desktop {
    fn state_sample(&self) -> Value {
        let screens = self.surfaces.values().map(|s| {
            let d = &s.scene.dodo;
            let mut state = json!({"owner":s.owner,"web":s.web,"ready":s.ready,"visible":s.visible,"running":s.running,
                "late":s.late,"missed":s.dropped,"invalidated":s.invalidated,"seq":s.seq,"waiting":s.waiting.is_some(),
                "receipts":s.receipts,"retired":s.retired,"outstanding":s.outstanding(),"inputSeq":s.input_seq,
                "callbacks":s.callbacks,"simulations":s.simulations,"primary":s.display.monitor.primary,
                "bounds":self.native.bounds(s.web),"window":self.native.window_status(s.web),
                "idle":s.scene.idle_sec,"area":s.area,
                // 真实桌面只保留自有窗口信息。受控三窗允许核验经过 DPI 和原点变换的局部坐标。
                "windows":self.fixed().then(||s.scene.ledges.windows.iter().map(|w|
                    [w.rect.x,w.rect.y,w.rect.w,w.rect.h]).collect::<Vec<_>>()),
                "stats":s.scene.stats(),"publishedStats":s.published_stats});
            let physics = json!({"elapsed":s.scene.time,"intensity":s.scene.intensity,"frost":s.scene.frost.amount.max(s.scene.frost.weather),
                "ice":s.scene.frost,
                "prints":s.scene.tracks.prints.len(),"sleigh":s.scene.holiday.sleigh,
                "particles":s.scene.particles.items.len(),"ground":s.scene.ledges.ground.actual_mass(),
                "roofs":s.scene.ledges.list.iter().map(|r|r.peak).collect::<Vec<_>>(),
                "bury":s.scene.bury,"clear":s.scene.clearing,"active":s.scene.active,"suspended":s.scene.suspended,
                "companion":{"character":d.character,"visible":d.visible,"original":d.events.current,
                    "reaction":d.reaction,"grab":d.events.grab.is_some(),"walk":d.walk,"jump":d.jump,"throw":d.throw_time,
                    "location":d.position(&s.scene.ledges.ground),"ink":d.events.ink},
                "stacks":self.fixed().then_some(&s.scene.play.stacks),
                "cars":self.fixed().then_some(&s.scene.fleet.cars),
                "depths":self.fixed().then(||s.scene.ledges.ground.spans.iter().map(|span|
                    s.scene.ledges.ground.h[span.first..span.limit].iter().copied().fold(0., f32::max)
                ).collect::<Vec<_>>()),
                "balls":s.scene.play.count(),"vehicles":s.scene.fleet.cars.len(),"rng":s.scene.particles.rng.draws});
            if let (Some(out), Value::Object(scene)) = (state.as_object_mut(), physics) {
                out.extend(scene);
            }
            state
        }).collect::<Vec<_>>();
        json!({"screens":screens,"panel":self.panel.shown,"settings":self.store.settings,
            "firstRun":self.store.state.first_run,"armed":self.gate.lease.map(|l|l.key),
            "snoozedUntil":self.store.state.snoozed_until,"nextPlowAt":self.store.state.next_plow_at,
            "panelWindow":self.native.window_status(0),
            "lease":self.gate.lease.map(|l|l.rect),"down":self.gate.down(),
            "nativeEvents":platform::queue_depth(),"panelWaiting":self.panel.waiting,
            "panelFlow":{"sent":self.panel.seq,"replies":self.panel.replies,"retired":self.panel.retired,
                "outstanding":self.panel.outstanding(),"queue":self.panel.queued(),"rejected":self.panel.rejected,
                "skipped":self.panel.skipped,"stillPending":self.panel.still.is_some(),"generation":self.panel.generation},
            "preview":self.panel.preview.as_ref().map(|b|b.entry.id),"paused":self.life.suspended})
    }
    /// 仅报告检查点是否匹配，绝不把真实窗口表、其他进程编号或坐标带出应用。
    fn test_windows(&self, op: &Value) -> Value {
        let mut answer = Vec::new();
        for pair in op["pairs"].as_array().into_iter().flatten().take(16) {
            let (Some(id), Some(front), Some(back)) = (
                pair["screen"].as_u64(),
                pair["front"].as_u64(),
                pair["back"].as_u64(),
            ) else {
                continue;
            };
            let Some(s) = self.surfaces.get(&id) else {
                continue;
            };
            let ledges = &s.scene.ledges;
            let f = ledges.roof(front);
            let b = ledges.roof(back);
            let moved = op["name"] == "shifted";
            let known = |r: &crate::snow::Roof, x, y, w, h| {
                r.x == x && r.y == y && r.w == w && r.win_h == h
            };
            let back_ok = b.is_some_and(|r| known(r, 260., 240., 400., 198.));
            let front_ok =
                f.is_some_and(|r| known(r, if moved { 530. } else { 410. }, 165., 202., 150.));
            let parked = ledges
                .parked
                .get(&front)
                .filter(|r| known(r, 410., 165., 202., 150.));
            let occluded = b
                .filter(|_| back_ok)
                .map(|r| ledges.occluded(500., 238., r.z));
            let edge = b
                .filter(|_| back_ok)
                .map(|r| ledges.occluded(335., 238., r.z));
            let above = f
                .zip(b)
                .filter(|_| back_ok && front_ok)
                .map(|(f, b)| f.z < b.z);
            let mass = f
                .filter(|_| front_ok)
                .or(parked)
                .map(crate::snow::Roof::actual_mass);
            answer.push(
                json!({"screen":id,"front":front_ok,"back":back_ok,"above":above,
                "occluded":occluded,"edge":edge,"parked":parked.is_some(),"mass":mass,
                "seq":s.seq,"receipts":s.receipts,"overlay":self.native.window_status(s.web)}),
            );
        }
        json!({"phase":op["name"],"results":answer})
    }
    fn lab_pointer(&mut self, v: &Value) {
        let Some(s) = self.surfaces.values().find(|s| s.display.monitor.primary) else {
            return;
        };
        let m = s.display.monitor;
        let foot = s.scene.dodo.position(&s.scene.ledges.ground);
        let point = if v["dodo"] == true {
            Some(Point::new(foot.x, foot.y - 26.))
        } else if let Some(index) = v["stack"].as_u64() {
            s.scene
                .play
                .stacks
                .get(index as usize)
                .and_then(|stack| stack.balls.last())
                .map(|ball| Point::new(ball.x, ball.y))
        } else if let (Some(x), Some(y)) = (v["x"].as_f64(), v["y"].as_f64()) {
            Some(Point::new(x, y))
        } else {
            None
        };
        let p =
            point.map(|p| Point::new(m.bounds.x + p.x * m.ratio(), m.bounds.y + p.y * m.ratio()));
        self.probe_pointer = p;
        if let Some(l) = &mut self.lab {
            l.pointer = p;
            l.input_seq += 1;
        }
        if v["bottom"] == true
            && let Some(p) = p
        {
            let r = Rect::new(p.x - 54., p.y - 68., 108., 136.).intersect(m.bounds);
            if r.valid() {
                self.native.underlay(r);
            }
        }
    }
    fn lab_mouse(&mut self, v: &Value) {
        let Some(pt) = self.probe_pointer else { return };
        let kind = v["event"].as_i64().unwrap_or(0) as i32;
        let p = if let Some(l) = self.gate.lease.filter(|_| v["center"] == true) {
            Point::new(l.rect.x + l.rect.w * 0.5, l.rect.y + l.rect.h * 0.5)
        } else {
            pt
        };
        let before = self.native.probe(0, p);
        let t = Instant::now();
        let owner = self.native.probe(kind, p);
        if let Some(l) = self.lab.as_mut()
            && (kind == 1 || kind == 3)
        {
            l.left_pressed = kind == 1 && owner == 1;
        }
        let ms = t.elapsed().as_secs_f64() * 1000.;
        let after = self.native.probe(0, p);
        let next = if kind == 3 && v["click"] == true {
            Some(self.native.probe(12, p))
        } else {
            None
        };
        let clicks = self.native.probe(9, p);
        if kind == 3 {
            self.native.probe(8, p);
        }
        self.report(
            "mouse",
            json!({"kind":kind,"before":before,"owner":owner,"after":after,"next":next,
            "elapsedMs":ms,"underClicks":clicks,"key":self.gate.lease.map(|l|l.key)}),
        );
    }
    fn exercise_op(&mut self, mut op: Value) -> io::Result<()> {
        let name = op["name"].as_str().unwrap_or_default().to_owned();
        let Some(action) = op["op"].as_str() else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        self.report("script", json!({"op":action,"name":name,"at":op["at"]}));
        match action {
            "show" | "hide" | "quit" | "toggle" => self.command(
                action,
                if op["at"].is_null() {
                    PanelSource::ScenarioDeadline
                } else {
                    PanelSource::Scenario
                },
            )?,
            "action" => self.action(&name, &op["arg"]),
            "command" => self.command(&name, PanelSource::Scenario)?,
            "binding" if self.fixed() => {
                let origin = match op["source"].as_str() {
                    Some("button") => 1,
                    Some("tray") => 2,
                    Some("menu") => 3,
                    Some("key") => 4,
                    _ => 0,
                };
                let result = self.native.binding(origin, &name);
                self.report(
                    "binding",
                    json!({"source":op["source"],"name":name,"sent":result>0,"checked":result==2}),
                );
            }
            "setting" => self.setting(&name, &op["value"]),
            "state" => self.report("state", self.state_sample()),
            "mark" => self.report("marker", json!(name)),
            "testWindows" if !self.fixed() => self.report("testWindows", self.test_windows(&op)),
            "power" => self.event(Event::Power(name, op["pause"] == true))?,
            "blur" => self.event(Event::blur(PanelSource::Scenario))?,
            "sync" => self.sync(false)?,
            #[cfg(target_os = "macos")]
            "tracking" if self.fixed() && self.lab.as_ref().is_some_and(|l| l.plan.passive) => {
                let accepted = self.native.track_probe();
                self.report("trackingProbe", json!({"accepted":accepted}));
            }
            #[cfg(target_os = "macos")]
            "screenNotice" if self.fixed() => {
                let kind = match name.as_str() {
                    "layout" => 1,
                    "space" => 2,
                    "hardware" => 3,
                    "drift" => 4,
                    "bounds" => 5,
                    "work" => 6,
                    "dpi" => 7,
                    "hz" => 8,
                    "id" => 9,
                    "count" => 10,
                    "primary" => 11,
                    _ => 0,
                };
                let web = self
                    .surfaces
                    .values()
                    .find(|s| s.display.monitor.primary)
                    .map_or(0, |s| s.web);
                let count = op["count"].as_u64().unwrap_or(1).clamp(1, 256);
                let sent = (0..count)
                    .filter(|_| self.native.probe_notice(web, kind))
                    .count();
                self.report(
                    "noticeProbe",
                    json!({"kind":name,"requested":count,"sent":sent}),
                );
            }
            "lost" => {
                if let Some(s) = self.surfaces.values().next() {
                    self.rebuild(s.web)?;
                }
            }
            #[cfg(target_os = "macos")]
            "metalLost" if self.fixed() => platform::metal::fail(),
            "panelLost" if self.panel.resident => self.rebuild(0)?,
            "panelShot" => {
                if let Some(path) = self.lab.as_ref().and_then(|l| l.path(&name)) {
                    self.native.snapshot(0, &path)?;
                }
            }
            "verify" => {
                op["kind"] = json!("verify");
                self.panel_send(op);
            }
            "attempt" if self.fixed() => self.begin_attempt(&op)?,
            "move" | "release" | "finish" if self.fixed() => self.attempt_action(action, &op),
            "pointer" if self.fixed() => self.lab_pointer(&op),
            "mouse" if self.fixed() => self.lab_mouse(&op),
            "delay" if self.fixed() => {
                self.lab.as_mut().unwrap().delay = op["ms"].as_u64().map(|x| x.min(5000) as u32)
            }
            "drawDelay" if self.fixed() => {
                self.lab.as_mut().unwrap().draw_delay =
                    op["ms"].as_u64().map(|x| x.min(5000) as u32)
            }
            "idle" if self.fixed() => {
                self.lab.as_mut().unwrap().idle = op["seconds"].as_f64().unwrap_or_default();
                self.next_idle = 0;
            }
            "capture" if self.fixed() && safe_leaf(&name) => {
                self.lab.as_mut().unwrap().capture = Some(name);
                let t = self.now();
                for s in self.surfaces.values_mut() {
                    s.activate(t)
                }
            }
            "lanes" if self.fixed() => {
                if let Ok(depths) = serde_json::from_value::<[f32; 3]>(op["depths"].clone()) {
                    for s in self.surfaces.values_mut() {
                        s.scene.intro = 0.;
                        s.scene.bury_level = 1.;
                        let g = &mut s.scene.ledges.ground;
                        for (span, h) in g.spans.iter().zip(depths) {
                            g.h[span.first..span.limit].fill(h.clamp(0., 420.));
                        }
                        s.scene.particles.clear();
                    }
                }
            }
            "bed" if self.fixed() => {
                let depth = op["depth"].as_f64().unwrap_or_default().clamp(0., 64.) as f32;
                for s in self.surfaces.values_mut() {
                    if let Some(r) = s
                        .scene
                        .ledges
                        .roof_mut(op["roof"].as_u64().unwrap_or(crate::snow::GROUND))
                    {
                        r.h.fill(depth);
                    }
                }
            }
            "windows" if self.fixed() => {
                let windows: Vec<Window> = serde_json::from_value(op["list"].clone())?;
                self.lab.as_mut().unwrap().backdrop = windows;
            }
            "pick" | "drop" => {
                let Some(isolated) = &self.isolated else {
                    return Ok(());
                };
                let mut paths = vec![];
                for folder in op["folders"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str())
                {
                    paths.push(isolated.fixture_folder(folder)?);
                }
                if action == "pick" {
                    if let Some(ticket) = self.panel.pick() {
                        self.event(Event::Picked(ticket, paths))?;
                    }
                } else {
                    let point = if op["center"] == true {
                        platform::drop_center().unwrap_or(Point::new(-1., -1.))
                    } else {
                        Point::new(
                            op["x"].as_f64().unwrap_or_default(),
                            op["y"].as_f64().unwrap_or_default(),
                        )
                    };
                    let result = self.native.probe_drop(&paths, point);
                    self.report("nativeDrop",json!({"result":result,"count":paths.len(),"inside":platform::drop_ticket(point).is_some()}));
                }
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "未识别的验收操作",
                ));
            }
        }
        Ok(())
    }
    pub(super) fn exercise(&mut self) -> io::Result<()> {
        let now = self.now();
        if self.lab.as_ref().is_some_and(|l| l.active.is_none()) {
            if ((self.panel.resident || self.panel.shown) && !self.panel.mounted)
                || !self.surfaces.values().all(|s| s.ready)
            {
                if now > 14. {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "隔离页面未就绪"));
                }
                return Ok(());
            }
            if self.fixed() {
                for surface in self.surfaces.values_mut() {
                    surface.last_tick = now;
                    surface.next_tick = now;
                }
            }
            self.lab.as_mut().unwrap().begin(now)?;
        }
        for _ in 0..12 {
            // 冷启动只阻塞依赖面板的操作，隐藏和退出仍能取消尚在加载的页面。
            if self.panel.shown
                && !self.panel.mounted
                && self
                    .lab
                    .as_ref()
                    .and_then(|l| l.plan.actions.front())
                    .is_some_and(|op| {
                        matches!(
                            op["op"].as_str(),
                            Some("verify" | "panelShot" | "pick" | "drop")
                        )
                    })
            {
                if self.ms().saturating_sub(self.panel.shown_since) > 14_000 {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "隔离面板未就绪"));
                }
                break;
            }
            let Some(op) = self.lab.as_mut().and_then(|l| l.next_action(now)) else {
                break;
            };
            self.exercise_op(op)?;
            if self.quit {
                break;
            }
        }
        Ok(())
    }
}
