use super::*;
use crate::festive::{HUG, Local, Reward};

// 只在主屏分配当日礼物和雪橇。保存跨屏共享的记录，不把场景内的动画进度写盘。
impl Desktop {
    pub(super) fn holidays(&mut self) {
        let local = Local::now(self.isolated.is_some());
        let active = self.store.active(wall_ms())
            && self.life.suspended.is_empty()
            && self.screens_ready
            && local.festive(self.store.settings.festive);
        let date = active.then_some(local.date);
        let changed = self.store.festive_date != date;
        self.store.festive_date = date;
        if changed
            && self
                .gate
                .lease
                .is_some_and(|l| l.key.id == crate::hit::GIFT)
        {
            self.clear_hit();
        }
        let time = self.now();
        let mut dirty = false;
        let album = &mut self.store.state.christmas;
        for s in self.surfaces.values_mut() {
            let primary = s.display.monitor.primary;
            if !primary {
                s.scene.holiday.sleigh = None;
            }
            let ready = active
                && primary
                && self.life.farewell.is_none()
                && s.ready
                && s.visible
                && !s.recovery.blocked
                && !s.stalled
                && s.scene.active
                && !s.scene.suspended
                && s.scene.clearing <= 0.;
            let depart = album.depart(local, ready);
            dirty |= depart;
            if ready {
                dirty |= album.bury(local.date, &s.scene.ledges.ground, &mut self.gift_rng);
            }
            let gift = date
                .filter(|_| primary)
                .and_then(|d| album.gifts.get(&d).copied());
            if depart || s.scene.holiday.date != date || s.scene.holiday.gift != gift {
                s.scene.holiday.sync(date, gift, depart);
                s.activate(time);
            }
        }
        if dirty {
            self.save_album();
        }
        if changed {
            self.update_panel();
        }
    }
    fn save_album(&mut self) {
        if let Err(e) = self.store.flush_state() {
            eprintln!("保存圣诞图鉴失败，将重试 {e}");
            self.store.dirty(wall_ms());
        }
    }
    pub(super) fn record_gift(&mut self, screen: u64) {
        let Some(s) = self.surfaces.get(&screen) else {
            return;
        };
        let h = &s.scene.holiday;
        if let (Some(date), Some(gift)) = (h.date, h.gift)
            && self.store.state.christmas.record(date, gift)
        {
            self.save_album();
            self.update_panel();
        }
    }
    pub(super) fn replay(&mut self, arg: &Value) {
        let Some(id) = arg.as_u64().map(|n| n as usize) else {
            return;
        };
        if id > HUG || !self.store.state.christmas.collected.contains(&id) {
            return;
        }
        self.holidays();
        let time = self.now();
        if let Some(s) = self
            .surfaces
            .values_mut()
            .find(|s| s.display.monitor.primary)
            && s.scene.holiday.date.is_some()
            && s.scene.clearing <= 0.
        {
            let g = &s.scene.ledges.ground;
            let x = g.w * 0.5;
            s.scene.holiday.reward = Some(Reward {
                at: Point::new(g.x + x, g.crust(x) - 13.),
                age: 0.,
                note: (id < HUG).then_some(id),
                hug: id == HUG,
            });
            s.activate(time);
        }
    }
}
