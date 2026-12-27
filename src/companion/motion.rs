//! 200×200 设计坐标，右为正，鞋底 y=0。动作模块计算骨架和挂球点，画笔按姿势绘制。
use super::jump::Route;
use crate::{geometry::Point, random::Random, snow::Roof};
use serde::Serialize;
use std::f64::consts::{PI, TAU};

pub const SCALE: f64 = 0.345;
pub const RELEASE: [f64; 3] = [1.46, 1.41, 1.46];
pub const PERIOD: [f64; 3] = [2. / 3., 1., 2. / 3.];
const STRIDES: [f64; 3] = [18., 24., 36. / SCALE / 1.5];
pub fn unit(n: f64) -> f64 {
    n.clamp(0., 1.)
}
pub fn smooth(n: f64) -> f64 {
    let u = unit(n);
    u * u * (3. - 2. * u)
}
pub fn ramp(x: f64, a: f64, b: f64) -> f64 {
    smooth((x - a) / (b - a))
}
pub fn wave(n: f64) -> f64 {
    (PI * unit(n)).sin()
}
fn modulo(x: f64, n: f64) -> f64 {
    ((x % n) + n) % n
}
pub(super) fn window(t: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    ramp(t, a, b) - ramp(t, c, d)
}
#[derive(Clone, Debug, Default)]
pub struct ShuffleBag<const N: usize> {
    items: Vec<usize>,
    last: Option<usize>,
}
pub type Bag = ShuffleBag<3>;
impl<const N: usize> ShuffleBag<N> {
    pub fn pick(&mut self, rng: &mut Random) -> usize {
        const { assert!(N >= 2) };
        if self.items.is_empty() {
            self.items.extend(0..N);
            if let Some(i) = self.last {
                self.items.swap(i, N - 1);
            }
        }
        let count = if self.items.len() == N && self.last.is_some() {
            N - 1
        } else {
            self.items.len()
        };
        let i = if count == 1 {
            0
        } else {
            (rng.unit() * count as f64) as usize
        };
        let kind = self.items.remove(i);
        self.last = Some(kind);
        kind
    }
}
/// Damped displacement of the torso relative to planted feet, in logical pixels.
/// Position is positive downward. The analytic step stays stable on missed frames.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Cushion {
    offset: f64,
    speed: f64,
    descent: f64,
}
impl Cushion {
    pub(super) fn advance(&mut self, dt: f64, rise: f64, landed: bool) {
        // x'' + 38x' + 761x = 0, followed by the measured floor displacement.
        let (sin, cos) = (20. * dt).sin_cos();
        let decay = (-19. * dt).exp();
        let b = (self.speed + 19. * self.offset) / 20.;
        self.speed = decay * (self.speed * cos - (19. * b + 20. * self.offset) * sin);
        self.offset = decay * (self.offset * cos + b * sin);
        if rise > 0. {
            self.descent = 0.;
            self.offset += rise * 0.105;
        } else if rise < 0. {
            self.descent = (self.descent - rise).min(48.);
            self.offset += rise * 0.045;
        }
        if landed && self.descent > 0. {
            // One compression when downward support comes to rest, not one per sample.
            self.speed += self.descent * 2.85;
            self.descent = 0.;
        }
        self.offset = self.offset.clamp(-1.45, 2.85);
        self.speed = self.speed.clamp(-105., 145.);
        if self.offset.abs() < 0.012 && self.speed.abs() < 0.4 {
            self.offset = 0.;
            self.speed = 0.;
        }
    }
    pub(super) fn active(&self) -> bool {
        self.offset != 0. || self.speed != 0.
    }
    pub(super) fn apply(self, mut pose: Pose) -> Pose {
        if !self.active() {
            return pose;
        }
        let bend = self.offset / SCALE;
        pose.y += bend;
        if let Some(flake) = &mut pose.flake {
            flake.y += bend;
        }
        if pose.original.is_none() {
            pose.squish += bend * 0.004;
            pose.tip_y += bend * 0.27;
            for f in &mut pose.feet {
                f.knee += f.side * bend.max(0.) * 0.76;
            }
        }
        pose
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Foot {
    pub side: f64,
    /// Horizontal offset of the shoe from the ankle in the rotated foot frame.
    #[serde(rename = "toeShift")]
    pub toe_shift: f64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub angle: f64,
    pub knee: f64,
    pub stance: bool,
}
impl Foot {
    pub fn shoe(&self, x: f64, y: f64) -> Point {
        let dx = self.toe_shift
            + self.side
                * if x > 10. {
                    10. + (x - 10.) * self.width
                } else {
                    x
                };
        let (s, c) = self.angle.sin_cos();
        Point::new(self.x + dx * c - y * s, self.y + dx * s + y * c)
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub tilt: f64,
    pub squish: f64,
    pub look: f64,
    // 普通步态没有这个字段。画笔用字段存在性区分低头时的嘴角补偿。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub down: Option<f64>,
    pub tip_x: f64,
    pub tip_y: f64,
    pub blink: bool,
    pub feet: [Foot; 2],
    pub air: f64,
    pub shadow_y: f64,
    pub clock: Option<f64>,
    pub hum: bool,
    pub spark: f64,
    pub dust: f64,
    pub proud: bool,
    pub startle: bool,
    pub bang: f64,
    pub stars: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yaw: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub puff: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flake: Option<super::idle::Snowflake>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<super::clips::Frame>,
}
impl Pose {
    pub fn idle(t: f64) -> Self {
        let feet = [-1., 1.].map(|side| Foot {
            side,
            x: side * 11.,
            y: -22.,
            width: 1.,
            stance: true,
            ..Default::default()
        });
        Self {
            feet,
            tip_y: -62.,
            blink: t > 2.84 && t < 2.95,
            dust: -1.,
            stars: -1.,
            ..Default::default()
        }
    }
    fn relaxed(t: f64) -> Self {
        Self {
            clock: Some(t),
            y: 1.85 * (t * 4.).sin(),
            tip_x: 1.8 * (t * 5.15).sin(),
            tilt: 0.013 * (t * 3.7).sin(),
            ..Self::idle(0.)
        }
    }
    pub fn local(&self, x: f64, y: f64) -> Point {
        let dx = x * (1. + self.squish * 0.48);
        let dy = y * (1. - self.squish);
        let (s, c) = self.tilt.sin_cos();
        Point::new(self.x + dx * c - dy * s, self.y - 96. + dx * s + dy * c)
    }
    pub fn grounded(mut self, g: &Roof, lx: f64, dir: f64, y: f64) -> Self {
        let base = g.base(lx);
        let mut height = 0.;
        for f in &mut self.feet {
            let x = lx + dir * (f.x + f.toe_shift + f.side * 4.5) * SCALE;
            let dy = if g.base(x) == base {
                (g.crust(x) - y) / SCALE
            } else {
                0.
            };
            f.y += dy;
            height += dy / 2.;
        }
        self.y += height;
        if let Some(flake) = &mut self.flake {
            flake.y += height;
        }
        self.shadow_y = y + height * SCALE;
        self
    }
    pub fn play(kind: Option<usize>, s: f64) -> Self {
        let mut p = Self::idle(s);
        let load = ramp(s, 0.16, 0.64);
        let release = ramp(s, 1.18, 1.46);
        let rest = ramp(s, 1.48, 1.98);
        let bend = load - ramp(s, 0.65, 0.94);
        let wind = ramp(s, 0.74, 1.14) - release;
        let hit = release - rest;
        p.y = 9. * bend + 4. * wind - 7. * hit;
        p.x = 6. * bend - 6. * wind + 6. * hit;
        p.tilt = 0.14 * bend - 0.11 * wind + 0.11 * hit;
        p.look = 4. * ramp(s, 0., 0.24) * (1. - ramp(s, 1.75, 2.12));
        p.blink = s > 1.28 && s < 1.44;
        let f = &mut p.feet[1];
        match kind {
            Some(0) => {
                let hook = window(s, 0.3, 0.78, 1.48, 1.94);
                p.x -= 10. * hook;
                p.tilt -= 0.12 * hook;
                f.x += 13. * hook + 16. * hit;
                f.y -= 5. * hook + 14. * hit;
                f.angle = -0.13 * hook - 0.47 * hit;
                f.knee = 3. * hook;
                f.stance = hook == 0. && hit == 0.;
            }
            Some(1) => {
                let kick = window(s, 0.29, 0.63, 0.65, 1.08);
                f.x += 20. * kick;
                f.y -= 12. * kick;
                f.angle = -0.42 * kick;
                f.knee = 4. * kick;
                f.stance = kick == 0.;
                p.x += 7. * hit;
                p.tilt += 0.09 * hit;
                p.y -= 3. * hit;
                p.y -= 5. * kick;
                p.x -= 4. * kick;
            }
            _ => {
                p.tilt = 0.12 * bend - 0.22 * wind + 0.17 * hit;
                p.tip_x = -13. * wind + 16. * hit;
                p.tip_y += 6. * wind - 6. * hit;
            }
        }
        p.clock = Some(s);
        if kind == Some(2) {
            p.spark = window(s, 0.26, 0.41, 1.35, 1.46);
        }
        p
    }
    pub fn contact(&self, kind: usize, s: f64, ball: Point, r: f64) -> Point {
        let dr = r - 16.;
        match kind {
            0 => {
                let u = ramp(s, 0.3, 0.78);
                let toe = self.feet[1].shoe(27., -21. - dr);
                Point::new(
                    ball.x + (toe.x - ball.x) * u + 8. * wave(u),
                    ball.y + (toe.y - ball.y) * u,
                )
            }
            1 => {
                let up = unit((s - 0.54) / 0.87);
                let head = self.local(32., -54. - dr);
                Point::new(
                    ball.x + 55. * wave((s - 0.46) / 0.54).powf(1.6) + (head.x - ball.x) * up,
                    ball.y - 23. * ramp(s, 0.3, 0.54) + (head.y - ball.y + 23.) * up
                        - 4. * 66. * up * (1. - up),
                )
            }
            _ => {
                let up = ramp(s, 0.26, 1.05);
                let tip = self.local(self.tip_x, self.tip_y - 22. - dr);
                Point::new(
                    ball.x + (tip.x - ball.x) * up + 85. * wave(up),
                    ball.y + (tip.y - ball.y) * up - 22. * wave(up),
                )
            }
        }
    }
    pub fn dodge(t: f64, ready: f64, u: f64, land: f64) -> Self {
        let mut p = Self::relaxed(t);
        let air = 4. * u * (1. - u);
        let notice = ramp(t, 0., 0.22) * (1. - ramp(u, 0.27, 0.68));
        let hit = wave(land / 0.29).powf(1.2);
        let back = ramp(u, 0.59, 0.9) * (1. - ramp(land, 0.69, 1.21));
        p.startle = t > 0.1 && u < 0.58;
        p.blink = hit > 0.15 || land > 0.75 && land < 0.86;
        p.down = Some(3. * notice + 6. * air);
        p.look = -7. * notice + 6. * back;
        p.tilt += -0.15 * notice + 0.17 * ready + 0.13 * back + 0.09 * air;
        p.tip_y += 10. * ready + 9. * hit - 3. * air;
        p.tip_x += 10. * notice - 12. * (u * 2. * PI).sin() + 7. * hit;
        p.x += -6. * notice + 8. * wave(u) + 3. * back;
        p.y += 14. * ready + 13. * hit - 5. * air;
        p.squish = 0.11 * ready + 0.11 * hit - 0.045 * air;
        p.air = 30. * air;
        p.bang =
            ramp(t, 0.04, 0.2) * (1. - ramp(ready + u * 6., 0.6, 1.1)) * (1. - ramp(u, 0., 0.1));
        for f in &mut p.feet {
            f.x += 8. * wave(u)
                + f.side
                    * 4.
                    * (ramp(t, 0., 0.15) * (1. - ready) * (1. - ramp(u, 0., 0.04))
                        + window(land, 0.02, 0.33, 0.69, 1.21));
            f.y -= 11. * air;
            f.knee = f.side * (3. * ready + 3. * hit + 1.9 * air);
            f.angle = f.side * 0.1 * air;
            f.stance = air == 0.;
        }
        p
    }
    pub fn ball(elapsed: f64, track: f64, bend: f64, strike: f64) -> Self {
        let mut p = Self::relaxed(elapsed);
        let shift = window(strike, -0.6, -0.22, -0.19, 0.05);
        let swing = window(strike, -0.19, 0.05, 0.15, 0.64);
        let brace = window(strike, -0.59, -0.21, 0.26, 0.67);
        let follow = window(strike, -0.04, 0.28, 1.18, 1.65);
        let through = window(strike, 0., 0.15, 0.21, 0.64);
        let watch = bend * (1. - ramp(strike, -0.08, 0.32));
        p.down = Some(10. * watch - 3. * follow);
        p.look = 7. * track * watch + 5. * follow;
        p.tilt += 0.21 * track * watch - 0.14 * shift - 0.2 * swing - 0.08 * follow;
        p.x += track * watch * 9. - 14. * brace - 6. * shift + 4. * swing;
        p.y += 11. * watch + 3. * shift - 6. * swing;
        p.squish = 0.035 * watch;
        p.tip_x += -9. * track * watch + 10. * swing;
        p.tip_y += 4. * watch - 4. * swing;
        p.blink = strike > -0.03 && strike < 0.07 || bend < 0.16 && elapsed > 0.65 && strike < -0.6;
        let f = &mut p.feet[1];
        f.x += -1.5 * shift + 35. * swing;
        f.y -= 5. * shift + 1.8 * swing + 9. * through;
        f.angle = 0.072 * shift - 0.14 * swing - 0.2 * through;
        f.knee = 3.8 * brace;
        f.stance = shift == 0. && swing == 0. && through == 0.;
        p
    }
    pub fn celebrate(elapsed: f64, walk: Option<&Walk>, t: f64) -> Self {
        let walking = walk.filter(|_| t < 0.);
        let mut p = walking.map_or_else(|| Self::relaxed(elapsed), Walk::pose);
        let spot = window(elapsed, 0., 0.27, 0.44, 0.85);
        let prep = window(t, 0.05, 0.22, 0.25, 0.49);
        let pose = window(t, 0.2, 0.56, 1.87, 2.28);
        p.look += 5. * spot + 2. * pose;
        p.down = Some(-4. * spot - if walking.is_some() { 3. } else { 0. } - 3. * pose);
        p.tilt += -0.12 * spot + 0.14 * prep - 0.18 * pose;
        p.x += 7. * spot + 7. * prep - 6. * pose;
        p.y += -4. * spot + 8. * prep - 7. * pose;
        p.tip_x += -4. * spot + 10. * pose + 6. * wave((t - 0.41) / 0.32);
        p.tip_y -= 3. * pose;
        p.proud = pose > 0.54;
        p.blink = t > 0.17 && t < 0.31 || t > 2.12 && t < 2.28;
        p.feet[1].x += 13. * pose;
        p.feet[1].angle = -0.32 * pose;
        p.feet[1].y -= 2.5 * pose;
        if pose != 0. {
            p.feet[1].stance = false;
            p.stars = t;
        }
        p.feet[0].x -= 3. * pose;
        p
    }
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Walk {
    pub kind: usize,
    pub from: f64,
    pub to: f64,
    pub duration: f64,
    pub elapsed: f64,
    pub stride: f64,
    pub route: Option<Route>,
}
impl Walk {
    pub fn distance(kind: usize, seconds: f64) -> f64 {
        seconds / PERIOD[kind] * if kind == 2 { 1. } else { 2. } * STRIDES[kind] * SCALE
    }
    pub fn plan(kind: usize, from: f64, to: f64) -> Self {
        let distance = (to - from).abs() / SCALE;
        let steps = if kind == 2 { 1. } else { 2. };
        let cycles = (distance / (steps * STRIDES[kind]) - 1e-6).ceil().max(1.);
        Self {
            kind,
            from,
            to,
            duration: cycles * PERIOD[kind],
            elapsed: 0.,
            stride: distance / (cycles * steps),
            route: None,
        }
    }
    pub fn pose(&self) -> Pose {
        let Self {
            kind: i,
            elapsed: t,
            duration,
            stride,
            ..
        } = *self;
        let mut p = Pose::idle(modulo(t, 4.));
        let amount = ramp(t, 0., 0.14) * ramp(duration - t, 0., 0.14);
        if i < 2 {
            let high = i == 1;
            let pick = |a: f64, b: f64| if high { a } else { b };
            // Match the game's light step and bouncing step. The desktop
            // keeps its own travel clock, so arrivals and jumps stay in sync.
            let cycle = modulo(t / PERIOD[i], 1.);
            let phase = TAU * cycle;
            let load = (2. * phase + 0.4).cos();
            let sway = phase.cos() * pick(1.55, 1.);
            p.x = 1.8 * sway;
            p.y = -(3.3 - 2.2 * load) * pick(2.9, 2.);
            p.tilt = pick(0.03, 0.07) + 0.048 * sway;
            p.squish = 0.025 * load;
            p.tip_x = -8. + pick(10., 6.5) * (phase - 0.8).cos();
            p.look = pick(3., 4.);
            p.hum = high;
            // Keep the amplitude modest on very short trips. The two boots
            // pass under the cheek instead of shuffling on separate tracks.
            let reach = pick(2.35, 2.) * (stride / STRIDES[i]).sqrt();
            // Reference distance of one left/right pair at game speed 260.
            const CYCLE: f64 = 40. + 0.26 * 260.;
            let stance = 15. / CYCLE;
            let hop = pick(5.2, 0.) * (-load).max(0.);
            for f in &mut p.feet {
                let beat = modulo(cycle + if f.side > 0. { 0.5 } else { 0. }, 1.) - 0.5;
                let a = (beat.abs() - stance).max(0.) / (0.5 - stance) * PI / 2.;
                let travel = -beat.clamp(-stance, stance) * CYCLE * a.cos();
                let lift = a.sin() * (7. - 0.12 * travel) * pick(1.15, 1.);
                let roll = (2. * a).sin() * if beat > 0. { 0.35 } else { -0.2 } - 0.009 * travel;
                f.stance = amount == 0. || (a == 0. && hop == 0.);
                f.x += (4. * f.side - 6. + reach * travel - f.x) * amount;
                f.knee = (3. + 1.35 * lift) * amount;
                f.angle = (roll - 0.06) * amount;
                // Move the boot around its ankle, keeping the calf attached
                // to the same hip as the trailing toe turns forward.
                f.toe_shift = if f.side < 0. { 20. } else { -3. } * amount;
                // The bottom edge runs from heel to toe. Keep its lower end
                // planted while rolling the shoe, then lift from that point.
                let sole = f.shoe(0., 22.).y.max(f.shoe(9., 22.).y);
                f.y -= sole + (lift * 2.25 + hop) * amount;
            }
        } else {
            let cycle = modulo(t * 1.5, 1.);
            let u = unit((cycle - 0.22) / 0.59);
            let lift = 4. * u * (1. - u);
            let squash = wave(cycle / 0.22).powi(2) + 0.85 * wave((cycle - 0.81) / 0.19).powi(2);
            p.x = (smooth(u) - cycle) * stride;
            p.air = 30. * lift;
            p.y = 9. * squash - p.air;
            p.squish = 0.066 * squash - 0.031 * lift;
            p.tilt = 0.055 * (TAU * cycle).sin();
            p.tip_x = -lift * 7. + 3. * (TAU * cycle).sin();
            p.tip_y += 6. * squash - 3. * lift;
            p.blink |= cycle > 0.84 && cycle < 0.95;
            for f in &mut p.feet {
                f.stance = lift == 0.;
                f.x += p.x + f.side * 1.5 * lift;
                f.y -= p.air + 3. * lift;
                f.knee = f.side * 3. * squash;
                f.angle = f.side * 0.15 * lift;
            }
            if t * 1.5 >= 0.81 {
                p.dust = modulo(cycle - 0.81, 1.) / 0.29;
            }
        }
        if i != 2 {
            p.x *= amount;
            p.y *= amount;
            p.squish *= amount;
        }
        p.tilt *= amount;
        p.tip_x *= amount;
        p.tip_y = -62. + (p.tip_y + 62.) * amount;
        p.look *= amount;
        p.hum &= amount > 0.3;
        p.clock = Some(t);
        p
    }
}

#[cfg(test)]
mod walk_tests {
    use super::*;

    #[test]
    fn walking_returns_to_idle_and_alternates_support() {
        for kind in [0, 1] {
            let mut w = Walk::plan(kind, 50., 50. + Walk::distance(kind, 2.));
            for end in [0., w.duration] {
                w.elapsed = end;
                let p = w.pose();
                assert!(p.y.abs() < 1e-9 && p.squish.abs() < 1e-9);
                for f in p.feet {
                    assert!(f.stance && (f.x - 11. * f.side).abs() < 1e-9);
                    assert!(f.toe_shift.abs() < 1e-9 && (f.y + 22.).abs() < 1e-9);
                }
            }
            let mut support = Vec::new();
            let mut crossed = false;
            for frame in 0..=240 {
                w.elapsed = w.duration * frame as f64 / 240.;
                let [back, front] = w.pose().feet;
                crossed |= back.x > front.x;
                for f in [back, front] {
                    let ground = f.shoe(0., 22.).y.max(f.shoe(9., 22.).y);
                    assert!(ground <= 1e-9);
                    if f.stance {
                        assert!(ground.abs() < 1e-9);
                        if frame > 0 && frame < 240 && support.last() != Some(&f.side) {
                            support.push(f.side);
                        }
                    }
                }
            }
            assert!(crossed && support.len() >= 4);
        }
    }
}
