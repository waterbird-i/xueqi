use super::{
    Companion,
    clips::{Action, Clip},
    idle::Idle,
    jump::{drag_floor, safe_foot},
    motion::{SCALE, unit},
    swing::Swing,
};
use crate::{
    geometry::{Point, Rect},
    hit::{DODO, Target},
    random::Random,
    snow::Roof,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Ink {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Grab {
    pub start: Point,
    pub lx: f64,
    pub foot: f64,
    pub moved: bool,
    // 身体按下只跟踪点击，离开阈值后即使移回原点也不恢复。
    pub body: bool,
    pub canceled: bool,
}
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Air {
    pub y: f64,
    pub vy: f64,
    pub from: f64,
    pub to: f64,
    pub start_y: f64,
}
impl Air {
    pub(super) const GRAVITY: f64 = 1850.;
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct Events {
    pub grab: Option<Grab>,
    #[serde(skip)]
    pub(crate) swing: Option<Swing>,
    #[serde(skip)]
    pub(super) flight_vx: f64,
    pub perch: Option<super::perch::Perch>,
    pub air: Option<Air>,
    pub current: Option<Action>,
    pub idle: Idle,
    pub finished: bool,
    pub idle_at: Option<f64>,
    pub ink: Option<Ink>,
}
impl Events {
    pub fn reset(&mut self) {
        self.grab = None;
        self.swing = None;
        self.flight_vx = 0.;
        self.perch = None;
        self.air = None;
        self.current = None;
        self.idle = Idle::Blink;
        self.finished = false;
        self.idle_at = None;
    }
    pub fn play(&mut self, name: Clip) {
        self.swing = None;
        self.flight_vx = 0.;
        self.current = Some(Action { name, elapsed: 0. });
        self.idle = Idle::Blink;
        self.idle_at = None;
    }
    pub(crate) fn play_idle(&mut self, idle: Idle) {
        self.play(Clip::Idle);
        self.idle = idle;
    }
    pub(super) fn gesturing(&self) -> bool {
        self.idle != Idle::Blink && self.current.is_some_and(|a| a.name == Clip::Idle)
    }
    pub fn locked(&self) -> bool {
        self.grab.is_some()
            || self.air.is_some()
            || self.perch.is_some()
            || self.current.is_some_and(|a| a.name == Clip::Exit)
    }
}
impl Companion {
    pub fn bounds(&self, g: &Roof) -> Option<Rect> {
        let b = self.events.ink?;
        if self.bird() || !self.visible || self.events.grab.is_some() {
            return None;
        }
        let x = self.x(g);
        let y = self.y(g);
        let left = x + if self.dir > 0. { b.left } else { -b.right } * SCALE;
        let right = x + if self.dir > 0. { b.right } else { -b.left } * SCALE;
        let top = y + b.top * SCALE;
        let bottom = y + b.bottom * SCALE;
        // 画笔回传的是旋转前的纹理轮廓。松手到落地之间，半空再抓要命中旋转后的位置。
        let (left, top, right, bottom) = if let Some(swing) = self.events.swing {
            let rotation = swing.rotation(Point::new(x, y), self.dir);
            let center = rotation.apply((left + right) / 2., (top + bottom) / 2.);
            let (s, c) = rotation.angle.sin_cos();
            let (w, h) = ((right - left) / 2., (bottom - top) / 2.);
            let dx = w * c.abs() + h * s.abs();
            let dy = w * s.abs() + h * c.abs();
            (center.x - dx, center.y - dy, center.x + dx, center.y + dy)
        } else {
            (left, top, right, bottom)
        };
        let bottom = bottom.ceil() + 6.;
        let bottom = self
            .events
            .perch
            .map_or(bottom, |p| bottom.min(p.ledge.floor()));
        Some(Rect::edges(
            left.floor() - 6.,
            top.floor() - 6.,
            right.ceil() + 6.,
            bottom,
        ))
    }
    pub fn target(&self, g: &Roof, cursor: Option<Point>) -> Option<Target> {
        let cursor = cursor?;
        let rect = self.bounds(g)?;
        rect.contains(cursor).then_some(Target { id: DODO, rect })
    }
    pub fn begin(&mut self, g: &Roof, p: Point, verified: bool) -> bool {
        if self.events.grab.is_some()
            || !self.visible
            || self.bird()
            || !verified && self.target(g, Some(p)).is_none()
        {
            return false;
        }
        self.events.grab = Some(Grab {
            start: p,
            lx: self.lx,
            foot: self.y(g),
            moved: false,
            body: false,
            canceled: false,
        });
        true
    }
    pub fn move_to(&mut self, g: &mut Roof, p: Option<Point>) {
        let (Some(grab), Some(p)) = (self.events.grab, p) else {
            return;
        };
        let (dx, dy) = (p.x - grab.start.x, p.y - grab.start.y);
        if grab.body {
            if dx.hypot(dy) >= 3. {
                self.events.grab.as_mut().unwrap().canceled = true;
            }
            return;
        }
        if !grab.moved {
            if dx.hypot(dy) < 3. {
                return;
            }
            self.events.grab.as_mut().unwrap().moved = true;
            self.events.perch = None;
            self.cancel_throw(g);
            self.reset_reaction();
            self.jump = None;
            self.cross_after = self.time + 8.;
            self.walk = None;
            self.walking = false;
            self.events.air = Some(Air {
                y: grab.foot,
                ..Default::default()
            });
            let swing = Swing::new(grab, g.x, self.dir, self.events.swing);
            self.events.play(Clip::Drag);
            self.events.swing = Some(swing);
        }
        self.lx = (grab.lx + dx).min(g.w - 26.).max(26.);
        self.goal = self.lx;
        self.events.air.as_mut().unwrap().y = (grab.foot + dy)
            .min(drag_floor(g, self.lx))
            .max(68_f64.min(grab.foot));
    }
    pub fn release(&mut self, g: &mut Roof, p: Option<Point>) {
        if self.events.grab.is_none() {
            return;
        }
        self.move_to(g, p);
        self.events.grab = None;
        if let Some(a) = &mut self.events.air {
            a.from = self.lx;
            a.to = safe_foot(g, self.lx);
            a.start_y = a.y;
        }
    }
    pub fn step_events(&mut self, g: &Roof, dt: f64, rng: &mut Random) -> bool {
        if self.events.grab.is_some_and(|a| !a.moved) {
            return true;
        }
        if let Some(a) = self
            .events
            .air
            .as_mut()
            .filter(|_| self.events.grab.is_none())
        {
            a.to = safe_foot(g, a.to);
            let floor = g.crust(a.to);
            a.y += a.vy * dt + 0.5 * Air::GRAVITY * dt * dt;
            a.vy += Air::GRAVITY * dt;
            let u = if self.events.flight_vx != 0. {
                // 横飞经过 Dock 时只在接近地面后修正落脚点。
                unit(1. - (floor - a.y) / 68.)
            } else {
                unit((a.y - a.start_y) / (floor - a.start_y).max(1.)).sqrt()
            };
            self.lx = a.from + (a.to - a.from) * u * u * (3. - 2. * u);
            self.goal = self.lx;
            if a.y >= floor {
                self.lx = a.to;
                self.goal = a.to;
                self.events.air = None;
                self.events.play(Clip::Fall);
                self.walk_at = self.walk_at.max(self.time + Clip::Fall.duration() + 1.);
                return true;
            }
        }
        if let Some(swing) = &mut self.events.swing {
            let held = self
                .events
                .grab
                .and(self.events.air)
                .map(|a| Point::new(self.lx, a.y));
            swing.advance(dt, held);
            return true;
        }
        if let Some(a) = &mut self.events.current {
            let clip = a.name;
            a.elapsed += dt;
            if clip == Clip::Drag {
                a.elapsed %= clip.duration();
            }
            let duration = if clip == Clip::Idle && self.events.idle != Idle::Blink {
                self.events.idle.duration()
            } else {
                clip.duration()
            };
            if a.elapsed >= duration {
                self.events.current = None;
                if clip == Clip::Exit {
                    self.events.finished = true;
                }
            } else if clip != Clip::Idle {
                return true;
            }
        }
        if self.events.finished {
            self.visible = false;
            return true;
        }
        if self.walk.is_some()
            || self.jump.is_some()
            || self.busy()
            || self.reaction.is_some()
            || (self.goal - self.lx).abs() > 0.01
        {
            self.events.current = None;
            self.events.idle_at = None;
        } else if self.events.current.is_none() {
            let idle = *self
                .events
                .idle_at
                .get_or_insert_with(|| self.time + 1.5 + 3.5 * rng.unit());
            if self.time >= idle {
                self.events.play_idle(Idle::ALL[self.idles.pick(rng)]);
            }
        }
        self.events.perch.is_some()
    }
}
