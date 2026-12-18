//! 一辆车只持有一道台阶的通行权。车身参与伙伴避让，铲刃扫过的并集才可撞碎独立雪球和雪人。
use crate::{
    geometry::{Point, Rect},
    particles::Particles,
    play::Play,
    snow::{CELL, GROUND, Ledges, Roof, Span, Wall},
};
use serde::Serialize;
use std::f64::consts::PI;

const FRONT: f64 = 63.5;
const LEN: f64 = FRONT - 3.;
// atlas.js 的轮底在 34，排气管顶在 0.2。仅给极薄雪保留辨识尺寸，窄道按实际可用宽度等比缩放。
fn route_scale(peak: f64, width: f64) -> f64 {
    (peak.max(18.) / 33.8).min(width / 64.)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Wait,
    Enter,
    Drive,
    Dump,
    Exit,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Manual,
    Storm,
    Timer,
}
#[derive(Clone, Copy, Debug)]
pub struct Route {
    pub dir: f64,
    pub scale: f64,
    pub delay: f64,
    pub speed: f64,
    pub full_pass: bool,
    pub lead_in: f64,
    pub span: usize,
}
#[derive(Clone, Debug, Serialize)]
pub struct Plow {
    pub id: u64,
    pub roof: u64,
    pub span: usize,
    pub dir: f64,
    pub s: f64,
    pub delay: f64,
    pub phase: Phase,
    pub t: f64,
    pub time: f64,
    pub speed: f64,
    pub vmax: f64,
    pub active: bool,
    pub wheel_rot: f64,
    pub pop: f64,
    pub hop: f64,
    smoke: f64,
    spray: f64,
    pub done: bool,
    pub abort: bool,
    pub seed: f64,
    pub load: f64,
    pub tilt: f64,
    pub start: f64,
    pub end: f64,
    pub front: f64,
    pub rear: f64,
    pub from_step: bool,
    enter_moving: bool,
    pub into_step: bool,
    pub check_again: bool,
}
impl Plow {
    fn create(id: u64, r: &mut Roof, route: Route, p: &mut Particles) -> Self {
        let Route {
            dir,
            scale: s,
            delay,
            speed,
            full_pass,
            lead_in,
            span,
        } = route;
        let seg = r.spans[span];
        let margin = (r.radius * 0.6).max(3.);
        let start = if dir > 0. { seg.start } else { seg.end };
        let end = if dir > 0. { seg.end } else { seg.start }
            - dir * if r.dock.is_some() { 0.5 * s } else { 0.5 };
        let from_step = seg.on_dock || start > 0. && start < r.w;
        let into_step = r.dock.is_some() && !seg.on_dock && !from_step;
        let front = if from_step {
            start
        } else {
            start
                + dir
                    * if full_pass {
                        -lead_in
                    } else {
                        margin + LEN * s
                    }
        };
        let rear = if from_step {
            start
        } else {
            front - dir * LEN * s
        };
        let car = Self {
            id,
            roof: r.id,
            span,
            dir,
            s,
            delay,
            phase: Phase::Wait,
            t: 0.,
            time: 0.,
            speed: 0.,
            vmax: speed,
            active: false,
            wheel_rot: 0.,
            pop: 0.,
            hop: 0.,
            smoke: 0.,
            spray: 0.,
            done: false,
            abort: false,
            seed: p.rng.unit() * 100.,
            load: 0.,
            tilt: 0.,
            start,
            end,
            front,
            rear,
            from_step,
            enter_moving: from_step || full_pass,
            into_step,
            check_again: false,
        };
        r.spans[span].plow = Some(car.wall());
        car
    }
    fn wall(&self) -> Wall {
        Wall {
            id: self.id,
            active: self.active,
            rear: self.rear,
            front: self.front,
        }
    }
    fn owns(&self, r: &Roof) -> bool {
        self.roof == r.id
            && r.spans
                .get(self.span)
                .and_then(|s| s.plow)
                .is_some_and(|w| w.id == self.id)
    }
    pub fn blade_h(&self) -> f64 {
        22. * self.s
    }
    pub fn heap_cap(&self) -> f64 {
        self.blade_h() * 1.12
    }
    pub fn heap_reach(&self) -> f64 {
        4. * CELL + 2.
    }
    pub fn sweeping(&self) -> bool {
        self.phase == Phase::Drive || self.enter_moving && self.phase == Phase::Enter
    }
    pub fn world(&self, r: &Roof, dx: f64, dy: f64) -> Point {
        let span = r.spans[self.span];
        let base = if r.ground() { r.base(span.start) } else { r.y };
        Point::new(
            r.x + self.front + self.dir * (dx - FRONT) * self.s,
            base + (dy - 34.) * self.s,
        )
    }
    pub fn bob(&self) -> f64 {
        let moving = if self.phase == Phase::Drive {
            (self.speed / 60.).min(1.)
        } else {
            0.3
        };
        ((self.time * 17. + self.seed).sin() * 0.28
            + (self.time * 29. + self.seed * 2.).sin() * 0.14)
            * self.s.min(1.)
            * moving
            + if self.load > 30. {
                (self.time * 83. + self.seed).sin() * 0.175 * self.s.min(1.)
            } else {
                0.
            }
    }
    pub fn bounds(&self, r: &Roof, blade: bool) -> Rect {
        let c = self.world(r, 32., 18.);
        let (sin, cos) = self.tilt.sin_cos();
        let scale = self.s;
        let bob = self.bob();
        let (xs, ys) = if blade {
            ([56.6, FRONT], [12., 34.])
        } else {
            ([0., 64.], [0., 36.])
        };
        let (mut left, mut top, mut right, mut bottom) = (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        for x in xs {
            for y in ys {
                let dx = (x - 32.) * scale * self.dir;
                let dy = (y - 18.) * scale;
                let px = c.x + dx * cos - dy * sin;
                let py = c.y + bob + dx * sin + dy * cos;
                left = left.min(px);
                right = right.max(px);
                top = top.min(py);
                bottom = bottom.max(py);
            }
        }
        if !blade {
            let span = r.spans[self.span];
            left = left.clamp(r.x + span.start, r.x + span.end);
            right = right.clamp(r.x + span.start, r.x + span.end);
        }
        Rect::edges(left, top, right, bottom)
    }
    pub fn blocker(&self, l: &Ledges) -> Option<Rect> {
        if !self.active || self.done {
            return None;
        }
        let r = l.roof(self.roof).filter(|r| self.owns(r))?;
        let body = self.bounds(r, false);
        body.valid().then_some(body)
    }
    fn burst(&self, r: &Roof, p: &mut Particles, big: bool) {
        let point = self.world(r, if big { 33. } else { FRONT }, 20.);
        let (x, y, z) = (point.x, point.y, r.depth);
        p.powder(
            x,
            y,
            0.,
            -30.,
            if big { 170. } else { 120. } * self.s.sqrt(),
            if big { 26 } else { 16 },
            z,
            self.s.max(1.),
        );
        for _ in 0..9 {
            let a = p.rng.unit() * PI * 2.;
            let v = 60. + p.rng.unit() * 140.;
            let size = (5. + p.rng.unit() * 7.) * (self.s * 0.8).max(1.);
            let life = 0.45 + p.rng.unit() * 0.4;
            p.spark(x, y, a.cos() * v, a.sin() * v - 40., size, life, z);
        }
    }
    fn exhaust(&mut self, r: &Roof, dt: f64, p: &mut Particles, rate: f64) {
        self.smoke -= dt * rate;
        if self.smoke > 0. {
            return;
        }
        self.smoke = 0.11 + p.rng.unit() * 0.08;
        let a = self.world(r, 26.3, 0.2);
        let span = r.spans[self.span];
        if a.x < r.x + span.start || a.x > r.x + span.end {
            return;
        }
        let vx = -self.dir * (14. + p.rng.unit() * 16.);
        let vy = -30. - p.rng.unit() * 18.;
        p.smoke(a.x, a.y, vx, vy, 2.6 * self.s, r.depth);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn eject(
        &self,
        r: &mut Roof,
        p: &mut Particles,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        mass: f64,
        z: f64,
    ) {
        let seg = r.spans[self.span];
        if seg.on_dock {
            let i = usize::from(self.dir >= 0.);
            if let Some(rim) = r.rim
                && (x - r.x - rim.sides[i].edge) * self.dir > 0.
            {
                r.shed(i, mass)
            }
            p.powder(
                x,
                y,
                vx * 0.3,
                vy * 0.5,
                65.,
                (mass / 14.).ceil().min(5.) as usize,
                z,
                self.s,
            );
        } else if self.into_step {
            let edge = r.x + if self.dir > 0. { seg.end } else { seg.start };
            let wall = (edge - x) * self.dir < 3.;
            p.powder(
                if wall { edge - self.dir * 3. } else { x },
                y,
                if wall { 0. } else { vx },
                vy,
                90.,
                (mass / 10.).ceil().min(8.) as usize,
                z,
                self.s,
            );
        } else {
            p.clump(x, y, vx, vy, mass, z)
        }
    }
    fn advance(&mut self, r: &mut Roof, nf: f64, p: &mut Particles, dt: f64, dumping: bool) {
        let seg = r.spans[self.span];
        let (dir, s) = (self.dir, self.s);
        self.front = nf;
        self.rear = nf - dir * LEN * s;
        let mut m = 0.;
        for i in seg.columns(self.rear.min(nf), self.rear.max(nf)) {
            m += r.h[i] as f64 * CELL;
            r.h[i] = 0.;
        }
        let edge = if dir > 0. { seg.end } else { seg.start };
        let edge_y = r.base(if r.dock.is_some() { seg.start } else { edge });
        if m > 0.01 {
            if (edge - nf) * dir < 5. * CELL || dumping {
                let vy = -70. - p.rng.unit() * 60.;
                self.eject(
                    r,
                    p,
                    r.x + edge + dir * 2.,
                    edge_y - self.blade_h().min(4. + m.sqrt() * 0.6),
                    dir * (self.speed * 0.9 + 70.),
                    vy,
                    m,
                    0.,
                );
            } else {
                for k in 1..=4 {
                    let j = ((nf + dir * k as f64 * CELL) / CELL + 0.5).floor() as isize;
                    if j >= seg.first as isize && j < seg.limit as isize {
                        let j = j as usize;
                        r.h[j] = (r.h[j] as f64 + (m / CELL) * ((5 - k) as f64 / 10.)) as f32;
                    }
                }
            }
        }
        if dumping {
            let reach = self.heap_reach();
            let (a, b) = if dir > 0. {
                (seg.end - reach, seg.end)
            } else {
                (seg.start, seg.start + reach)
            };
            let frac = 1. - (-dt * 7.).exp();
            let mut mm = 0.;
            for j in seg.columns(a, b) {
                let h = r.h[j] as f64;
                let take = h * frac;
                r.h[j] = (h - take) as f32;
                mm += take * CELL;
            }
            if mm > 0.3 {
                let vx = dir * (60. + p.rng.unit() * 60.);
                let vy = -40. - p.rng.unit() * 50.;
                self.eject(r, p, r.x + edge + dir * 2., edge_y - 3., vx, vy, mm, 0.);
            }
        }
        let cap = self.heap_cap();
        let zone = self.heap_reach();
        let (a, b) = if dir > 0. {
            (nf, nf + zone)
        } else {
            (nf - zone, nf)
        };
        let (mut load, mut excess, mut leaked) = (0., 0., 0.);
        let leak = 1. - (-dt * 0.22).exp();
        for j in seg.columns(a, b) {
            if r.h[j] as f64 > cap {
                excess += (r.h[j] as f64 - cap) * CELL;
                r.h[j] = cap as f32;
            }
            let h = r.h[j] as f64;
            let amount = h * leak;
            r.h[j] = (h - amount) as f32;
            leaked += amount * CELL;
            load += r.h[j] as f64 * CELL;
        }
        self.load = load;
        let bt = self.world(r, FRONT, 14.);
        if excess > 0.5 {
            let vx = dir * (self.speed * 1.3 + 40. + p.rng.unit() * 90.);
            let vy = -150. - p.rng.unit() * 170.;
            self.eject(r, p, bt.x + dir * 3., bt.y - 2., vx, vy, excess, r.depth);
        }
        self.spray -= dt * (8. + load * 0.06 * (self.speed / 120.)).min(70.);
        if load > 4. {
            while self.spray < 0. {
                self.spray += 1.;
                let vy = -110. - p.rng.unit() * 80.;
                p.powder(
                    bt.x + dir * 2.,
                    bt.y,
                    dir * (self.speed * 0.8 + 40.),
                    vy,
                    60.,
                    1,
                    r.depth,
                    s.max(0.9),
                );
            }
        }
        if leaked > 3. && p.rng.unit() < 0.5 {
            p.powder(
                bt.x,
                bt.y + self.blade_h() * 0.4,
                dir * 30.,
                -60.,
                40.,
                1,
                r.depth,
                s.max(0.9),
            );
        }
    }
    fn integrate(&mut self, r: &mut Roof, dt: f64, p: &mut Particles) {
        self.time += dt;
        if self.abort && self.phase != Phase::Exit {
            self.phase = Phase::Exit;
            self.t = 0.35;
        }
        match self.phase {
            Phase::Wait => {
                self.t += dt;
                if self.t >= self.delay {
                    self.phase = Phase::Enter;
                    self.t = 0.;
                    self.active = true;
                    self.pop = 1.;
                    self.burst(r, p, false);
                }
            }
            Phase::Enter => {
                self.t += dt;
                let k = (self.t / 0.55).clamp(0., 1.);
                if self.enter_moving {
                    // 车从路线起点驶入。裁剪车身而不缩小铲刃，整趟共用同一个前缘。
                    self.speed = self.vmax.min(r.spans[self.span].width() / 0.8) * k;
                    let distance = self.speed * dt;
                    self.advance(r, self.front + self.dir * distance, p, dt, false);
                    self.wheel_rot += distance / (6. * self.s);
                }
                self.exhaust(r, dt, p, 2.2);
                if k >= 1. {
                    self.phase = Phase::Drive;
                    self.t = 0.;
                    self.pop = 1.;
                    self.hop = 0.;
                }
            }
            Phase::Drive => {
                self.t += dt;
                let target = self.vmax / (1. + self.load / (900. * self.s * self.s));
                let prev = self.speed;
                self.speed += (target - self.speed) * (1. - (-dt * 2.6).exp());
                self.tilt += ((self.speed - prev) / dt.max(1e-3) * -0.00035 * self.dir - self.tilt)
                    * (1. - (-dt * 8.).exp());
                self.tilt = self.tilt.clamp(-0.012 / self.s, 0.012 / self.s);
                let nf = self.front + self.dir * self.speed * dt;
                let reached = (nf - self.end) * self.dir >= 0.;
                self.advance(r, if reached { self.end } else { nf }, p, dt, false);
                self.wheel_rot += self.speed * dt / (6. * self.s);
                self.exhaust(r, dt, p, 1.);
                if reached {
                    self.phase = Phase::Dump;
                    self.t = 0.;
                }
            }
            Phase::Dump => {
                self.t += dt;
                self.speed *= (-dt * 6.).exp();
                self.advance(r, self.end, p, dt, true);
                self.tilt *= (-dt * 6.).exp();
                self.exhaust(r, dt, p, 1.6);
                if self.t > 0.85 || self.load < 2. && self.t > 0.35 {
                    self.phase = Phase::Exit;
                    self.t = 0.;
                }
            }
            Phase::Exit => {
                if self.t == 0. {
                    self.burst(r, p, true);
                }
                self.t += dt;
                let k = (self.t / 0.38).clamp(0., 1.);
                self.pop = 1. - k * k * (3. - 2. * k);
                if k >= 1. {
                    self.done = true;
                    self.active = false;
                    self.pop = 0.;
                }
            }
        }
    }
    fn update(&mut self, l: &mut Ledges, dt: f64, p: &mut Particles, play: &mut Play) {
        if self.done {
            return;
        }
        let Some(r) = l.roof_mut(self.roof).filter(|r| self.owns(r)) else {
            self.abort = true;
            self.done = true;
            self.active = false;
            self.pop = 0.;
            return;
        };
        let before = (!self.abort && self.sweeping() && play.has_plow_target(r, Some(self.span)))
            .then(|| self.bounds(r, true));
        self.integrate(r, dt, p);
        r.spans[self.span].plow = (!self.done).then(|| self.wall());
        if let Some(a) = before {
            let b = self.bounds(r, true);
            let blade = Rect::edges(
                a.x.min(b.x),
                a.y.min(b.y),
                a.right().max(b.right()),
                a.bottom().max(b.bottom()),
            );
            play.collide(r, self.span, blade, self.dir, p);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Fleet {
    pub cars: Vec<Plow>,
    serial: u64,
}
impl Fleet {
    pub fn dispatch(&mut self, r: &mut Roof, route: Route, p: &mut Particles) -> Option<u64> {
        if r.spans.get(route.span)?.plow.is_some() {
            return None;
        }
        self.serial += 1;
        self.cars.push(Plow::create(self.serial, r, route, p));
        Some(self.serial)
    }
    fn visible(l: &Ledges, r: &Roof) -> bool {
        (0..12)
            .filter(|&i| {
                let x = r.x + r.w * (i as f64 + 0.5) / 12.;
                x >= 0. && x <= l.area.w && !l.occluded(x, r.y - 2., r.z)
            })
            .count()
            > 3
    }
    fn pick_dir(l: &Ledges, r: &Roof, p: &mut Particles) -> f64 {
        let blocked = |dir: f64| {
            let x = r.x + if dir > 0. { r.w + 10. } else { -10. };
            l.list.iter().any(|o| {
                o.id != r.id
                    && o.y > r.y + 4.
                    && x >= o.x
                    && x <= o.x + o.w
                    && !l.occluded(x, o.y - 2., o.z)
            })
        };
        let left = blocked(-1.);
        let right = blocked(1.);
        if left == right {
            p.rng.sign()
        } else if left {
            1.
        } else {
            -1.
        }
    }
    pub fn trigger(
        &mut self,
        l: &mut Ledges,
        play: &Play,
        companion: Option<f64>,
        reason: Reason,
        p: &mut Particles,
    ) {
        let force = reason != Reason::Timer;
        if force {
            for c in &mut self.cars {
                if l.roof(c.roof)
                    .is_some_and(|r| play.has_plow_target(r, Some(c.span)))
                {
                    c.check_again = true;
                }
            }
        }
        let mut candidates = l
            .list
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let target = play.has_plow_target(r, None);
                (r.spans[0].plow.is_none()
                    && (force && target
                        || r.max_h >= 2.5
                            && r.w > 150.
                            && (force || r.mass > 60.)
                            && Self::visible(l, r)))
                .then_some((!target, r.z, i))
            })
            .collect::<Vec<_>>();
        candidates.sort();
        let mut delay = 0.15;
        for (_, _, i) in candidates.into_iter().take(8) {
            let r = &l.list[i];
            let scale = route_scale(span_snow(r, r.spans[0]).1, r.w);
            let dir = Self::pick_dir(l, r, p);
            self.dispatch(
                &mut l.list[i],
                Route {
                    dir,
                    scale,
                    delay,
                    speed: 120. + 45. * scale,
                    full_pass: true,
                    lead_in: 0.,
                    span: 0,
                },
                p,
            );
            delay += p.rng.between(0.35, 0.7);
        }
        let g = &mut l.ground;
        let manual = if g.dock.is_some() {
            reason == Reason::Manual
        } else {
            force
        };
        for i in 0..g.spans.len() {
            let seg = g.spans[i];
            if seg.plow.is_some() {
                continue;
            }
            let width = seg.width();
            let target = play.has_plow_target(g, Some(i));
            if width < 144. && (!target || width < 35.) {
                continue;
            }
            let (mass, peak) = span_snow(g, seg);
            if manual && g.dock.is_some() && !target && mass == 0.
                || !manual && mass <= 400. * width / g.w
            {
                continue;
            }
            let scale = route_scale(peak, width);
            let lx = companion.unwrap_or(0.);
            let local = companion.is_some() && g.span_index(lx) == i;
            let mut dir = p.rng.sign();
            if g.dock.is_some() && local {
                dir = if seg.on_dock {
                    if lx < (seg.start + seg.end) / 2. {
                        -1.
                    } else {
                        1.
                    }
                } else if seg.start == 0. {
                    1.
                } else {
                    -1.
                };
            }
            let distance = if dir > 0. {
                lx - seg.start
            } else {
                seg.end - lx
            };
            let near = local && distance < 65. * scale + 80.;
            self.dispatch(
                g,
                Route {
                    dir,
                    scale,
                    delay: if target { 0.15 } else { delay + 0.2 },
                    speed: 170. + 45. * scale.sqrt(),
                    full_pass: true,
                    lead_in: if near { (145. - distance).max(0.) } else { 0. },
                    span: i,
                },
                p,
            );
        }
    }
    pub fn update(&mut self, l: &mut Ledges, dt: f64, p: &mut Particles, play: &mut Play) {
        for c in &mut self.cars {
            c.update(l, dt, p, play)
        }
    }
    pub fn retry(&mut self, l: &mut Ledges, play: &Play, p: &mut Particles) {
        if !self.cars.iter().any(|c| c.done) {
            return;
        }
        self.cars.retain_mut(|c| {
            if !c.done {
                return true;
            }
            if !c.check_again || c.abort {
                return false;
            }
            let Some(r) = l.roof_mut(c.roof) else {
                return false;
            };
            if r.spans.get(c.span).is_none_or(|s| s.plow.is_some())
                || !play.has_plow_target(r, Some(c.span))
            {
                return false;
            }
            self.serial += 1;
            let seg = r.spans[c.span];
            let scale = route_scale(span_snow(r, seg).1, seg.width());
            *c = Plow::create(
                self.serial,
                r,
                Route {
                    dir: -c.dir,
                    scale,
                    delay: 0.15,
                    speed: if r.ground() {
                        170. + 45. * scale.sqrt()
                    } else {
                        120. + 45. * scale
                    },
                    full_pass: true,
                    lead_in: 0.,
                    span: c.span,
                },
                p,
            );
            true
        });
    }
    pub fn busy(&self, g: &Roof, lx: f64) -> bool {
        self.cars
            .iter()
            .any(|c| c.roof != GROUND || c.span == g.span_index(lx))
    }
    pub fn at(&self, g: &Roof, lx: f64) -> Option<&Plow> {
        let wall = g.span(lx).plow?;
        self.cars.iter().find(|c| c.id == wall.id)
    }
}
fn span_snow(g: &Roof, seg: Span) -> (f64, f64) {
    let mut mass = 0.;
    let mut peak = 0_f64;
    for &h in &g.h[seg.first..seg.limit] {
        mass += h as f64 * CELL;
        peak = peak.max(h as f64);
    }
    (mass, peak)
}
