//! Rust 持有每个粒子，倒序更新、尾部交换剔除；视觉喷粉和会再沉积的实心雪团互不替代。
use crate::{
    random::Random,
    snow::{Ledges, Spill},
};
use serde::Serialize;
use std::f64::consts::PI;
pub const FAR: u8 = 0;
pub const MID: u8 = 1;
pub const NEAR: u8 = 2;
pub const CLUMP: u8 = 3;
pub const POWDER: u8 = 4;
pub const SMOKE: u8 = 5;
pub const SPARK: u8 = 6;

#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct Cursor {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
}
#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct Particle {
    pub kind: u8,
    pub tex: u8,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub ex: f32,
    pub ey: f32,
    pub size: f32,
    pub alpha: f32,
    pub rot: f32,
    pub vrot: f32,
    pub life: f32,
    pub max: f32,
    pub mass: f32,
    pub seed: f32,
    pub z: f32,
    pub grow: f32,
}
#[derive(Debug, Clone)]
pub struct Particles {
    pub rng: Random,
    pub items: Vec<Particle>,
    pub counts: [usize; 8],
    cap: usize,
}
#[derive(Debug, Clone, Copy)]
pub struct Weather {
    pub time: f64,
    pub wind: f64,
    pub cursor: Option<Cursor>,
    pub deposit: f64,
}

#[allow(clippy::too_many_arguments, clippy::approx_constant)]
impl Particles {
    pub fn new(cap: usize, seed: u64) -> Self {
        Self {
            cap,
            items: Vec::with_capacity(cap),
            counts: [0; 8],
            rng: Random::new(seed),
        }
    }
    fn spawn(&mut self, kind: u8) -> Option<usize> {
        let i = self.items.len();
        if i >= self.cap {
            return None;
        }
        self.items.push(Particle {
            kind,
            size: 2.,
            alpha: 1.,
            max: 1e9,
            seed: (self.rng.unit() * 1000.) as f32,
            ..Default::default()
        });
        self.counts[kind as usize] += 1;
        Some(i)
    }
    fn kill(&mut self, i: usize) {
        let p = self.items.swap_remove(i);
        self.counts[p.kind as usize] -= 1;
    }
    pub fn clear(&mut self) {
        self.items.clear();
        self.counts.fill(0);
    }
    pub fn flake(&mut self, kind: u8, x0: f64, x1: f64) {
        let Some(i) = self.spawn(kind) else { return };
        let p = &mut self.items[i];
        let rng = &mut self.rng;
        let r = rng.unit();
        p.x = rng.between(x0, x1) as f32;
        p.y = (-12. - rng.unit() * 40.) as f32;
        match kind {
            FAR => {
                p.size = (1.1 + r * 1.5) as f32;
                p.vy = (26. + r * 22.) as f32;
                p.alpha = (0.35 + rng.unit() * 0.35) as f32;
                p.z = 0.995;
            }
            MID => {
                let crystal = rng.unit() < 0.05;
                if crystal {
                    p.tex = 1 + (rng.unit() * 3.) as u8
                }
                p.size = if crystal { 7. + r * 6. } else { 2.2 + r * 2.8 } as f32;
                p.vy = if crystal {
                    48. + r * 20.
                } else {
                    52. + r * 46.
                } as f32;
                p.alpha = if crystal {
                    0.95
                } else {
                    0.78 + rng.unit() * 0.22
                } as f32;
                p.vrot = ((rng.unit() - 0.5) * 1.6) as f32;
                p.rot = (rng.unit() * 6.28) as f32;
                p.mass = if crystal { 3.2 } else { 0.6 + r * 1.2 } as f32;
            }
            _ => {
                p.tex = 4;
                p.vy = (150. + r * 110.) as f32;
                p.alpha = (0.09 + rng.unit() * 0.13) as f32;
                p.size = (18. + r * 26.) as f32;
                p.y = (-50. - rng.unit() * 60.) as f32;
            }
        }
    }
    pub fn clump(&mut self, x: f64, y: f64, vx: f64, vy: f64, mass: f64, z: f64) {
        if self.counts[CLUMP as usize] > 2600 {
            return;
        }
        let mut left = mass;
        for _ in 0..6 {
            if left <= 0.4 {
                break;
            }
            let m = left.min(10. + self.rng.unit() * 26.);
            left -= m;
            let Some(i) = self.spawn(CLUMP) else { return };
            let p = &mut self.items[i];
            let rng = &mut self.rng;
            p.x = (x + (rng.unit() - 0.5) * 4.) as f32;
            p.y = (y + (rng.unit() - 0.5) * 3.) as f32;
            p.vx = (vx + (rng.unit() - 0.5) * 40.) as f32;
            p.vy = (vy + (rng.unit() - 0.5) * 30.) as f32;
            p.mass = m as f32;
            p.size = (m.sqrt() * 1.25).clamp(2.6, 10.) as f32;
            p.rot = (rng.unit() * 6.28) as f32;
            p.vrot = ((rng.unit() - 0.5) * 8.) as f32;
            p.tex = if rng.unit() < 0.5 { 5 } else { 6 };
            p.z = z as f32;
        }
    }
    pub fn sweep(&mut self, x: f64, y: f64, vx: f64, vy: f64, mass: f64) {
        // 扫开的雪块仍会飞溅、落地扬粉，但不把刚清出的缺口重新填满。
        let start = self.items.len();
        self.clump(x, y, vx, vy, mass, 0.);
        for chunk in &mut self.items[start..] {
            chunk.mass = 0.;
        }
        self.powder(x, y, vx * 0.7, vy, 65., 1, 0., 1.);
    }
    pub fn powder(
        &mut self,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        spread: f64,
        count: usize,
        z: f64,
        mul: f64,
    ) {
        for _ in 0..count {
            let Some(i) = self.spawn(POWDER) else { return };
            let p = &mut self.items[i];
            let rng = &mut self.rng;
            let a = rng.unit() * PI * 2.;
            let s = rng.unit() * spread;
            p.x = x as f32;
            p.y = y as f32;
            p.vx = (vx + a.cos() * s) as f32;
            p.vy = (vy + a.sin() * s * 0.7 - rng.unit() * spread * 0.4) as f32;
            p.size = ((1. + rng.unit() * 2.4) * mul) as f32;
            p.max = (0.35 + rng.unit() * 0.6) as f32;
            p.alpha = 0.9;
            p.z = z as f32;
        }
    }
    pub fn smoke(&mut self, x: f64, y: f64, vx: f64, vy: f64, size: f64, z: f64) {
        let Some(i) = self.spawn(SMOKE) else { return };
        let p = &mut self.items[i];
        let rng = &mut self.rng;
        p.x = x as f32;
        p.y = y as f32;
        p.vx = vx as f32;
        p.vy = vy as f32;
        p.size = size as f32;
        p.grow = (size * 2.4) as f32;
        p.max = (0.9 + rng.unit() * 0.5) as f32;
        p.alpha = 0.42;
        p.rot = (rng.unit() * 6.28) as f32;
        p.vrot = ((rng.unit() - 0.5) * 1.5) as f32;
        p.z = z as f32;
    }
    pub fn spark(&mut self, x: f64, y: f64, vx: f64, vy: f64, size: f64, life: f64, z: f64) {
        let Some(i) = self.spawn(SPARK) else { return };
        let p = &mut self.items[i];
        p.x = x as f32;
        p.y = y as f32;
        p.vx = vx as f32;
        p.vy = vy as f32;
        p.size = size as f32;
        p.max = life as f32;
        p.rot = (self.rng.unit() * 0.8) as f32;
        p.z = z as f32;
    }
    pub fn spills(&mut self, ledges: &Ledges, spills: &mut Vec<Spill>) {
        for s in spills.drain(..) {
            if s.mass < 0.3 || ledges.occluded(s.x, s.ledge_y - 1., s.z) {
                continue;
            }
            let vx = s.side * self.rng.between(15., 55.);
            let vy = self.rng.between(-30., 10.);
            self.clump(s.x + s.side * 1.5, s.y - 2., vx, vy, s.mass, 0.);
        }
    }
    pub fn step(&mut self, dt: f64, l: &mut Ledges, weather: Weather) {
        let Weather {
            time,
            wind,
            cursor,
            deposit,
        } = weather;
        let (w, h) = (l.area.w, l.area.h);
        let drag = (-2.4 * dt).exp();
        for i in (0..self.items.len()).rev() {
            let mut p = self.items[i];
            let x = p.x as f64;
            let y = p.y as f64;
            p.life = (p.life as f64 + dt) as f32;
            if p.kind <= NEAR {
                let seed = p.seed as f64;
                let layer = [0.45, 1., 1.7][p.kind as usize];
                let freq = 0.6 + seed % 7. * 0.11;
                let amp = if p.kind == NEAR { 26. } else { 14. } + seed % 5. * 3.;
                let sway = (time * freq + seed).cos() * amp * freq;
                if let Some(c) = cursor.filter(|_| p.kind != FAR) {
                    let (dx, dy) = (x - c.x, y - c.y);
                    let d2 = dx * dx + dy * dy;
                    if d2 < 14400. {
                        let d = d2.sqrt() + 0.001;
                        let f = (1. - d / 120.) * (1. - d / 120.);
                        let push = 260. * f;
                        p.ex = (p.ex as f64 + (c.vx * 0.85 * f + dx / d * push) * dt * 5.) as f32;
                        p.ey = (p.ey as f64 + (c.vy * 0.85 * f + dy / d * push) * dt * 5.) as f32;
                    }
                }
                p.ex = (p.ex as f64 * drag) as f32;
                p.ey = (p.ey as f64 * drag) as f32;
                let nx = x + (wind * layer + sway + p.ex as f64) * dt;
                let ny = y + (p.vy as f64 + p.ey as f64) * dt;
                p.rot = (p.rot as f64 + p.vrot as f64 * dt) as f32;
                if p.kind == MID
                    && let Some(hit) = l.hit(nx, y, ny)
                {
                    l.roof_mut(hit.roof).unwrap().deposit(
                        hit.lx,
                        p.mass as f64 * deposit,
                        if p.tex != 0 { 4. } else { 3. },
                    );
                    self.kill(i);
                    continue;
                }
                if ny > h + 40. || nx < -w - 100. || nx > 2. * w + 100. {
                    self.kill(i);
                    continue;
                }
                p.x = nx as f32;
                p.y = ny as f32;
            } else if p.kind == CLUMP {
                p.vy = (p.vy as f64 + 1250. * dt) as f32;
                p.vx = (p.vx as f64 * (-0.6 * dt).exp()) as f32;
                let nx = x + p.vx as f64 * dt;
                let ny = y + p.vy as f64 * dt;
                p.rot = (p.rot as f64 + p.vrot as f64 * dt) as f32;
                if p.vy > 0.
                    && let Some(hit) = l.hit(nx, y, ny)
                {
                    let roof = l.roof_mut(hit.roof).unwrap();
                    if p.mass > 0. {
                        roof.deposit(hit.lx, p.mass as f64, (p.size as f64 * 1.2).max(4.));
                    }
                    let (depth, z, ground) = (roof.depth, roof.z, roof.ground());
                    if ground || !l.occluded(nx, hit.sy - 1., z) {
                        self.powder(
                            nx,
                            hit.sy - 1.,
                            p.vx as f64 * 0.15,
                            -40.,
                            60. + p.size as f64 * 6.,
                            2 + (p.size / 2.) as usize,
                            depth,
                            1.,
                        );
                    }
                    self.kill(i);
                    continue;
                }
                if ny > h + 40. || nx < -200. || nx > w + 200. {
                    self.kill(i);
                    continue;
                }
                p.x = nx as f32;
                p.y = ny as f32;
            } else {
                if p.life >= p.max {
                    self.kill(i);
                    continue;
                }
                match p.kind {
                    POWDER => {
                        p.vy = (p.vy as f64 + 1250. * 0.35 * dt) as f32;
                        p.vx = (p.vx as f64 * (-2.5 * dt).exp()) as f32;
                        p.vy = (p.vy as f64 * (-1.2 * dt).exp()) as f32;
                    }
                    SMOKE => {
                        p.vy = (p.vy as f64 - 18. * dt) as f32;
                        p.vx = (p.vx as f64 * (-1.2 * dt).exp()) as f32;
                        p.vx = (p.vx as f64 + wind * 0.35 * dt) as f32;
                        p.rot = (p.rot as f64 + p.vrot as f64 * dt) as f32;
                    }
                    SPARK => {
                        p.vy = (p.vy as f64 + 120. * dt) as f32;
                        p.vx = (p.vx as f64 * (-3. * dt).exp()) as f32;
                        p.vy = (p.vy as f64 * (-3. * dt).exp()) as f32;
                    }
                    _ => unreachable!(),
                }
                p.x = (x + p.vx as f64 * dt) as f32;
                p.y = (y + p.vy as f64 * dt) as f32;
            }
            self.items[i] = p;
        }
    }
}
