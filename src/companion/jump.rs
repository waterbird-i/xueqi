use super::{
    Companion,
    motion::{Pose, ramp, wave},
};
use crate::{
    particles::Particles,
    play::Play,
    snow::{GROUND, Roof, Step},
};
use serde::Serialize;

const PREP: f64 = 0.19;
const LAND: f64 = 0.26;
const GRAVITY: f64 = 1340.;
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Route {
    pub dock: Option<Step>,
    pub width: f64,
    pub edge: f64,
    pub up: bool,
    pub from: f64,
    pub to: f64,
}
impl Route {
    fn matches(&self, g: &Roof) -> bool {
        self.dock == g.dock && self.width == g.w
    }
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Jump {
    pub route: Route,
    pub start: f64,
    pub arc: f64,
    pub duration: f64,
    pub t: f64,
    pub u: f64,
    pub y: Option<f64>,
}
pub fn safe_foot(g: &Roof, mut x: f64) -> f64 {
    if let Some(d) = g.dock {
        if x < d.start && d.start >= 68. {
            x = x.min(d.start - 34.);
        } else if x >= d.end && g.w - d.end >= 68. {
            x = x.max(d.end + 34.);
        } else if d.end - d.start >= 68. {
            x = x.clamp(d.start + 34., d.end - 34.);
        }
    }
    x.min(g.w - 34.).max(34.)
}
pub fn drag_floor(g: &Roof, x: f64) -> f64 {
    let floor = g.crust(x);
    let Some(rim) = g.rim.filter(|_| !g.span(x).on_dock) else {
        return floor;
    };
    let step = g.dock.unwrap();
    let edge = if x < step.start { step.start } else { step.end };
    let t = ((x - edge).abs() / 26.).min(1.);
    floor + (rim.base(g.y, edge) - floor) * (1. - t).powi(2)
}
fn clear(g: &Roof, x: f64, play: &Play) -> bool {
    let span = g.span(x);
    span.plow.is_none()
        && x >= span.start + 34.
        && x <= span.end - 34.
        && (g.crust(x - 9.) - g.crust(x + 9.)).abs() <= 10.
        && !play
            .stacks
            .iter()
            .any(|s| s.roof == GROUND && s.fall.is_none() && (s.lx - x).abs() < 32. + s.balls[0].r)
}
impl Companion {
    pub fn dock_route(&self, g: &Roof, play: &Play) -> Option<Route> {
        let rim = g.rim?;
        if self.bird() || self.time < self.cross_after || play.drag.is_some() {
            return None;
        }
        let up = !g.span(self.lx).on_dock;
        let [left, right] = rim.sides;
        let side = if self.lx - left.edge < right.edge - self.lx {
            left
        } else {
            right
        };
        let (edge, dir) = (side.edge, side.dir);
        let room = if dir < 0. { edge } else { g.w - edge };
        let lo = edge + dir * (room - 34.).min(57. - g.dock?.drop * 0.24);
        let hi = edge - dir * (rim.radius + 16.).max(41.);
        let (from, to) = if up { (lo, hi) } else { (hi, lo) };
        if (lo - edge) * dir < 52.
            || (self.lx - from).abs() > 74.
            || !g.span(hi).on_dock
            || !clear(g, lo, play)
            || !clear(g, hi, play)
            || g.crust(lo) - g.crust(hi) < 8.
        {
            return None;
        }
        Some(Route {
            dock: g.dock,
            width: g.w,
            edge,
            up,
            from,
            to,
        })
    }
    pub fn take_off(&mut self, g: &Roof, route: Route, play: &Play) {
        if !route.matches(g)
            || self.busy()
            || play.drag.is_some()
            || !clear(g, route.from, play)
            || !clear(g, route.to, play)
        {
            return;
        }
        let Route {
            from, to, edge, up, ..
        } = route;
        let start = g.crust(from);
        let end = g.crust(to);
        let upper = start.min(end);
        let peak = upper - 34.;
        let cross = (edge - from) / (to - from);
        let u = cross + (if up { -1. } else { 1. }) * 22. / (to - from).abs();
        let clearance = (mix(start, end, u) - upper + 11.) / (u * (1. - u));
        let arc = clearance.max(((start - peak).sqrt() + (end - peak).sqrt()).powi(2));
        if start - (arc + start - end).powi(2) / (4. * arc) < 70. {
            return;
        }
        self.events.reset();
        self.dir = (to - from).signum();
        self.jump = Some(Jump {
            route,
            start,
            arc,
            duration: (2. * arc / GRAVITY).sqrt(),
            t: -PREP,
            u: 0.,
            y: None,
        });
    }
    pub fn jump_step(&mut self, g: &Roof, dt: f64, p: &mut Particles) {
        let Some(mut a) = self.jump.take() else {
            return;
        };
        if !a.route.matches(g) {
            let Some(y) = a.y else { return };
            a.route.dock = g.dock;
            a.route.width = g.w;
            a.route.from = self.lx;
            a.route.to = safe_foot(g, self.lx);
            a.start = y;
            a.t = 0.;
            let delta = g.crust(a.route.to) - a.start;
            a.duration = (2. * delta.abs() / GRAVITY).sqrt().max(0.18);
            a.arc = delta.max(0.);
        }
        let prev = a.t;
        a.t += dt;
        if a.t < 0. {
            if g.span(a.route.from).plow.is_none() && g.span(a.route.to).plow.is_none() {
                self.jump = Some(a);
            }
            return;
        }
        let dust = |p: &mut Particles, lx: f64, n| {
            p.powder(g.x + lx, g.crust(lx) - 1., 0., -35., 55., n, 0., 1.2)
        };
        if prev < 0. {
            dust(p, self.lx, 5);
        }
        a.u = (a.t / a.duration).min(1.);
        self.lx = mix(a.route.from, a.route.to, a.u);
        self.goal = self.lx;
        a.y = Some(mix(a.start, g.crust(a.route.to), a.u) - a.arc * a.u * (1. - a.u));
        if a.u < 1. {
            self.jump = Some(a);
            return;
        }
        a.y = None;
        if prev < a.duration {
            dust(p, self.lx, 9);
            self.cross_after = self.time + 20.;
            self.walk_at = self.walk_at.max(self.time + 4.);
        }
        if a.t < a.duration + LAND && g.span(self.lx).plow.is_none() {
            self.jump = Some(a);
        }
    }
}
impl Jump {
    pub fn pose(self, d: &Companion, g: &Roof) -> Pose {
        let Self { t, u, duration, .. } = self;
        let mut p = Pose::idle(0.);
        let lift = wave(u);
        let press = wave((t + PREP) / PREP) + wave((t - duration) / LAND);
        p.clock = Some(t);
        p.squish = 0.105 * press - 0.025 * lift;
        p.y = 14. * press - 2. * lift;
        p.tilt = 0.12 * press + 0.09 * lift;
        p.tip_x = -11. * lift;
        p.tip_y += 8. * press - 3. * lift;
        p.look = 5. * lift;
        p.down = Some(if self.route.up { -6. } else { 6. } * lift);
        p.blink = t > duration && press > 0.7;
        p.air = 50. * lift;
        for f in &mut p.feet {
            f.stance = u == 0. || u == 1.;
            f.x += f.side * 8. * lift;
            f.y -= if f.side > 0. { 19. } else { 10. } * lift;
            f.angle = -f.side * 0.3 * lift;
            f.knee = f.side * (3. * press + 4. * lift);
        }
        if u > 0. && u < 1. {
            p.shadow_y = g.crust(d.lx);
            p.air = p.air.max(50. * ramp(p.shadow_y - d.y(g), 8., 65.));
            p
        } else {
            p.grounded(g, d.lx, d.dir, d.y(g))
        }
    }
}
