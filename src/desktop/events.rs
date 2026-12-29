use super::*;

impl Desktop {
    fn clear_web_hit(&mut self, web: u64) {
        if let Some(s) = self.surfaces.values().find(|s| s.web == web) {
            self.clear_screen_hit(s.owner.screen);
        }
    }
    fn view_for(&self, screen: u64, p: Option<Point>) -> Option<crate::hit::View> {
        if !self.screens_ready || !self.life.suspended.is_empty() {
            return None;
        }
        let s = self.surfaces.get(&screen)?;
        let panel = self.native.bounds(0);
        let panel = [platform::BOT_CHAT, platform::BOT_BUBBLE]
            .into_iter()
            .filter_map(|id| self.bot.rect(id))
            .find(|r| p.is_some_and(|p| r.contains(p)))
            .or(panel);
        Some(s.view(self.native.bounds(s.web), p, panel))
    }
    fn mouse(&mut self, token: u64, kind: Input, p: Point) {
        let Some(lease) = self.gate.lease.filter(|l| l.key.token == token) else {
            return;
        };
        let key = lease.key;
        let now = self.ms();
        let point = if matches!(kind, Input::Pulse | Input::Cancel) {
            self.pointer()
        } else {
            Some(p)
        };
        let Some(view) = self.view_for(key.owner.screen, point) else {
            self.clear_hit();
            return;
        };
        let evt = self.gate.input(&mut self.native, view, key, kind, now);
        if kind == Input::Up {
            // 同一位置的下一次点击优先交还桌面。移动指针或短暂离开后可再次抓起。
            self.suppress = Some((p, now + 110));
        }
        if !self.dispatch_drag(evt) && kind == Input::Down {
            self.clear_hit()
        }
    }
    pub(super) fn inspect(&mut self) {
        let Some(lease) = self.gate.lease else { return };
        let Some(view) = self.view_for(lease.key.owner.screen, self.pointer()) else {
            self.clear_hit();
            return;
        };
        if view.owner != lease.key.owner {
            self.clear_hit();
            return;
        }
        let now = self.ms();
        let event = self.gate.inspect(&mut self.native, view, now);
        self.dispatch_drag(event);
    }
    fn publish(&mut self, screen: u64) {
        let cursor = self.pointer();
        let Some(view) = self.view_for(screen, cursor) else {
            return;
        };
        let now = self.ms();
        // 绘制恢复可能早于实体按键松开。取消后只观察按键，不能为同一次按住重开捕获窗。
        if self.canceled_down {
            let held = self
                .lab
                .as_ref()
                .map_or_else(|| self.native.left_pressed(), |lab| lab.left_pressed);
            if held {
                return;
            }
            self.canceled_down = false;
            self.suppress = cursor.map(|p| (p, now + 110));
        }
        if self
            .suppress
            .is_some_and(|(p, until)| now < until && cursor.is_some_and(|c| c.distance(p) < 3.))
        {
            return;
        }
        self.suppress = None;
        let Some(s) = self.surfaces.get_mut(&screen) else {
            return;
        };
        let target = s.scene.target();
        let offered = target.filter(|t| view.checked(*t).is_some()).map(|t| t.id);
        // 只在重放同带试验时取首次六个真实命中判定，避免借用旧回执或重新计算命中。
        if let Some(l) = &mut self.lab
            && l.input_seq == s.input_seq
            && let Some(a) = &mut l.attempt
            && a.crowded
            && !a.dodo
            && a.sampled < 6
            && a.sent.is_none()
        {
            a.sampled += 1;
            let candidate = s
                .scene
                .play
                .stacks
                .iter()
                .flat_map(|stack| &stack.balls)
                .find(|b| Some(b.id) == a.intended);
            let evidence = json!({"id":a.id, "sample":a.sampled, "seq":s.seq,
                "cursor":s.scene.cursor, "ball":candidate, "target":target.map(|t|t.id),
                "rect":target.map(|t|t.rect), "checked":offered, "cover":s.scene.play.cover});
            self.report("candidate", evidence);
        }
        let began = self.now();
        let event = self.gate.update(&mut self.native, view, target, now);
        if self.lab.as_ref().is_some_and(|l| l.attempt.is_some()) {
            self.attempt_press(screen, began, offered);
        }
        self.dispatch_drag(event);
    }
    pub(super) fn rebuild(&mut self, web: u64) -> io::Result<()> {
        if web == 0 {
            let now = self.now();
            if !self.panel.retrying() {
                self.revoke_folders(false);
                self.native.close(0);
                self.panel.disconnected(now);
            }
            if !self.panel.needs_rebuild(now)
                || !self.screens_ready
                || !self.life.suspended.is_empty()
                || self.life.farewell.is_some()
            {
                return Ok(());
            }
            if let Err(error) = self.create_panel() {
                self.panel.disconnected(self.now());
                eprintln!("设置面板恢复失败，将延迟重试：{error}");
                return Ok(());
            }
            // 仅还原已经打开的面板，不借故障重试激活应用、取消其他显示器的抓取或重复首启。
            self.native.show(0, self.panel_bounds(), true, false);
            self.report(
                "panelRebuild",
                json!({"generation":self.panel.generation,
                "retired":self.panel.retired,"shown":self.panel.shown,"focus":false}),
            );
            return Ok(());
        }
        let now = self.now();
        let Some(id) = self
            .surfaces
            .values()
            .find(|s| s.web == web)
            .map(|s| s.owner.screen)
        else {
            return Ok(());
        };
        self.clear_screen_hit(id);
        let status = self.native.canvas_status(web);
        if status == platform::CanvasStatus::Untrusted {
            self.fence_displays();
        }
        let s = self.surfaces.get_mut(&id).unwrap();
        if status == platform::CanvasStatus::WrongSpace {
            s.recovery.wrong_space = true;
            s.defer_rebuild(now);
            return Ok(());
        }
        if !s.scene.active
            || (!s.running && !s.scene.visible())
            || !s.visible
            || !self.screens_ready
            || !self.life.suspended.is_empty()
            || s.recovery.reload_at.is_some_and(|at| now < at)
            || (s.restart_count > 0
                && s.recovery.reload_at.is_none()
                && now - s.born < s.retry_delay())
        {
            if s.recovery.reload_at.is_none() {
                self.native
                    .show(web, s.display.monitor.bounds, false, false);
                s.defer_rebuild(now);
            }
            if !s.scene.active {
                s.visible = false;
                s.running = false;
            }
            return Ok(());
        }
        self.native.close(web);
        self.serial += 1;
        s.restart(self.serial, now);
        // 新页面未 ready 前不反复显示。即使平台创建失败也保留模型，按屏退避重试。
        if let Err(error) = create_sky(&mut self.native, s.web, id, s.display.monitor.bounds) {
            s.defer_rebuild(now);
            eprintln!("第 {id} 屏重建失败：{error}");
        }
        self.report("rebuild", json!({"screen":id,"old":web,"new":self.serial}));
        Ok(())
    }
    fn receipt(&mut self, web: u64, r: Receipt) -> io::Result<()> {
        let now = self.now();
        let Some(s) = self.surfaces.values_mut().find(|s| s.web == web) else {
            return Ok(());
        };
        let screen = s.owner.screen;
        let Some(record) = s.receive(&r, now) else {
            return Ok(());
        };
        let accepted = record.accepted;
        let hide = accepted && !s.running && !s.scene.active && s.visible;
        let departed = accepted && s.scene.departed;
        if let Some(l) = &mut self.lab {
            l.record(&record)?;
            if let (Some(name), Some(data)) =
                (record.frame.capture.as_deref(), r.capture.as_deref())
                && let Some(path) = l.path(name)
            {
                save_png(&path, data)?;
                l.event(
                    now,
                    "capture",
                    json!({"name":name,"seq":r.seq,"screen":screen,"ink":r.ink,"accepted":accepted}),
                )?;
            }
        }
        if departed {
            self.life.finished(screen);
            self.report("departed", json!(screen));
        }
        if hide {
            self.clear_screen_hit(screen);
            let s = self.surfaces.get_mut(&screen).unwrap();
            self.native
                .show(web, s.display.monitor.bounds, false, false);
            s.visible = false;
            s.invalidate(now);
            s.running = false;
        } else if accepted {
            self.publish(screen);
        } else {
            if self
                .gate
                .lease
                .is_some_and(|l| l.key.owner.screen == screen)
            {
                self.clear_hit()
            }
            self.report("late", json!({"screen":screen,"epoch":r.epoch,"seq":r.seq,
                "reason":record.rejected,"armed":self.gate.lease.is_some_and(|l|l.key.owner.screen==screen)}));
        }
        Ok(())
    }
    fn page(&mut self, web: u64, text: &str) -> io::Result<()> {
        if web != 0 && !self.surfaces.values().any(|s| s.web == web) {
            return Ok(());
        }
        let before = Instant::now();
        if text.len() > 32 * 1024 * 1024 {
            self.clear_web_hit(web);
            return Ok(());
        }
        if web != 0 && text.starts_with("{\"kind\":\"ack\",") {
            let Ok(mut ack) = serde_json::from_str::<Receipt>(text) else {
                self.clear_web_hit(web);
                return Ok(());
            };
            ack.reply_bytes = text.len();
            ack.reply_parse_ms = before.elapsed().as_secs_f64() * 1000.;
            return self.receipt(web, ack);
        }
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            self.clear_web_hit(web);
            return Ok(());
        };
        if web == 0 && v["kind"] == "painted" {
            let parse_ms = before.elapsed().as_secs_f64() * 1000.;
            let seq = v["seq"].as_u64();
            let expected = self.panel.waiting;
            let now = self.now();
            let queue = self.panel.queued();
            let accepted = self.panel.ack(seq.unwrap_or_default());
            if let Some(l) = &mut self.lab
                && l.plan.record_frames
            {
                l.record_panel(&json!({"seq":expected,"replySeq":seq,"submittedWallMs":v["submittedWallMs"],
                    "parseMs":v["parseMs"],"drawMs":v["drawMs"],"replySerializeMs":v["replySerializeMs"],
                    "replyParseMs":parse_ms,"replyBytes":text.len(),"accepted":accepted,
                    "generation":self.panel.generation,"sentGeneration":self.panel.sent_generation,
                    "scheduled":self.panel.seq,"received":self.panel.replies,"retired":self.panel.retired,
                    "rejected":self.panel.rejected,"skipped":self.panel.skipped,"nativeEvents":platform::queue_depth(),
                    "inFlight":u64::from(expected.is_some()),"queue":queue,"ack":now,"sent":self.panel.sent_at,
                    "bytes":self.panel.bytes,"serializeMs":self.panel.serialize_ms}))?;
            }
            return Ok(());
        }
        match v["kind"].as_str() {
            Some("lost") => self.rebuild(web)?,
            Some("error") => {
                eprintln!("绘制页面 {web} 报错 {v}");
                self.clear_web_hit(web);
                self.report("webError", v);
                if let Some(s) = self.surfaces.values_mut().find(|s| s.web == web) {
                    if !s.ready && s.recovery.blocked {
                        return Ok(());
                    }
                    s.quarantine(self.origin.elapsed().as_secs_f64());
                    s.ready = false;
                    s.born = self.origin.elapsed().as_secs_f64();
                }
            }
            Some("ready") if web != 0 => {
                let now = self.now();
                if let Some(s) = self.surfaces.values_mut().find(|s| s.web == web) {
                    if s.ready || s.recovery.reload_at.is_some() {
                        return Ok(());
                    }
                    s.ready = true;
                    s.last_tick = now;
                    s.next_tick = now;
                    s.running = s.visible && (s.scene.active || s.scene.visible());
                    let id = s.owner.screen;
                    self.check_canvas(id)?;
                    self.report(
                        "windowReady",
                        json!({"web":web,"content":v,"actual":self.native.bounds(web)}),
                    );
                }
            }
            Some("ack") if web != 0 => {
                if let Ok(ack) = serde_json::from_value(v) {
                    self.receipt(web, ack)?;
                } else {
                    self.clear_web_hit(web);
                }
            }
            _ if web == 0 => self.panel_event(v)?,
            _ => {}
        }
        Ok(())
    }
    fn panel_event(&mut self, mut v: Value) -> io::Result<()> {
        let Some(kind) = v["kind"].as_str() else {
            return Ok(());
        };
        if !self.panel.resident || self.panel.ready == (kind == "ready") {
            return Ok(());
        }
        // 隐藏、重建及退出时拒绝有副作用的面板请求。初始化列表和画笔回执不受影响。
        if (matches!(
            kind,
            "set" | "action" | "hide" | "quit" | "choose" | "style" | "appearance"
        ) || (kind == "folders" && v["op"] != "list"))
            && (!self.panel.shown || !self.panel.mounted || self.life.farewell.is_some())
        {
            // 预览先于写盘更新，面板恰好收起时也要回传实际生效的值。
            if kind == "appearance" {
                self.reply_bot_appearance(&v);
            }
            return Ok(());
        }
        match kind {
            "ready" => {
                let mut init = self.panel.init(&self.store, wall_ms());
                init["botAvailable"] = json!(self.lab.is_none());
                init["appearance"] = self.bot_appearance();
                init["update"] = self.updater.status();
                init["announceUpdate"] = json!(std::mem::take(&mut self.panel.announce_update));
                self.panel_send(init);
                self.panel_send(json!({"kind":"shown","value":self.panel.shown}));
                self.stats();
            }
            "mounted" => {
                self.panel.mounted = true;
                self.report("mounted", json!({}));
            }
            "position" => self.panel.remember(v),
            "appearance" => self.change_bot_appearance(&v),
            "preview" => {
                self.panel.book(&v, &self.store);
                self.report("preview", v);
            }
            "set" => {
                if let Some(key) = v["key"].as_str() {
                    self.setting(key, &v["value"])
                }
            }
            "action" => match v["name"].as_str() {
                Some("bot") if self.lab.is_none() => self.open_bot(),
                Some("botWorkspace") if self.lab.is_none() => self.open_bot_workspace(),
                Some(name) if name.starts_with("update-") => {
                    self.command(name, PanelSource::PanelButton)?
                }
                Some(name) => self.action(name, &v["arg"]),
                None => {}
            },
            "hide" => self.command(kind, PanelSource::PanelEscape)?,
            "quit" => self.command(kind, PanelSource::PanelButton)?,
            "dropZone" => {
                let active = self.panel.shown
                    && self.panel.mounted
                    && self.screens_ready
                    && self.life.suspended.is_empty()
                    && self.life.farewell.is_none()
                    && v["active"] == true;
                if active {
                    self.panel.folder_view = true;
                    platform::set_zone(serde_json::from_value(v["rect"].take()).ok());
                    self.native.refresh_drop();
                } else {
                    self.revoke_folders(false);
                }
            }
            "choose" => {
                if let Some(ticket) = self.panel.pick() {
                    self.invalidate();
                    self.native.choose(ticket);
                }
            }
            "style" => {
                if let Some(style) = v["styleId"].as_str() {
                    if folders::save_style(&self.store, style).is_ok() {
                        self.panel.style = style.to_owned();
                    } else {
                        self.notice("无法保存图标样式，请检查文件权限。")
                    }
                }
            }
            "discardGrant" => {
                if let Some(id) = v["grant"].as_u64() {
                    self.folders.forget(id);
                }
            }
            "folders" => {
                if v["op"] != "list" {
                    if !self.panel.folder_view
                        || !self.screens_ready
                        || !self.life.suspended.is_empty()
                    {
                        self.panel_send(json!({"kind":"folders","ticket":v["ticket"],"error":"授权已失效，请重新选择文件夹。"}));
                        return Ok(());
                    }
                    self.invalidate();
                }
                let sys: &dyn folders::IconOps = if let Some(sandbox) = &self.isolated {
                    sandbox
                } else {
                    &self.native
                };
                let result = self.folders.request(&mut self.store, sys, &v);
                let answer = match result {
                    Ok(data) => json!({"kind":"folders","ticket":v["ticket"],"result":data}),
                    Err(_) => {
                        json!({"kind":"folders","ticket":v["ticket"],"error":"无法处理所选目录或图片。"})
                    }
                };
                if self.lab.is_some() {
                    self.report("folderResult",json!({"operation":v["op"],"ok":answer["error"].is_null(),"count":answer["result"].as_array().map(Vec::len)}));
                }
                self.panel_send(answer);
            }
            "verified" if self.lab.is_some() => {
                let name = v["ticket"].as_str().unwrap_or_default().to_owned();
                if let Some(data) = v["canvas"].take().as_str()
                    && let Some(path) = self.lab.as_ref().and_then(|l| l.path(&name))
                {
                    save_png(&path, data)?;
                }
                self.report("verified", v);
            }
            "iconProof" if self.lab.is_some() => {
                let style = v["styleId"].as_str().unwrap_or_default();
                if folders::STYLES.contains(&style) {
                    let images = folders::Images::parse(&v["images"])?;
                    let l = self.lab.as_ref().unwrap();
                    let file = l.path(style).unwrap();
                    atomic_write(&file, &images.png)?;
                    atomic_write(&file.with_extension("ico"), &images.ico)?;
                    self.report("icon",json!({"style":style,"png":folders::digest(&images.png),"ico":folders::digest(&images.ico)}));
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn folder_grant(&mut self, paths: &[std::path::PathBuf]) -> Option<u64> {
        if !self.panel.shown
            || !self.panel.mounted
            || !self.panel.folder_view
            || self.life.farewell.is_some()
            || !self.life.suspended.is_empty()
            || !self.screens_ready
            || self.native.bounds(0).is_none()
        {
            return None;
        }
        let sys: &dyn folders::IconOps = if let Some(sandbox) = &self.isolated {
            sandbox
        } else {
            &self.native
        };
        self.folders.authorize(sys, paths)
    }
    pub(super) fn event(&mut self, event: Event) -> io::Result<()> {
        match event {
            #[cfg(target_os = "macos")]
            Event::Metal(web, receipt) => self.receipt(web, *receipt)?,
            Event::Web(id @ (platform::BOT_CHAT | platform::BOT_BUBBLE), text) => {
                self.bot_message(id, &text)
            }
            Event::Hide(id @ (platform::BOT_CHAT | platform::BOT_BUBBLE)) => self.hide_bot(id),
            Event::Lost(id @ (platform::BOT_CHAT | platform::BOT_BUBBLE)) => self.bot_lost(id),
            Event::Web(web, text) => self.page(web, &text)?,
            Event::Lost(web) => self.rebuild(web)?,
            Event::Mouse(token, kind, p) => self.mouse(token, kind, p),
            Event::Screen(notice) => {
                // 原生确认全量几何后还要核查实际画布。窗口错位、更换 Space、窗口掉线都不能跳过。
                let trusted = self.screens_ready
                    && notice.unchanged_hint()
                    && !self.displays.is_empty()
                    && self.displays.len() == self.surfaces.len();
                let same = trusted
                    && self.displays.iter().all(|d| {
                        self.surfaces
                            .get(&d.monitor.id)
                            .is_some_and(|s| s.aligned(*d, self.native.bounds(s.web)))
                    });
                if self.lab.is_some() {
                    self.report("screenNotice", json!({"notice":notice,"preserved":same,
                        "holding":self.gate.down(),"waiting":self.surfaces.values().any(|s| s.waiting.is_some())}));
                }
                if same {
                    self.inspect();
                } else if trusted {
                    self.check_canvases()?;
                } else if notice.inside_scan || notice.inside_show {
                    // 不在同一回调栈反复枚举或重显。下一次常规巡检必须拿到完整、无重入的快照。
                    self.fence_displays();
                } else {
                    self.sync(false)?;
                }
            }
            Event::Command {
                name,
                source,
                received,
            } => {
                self.report(
                    "nativeCommand",
                    json!({"name":name,"source":source,"received":received}),
                );
                self.command(&name, source)?;
            }
            Event::Blur { source, received } => {
                self.invalidate();
                let age = self.ms().saturating_sub(self.panel.shown_since);
                let hide = self.panel.shown && !self.panel.choosing && age >= 250;
                self.report(
                    "blur",
                    json!({"source":source,"received":received,"visible":self.panel.shown,
                    "choosing":self.panel.choosing,"sinceShowMs":age,"hide":hide}),
                );
                if hide {
                    self.show(false, source)
                }
            }
            Event::Hide(web) => {
                self.clear_web_hit(web);
                let now = self.now();
                if let Some(s) = self.surfaces.values_mut().find(|s| s.web == web) {
                    s.visible = false;
                    s.invalidate(now);
                }
            }
            Event::Power(reason, on) => {
                self.invalidate();
                let suspended = self.life.power(&reason, on);
                if suspended {
                    self.revoke_folders(true);
                    self.screens_ready = false;
                }
                for s in self.surfaces.values_mut() {
                    s.scene.suspend(suspended)
                }
                if !suspended {
                    self.broadcast(Command::Resume);
                    self.sync(false)?;
                }
                self.report(
                    "power",
                    json!({"event":reason,"on":on,"reasons":self.life.suspended}),
                );
            }
            Event::Hover(p) => self.panel_send(json!({"kind":"hover","x":p.x,"y":p.y})),
            Event::Drop(ticket, paths, p) => {
                if platform::drop_ticket(p) == Some(ticket) && !self.panel.choosing {
                    let grant = self.folder_grant(&paths);
                    self.panel_send(json!({"kind":"drop","grant":grant,"x":p.x,"y":p.y}));
                }
            }
            Event::Attachments(ticket, paths) => self.bot_attachments(ticket, paths),
            Event::Picked(ticket, paths) => {
                if self.panel.picked(ticket) {
                    let grant = self.folder_grant(&paths);
                    self.panel_send(json!({"kind":"picked","grant":grant}));
                }
            }
            Event::Snapshot(file, ok) => self.report("snapshot", json!({"file":file,"ok":ok})),
        }
        Ok(())
    }
}
