pub mod clips;
pub mod events;
pub mod idle;
pub mod jump;
pub mod motion;
mod perch;
pub mod reaction;
mod swing;

use crate::{
    geometry::Point,
    particles::Particles,
    play::Play,
    plow::Fleet,
    random::Random,
    snow::{CELL, Ledges, Roof},
};
use events::Events;
use idle::Idle;
use jump::Jump;
use motion::{Bag, Pose, RELEASE, SCALE, Walk, ramp};
use reaction::Reaction;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Character {
    #[default]
    Dodo,
    Bird,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Request {
    Busy,
    Perched,
    Empty,
    Ready,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Shot {
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub mass: f64,
    pub r: f64,
    pub vx: f64,
    pub vy: f64,
}
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BirdPose {
    pub stride: f64,
    pub bend: f64,
    pub wind: f64,
    pub swing: f64,
    pub bounce: f64,
    pub blink: bool,
    pub hand_x: f64,
    pub hand_y: f64,
    pub reaching: f64,
}
#[derive(Debug, Clone)]
pub struct Companion {
    pub character: Character,
    pub lx: f64,
    pub dir: f64,
    pub time: f64,
    pub next: f64,
    pub walk_at: f64,
    pub goal: f64,
    pub stride: f64,
    pub visible: bool,
    pub events: Events,
    cushion: motion::Cushion,
    pub reaction: Option<Reaction>,
    pub invitation: Option<u64>,
    pub last_car: Option<u64>,
    pub jump: Option<Jump>,
    pub cross_after: f64,
    pub walk: Option<Walk>,
    pub walking: bool,
    pub held: f64,
    pub source: f64,
    pub play_kind: Option<usize>,
    pub bird_throw: bool,
    pub throw_time: Option<f64>,
    pub shot: Option<Shot>,
    walks: Bag,
    plays: Bag,
    idles: motion::ShuffleBag<{ Idle::ALL.len() }>,
    pub fixed_walk: Option<usize>,
    pub fixed_play: Option<usize>,
    pub originals: bool,
}
impl Default for Companion {
    fn default() -> Self {
        Self {
            character: Character::Dodo,
            lx: 0.,
            dir: 1.,
            time: 0.,
            next: 26.,
            walk_at: 5.,
            goal: 0.,
            stride: 0.,
            visible: false,
            events: Events::default(),
            cushion: Default::default(),
            reaction: None,
            invitation: None,
            last_car: None,
            jump: None,
            cross_after: 0.,
            walk: None,
            walking: false,
            held: 0.,
            source: 0.,
            play_kind: None,
            bird_throw: false,
            throw_time: None,
            shot: None,
            walks: Bag::default(),
            plays: Bag::default(),
            idles: Default::default(),
            fixed_walk: None,
            fixed_play: None,
            originals: true,
        }
    }
}
impl Companion {
    pub fn bird(&self) -> bool {
        self.character == Character::Bird
    }
    pub fn stop(&mut self, g: &mut Roof) {
        self.cushion = Default::default();
        self.events.reset();
        self.reset_reaction();
        self.cancel_throw(g);
        self.shot = None;
        self.visible = false;
        self.jump = None;
        self.cross_after = 0.;
        self.walk = None;
        self.walking = false;
        self.goal = self.lx;
    }
    pub fn cancel_throw(&mut self, g: &mut Roof) {
        if self.held > 0. {
            g.deposit(self.source, self.held, 16.);
        }
        self.held = 0.;
        self.play_kind = None;
        if self.shot.is_none() {
            self.bird_throw = false;
        }
        self.throw_time = None;
    }
    pub fn busy(&self) -> bool {
        self.throw_time.is_some() || self.shot.is_some()
    }
    pub fn x(&self, g: &Roof) -> f64 {
        g.x + self.lx
    }
    pub fn y(&self, g: &Roof) -> f64 {
        if let Some(p) = self.events.perch {
            return p.y;
        }
        if self.events.current.is_some() && !self.events.gesturing() {
            return self.events.air.map_or_else(|| g.crust(self.lx), |a| a.y);
        }
        if let Some(y) = self
            .jump
            .and_then(|j| j.y)
            .or_else(|| self.reaction.as_ref().and_then(Reaction::y))
        {
            return y;
        }
        if g.dock.is_some() && g.base(self.lx - 8.) != g.base(self.lx + 8.) {
            return g.surface(self.lx);
        }
        (g.surface(self.lx - 8.) + g.surface(self.lx + 8.)) / 2.
    }
    pub fn position(&self, g: &Roof) -> Point {
        Point::new(self.x(g), self.y(g))
    }
    pub fn request(&mut self, g: &Roof, rng: &mut Random) -> Request {
        if self.events.perch.is_some() {
            return Request::Perched;
        }
        if self.busy()
            || self.jump.is_some()
            || self.events.locked()
            || self.reaction.as_ref().is_some_and(Reaction::dodging)
        {
            return Request::Busy;
        }
        if g.w < 160. {
            return Request::Empty;
        }
        if self.lx == 0. {
            self.lx = (g.w * 0.18).max(42.);
        }
        let bird = self.bird();
        let from = self.walk.map_or(self.lx, |w| w.to);
        let span = g.span(from);
        let (left, right) = if bird {
            (0., g.w)
        } else {
            (span.start, span.end)
        };
        let middle = (left + right) / 2.;
        let facing = |x: f64| {
            if (if !bird && (x - middle).abs() <= 23. {
                from
            } else {
                x
            }) < middle
            {
                1.
            } else {
                -1.
            }
        };
        let source = from + facing(from) * 21.;
        let mut best = f64::INFINITY;
        for i in 0..g.n() {
            let x = g.col(i);
            if x < 48. || x > g.w - 48. || (g.h[i] as f64) < 0.8 {
                continue;
            }
            let goal = x - facing(x) * 21.;
            if g.dock.is_some()
                && (g.base(x) != g.base(goal)
                    || !bird
                        && (x < left || x >= right || goal < left + 26. || goal >= right - 26.))
            {
                continue;
            }
            let distance = (source - x).abs();
            if distance < best {
                self.source = x;
                best = distance;
            }
        }
        if !best.is_finite() {
            return Request::Empty;
        }
        self.reset_reaction();
        self.events.reset();
        let dir = facing(self.source);
        if self.walk.is_none() {
            self.dir = dir;
        }
        self.goal = self.source - dir * 21.;
        if !bird && (self.goal - from).abs() <= CELL / 2. {
            self.goal = from
        }
        self.bird_throw = bird;
        self.play_kind = None;
        self.throw_time = Some(0.);
        self.next = self.time + 32. + rng.unit() * 24.;
        self.visible = true;
        Request::Ready
    }
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        l: &mut Ledges,
        fleet: &Fleet,
        play: &mut Play,
        p: &mut Particles,
        dt: f64,
        snowy: bool,
        auto: bool,
    ) {
        self.time += dt;
        if l.ground.w < 160. {
            self.stop(&mut l.ground);
            return;
        }
        let g = &l.ground;
        if self.lx == 0. {
            self.lx = (g.w * 0.18).max(42.);
            self.goal = self.lx;
        }
        self.lx = self.lx.clamp(26., g.w - 26.);
        self.goal = self.goal.clamp(26., g.w - 26.);
        let orig = !self.bird() && self.originals;
        self.visible = snowy || self.busy() || orig;
        if self.shot.is_some() {
            self.step_shot(g, dt, p);
        }
        if orig && self.events.grab.is_none() {
            self.follow(l, dt);
        }
        if orig {
            let falling = self.events.air.is_some() && self.events.grab.is_none();
            let from = self.position(g);
            let locked = self.step_events(g, dt, &mut p.rng);
            if falling {
                self.land_on_window(l, from);
            }
            if locked || self.events.perch.is_some() {
                return;
            }
        }
        if self.jump.is_some() {
            self.visible = true;
            self.jump_step(g, dt, p);
            return;
        }
        if !self.bird() && self.react(l, fleet, play, p, dt) {
            self.visible = true;
            return;
        }
        if !snowy && !self.busy() {
            if self.walk.is_some() {
                self.walk = None;
                self.walking = false;
                self.goal = self.lx;
            }
            return;
        }
        let g = &mut l.ground;
        if !self.busy() && self.time >= self.next && auto {
            self.next = self.time + 8.;
            self.request(g, &mut p.rng);
        }
        let mut route = None;
        if !self.busy() && self.walk.is_none() && self.time >= self.walk_at {
            self.walk_at = self.time + 7. + p.rng.unit() * 10.;
            self.dir = if self.lx > g.w * 0.74 {
                -1.
            } else if self.lx < g.w * 0.18 {
                1.
            } else {
                -p.rng.sign()
            };
            self.goal = (self.lx + self.dir * (24. + p.rng.unit() * 45.)).clamp(42., g.w - 42.);
            route = self.dock_route(g, play);
            if let Some(r) = route {
                self.goal = r.from;
                if (self.goal - self.lx).abs() <= 0.01 {
                    self.take_off(g, r, play);
                    return;
                }
            } else if let Some(d) = g.dock {
                if self.lx < d.start {
                    self.goal = self.goal.min((d.start - 26.).max(26.));
                } else if self.lx >= d.end {
                    self.goal = self.goal.max((d.end + 26.).min(g.w - 26.));
                } else if d.end - d.start > 52. {
                    self.goal = self.goal.clamp(d.start + 26., d.end - 26.);
                }
            }
        }
        let dx = self.goal - self.lx;
        self.walking = self.walk.is_some() || dx.abs() > 0.01;
        if self.walking && (self.walk.is_some() || !self.bird()) {
            if orig && self.events.current.is_some() {
                self.events.reset();
            }
            let mut w = self.walk.take().unwrap_or_else(|| {
                Walk::plan(
                    self.fixed_walk
                        .unwrap_or_else(|| self.walks.pick(&mut p.rng)),
                    self.lx,
                    self.goal,
                )
            });
            if route.is_some() {
                w.route = route;
            }
            self.dir = (w.to - w.from).signum();
            w.elapsed = (w.elapsed + dt).min(w.duration);
            let next = w.from + (w.to - w.from) * (w.elapsed / w.duration);
            if next < 26. || next > g.w - 26. || g.base(next) != g.base(self.lx) {
                self.goal = self.lx;
                self.walking = false;
                self.throw_time = None;
                return;
            }
            self.stride += (next - self.lx).abs() * 0.27;
            self.lx = next;
            if w.elapsed >= w.duration {
                self.walking = false;
                if let Some(r) = w.route {
                    self.take_off(g, r, play);
                }
            } else {
                self.walk = Some(w);
            }
            return;
        } else if self.walking {
            self.dir = dx.signum();
            let distance = dx.abs().min(dt * if self.busy() { 115. } else { 36. });
            self.lx += self.dir * distance;
            self.stride += distance * 0.27;
            return;
        }
        let Some(prev) = self.throw_time else { return };
        self.dir = if self.source < self.lx { -1. } else { 1. };
        let now = prev + dt;
        self.throw_time = Some(now);
        let take = if self.bird_throw { 0.42 } else { 0.16 };
        if prev < take && now >= take {
            let dock = g.dock;
            let base = g.base(self.lx);
            let y = g.y;
            self.held = g.scoop(
                self.source - 4. * CELL,
                self.source + 4. * CELL,
                0.72,
                132.,
                |x| {
                    self.bird_throw
                        || base
                            == y + dock
                                .filter(|d| x >= d.start && x < d.end)
                                .map_or(0., |d| d.drop)
                },
            );
            if self.held == 0. {
                self.throw_time = None;
                return;
            }
            if !self.bird_throw {
                self.play_kind = Some(
                    self.fixed_play
                        .unwrap_or_else(|| self.plays.pick(&mut p.rng)),
                );
            }
        }
        let release = self.play_kind.map_or(1.59, |k| RELEASE[k]);
        if prev < release && now >= release && self.held > 0. {
            let pose = self.pose(g, Some(release));
            let x = self.x(g) + self.dir * pose.hand_x;
            let y = self.y(g) + pose.hand_y;
            let span = g.span(self.lx);
            let (left, right) = if self.bird_throw {
                (0., g.w)
            } else {
                (span.start, span.end)
            };
            let end = (x + self.dir * (g.w * 0.33).min(270.))
                .min(g.x + right - 24.)
                .max(g.x + left + 24.);
            let target = if self.bird_throw {
                g.surface(end - g.x)
            } else {
                g.crust(end - g.x)
            };
            let flight = 1.07;
            self.shot = Some(Shot {
                x,
                y,
                angle: 0.,
                mass: self.held,
                r: self.ball_radius(),
                vx: (end - x) / flight,
                vy: (target - y) / flight - 940. * flight / 2.,
            });
            self.held = 0.;
        }
        if now >= 2.18 {
            self.throw_time = None;
            self.play_kind = None;
            self.walk_at = self.time + 3.;
        }
    }
    fn step_shot(&mut self, g: &Roof, dt: f64, p: &mut Particles) {
        let Some(s) = &mut self.shot else { return };
        s.x += s.vx * dt;
        s.y += (s.vy + 940. * dt * 0.5) * dt;
        s.vy += 940. * dt;
        s.angle += 9. * if s.vx == 0. { 0. } else { s.vx.signum() } * dt;
        let u = s.x - g.x;
        let x = u.clamp(0., g.w);
        let y = if self.bird_throw {
            g.surface(x)
        } else {
            g.crust(x)
        };
        if u < 0. || u > g.w || s.vy > 0. && s.y + s.r >= y {
            p.powder(s.x, y - 2., s.vx * 0.14, -80., 138., 28, 0., 1.9);
            p.clump(s.x, y - 3., s.vx * 0.18, -104., s.mass, 0.);
            self.shot = None;
        }
    }
    pub fn ball_radius(&self) -> f64 {
        ((self.held / PI).sqrt() * 1.18).min(7.5)
    }
    pub(crate) fn follow_floor(&mut self, dt: f64, rise: f64, landed: bool, animated: bool) {
        if !animated
            || self.bird()
            || !self.visible
            || self.events.perch.is_some()
            || self.events.grab.is_some()
            || self.events.air.is_some()
            || self.jump.is_some()
            || self.reaction.is_some()
            || self.busy()
            || self.walk.is_some_and(|w| w.kind == 2)
            || self
                .events
                .current
                .is_some_and(|a| a.name != clips::Clip::Idle)
        {
            self.cushion = Default::default();
        } else {
            self.cushion.advance(dt, rise, landed);
        }
    }
    pub(crate) fn cushioning(&self) -> bool {
        self.cushion.active()
    }
    pub fn ink_pose(&self, g: &Roof, t: Option<f64>) -> Pose {
        self.cushion.apply(self.base_ink_pose(g, t))
    }
    fn base_ink_pose(&self, g: &Roof, t: Option<f64>) -> Pose {
        if let Some(a) = self.events.current {
            let mut pose = if a.name == clips::Clip::Idle {
                self.events.idle.pose(a.elapsed)
            } else {
                let mut frame = a.name.frame(a.elapsed);
                if a.name == clips::Clip::Drag && self.events.swing.is_some() {
                    frame.index = swing::Swing::FRAME;
                }
                Pose {
                    original: Some(frame),
                    ..Pose::idle(0.)
                }
            };
            if pose.original.is_none() && self.events.perch.is_none() {
                return pose.grounded(g, self.lx, self.dir, self.y(g));
            }
            pose.shadow_y = self.y(g);
            return pose;
        }
        if let Some(p) = self.events.perch {
            return Pose {
                shadow_y: self.y(g),
                ..p.walk.map_or_else(|| Pose::idle(0.), |w| w.pose())
            };
        }
        if let Some(j) = self.jump {
            return j.pose(self, g);
        }
        if let Some(a) = &self.reaction {
            return a.pose(self, g);
        }
        let pose = if let Some(w) = self.walk {
            w.pose()
        } else if let Some(t) = t.filter(|_| !self.bird_throw) {
            Pose::play(self.play_kind, t)
        } else {
            Pose::idle(if self.originals { 0. } else { self.time % 3.75 })
        };
        pose.grounded(g, self.lx, self.dir, self.y(g))
    }
    pub fn contact(&self, g: &Roof, t: f64, kind: usize) -> Point {
        let ball = Point::new(
            (self.source - self.lx).abs() / SCALE,
            (g.crust(self.source) - self.y(g) - self.ball_radius()) / SCALE,
        );
        let pt = self
            .ink_pose(g, Some(t))
            .contact(kind, t, ball, self.ball_radius() / SCALE);
        Point::new(pt.x * SCALE, pt.y * SCALE)
    }
    pub fn pose(&self, g: &Roof, t: Option<f64>) -> BirdPose {
        let t = t.unwrap_or_else(|| {
            if self.walking {
                0.
            } else {
                self.throw_time.unwrap_or(0.)
            }
        });
        let bend = ramp(t, 0., 0.42) - ramp(t, 0.42, 0.94);
        let wind = ramp(t, 0.94, 1.38) - ramp(t, 1.38, 1.59);
        let swing = ramp(t, 1.38, 1.59) - ramp(t, 1.59, 2.18);
        let stride = if self.walking { self.stride.sin() } else { 0. };
        let bounce = stride.abs() * 2. + (self.time * 2.8).sin() * 0.75;
        let contact = self
            .play_kind
            .filter(|_| self.held != 0.)
            .map(|k| self.contact(g, t, k));
        BirdPose {
            stride,
            bend,
            wind,
            swing,
            bounce,
            blink: self.time % 3.75 < 0.12 || t > 1.38 && t < 1.38 + 0.11,
            hand_x: contact.map_or(18. + 3. * bend - 12. * wind + 13. * swing, |v| v.x),
            hand_y: contact.map_or(-18. + 13. * bend - 2. * wind - 19. * swing, |v| v.y),
            reaching: if contact.is_some() {
                1.
            } else {
                ramp(t, 0., 0.42) - ramp(t, 1.59, 2.18)
            },
        }
    }
}
