use super::{
    Companion,
    motion::{Pose, SCALE, Walk, ramp},
};
use crate::{
    geometry::Point,
    particles::Particles,
    play::{Play, Stack},
    plow::{Fleet, Plow},
    snow::{CELL, GROUND, Ledges, Roof},
};
use serde::Serialize;

pub const KICK_CHANCE: f64 = 0.25;
const MARGIN: f64 = 32.;
fn dust(p: &mut Particles, x: f64, y: f64, n: usize) {
    p.powder(x, y - 1., 0., -36., 58., n, 0., 1.3)
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Descent {
    pub from: f64,
    pub u: f64,
    pub t: f64,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Dodge {
    pub car: u64,
    pub u: f64,
    pub ready: f64,
    pub landed: f64,
    pub start: f64,
    pub rise: f64,
    pub peak: f64,
    pub descent: Option<Descent>,
    pub y: Option<f64>,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Track {
    pub stack: u64,
    pub still: f64,
    pub strike: f64,
    pub hit: bool,
    pub track: f64,
    pub bend: f64,
    pub retire: Option<f64>,
    pub kick: Option<bool>,
    pub speed: Option<f64>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Celebrate {
    pub stack: u64,
    pub goal: f64,
    pub face: f64,
    pub beat: usize,
    pub prints: Vec<f64>,
    pub arrived: f64,
    pub walk: Walk,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ReactionKind {
    Dodge(Dodge),
    Ball(Track),
    Celebrate(Celebrate),
}
#[derive(Clone, Debug, Serialize)]
pub struct Reaction {
    pub elapsed: f64,
    pub from: Option<(Pose, f64)>,
    #[serde(flatten)]
    pub kind: ReactionKind,
}
impl Reaction {
    pub fn y(&self) -> Option<f64> {
        match &self.kind {
            ReactionKind::Dodge(a) => a.y,
            _ => None,
        }
    }
    pub fn dodging(&self) -> bool {
        matches!(self.kind, ReactionKind::Dodge(_))
    }
    pub fn pose(&self, d: &Companion, g: &Roof) -> Pose {
        let mut p = match &self.kind {
            ReactionKind::Dodge(a) => Pose::dodge(self.elapsed, a.ready, a.u, a.landed),
            ReactionKind::Ball(a) => Pose::ball(self.elapsed, a.track, a.bend, a.strike),
            ReactionKind::Celebrate(a) => Pose::celebrate(self.elapsed, Some(&a.walk), a.arrived),
        };
        if self.y().is_some() {
            p.shadow_y = g.crust(d.lx);
        } else {
            p = p.grounded(g, d.lx, d.dir, d.y(g));
        }
        if let Some((prev, dir)) = self.from
            && self.elapsed < 0.15
            && self.y().is_none()
            && !matches!(&self.kind,ReactionKind::Ball(a) if a.hit)
        {
            let k = 1. - ramp(self.elapsed, 0., 0.15);
            let sign = d.dir * dir;
            let blend = |v: &mut f64, target: f64| *v += (target - *v) * k;
            blend(&mut p.x, prev.x * sign);
            blend(&mut p.tilt, prev.tilt * sign);
            blend(&mut p.look, prev.look * sign);
            blend(&mut p.tip_x, prev.tip_x * sign);
            blend(&mut p.y, prev.y);
            blend(&mut p.squish, prev.squish);
            blend(&mut p.tip_y, prev.tip_y);
            for (i, f) in p.feet.iter_mut().enumerate() {
                let old = prev.feet[if sign > 0. { i } else { 1 - i }];
                blend(&mut f.x, old.x * sign);
                blend(&mut f.toe_shift, old.toe_shift * sign);
                blend(&mut f.angle, old.angle * sign);
                blend(&mut f.knee, old.knee * sign);
                blend(&mut f.y, old.y);
                blend(&mut f.width, old.width);
                f.stance = false;
            }
        }
        p
    }
}
fn heap_lead(g: &Roof, lx: f64, car: &Plow) -> f64 {
    if g.height(lx) > car.heap_cap() {
        (car.heap_reach() + 12. - MARGIN).max(0.)
    } else {
        0.
    }
}
fn approaching(g: &Roof, lx: f64, car: &Plow) -> bool {
    if !car.active
        || car.abort
        || car.done
        || car.roof != GROUND
        || !car.sweeping()
        || car.speed <= 0.
        || (car.end - lx) * car.dir < 0.
    {
        return false;
    }
    let gap = (lx - car.front) * car.dir;
    gap >= -car.speed / 15. && gap <= MARGIN + heap_lead(g, lx, car) + 1.06 * car.speed
}
impl Dodge {
    fn step(&mut self, d: &Companion, g: &Roof, fleet: &Fleet, dt: f64, p: &mut Particles) -> bool {
        if self.u == 1. {
            self.landed += dt;
            return self.landed < 1.25;
        }
        let car = fleet
            .at(g, d.lx)
            .filter(|c| c.id == self.car && c.active && !c.done);
        let mut gap = 0.;
        let mut tail = 0.;
        let mut top = 0.;
        if let Some(c) = car {
            let body = c.bounds(g, false);
            let (front, rear) = if c.dir > 0. {
                (body.right(), body.x)
            } else {
                (body.x, body.right())
            };
            gap = (d.x(g) - front) * c.dir - MARGIN;
            tail = (d.x(g) - rear) * c.dir + MARGIN;
            top = body.y;
        }
        let gone = car.is_none() || tail <= 0.;
        if self.u == 0. {
            let Some(c) = car else { return false };
            if gone || c.abort || !c.sweeping() || (c.end - d.lx) * c.dir < 0. {
                return false;
            }
            let extra = heap_lead(g, d.lx, c);
            let eta = (gap - extra) / c.speed.max(1.);
            self.ready = ramp(eta, 0.69, 0.39);
            if eta > 0.31 {
                return true;
            }
            self.start = g.crust(d.lx);
            self.rise = (0.31 * c.speed + extra).max(1.);
            self.peak = (self.start - 54.).min(g.base(d.lx) - 43. * c.s - 10.);
            dust(p, d.x(g), self.start, 10);
        }
        if !gone && self.descent.is_none() {
            let phase = if gap > 0. {
                0.32 * (1. - gap / self.rise)
            } else {
                0.32 + 0.36 * -gap / (tail - gap)
            };
            self.u = self.u.max(0.001).max(phase);
            self.ready = 1. - ramp(self.u, 0., 0.1);
            let lift = 4. * self.u * (1. - self.u);
            let y = (self.start + (self.peak - self.start) * lift).min(g.crust(d.lx));
            self.y = Some(if gap <= 0. { y.min(top - 6.) } else { y });
        } else {
            if self.u == 0. {
                return false;
            }
            let fall = self.descent.get_or_insert(Descent {
                from: self.y.unwrap_or(g.crust(d.lx)),
                u: self.u,
                t: 0.,
            });
            let floor = g.crust(d.lx);
            fall.t = (fall.t
                + dt / ((floor - fall.from).max(0.) / 680.)
                    .sqrt()
                    .clamp(0.29, 0.78))
            .min(1.);
            self.y =
                Some(floor.min(fall.from + (floor - fall.from) * fall.t * (0.38 + 0.62 * fall.t)));
            self.u = fall.u + (1. - fall.u) * fall.t;
            self.ready = 0.;
            if fall.t == 1. {
                self.y = None;
                self.u = 1.;
                dust(p, d.x(g), floor, 17);
            }
        }
        true
    }
}
fn same_span(g: &Roof, lx: f64, s: &Stack) -> bool {
    let span = g.span(lx);
    s.roof == GROUND && s.lx >= span.start && s.lx < span.end
}
fn loose(d: &Companion, l: &Ledges, play: &Play, s: &Stack) -> bool {
    play.drag.is_none()
        && s.loose()
        && same_span(&l.ground, d.lx, s)
        && (s.foot - d.y(&l.ground)).abs() <= 36. + s.balls[0].r
        && Play::visible(l, s, &s.balls[0])
}
fn contact_x(g: &Roof, dir: f64, s: &Stack, toe: Point, travel: f64) -> Option<f64> {
    let r = s.balls[0].r;
    let separation = |x: f64| (x - toe.x).hypot(g.surface(x) - 0.93 * r - toe.y) - r;
    let mut from = s.lx + dir * travel;
    if separation(from) < -1.5 {
        return None;
    }
    let mut left = travel;
    while left > 0. {
        let mut to = s.lx + dir * (left - CELL).max(0.);
        if separation(to) <= 0. {
            for _ in 0..10 {
                let mid = (from + to) / 2.;
                if separation(mid) > 0. {
                    from = mid
                } else {
                    to = mid
                }
            }
            return Some(to);
        }
        from = to;
        left -= CELL;
    }
    None
}
impl Track {
    fn step(
        &mut self,
        d: &Companion,
        l: &Ledges,
        play: &mut Play,
        p: &mut Particles,
        dt: f64,
        elapsed: f64,
    ) -> bool {
        let Some(s) = play.stack(self.stack) else {
            return false;
        };
        let g = &l.ground;
        if play.drag.is_some() || !same_span(g, d.lx, s) || s.balls.len() != 1 {
            return false;
        }
        if self.hit {
            self.strike += dt;
            return self.strike < 1.66;
        }
        if !loose(d, l, play, s) {
            return false;
        }
        let b = s.balls[0];
        let dist = (s.lx - d.lx) * d.dir;
        let travel = -s.dx * d.dir;
        let sample = self.still + dt;
        self.still = if travel > 0. { 0. } else { self.still + dt };
        if travel < 0. && dist > 0. {
            return false;
        }
        self.track = 2. * ramp(dist, -43., 43.) - 1.;
        if self.still > 0.14 || dist < -90. {
            self.retire.get_or_insert(elapsed);
        }
        let fade = self.retire.map_or(1., |t| 1. - ramp(elapsed - t, 0., 0.44));
        self.bend = ramp(elapsed, 0., 0.35) * fade;
        if self.retire.is_some() {
            self.strike = (self.strike - dt * 2.).min(-0.001);
            return fade > 0.;
        }
        if travel <= 0. || dist <= 0. || self.kick == Some(false) {
            return true;
        }
        let pose = Pose::ball(elapsed, self.track, self.bend, 0.).grounded(g, d.lx, d.dir, d.y(g));
        let foot = pose.feet[1].shoe(36., 6.);
        let toe = Point::new(d.lx + foot.x * SCALE * d.dir, d.y(g) + foot.y * SCALE);
        let dy = b.y - toe.y;
        if b.r < 4. || dy.abs() >= b.r && self.kick != Some(true) {
            return true;
        }
        let gap = (s.lx - toe.x) * d.dir - (b.r * b.r - dy * dy).max(0.).sqrt();
        if (s.lx - toe.x) * d.dir + travel <= 0. {
            self.kick = Some(false);
            return true;
        }
        if gap > 88. {
            return true;
        }
        if !*self.kick.get_or_insert_with(|| p.rng.unit() < KICK_CHANCE) {
            return true;
        }
        let speed = (travel / sample).clamp(25., 380.);
        let speed = self.speed.map_or(speed, |v| v * 0.75 + speed * 0.25);
        self.speed = Some(speed);
        self.strike = self.strike.max((-gap / speed).min(-0.001));
        if (s.lx - toe.x) * d.dir > b.r {
            return true;
        }
        let Some(touch) = contact_x(g, d.dir, s, toe, travel) else {
            return true;
        };
        self.strike = 0.;
        self.hit = play.kick(
            l,
            self.stack,
            touch,
            d.dir * (speed * 1.15).clamp(124., 235.),
        );
        if self.hit {
            dust(p, g.x + toe.x, toe.y, 7);
        }
        true
    }
}
fn destination(d: &Companion, l: &Ledges, play: &Play, id: u64) -> Option<f64> {
    let s = play.stack(id)?;
    let g = &l.ground;
    if !s.man() || !same_span(g, d.lx, s) || !Play::visible(l, s, &s.balls[2]) {
        return None;
    }
    let span = g.span(d.lx);
    let dir = if s.lx < d.lx { -1. } else { 1. };
    let space = 35. + s.balls[0].r * 1.7;
    let x = s.lx - dir * space;
    if x < span.start + MARGIN
        || x > span.end - MARGIN
        || d.lx < span.start + 24.
        || d.lx > span.end - 24.
    {
        return None;
    }
    for other in &play.stacks {
        if other.id == id || other.fall.is_some() || other.roof != s.roof {
            continue;
        }
        let padding = 23. + other.balls[0].r;
        if other.lx > d.lx.min(x) - padding && other.lx < d.lx.max(x) + padding {
            return None;
        }
    }
    Some(x)
}
impl Celebrate {
    fn step(
        &mut self,
        d: &mut Companion,
        l: &Ledges,
        play: &Play,
        p: &mut Particles,
        dt: f64,
        elapsed: f64,
    ) -> bool {
        if destination(d, l, play, self.stack).is_none_or(|x| (x - self.goal).abs() > 0.1) {
            return false;
        }
        if self.arrived >= 0. {
            self.arrived += dt;
            return self.arrived < 2.34;
        }
        if elapsed < 0.38 {
            return true;
        }
        if (self.goal - d.lx).abs() < 0.01 {
            self.arrived = 0.;
            return true;
        }
        let w = &mut self.walk;
        w.elapsed = (w.elapsed + dt * 1.3).min(w.duration);
        let next = w.from + (w.to - w.from) * w.elapsed / w.duration;
        let g = &l.ground;
        if g.base(next) != g.base(d.lx) || (g.crust(next) - g.crust(d.lx)).abs() > 2. * CELL {
            return false;
        }
        d.dir = if w.to == w.from {
            self.face
        } else {
            (w.to - w.from).signum()
        };
        d.lx = next;
        d.goal = next;
        let beat = (w.elapsed * 3.).floor() as usize;
        if beat > self.beat {
            self.beat = beat;
            let x = next + d.dir * if beat % 2 == 1 { 1. } else { -1. } * 6.;
            self.prints.push(x);
            if self.prints.len() > 8 {
                self.prints.remove(0);
            }
            dust(p, g.x + x, g.crust(x), 3);
        }
        if w.elapsed >= w.duration {
            d.dir = self.face;
            self.arrived = 0.;
        }
        true
    }
}
impl Companion {
    pub fn reset_reaction(&mut self) {
        self.reaction = None;
        self.invitation = None;
    }
    fn start_reaction(&mut self, g: &Roof, dir: f64, kind: ReactionKind) {
        let from = (self.walk.is_some() || self.reaction.is_some() || self.events.gesturing())
            .then(|| (self.ink_pose(g, self.throw_time), self.dir));
        self.events.reset();
        self.walking = false;
        self.walk = None;
        self.goal = self.lx;
        self.dir = dir;
        self.reaction = Some(Reaction {
            elapsed: 0.,
            kind,
            from,
        });
    }
    pub fn react(
        &mut self,
        l: &mut Ledges,
        fleet: &Fleet,
        play: &mut Play,
        p: &mut Particles,
        dt: f64,
    ) -> bool {
        let man = self.invitation.take();
        if !self.reaction.as_ref().is_some_and(Reaction::dodging)
            && let Some(c) = fleet.at(&l.ground, self.lx)
            && approaching(&l.ground, self.lx, c)
            && self.last_car != Some(c.id)
        {
            self.last_car = Some(c.id);
            self.cancel_throw(&mut l.ground);
            self.start_reaction(
                &l.ground,
                c.dir,
                ReactionKind::Dodge(Dodge {
                    car: c.id,
                    ..Default::default()
                }),
            );
        }
        if !self.reaction.as_ref().is_some_and(Reaction::dodging) {
            if self.busy() || play.drag.is_some() {
                self.reset_reaction();
                return false;
            }
            if let Some(id) = man
                && let Some(goal) = destination(self, l, play, id)
            {
                let face = if play.stack(id).unwrap().lx < self.lx {
                    -1.
                } else {
                    1.
                };
                self.start_reaction(
                    &l.ground,
                    face,
                    ReactionKind::Celebrate(Celebrate {
                        stack: id,
                        goal,
                        face,
                        beat: 0,
                        prints: vec![],
                        arrived: -1.,
                        walk: Walk::plan(0, self.lx, goal),
                    }),
                );
            }
            if self.reaction.is_none()
                && let Some(s) = play.stacks.iter().find(|s| {
                    s.dx != 0.
                        && (self.lx - s.lx) * s.dx > 0.
                        && (self.lx - s.lx).abs() < 147.
                        && loose(self, l, play, s)
                })
            {
                self.start_reaction(
                    &l.ground,
                    -s.dx.signum(),
                    ReactionKind::Ball(Track {
                        stack: s.id,
                        strike: -1.,
                        ..Default::default()
                    }),
                );
            }
        }
        let Some(mut a) = self.reaction.take() else {
            return false;
        };
        a.elapsed += dt;
        let active = match &mut a.kind {
            ReactionKind::Dodge(d) => d.step(self, &l.ground, fleet, dt, p),
            ReactionKind::Ball(b) => b.step(self, l, play, p, dt, a.elapsed),
            ReactionKind::Celebrate(c) => c.step(self, l, play, p, dt, a.elapsed),
        };
        if active {
            self.reaction = Some(a);
            return true;
        }
        self.reset_reaction();
        self.walk_at = self.walk_at.max(self.time + 1.);
        false
    }
}
