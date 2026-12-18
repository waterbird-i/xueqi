//! 屏幕拓扑变化撤销所有旧坐标。单个画布故障只隔离所属屏，其他屏继续提交和拖拽。
use super::*;
use platform::CanvasStatus;

impl Desktop {
    pub(super) fn fence_displays(&mut self) {
        if self.screens_ready {
            self.invalidate();
        } else {
            self.clear_hit();
        }
        self.revoke_folders(true);
        self.screens_ready = false;
    }
    pub(super) fn poll_displays(&mut self) -> io::Result<()> {
        if !self.life.suspended.is_empty() {
            return Ok(());
        }
        let list = self.displays_for_run();
        if list.is_empty() {
            self.fence_displays();
        } else if !self.screens_ready || list != self.displays {
            if self.screens_ready {
                self.invalidate();
            }
            self.revoke_folders(true);
            self.report("displayPoll", json!({"topology":true}));
            self.apply_displays(list, false)?;
            if self.screens_ready && self.panel.shown {
                self.panel_send(json!({"kind":"layout"}));
            }
        } else {
            self.check_canvases()?;
        }
        Ok(())
    }
    pub(super) fn check_canvases(&mut self) -> io::Result<()> {
        for d in self.displays.clone() {
            self.check_canvas(d.monitor.id)?;
        }
        Ok(())
    }
    pub(super) fn check_canvas(&mut self, id: u64) -> io::Result<()> {
        let Some(s) = self.surfaces.get(&id) else {
            return Ok(());
        };
        if !self.screens_ready || !self.life.suspended.is_empty() || !s.visible {
            return Ok(());
        }
        let now = self.now();
        let web = s.web;
        let expected = s.display.monitor.bounds;
        let status = self.native.canvas_status(web);
        if status == CanvasStatus::Untrusted {
            self.fence_displays();
            return Ok(());
        }
        let s = self.surfaces.get_mut(&id).unwrap();
        s.recovery.wrong_space = status == CanvasStatus::WrongSpace;
        if status.bounds() == Some(expected) {
            if s.recovery.blocked && s.ready {
                s.repaired(now);
            }
            return Ok(());
        }
        self.clear_screen_hit(id);
        let s = self.surfaces.get_mut(&id).unwrap();
        let dormant = !s.running && !s.scene.visible();
        s.quarantine(now);
        if !s.scene.active || dormant {
            // 已停雪或空场时不为一次异常强制显示，唤醒会重新经过实际边界验证。
            self.native.show(web, expected, false, false);
            if !s.scene.active {
                s.visible = false;
            }
            s.running = false;
            return Ok(());
        }
        if !s.ready || status == CanvasStatus::WrongSpace || now < s.recovery.retry_at {
            return Ok(());
        }
        if status == CanvasStatus::Missing || s.recovery.attempts >= 3 {
            return self.rebuild(web);
        }
        // 先恢复原画布，只有窗口仍属于我们且原生端读回全部有效标志才允许后续命中。
        s.retry_repair(now);
        self.native.show(web, expected, true, false);
        let after = self.native.canvas_status(web);
        let repaired = after.bounds() == Some(expected);
        if repaired {
            s.repaired(now);
        } else if after == CanvasStatus::Untrusted {
            self.fence_displays();
        }
        self.report(
            "canvasRepair",
            json!({"screen":id,"web":web,"before":status,"after":after,"repaired":repaired}),
        );
        Ok(())
    }
}
