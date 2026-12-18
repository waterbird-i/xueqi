//! 每个窗沿和地面使用独立的 Float32 高度场。计算用双精度，写回时才舍入。
use crate::geometry::{Area, Edge, Point, Window};
use crate::random::Random;
use serde::Serialize;
use std::{collections::BTreeMap, f64::consts::PI};

mod rim;

pub const CELL: f64 = 2.5;
pub const GROUND: u64 = 0;
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Step {
    pub start: f64,
    pub end: f64,
    pub drop: f64,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Wall {
    pub id: u64,
    pub active: bool,
    pub rear: f64,
    pub front: f64,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize)]
pub struct Span {
    pub start: f64,
    pub end: f64,
    /// 左闭右开，台阶小于一列时允许为空。
    pub first: usize,
    pub limit: usize,
    pub on_dock: bool,
    pub plow: Option<Wall>,
}
impl Span {
    pub fn columns(self, a: f64, b: f64) -> std::ops::Range<usize> {
        let i = self.first.max((a / CELL).floor() as usize);
        let j = self
            .limit
            .min(((b / CELL).ceil() as isize).saturating_add(1).max(0) as usize);
        i..j
    }
    pub fn width(self) -> f64 {
        self.end - self.start
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Slide {
    pub x: f64,
    pub y: f64,
    pub age: f64,
    pub mass: f64,
    pub radius: f64,
    pub vy: f64,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Side {
    pub dir: f64,
    pub edge: f64,
    pub cooldown: f64,
    pub previous: f64,
    pub slide: Option<Slide>,
    pub overhang: f64,
    last_height: f64,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Rim {
    pub radius: f64,
    pub sides: [Side; 2],
    step: Step,
}
impl Rim {
    fn new(d: Step) -> Self {
        let side = |dir, edge| Side {
            dir,
            edge,
            cooldown: 0.,
            previous: 0.,
            slide: None,
            overhang: 0.,
            last_height: 0.,
        };
        Self {
            radius: 32_f64.min(-d.drop * 0.28).min((d.end - d.start) / 2.),
            sides: [side(-1., d.start), side(1., d.end)],
            step: d,
        }
    }
    fn distance(&self, x: f64) -> f64 {
        (x - self.step.start).min(self.step.end - x)
    }
    pub fn base(&self, y: f64, x: f64) -> f64 {
        let r = self.radius;
        let u = (r - self.distance(x)).max(0.);
        y + self.step.drop + r - (r * r - u * u).max(0.).sqrt()
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Spill {
    pub x: f64,
    pub y: f64,
    pub ledge_y: f64,
    pub z: i32,
    pub mass: f64,
    pub side: f64,
}
#[derive(Debug, Clone)]
pub struct Roof {
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub win_h: f64,
    pub z: i32,
    pub depth: f64,
    pub radius: f64,
    pub dock: Option<Step>,
    pub rim: Option<Rim>,
    pub spans: Vec<Span>,
    pub h: Vec<f32>,
    pub drop: Vec<f32>,
    pub lumps: Vec<f32>,
    pub drips: Vec<f32>,
    cap: Vec<f32>,
    flux: Vec<f32>,
    pub(crate) seed: f64,
    pub max_h: f64,
    pub placed: bool,
    pub vx: f64,
    pub vy: f64,
    pub svx: f64,
    pub svy: f64,
    spill: [f64; 2],
    pub mass: f64,
    pub peak: f64,
    pub last_seen: f64,
}
impl Roof {
    pub fn new(id: u64, lumps: &mut Random) -> Self {
        Self {
            id,
            x: 0.,
            y: 0.,
            w: 0.,
            win_h: 0.,
            z: if id == GROUND { -1 } else { 0 },
            depth: if id == GROUND { 0. } else { 0.5 },
            radius: 0.,
            dock: None,
            rim: None,
            spans: vec![Span::default()],
            h: vec![],
            drop: vec![],
            lumps: vec![],
            drips: vec![],
            cap: vec![],
            flux: vec![],
            seed: (lumps.next_int() % 1000) as f64 / 37.,
            max_h: 26.,
            placed: false,
            vx: 0.,
            vy: 0.,
            svx: 0.,
            svy: 0.,
            spill: [0.; 2],
            mass: 0.,
            peak: 0.,
            last_seen: 0.,
        }
    }
    pub fn ground(&self) -> bool {
        self.id == GROUND
    }
    pub fn n(&self) -> usize {
        self.h.len()
    }
    pub fn col(&self, i: usize) -> f64 {
        (i as f64 * CELL).min(self.w)
    }
    pub fn span_index(&self, x: f64) -> usize {
        match self.dock {
            Some(d) if x >= d.end => 2,
            Some(d) if x >= d.start => 1,
            _ => 0,
        }
    }
    pub fn span(&self, x: f64) -> Span {
        self.spans[self.span_index(x)]
    }
    fn spill_at(&self, x: f64, mass: f64, side: f64) -> Spill {
        Spill {
            x: self.x + x,
            y: self.base(x),
            ledge_y: self.y,
            z: self.z,
            mass,
            side,
        }
    }
    pub fn geometry(&mut self, w: f64, radius: f64, dock: Option<Step>, spills: &mut Vec<Spill>) {
        let n = ((w / CELL).floor() as usize + 1).max(3);
        let dock = dock.filter(|d| d.start >= 0. && d.start < d.end && d.end <= w && d.drop < 0.);
        let changed = self.dock != dock;
        if changed || dock.is_some() && w != self.w {
            // 已从旧台阶扣走的雪必须在改几何前落回原侧。移除所有旧车的占位。
            if self.rim.is_some() {
                self.land(0);
                self.land(1);
            }
            let edges = match dock {
                Some(d) => vec![0., d.start, d.end, w],
                None => vec![0., w],
            };
            self.spans = edges
                .windows(2)
                .enumerate()
                .map(|(i, pair)| Span {
                    start: pair[0],
                    end: pair[1],
                    first: (pair[0] / CELL).ceil() as usize,
                    limit: if i + 2 == edges.len() {
                        n
                    } else {
                        (pair[1] / CELL).ceil() as usize
                    },
                    on_dock: i == 1,
                    plow: None,
                })
                .collect();
        } else if dock.is_none() {
            self.spans[0].end = w;
            self.spans[0].limit = n;
        }
        if n != self.n() {
            if !self.ground() {
                for i in n..self.n() {
                    let v = self.h[i] as f64;
                    if v > 0.05 {
                        spills.push(self.spill_at(i as f64 * CELL, v * CELL, 1.));
                    }
                }
            }
            self.h.resize(n, 0.);
            self.flux.resize(n, 0.);
            let (a, b, c) = (self.seed * 1.7, self.seed * 3.1, self.seed * 0.7);
            self.lumps = (0..n)
                .map(|i| {
                    let i = i as f64;
                    (0.11 * (i * 0.061 + a).sin()
                        + 0.075 * (i * 0.167 + b).sin()
                        + 0.04 * (i * 0.43 + c).sin()
                        + 0.022 * (i * 1.13 + a * 2.).sin()) as f32
                })
                .collect();
            self.drips.clear();
            let mut k = self.seed * 13.7;
            while self.drips.len() < n {
                k = (k * 9301. + 49297.) % 233280.;
                let len = 7 + (k / 233280. * 9.).floor() as usize;
                let depth = 0.45 + 0.55 * ((k * 7.) % 1000.) / 1000.;
                for j in 0..len.min(n - self.drips.len()) {
                    let u = (j as f64 + 0.5) / len as f64;
                    self.drips
                        .push((depth * (u * PI).sin().max(0.).sqrt()) as f32);
                }
            }
            if self.ground() {
                let a = self.seed * 2.3;
                self.cap = (0..n)
                    .map(|i| {
                        let x = i as f64 * CELL;
                        let u = 0.5
                            + 0.32 * (x * 0.0052 + a).sin()
                            + 0.18 * (x * 0.0131 + a * 1.7).sin();
                        (0.7 + 0.3 * u.clamp(0., 1.)) as f32
                    })
                    .collect();
            }
            self.radius = -1.;
        }
        self.w = w;
        if radius != self.radius || changed {
            self.dock = dock;
            self.rim = dock.map(Rim::new);
            self.radius = radius;
            self.drop = (0..n).map(|i| self.corner(self.col(i)) as f32).collect();
        }
    }
    pub fn corner(&self, x: f64) -> f64 {
        if let Some(d) = self.dock {
            return if x >= d.start && x < d.end {
                d.drop
            } else {
                0.
            };
        }
        let r = self.radius;
        if r <= 0. {
            return 0.;
        }
        let e = if x < r {
            r - x
        } else if x > self.w - r {
            x - (self.w - r)
        } else {
            return 0.;
        };
        r - (r * r - e * e).max(0.).sqrt()
    }
    pub fn base(&self, x: f64) -> f64 {
        self.y + self.corner(x)
    }
    pub fn height(&self, x: f64) -> f64 {
        let f = x / CELL;
        if f < 0. || f >= self.n() as f64 {
            return 0.;
        }
        let i = f.floor() as usize;
        if i + 1 == self.n() {
            return self.h[i] as f64;
        }
        if self.dock.is_some() && self.drop[i] != self.drop[i + 1] {
            return self.h[i + usize::from(self.span(x).first > i)] as f64;
        }
        let t = f - i as f64;
        self.h[i] as f64 * (1. - t) + self.h[i + 1] as f64 * t
    }
    pub fn snow_y(&self, x: f64, h: f64) -> f64 {
        if let Some(r) = &self.rim {
            r.surface(self, x, h, self.span(x).on_dock)
        } else {
            self.base(x) - h
        }
    }
    pub fn surface(&self, x: f64) -> f64 {
        self.snow_y(x, self.height(x))
    }
    fn cap_at(&self, i: usize) -> f64 {
        self.cap.get(i).copied().unwrap_or(1.) as f64
    }
    pub fn space(&self, x: f64) -> f64 {
        self.max_h * self.cap_at((x / CELL).floor() as usize) - self.height(x)
    }
    pub fn crust_height(&self, i: usize) -> f64 {
        let raw = self.h[i] as f64;
        let lump = self.lumps[i] as f64;
        if raw > 0.01 {
            raw + raw.min(22.) * lump + raw.min(3.) * lump * 2.4
        } else {
            0.
        }
    }
    pub fn crust(&self, x: f64) -> f64 {
        if self.h.is_empty() {
            return self.y;
        }
        let i = ((x / CELL).floor() as usize).min(self.n() - 1);
        let j = (i + 1).min(self.n() - 1);
        let h = if self.drop[i] != self.drop[j] {
            self.crust_height(if self.base(self.col(i)) == self.base(x) {
                i
            } else {
                j
            })
        } else {
            let a = self.crust_height(i);
            a + (self.crust_height(j) - a) * (x / CELL - i as f64)
        };
        self.snow_y(x, h)
    }
    pub fn deposit(&mut self, x: f64, mass: f64, radius: f64) {
        if self.max_h <= 0.5 {
            return;
        }
        let r = radius.max(CELL * 1.01);
        let cols = self.span(x).columns(x - r, x + r);
        let weight = |i: usize| (1. - (i as f64 * CELL - x).abs() / r).max(0.);
        let sum: f64 = cols.clone().map(weight).sum();
        if sum <= 0. {
            return;
        }
        let k = mass / CELL / sum;
        for i in cols {
            self.h[i] = (self.max_h * self.cap_at(i)).min(self.h[i] as f64 + k * weight(i)) as f32;
        }
    }
    /// 余额取自 Float32 写回后的实际差值，不适用上一帧沉降缓存。
    pub fn scoop(
        &mut self,
        a: f64,
        b: f64,
        frac: f64,
        limit: f64,
        mut visible: impl FnMut(f64) -> bool,
    ) -> f64 {
        let mut m = 0.;
        let range = Span {
            limit: self.n(),
            ..Span::default()
        }
        .columns(a, b);
        for i in range {
            if m >= limit {
                break;
            }
            let h = self.h[i] as f64;
            if h <= 0. || !visible(self.col(i)) {
                continue;
            }
            self.h[i] = (h - (h * frac).min((limit - m) / CELL)) as f32;
            m += (h - self.h[i] as f64) * CELL;
        }
        m
    }
    pub fn clamp_to(&mut self, max_h: f64) {
        for i in 0..self.n() {
            let m = max_h * self.cap_at(i);
            if self.h[i] as f64 > m {
                self.h[i] = m as f32;
            }
        }
    }
    pub fn actual_mass(&self) -> f64 {
        self.h.iter().map(|v| *v as f64).sum::<f64>() * CELL
    }
    pub fn in_flight(&self) -> f64 {
        self.rim.as_ref().map_or(0., |r| {
            r.sides.iter().filter_map(|s| s.slide).map(|s| s.mass).sum()
        })
    }
    fn relax_span(&mut self, dt: f64, span: Span) {
        if span.limit <= span.first + 1 {
            return;
        }
        let ground = self.ground();
        let step = if ground { 0.5 } else { 1.2 } * CELL;
        let (wall0, wall1) = span.plow.filter(|p| p.active).map_or((-1, -1), |p| {
            let a = (p.rear / CELL).floor() as i64;
            let b = (p.front / CELL).ceil() as i64;
            (a.min(b), a.max(b))
        });
        let h = &mut self.h;
        let blocked = |i: usize| (wall0..=wall1).contains(&(i as i64));
        let last = span.limit - 1;
        for pass in 0..3 {
            for k in span.first..last {
                let i = if pass == 1 {
                    span.first + last - 1 - k
                } else {
                    k
                };
                let j = i + 1;
                let hi = h[i] as f64;
                let hj = h[j] as f64;
                let diff = (hi - self.drop[i] as f64) - (hj - self.drop[j] as f64);
                if diff > step && hi > 0. && !blocked(j) {
                    let m = hi.min((diff - step) * 0.45);
                    h[i] = (hi - m) as f32;
                    h[j] = (hj + m) as f32;
                } else if -diff > step && hj > 0. && !blocked(i) {
                    let m = hj.min((-diff - step) * 0.45);
                    h[j] = (hj - m) as f32;
                    h[i] = (hi + m) as f32;
                }
            }
        }
        let k = (dt * if ground { 16. } else { 5. }).min(0.45) * 0.5;
        for i in span.first..last {
            self.flux[i] = if (wall0 - 1..=wall1).contains(&(i as i64)) {
                0.
            } else {
                (k * (h[i] as f64 - h[i + 1] as f64)) as f32
            };
        }
        for i in span.first..last {
            let f = self.flux[i];
            h[i] -= f;
            h[i + 1] += f;
        }
    }
    pub fn relax(&mut self, dt: f64, spills: &mut Vec<Spill>) {
        if self.n() < 3 {
            return;
        }
        for idx in 0..self.spans.len() {
            self.relax_span(dt, self.spans[idx]);
        }
        if self.rim.is_some() && dt > 0. {
            self.step_rim(dt);
        }
        let last = self.n() - 1;
        if !self.ground() {
            for (side, i) in [0, last].into_iter().enumerate() {
                if self.h[i] as f64 > 1.8 {
                    self.spill[side] += (self.h[i] as f64 - 1.8) * CELL;
                    self.h[i] = 1.8;
                }
                if self.spill[side] > 7. {
                    spills.push(self.spill_at(
                        if side == 0 { 0. } else { self.w },
                        self.spill[side],
                        if side == 0 { -1. } else { 1. },
                    ));
                    self.spill[side] = 0.;
                }
            }
        } else {
            self.h[0] = self.h[0].min(self.h[1]);
            self.h[last] = self.h[last].min(self.h[last - 1]);
        }
        self.mass = self.actual_mass();
        self.peak = self.h.iter().copied().fold(0., f32::max) as f64;
    }
    /// 车铲传来的是已经扣除的雪量。自然雪团才从坡顶取雪。
    pub fn shed(&mut self, i: usize, pushed: f64) {
        let Some(rim) = self.rim else { return };
        let side = rim.sides[i];
        let (dir, edge) = (side.dir, side.edge);
        let room = if dir < 0. { edge } else { self.w - edge };
        if room < 16.
            || side.slide.is_some()
            || side.cooldown > 0.
            || rim.base(self.y, edge) + 6. >= self.surface(edge + dir * 6.)
            || self.space(edge + dir * 8.) < 4.
        {
            return;
        }
        let inner = edge - dir * rim.radius;
        let outer = edge - dir * rim.radius * 0.45;
        let mass = if pushed > 0. {
            pushed.min(32.)
        } else {
            self.scoop(inner.min(outer), inner.max(outer), 0.18, 24., |x| {
                x >= rim.step.start && x < rim.step.end
            })
        };
        if mass <= 0. {
            return;
        }
        let radius = (mass / PI).sqrt();
        let y = self.crust(inner) - radius;
        let side = &mut self.rim.as_mut().unwrap().sides[i];
        side.slide = Some(Slide {
            x: inner,
            y,
            age: 0.,
            mass,
            radius,
            vy: 0.,
        });
        side.cooldown = if pushed > 0. { 0.7 } else { 1.35 };
    }
    fn land(&mut self, i: usize) {
        let side = &mut self.rim.as_mut().unwrap().sides[i];
        if let Some(s) = side.slide.take() {
            let x = side.edge + side.dir * s.radius.max((s.x - side.edge) * side.dir);
            self.deposit(x.clamp(0., self.w), s.mass, 5. + s.radius);
        }
    }
    fn step_rim(&mut self, dt: f64) {
        for i in 0..2 {
            self.settle_edge(i, dt);
            let rim = self.rim.unwrap();
            let r = rim.radius;
            let h = self.height(rim.sides[i].edge - rim.sides[i].dir * r * 0.65);
            let side = &mut self.rim.as_mut().unwrap().sides[i];
            side.grow(h, r);
            let (dir, edge) = (side.dir, side.edge);
            side.cooldown = (side.cooldown - dt).max(0.);
            let Some(mut s) = side.slide else {
                let side = &mut self.rim.as_mut().unwrap().sides[i];
                if h < side.previous - 3. {
                    side.previous = h
                }
                if self.spans[1].plow.is_none()
                    && h > 8_f64.max(r * 0.5).max(side.previous + 2.5)
                    && side.cooldown == 0.
                {
                    self.shed(i, 0.);
                    self.rim.as_mut().unwrap().sides[i].previous = h;
                }
                continue;
            };
            s.age += dt;
            let duration = 0.22 + r * 0.009;
            if s.age < duration {
                let a = PI / 2. * (s.age / duration).powf(1.6);
                let x = edge - dir * r * (1. - a.sin());
                s.x = x + dir * s.radius * a.sin();
                s.y = self.crust(x.min(rim.step.end - 1e-6)) - s.radius * a.cos();
            } else {
                if s.vy == 0. {
                    s.x = edge + dir * s.radius;
                    s.y = rim.base(self.y, edge);
                    s.vy = 0.8 * PI * (r + s.radius) / duration;
                }
                let t = dt.min(s.age - duration);
                s.x += dir * 26. * t;
                s.y += (s.vy + 625. * t) * t;
                s.vy += 1250. * t;
            }
            self.rim.as_mut().unwrap().sides[i].slide = Some(s);
            if (s.x - edge) * dir > 0. && s.y + s.radius >= self.crust(s.x) {
                self.land(i)
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Contact {
    pub roof: u64,
    pub lx: f64,
    pub sy: f64,
}
#[derive(Debug, Clone)]
pub struct Ledges {
    pub ground: Roof,
    pub list: Vec<Roof>,
    pub parked: BTreeMap<u64, Roof>,
    pub windows: Vec<Window>,
    pub area: Area,
    pub time: f64,
    lumps: Random,
}
impl Ledges {
    pub fn new(area: Area) -> Self {
        let mut lumps = Random::new(1);
        let ground = Roof::new(GROUND, &mut lumps);
        let mut s = Self {
            ground,
            list: vec![],
            parked: BTreeMap::new(),
            windows: vec![],
            area,
            time: 0.,
            lumps,
        };
        s.sync(
            &[],
            0.,
            area,
            24.,
            (area.ground.h * 0.08).min(64.),
            &mut vec![],
        );
        s
    }
    pub fn roof(&self, id: u64) -> Option<&Roof> {
        if id == GROUND {
            Some(&self.ground)
        } else {
            self.list.iter().find(|r| r.id == id)
        }
    }
    pub fn roof_mut(&mut self, id: u64) -> Option<&mut Roof> {
        if id == GROUND {
            Some(&mut self.ground)
        } else {
            self.list.iter_mut().find(|r| r.id == id)
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = &Roof> {
        self.list.iter().chain([&self.ground])
    }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Roof> {
        self.list.iter_mut().chain([&mut self.ground])
    }
    pub fn sync(
        &mut self,
        windows: &[Window],
        dt: f64,
        area: Area,
        max_window: f64,
        max_ground: f64,
        spills: &mut Vec<Spill>,
    ) {
        self.time += dt;
        self.area = area;
        self.windows.clear();
        self.windows.extend_from_slice(windows);
        let mut old = std::mem::take(&mut self.list);
        self.list.reserve(windows.len());
        for &Window { id, rect: b, z } in windows {
            if id == GROUND || !b.valid() {
                continue;
            }
            let mut r = if let Some(i) = old.iter().position(|r| r.id == id) {
                old.swap_remove(i)
            } else {
                self.parked
                    .remove(&id)
                    .unwrap_or_else(|| Roof::new(id, &mut self.lumps))
            };
            if r.placed && dt > 0. {
                let dx = b.x - r.x;
                let dy = b.y - r.y;
                let jump = dx.abs() > 220. || dy.abs() > 220.;
                let (vx, vy) = if jump { (0., 0.) } else { (dx / dt, dy / dt) };
                let a = 1. - (-dt / 0.035).exp();
                r.vx += (vx - r.vx) * a;
                r.vy += (vy - r.vy) * a;
                if jump {
                    r.svx = 0.;
                    r.svy = 0.;
                }
                let b = 1. - (-dt * 9.).exp();
                r.svx += (r.vx - r.svx) * b;
                r.svy += (r.vy - r.svy) * b;
            }
            r.placed = true;
            r.x = b.x;
            r.y = b.y;
            r.win_h = b.h;
            r.z = z;
            r.depth = 0.02 + z.min(600) as f64 * 0.0015;
            r.geometry(b.w, area.radius.min(b.w / 4.), None, spills);
            let max = max_window.min(r.y - area.top_limit - 1.).max(0.);
            if max < r.max_h - 0.01 {
                r.clamp_to(max)
            }
            r.max_h = max;
            r.last_seen = self.time;
            self.list.push(r);
        }
        for mut r in old {
            r.placed = false;
            for span in &mut r.spans {
                span.plow = None
            }
            self.parked.insert(r.id, r);
        }
        if self.parked.len() > 64 {
            self.parked.retain(|_, r| self.time - r.last_seen <= 1800.)
        }
        let g = &mut self.ground;
        let base = area.ground;
        g.x = base.x;
        g.y = base.bottom();
        g.z = -1;
        let dock = area
            .dock
            .filter(|d| d.edge == Edge::Bottom && d.rect.w > 0. && d.rect.y < g.y)
            .map(|d| Step {
                start: d.rect.x - g.x,
                end: d.rect.right() - g.x,
                drop: d.rect.y - g.y,
            });
        g.geometry(base.w.max(CELL * 2.), 0., dock, spills);
        g.max_h = max_ground;
        g.clamp_to(max_ground);
    }
    pub fn occluded(&self, x: f64, y: f64, z: i32) -> bool {
        occluded(
            self.area,
            &self.windows,
            self.ground.rim,
            self.ground.x,
            self.ground.y,
            x,
            y,
            z,
        )
    }
    pub fn hit(&self, x: f64, y0: f64, y1: f64) -> Option<Contact> {
        for r in &self.list {
            let lx = x - r.x;
            if r.max_h < 2.5 || lx < 0. || lx > r.w {
                continue;
            }
            let sy = r.surface(lx);
            if y0 <= sy + 1. && y1 >= sy - 0.5 && !self.occluded(x, sy - 1., r.z) {
                return Some(Contact { roof: r.id, lx, sy });
            }
        }
        let g = &self.ground;
        let lx = x - g.x;
        if lx >= 0. && lx <= g.w {
            if let Some(rim) = &g.rim {
                for (i, side) in rim.sides.iter().enumerate() {
                    let out = (lx - side.edge) * side.dir;
                    if out <= 0. || out > side.overhang {
                        continue;
                    }
                    let join = rim.join(g, i);
                    if out > join.overhang {
                        continue;
                    }
                    let (sy, base) = join.profile(-out, join.height);
                    if base - sy > 0.5 && y0 <= sy + 1. && y1 >= sy - 0.5 {
                        return Some(Contact {
                            roof: GROUND,
                            lx: side.edge - side.dir * 2_f64.min(rim.radius * 0.25),
                            sy,
                        });
                    }
                }
            }
            if let Some(rim) = g.rim.filter(|_| g.span(lx).on_dock)
                && y0 > rim.base(g.y, lx) + 1.
            {
                return None;
            }
            let sy = g.surface(lx);
            if y1 >= sy {
                return Some(Contact {
                    roof: GROUND,
                    lx,
                    sy,
                });
            }
        }
        None
    }
}

#[allow(clippy::too_many_arguments)]
pub fn occluded(
    area: Area,
    windows: &[Window],
    rim: Option<Rim>,
    gx: f64,
    gy: f64,
    x: f64,
    y: f64,
    z: i32,
) -> bool {
    let c = area.clip;
    if x < c.x || x > c.right() || y < c.y || y > c.bottom() {
        return true;
    }
    if area.dock.is_some_and(|d| d.rect.contains(Point::new(x, y)))
        && rim.is_none_or(|r| y >= r.base(gy, x - gx))
    {
        return true;
    }
    windows.iter().take_while(|w| w.z < z).any(|w| {
        let r = w.rect;
        x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom()
    })
}
