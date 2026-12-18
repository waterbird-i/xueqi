//! 全屏永远穿透。唯一可命中的小窗在系统确认位置、层级和焦点后才接收事件。
use crate::geometry::{Monitor, Point, Rect};
use serde::Serialize;

pub const DODO: u64 = 9_007_199_254_740_991;
pub const GIFT: u64 = DODO - 1;
pub const WATCH_MS: u64 = 50;
pub const TIMEOUT_MS: u64 = 420;
pub const HOLD_MS: u64 = 30_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub id: u64,
    pub rect: Rect,
}
impl Target {
    pub fn ball(id: u64, x: f64, y: f64, half: f64) -> Self {
        Self {
            id,
            rect: Rect::new(x - half, y - half, half * 2., half * 2.),
        }
    }
    fn valid(self) -> bool {
        let r = self.rect;
        r.valid()
            && [r.x, r.y, r.w, r.h].iter().all(|v| v.fract() == 0.)
            && match self.id {
                DODO => r.w <= 104. && r.h <= 104.,
                1..DODO => r.w == r.h && r.w % 2. == 0. && (6.0..=38.).contains(&r.w),
                _ => false,
            }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Owner {
    pub screen: u64,
    pub epoch: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Key {
    pub owner: Owner,
    pub token: u64,
    pub id: u64,
}
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub owner: Owner,
    pub monitor: Monitor,
    pub actual: Rect,
    pub cursor: Option<Point>,
    pub dock: Option<Rect>,
    pub panel: Option<Rect>,
    pub enabled: bool,
    pub farewell: bool,
}
impl View {
    fn allows(self, id: u64) -> bool {
        self.enabled && self.monitor.id == self.owner.screen && (!self.farewell || id == DODO)
    }
    fn point(self, dragging_dodo: bool) -> Option<Point> {
        let p = self.cursor?;
        if !self.actual.contains(p) || !self.monitor.bounds.contains(p) {
            return None;
        }
        if !dragging_dodo
            && [self.dock, self.panel]
                .into_iter()
                .flatten()
                .any(|r| r.contains(p))
        {
            return None;
        }
        let scale = self.monitor.ratio();
        Some(Point::new(
            (p.x - self.actual.x) / scale,
            (p.y - self.actual.y) / scale,
        ))
    }
    pub fn checked(self, t: Target) -> Option<Rect> {
        if !self.allows(t.id) || !t.valid() {
            return None;
        }
        self.point(false)?;
        let p = self.cursor?;
        let b = self.monitor.bounds.intersect(self.actual);
        let a = if self.dock.is_some() {
            self.monitor.bounds
        } else {
            self.monitor.work
        };
        let clip =
            b.intersect(a)
                .intersect(Rect::edges(b.x, self.monitor.work.y, b.right(), b.bottom()));
        let mut r = t
            .rect
            .scale(self.monitor.ratio())
            .translate(self.actual.x, self.actual.y);
        if t.id == DODO {
            r = r.intersect(clip);
        }
        for o in [self.dock, self.panel].into_iter().flatten() {
            if !r.overlaps(o) {
                continue;
            }
            if t.id != DODO {
                return None;
            }
            // 仅保留指针仍位于其中的可见矩形。脚底碰到 Dock 时上半身照常可抓。
            if p.y < o.y {
                r.h = o.y - r.y
            } else if p.y >= o.bottom() {
                r = Rect::edges(r.x, o.bottom(), r.right(), r.bottom())
            } else if p.x < o.x {
                r.w = o.x - r.x
            } else if p.x >= o.right() {
                r = Rect::edges(o.right(), r.y, r.right(), r.bottom())
            } else {
                return None;
            }
        }
        r = r.inset_int();
        (r.contains(p) && clip.covers(r)).then_some(r)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Down,
    Move,
    Up,
    Cancel,
    Pulse,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragEvent {
    pub key: Key,
    pub kind: Input,
    pub local: Option<Point>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArmResult {
    Ready,
    WrongSpace,
    Rejected,
}

/// 平台先隐藏再移动，读回系统 bounds 并确认不获焦；失败路径必须保持穿透。
pub trait HitWindow {
    fn arm(&mut self, key: Key, rect: Rect) -> ArmResult;
    fn health(&self, key: Key, rect: Rect) -> ArmResult;
    fn disarm(&mut self, retire: bool);
}
#[derive(Debug, Clone, Copy)]
pub struct Lease {
    pub key: Key,
    pub rect: Rect,
    pub since: Option<u64>,
    pub seen: u64,
    pub pulse: u64,
}
#[derive(Default, Debug)]
pub struct HitGate {
    serial: u64,
    pub lease: Option<Lease>,
    retry_at: u64,
    retry_delay: u64,
}
impl HitGate {
    pub fn down(&self) -> bool {
        self.lease.is_some_and(|l| l.since.is_some())
    }
    fn stop(&mut self, win: &mut impl HitWindow, retire: bool) -> Option<DragEvent> {
        let old = self.lease.take();
        // 先同步归还系统点击权，再向模型发送取消。调用者不得把取消解释为松手。
        if old.is_some() || retire {
            win.disarm(retire)
        }
        old.filter(|l| l.since.is_some()).map(|l| DragEvent {
            key: l.key,
            kind: Input::Cancel,
            local: None,
        })
    }
    pub fn clear(&mut self, win: &mut impl HitWindow) -> Option<DragEvent> {
        self.stop(win, false)
    }
    fn retire(&mut self, win: &mut impl HitWindow, now: u64) -> Option<DragEvent> {
        self.retry_delay = (self.retry_delay * 2).clamp(250, 2000);
        self.retry_at = now + self.retry_delay;
        self.stop(win, true)
    }
    pub fn update(
        &mut self,
        win: &mut impl HitWindow,
        v: View,
        target: Option<Target>,
        now: u64,
    ) -> Option<DragEvent> {
        if let Some(l) = self.lease {
            if v.owner.screen == l.key.owner.screen && l.key.owner != v.owner {
                return None;
            }
            if l.since.is_some() {
                if l.key.owner != v.owner {
                    return None;
                }
                if !v.allows(l.key.id) || target.is_none_or(|t| t.id != l.key.id) {
                    return self.clear(win);
                }
                if let Some(lease) = &mut self.lease {
                    lease.seen = now
                }
                return None;
            }
        }
        let Some((id, r)) = target.and_then(|t| v.checked(t).map(|r| (t.id, r))) else {
            if self.lease.is_some_and(|l| l.key.owner == v.owner) {
                return self.clear(win);
            }
            return None;
        };
        if now < self.retry_at {
            return None;
        }
        if self
            .lease
            .is_some_and(|l| l.key.id != id || l.key.owner != v.owner)
        {
            self.clear(win);
        }
        let l = self.lease.get_or_insert_with(|| {
            self.serial += 1;
            Lease {
                key: Key {
                    owner: v.owner,
                    token: self.serial,
                    id,
                },
                rect: Rect::default(),
                since: None,
                seen: now,
                pulse: now,
            }
        });
        l.seen = now;
        if l.rect == r {
            return None;
        }
        l.rect = r;
        match win.arm(l.key, r) {
            ArmResult::Ready => {
                self.retry_delay = 0;
                self.retry_at = 0;
                None
            }
            ArmResult::WrongSpace => self.retire(win, now),
            ArmResult::Rejected => self.clear(win),
        }
    }
    pub fn inspect(&mut self, win: &mut impl HitWindow, v: View, now: u64) -> Option<DragEvent> {
        let l = self.lease?;
        if v.owner != l.key.owner {
            return None;
        }
        if now.saturating_sub(l.pulse) > TIMEOUT_MS {
            return self.stop(win, true);
        }
        if !v.allows(l.key.id)
            || now.saturating_sub(l.seen) > TIMEOUT_MS
            || l.since.is_some_and(|s| now.saturating_sub(s) > HOLD_MS)
            || v.point(l.since.is_some() && l.key.id == DODO).is_none()
            || l.since.is_none() && !v.cursor.is_some_and(|p| l.rect.contains(p))
        {
            return self.clear(win);
        }
        match win.health(l.key, l.rect) {
            ArmResult::Ready => None,
            ArmResult::WrongSpace => self.retire(win, now),
            ArmResult::Rejected => self.clear(win),
        }
    }
    pub fn input(
        &mut self,
        win: &mut impl HitWindow,
        v: View,
        key: Key,
        kind: Input,
        now: u64,
    ) -> Option<DragEvent> {
        if self.lease?.key != key || v.owner != key.owner {
            return None;
        }
        if kind == Input::Cancel {
            return self.clear(win);
        }
        if let Some(evt) = self.inspect(win, v, now) {
            return Some(evt);
        }
        let l = self.lease.as_mut()?;
        let local = v.point(l.since.is_some() && key.id == DODO)?;
        match kind {
            Input::Down if l.since.is_none() => {
                l.since = Some(now);
                l.pulse = now;
            }
            Input::Pulse => {
                l.pulse = now;
                return None;
            }
            Input::Move if l.since.is_some() => {
                l.pulse = now;
            }
            Input::Up if l.since.is_some() => {
                self.lease = None;
                win.disarm(false);
            }
            _ => return None,
        }
        Some(DragEvent {
            key,
            kind,
            local: Some(local),
        })
    }
}
