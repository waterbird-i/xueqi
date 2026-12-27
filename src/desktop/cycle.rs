use super::*;
use crate::frost::{FROST_POLL_MS, IDLE_POLL_MS};
impl Desktop {
    fn health(&mut self) -> io::Result<()> {
        self.inspect();
        if !self.life.suspended.is_empty() || !self.screens_ready {
            return Ok(());
        }
        let now = self.now();
        #[cfg(target_os = "macos")]
        if self.panel.idle(self.ms()) && self.life.farewell.is_none() && !platform::pending() {
            self.native.close(0);
            self.panel.release();
            self.report("panelReleased", json!({"generation":self.panel.generation}));
        }
        if self.panel.shown && self.life.farewell.is_none() && self.panel.needs_rebuild(now) {
            self.report(
                "panelTimeout",
                json!({"waiting":self.panel.waiting,
                "mounted":self.panel.mounted,"generation":self.panel.generation}),
            );
            self.rebuild(0)?;
        }
        let mut rebuild = vec![];
        let mut lost = vec![];
        for s in self.surfaces.values() {
            if !s.visible {
                continue;
            }
            if s.should_rebuild(now) {
                // 驱动的连续空缓冲可能比窗口看门狗更慢。两次重建仍无一帧成功时，
                // 不再让旧窗口的异步重试和新窗口的创建无限交替。
                #[cfg(target_os = "macos")]
                if s.restart_count >= 2 && s.lost(now) && platform::metal::active(s.web) {
                    platform::metal::fail();
                    continue;
                }
                rebuild.push(s.web)
            } else if s.lost(now) && !s.stalled {
                lost.push(s.owner.screen)
            }
        }
        for id in lost {
            self.clear_screen_hit(id);
            let s = self.surfaces.get_mut(&id).unwrap();
            s.invalidate(now);
            s.stalled = true;
            self.report(
                "timeout",
                json!({"screen":id,"thresholdMs":TIMEOUT_MS,"armed":self.gate.lease.is_some()}),
            );
        }
        for web in rebuild {
            self.rebuild(web)?;
        }
        Ok(())
    }
    #[cfg(windows)]
    fn check_tray(&mut self) -> io::Result<()> {
        if !self.quit && self.life.farewell.is_none() && self.native.tray_exit_due(&self.panel) {
            // 最后再读一次唤起请求，即便尚未轮到常规 200 ms 巡检。明确用户动作优先。
            if self.instance.requested() {
                self.report("secondInstance", json!({"opened":true}));
                self.show(true, PanelSource::SecondInstance);
            } else {
                self.command("quit", PanelSource::SystemTermination)?;
            }
        }
        Ok(())
    }
    fn schedule(&mut self) -> io::Result<()> {
        let ms = self.ms();
        let wall = wall_ms();
        if ms >= self.next_watch {
            self.next_watch = ms + WATCH_MS;
            self.health()?;
        }
        if ms >= self.next_displays {
            self.next_displays = ms + 1000;
            #[cfg(target_os = "macos")]
            self.native.check_session();
            self.poll_displays()?;
        }
        #[cfg(windows)]
        if ms >= self.next_bar_sample
            && self.screens_ready
            && !self.fixed()
            && self.life.suspended.is_empty()
            && self.store.settings.enabled
        {
            // Poll more often only while the pointer approaches an edge, the
            // taskbar is moving, or the shell is about to hide it again.
            let near = self.pointer().is_some_and(|p| {
                self.displays.iter().any(|d| {
                    let m = d.monitor;
                    let b = m.bounds;
                    p.x >= b.x - 6.
                        && p.x <= b.right() + 6.
                        && p.y >= b.bottom() - 12. * m.ratio()
                        && p.y <= b.bottom() + 6.
                })
            });
            let expanded = self
                .surfaces
                .values()
                .any(|s| s.area.clip.bottom() < s.area.ground.bottom());
            if near {
                self.bar_active_until = ms + 320;
            }
            let fast = ms < self.bar_active_until;
            self.next_bar_sample = ms
                + if fast {
                    8
                } else if expanded {
                    16
                } else {
                    45
                };
            if ms < self.next_edges {
                self.edges();
            }
        }
        if ms >= self.next_edges {
            self.next_edges = ms + 400;
            #[cfg(windows)]
            if !self.fixed() {
                let reduced = !platform::taskbar_animations();
                for s in self.surfaces.values_mut() {
                    s.scene.floor.reduced = reduced;
                }
            }
            if self.panel.shown && self.panel.folder_view {
                self.native.refresh_drop();
            }
            self.edges();
        }
        if ms >= self.next_idle {
            let frosted = self
                .surfaces
                .values()
                .any(|s| s.visible && s.scene.frost.visible());
            self.next_idle = ms + if frosted { FROST_POLL_MS } else { IDLE_POLL_MS };
            let idle = if let Some(l) = &self.lab
                && l.plan.fixed_desktop
            {
                l.idle
            } else {
                self.native.idle()
            };
            let settings = &self.store.settings;
            let threshold = settings.idle_threshold_min as f64 * 60.;
            let idle = if self.frost_preview {
                crate::frost::preview_idle(idle.min(self.now()), threshold)
            } else {
                idle
            };
            let away = settings.frost && idle > threshold;
            let protection = if !away || self.fixed() {
                self.next_protection = 0;
                Some(Default::default())
            } else if ms >= self.next_protection {
                self.next_protection = ms + 1000;
                Some(self.native.frost_protection(&self.displays))
            } else {
                None
            };
            let now = self.now();
            for s in self.surfaces.values_mut() {
                if let Some(protection) = protection {
                    s.scene.frost_protection = protection;
                }
                s.sample_idle(now, idle);
            }
        }
        if ms >= self.next_tick {
            self.next_tick = ms + 1000;
            let actions = self.store.tick(wall);
            self.effects(actions);
            self.sync_calendar();
            self.stats();
            if self.updater.tick(ms, self.store.settings.auto_update) {
                self.send_update();
            }
        }
        if ms >= self.next_instance {
            self.next_instance = ms + 200;
            if self.instance.requested() {
                let open = self.life.farewell.is_none();
                self.report("secondInstance", json!({"opened":open}));
                if open {
                    self.show(true, PanelSource::SecondInstance);
                }
            }
        }
        if self.life.farewell.is_none() {
            let first_run = self.store.state.first_run;
            let first = self.life.startup(&mut self.store, wall);
            if first_run && !self.store.state.first_run && self.lab.is_some() {
                self.report(
                    "firstRunCompleted",
                    json!({"at":wall,"elapsedMs":wall.saturating_sub(self.life.started)}),
                );
            }
            self.effects(first);
        }
        if let Err(e) = self.store.flush_if_due(wall) {
            self.store.dirty(wall + 2000);
            eprintln!("保存配置失败 {e}");
            self.notice("无法保存更改，将稍后重试。");
        }
        // 先收完异步选择并处理二开、首启，再判断是否真的没有可操作入口。
        #[cfg(windows)]
        self.check_tray()?;
        if self.life.can_exit(wall) {
            self.quit = true;
        }
        Ok(())
    }
    fn paint(&mut self) -> io::Result<()> {
        if !self.life.suspended.is_empty() || !self.screens_ready {
            return Ok(());
        }
        let now = self.now();
        let mut due = Vec::new();
        for (&id, s) in &mut self.surfaces {
            if let Some((dt, missed)) = s.due(now) {
                due.push((id, dt, missed));
            }
        }
        if !due.is_empty() {
            let fixed = self.fixed();
            let cursor = self.pointer();
            let windows = if fixed { vec![] } else { self.native.windows() };
            for (id, dt, missed) in due {
                let s = self.surfaces.get_mut(&id).unwrap();
                let m = s.display.monitor;
                let (list, capture, delay_ack, draw_delay) = if let Some(l) = &mut self.lab
                    && fixed
                {
                    let capture = if m.primary {
                        l.capture.take().or_else(|| {
                            if l.plan.passive {
                                l.plan
                                    .pose_frames
                                    .pop_front()
                                    .filter(|name| name.starts_with("pose-") && safe_leaf(name))
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    };
                    if m.primary {
                        s.input_seq = l.input_seq;
                    }
                    (l.windows(m), capture, l.delay.take(), l.draw_delay.take())
                } else {
                    (m.local_windows(&windows), None, None, None)
                };
                // 对照帧直接提交预置完成时的真实状态，不再额外推进一个可变时间步。
                let dt = if s.seq == 0
                    && m.primary
                    && self.lab.as_ref().is_some_and(|l| l.plan.freeze_first)
                {
                    0.
                } else {
                    dt
                };
                let local = cursor.map(|p| m.point(p));
                let text = s.submit(Batch {
                    start: self.origin,
                    dt,
                    missed,
                    windows: &list,
                    cursor: local,
                    capture,
                    delay_ack,
                    draw_delay,
                })?;
                // 首帧可能落在普通轮询的两个采样点之间，例如手动触发暴风雪。
                if s.scene.frost.visible() {
                    self.next_idle = self.next_idle.min((now * 1000.) as u64 + FROST_POLL_MS);
                }
                if !text.is_empty() {
                    self.native.send(s.web, &text);
                }
            }
        }
        if let Some(frame) = self.panel.frame(now) {
            self.panel.sent_at = self.now();
            self.native.send(0, &frame);
        }
        Ok(())
    }
    fn wait(&self) -> f64 {
        if platform::pending() {
            return 0.;
        }
        let time = self.now();
        let mut delay = 0.025_f64.min(self.next_watch.saturating_sub(self.ms()) as f64 / 1000.);
        if self.life.suspended.is_empty() && self.screens_ready {
            #[cfg(windows)]
            if self.ms() < self.bar_active_until && !self.fixed() && self.store.settings.enabled {
                delay = delay.min(self.next_bar_sample.saturating_sub(self.ms()) as f64 / 1000.);
            }
            for s in self.surfaces.values() {
                if !s.visible || s.recovery.blocked {
                    continue;
                }
                if s.waiting.is_some() || !s.ready {
                    delay = delay.min(0.0025);
                } else if s.running {
                    delay = delay.min((s.next_tick - time).max(0.));
                }
            }
            if self.panel.shown && self.panel.mounted {
                delay = delay.min(if self.panel.waiting.is_some() {
                    0.003
                } else {
                    (self.panel.last_draw + 1. / 60. - time).max(0.)
                });
            }
        }
        delay
    }
    #[cfg(target_os = "macos")]
    pub fn mac_step(&mut self, boundary: Option<u64>) -> io::Result<Option<f64>> {
        if let Some(generation) = boundary {
            // 原生侧已同步收回授权。换代只作废旧输入和在途回执，不重置帧时钟或角色动作。
            self.clear_hit();
            for s in self.surfaces.values_mut() {
                s.owner.epoch += 1;
                s.invalidated += 1;
                s.scene.reset_input();
            }
            if generation.is_multiple_of(2) {
                self.canceled_down = true;
            } else {
                self.prewarm_panel();
            }
            if self.lab.is_some() {
                self.report(
                    "menuBoundary",
                    json!({"generation":generation,
                    "tracking":generation%2==1,"armed":self.gate.lease.is_some(),
                    "panelSeq":self.panel.seq,"panelReplies":self.panel.replies}),
                );
            }
        }
        let running = self.cycle()?;
        if let Some(generation) = boundary {
            self.pending_panel_focus = generation.is_multiple_of(2).then_some(generation);
        }
        if let Some(generation) = self.pending_panel_focus {
            // 先消费本轮的隐藏、退出和二开。这里只批准意图，原生泵在借用归还后才可执行。
            let allowed = running
                && self.isolated.is_none()
                && self.screens_ready
                && self.life.suspended.is_empty()
                && self.life.farewell.is_none()
                && self.panel.shown
                && self.panel.resident
                && !self.panel.choosing
                && !platform::pending();
            // 首次从菜单打开时网页仍在加载。原生侧继续核验输入、窗口和菜单代次。
            if !allowed || self.panel.mounted {
                self.pending_panel_focus = None;
                self.native
                    .panel_focus_boundary(generation, allowed && self.panel.ready);
            }
        }
        Ok(running.then(|| self.wait()))
    }
    pub fn cycle(&mut self) -> io::Result<bool> {
        for _ in 0..512 {
            let Some(event) = platform::next() else { break };
            self.event(event)?;
            if self.quit {
                return Ok(false);
            }
        }
        self.schedule()?;
        #[cfg(windows)]
        if self.lab.is_none() {
            self.bot_tick();
        }
        if self.lab.is_some() {
            self.exercise()?;
        }
        if self.quit {
            return Ok(false);
        }
        // 对照必须从预置完成的同一帧开始。隔离页面尚未全部就绪时不抢先推进某一块屏。
        if !self
            .lab
            .as_ref()
            .is_some_and(|l| l.plan.fixed_desktop && l.active.is_none())
        {
            self.paint()?;
        }
        #[cfg(windows)]
        self.native.pump(self.wait());
        Ok(true)
    }
}
