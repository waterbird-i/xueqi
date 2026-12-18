//! 雪球所有权只在单球、拖拽、落体和雪人之间转移。取消总是归还原位。
use crate::{
    geometry::{Point, Rect},
    hit::Target,
    particles::Particles,
    snow::{CELL, GROUND, Ledges, Roof},
};
use serde::Serialize;
use std::f64::consts::{FRAC_1_SQRT_2, PI};
pub const MAX_BALLS: usize = 24;
pub const MAX_RADIUS: f64 = 32.;
pub const MAX_MASS: f64 = PI * MAX_RADIUS * MAX_RADIUS;

#[derive(Debug, Default, Clone, Copy, Serialize)]
pub struct Ball {
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub mass: f64,
    pub angle: f64,
}
#[derive(Debug, Default, Clone, Copy, Serialize)]
pub struct Fall {
    pub kick: bool,
    pub y: f64,
    pub vy: f64,
    pub vx: f64,
    pub rebounds: u8,
}
#[derive(Debug, Default, Clone, Serialize)]
pub struct Stack {
    pub id: u64,
    pub roof: u64,
    pub lx: f64,
    pub balls: Vec<Ball>,
    pub fall: Option<Fall>,
    pub age: Option<f64>,
    pub foot: f64,
    pub depth: Option<f64>,
    pub dx: f64,
    pub roll_from: Option<f64>,
}
impl Stack {
    pub fn loose(&self) -> bool {
        self.balls.len() == 1 && self.fall.is_none()
    }
    pub fn man(&self) -> bool {
        self.balls.len() == 3
    }
    pub fn place(&mut self, r: &Roof) {
        let first = self.balls[0].r;
        let edge = (r.w / 2.).min(r.radius.max(first));
        self.lx = self.lx.clamp(edge, r.w - edge);
        let x = r.x + self.lx;
        let mut foot = r.surface(self.lx);
        let base = r.snow_y(self.lx, 0.);
        if r.span(self.lx).plow.is_some_and(|p| p.active)
            && let Some(depth) = self.depth
        {
            foot = foot.max(base - depth);
        }
        self.depth = Some(base - foot);
        if let Some(f) = self.fall {
            foot = f.y + first * if f.kick { 0.93 } else { 1. };
        }
        self.foot = foot;
        for b in &mut self.balls {
            b.x = x;
            b.y = foot - b.r * 0.93;
            foot = b.y - b.r * 0.82;
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Snap {
    pub id: u64,
    pub x: f64,
    pub y: f64,
}
#[derive(Debug, Clone, Serialize)]
pub struct Drag {
    pub ball: Ball,
    pub source: Stack,
    pub index: usize,
    pub dx: f64,
    pub dy: f64,
    pub start: Point,
    pub moved: bool,
    pub snap: Option<Snap>,
}
#[derive(Debug, Default, Clone)]
pub struct Play {
    pub festive: bool,
    pub stacks: Vec<Stack>,
    serial: u64,
    next_stack: u64,
    pub cover: Vec<Rect>,
    pub drag: Option<Drag>,
    pub hover: Option<u64>,
}
impl Play {
    pub fn clear(&mut self) {
        self.stacks.clear();
        self.cover.clear();
        self.drag = None;
        self.hover = None;
    }
    pub fn inside(l: &Ledges, x: f64, y: f64) -> bool {
        x >= 0. && x < l.area.w && y >= 0. && y < l.area.h && !l.occluded(x, y, -1)
    }
    pub fn visible_snow(l: &Ledges, r: &Roof, lx: f64, y: f64) -> bool {
        let x = r.x + lx;
        let sy = r.surface(lx);
        Self::inside(l, x, sy) && !l.occluded(x, sy, r.z) && !l.occluded(x, y, r.z)
    }
    pub fn on_snow(l: &Ledges, r: &Roof, lx: f64, y: f64, fast: bool) -> bool {
        let base = r.snow_y(lx, 0.);
        let surface = r.surface(lx);
        lx >= 0.
            && lx <= r.w
            && base - surface > 0.15
            && y >= surface - if fast { 6. } else { 3. }
            && y <= base + if fast { 3. } else { 0. }
            && Self::visible_snow(l, r, lx, y)
    }
    fn connected(l: &Ledges, r: &Roof, from: f64, to: f64, y: f64) -> bool {
        let mut x = (from.min(to) / CELL).ceil() * CELL;
        while x < from.max(to) {
            if !Self::on_snow(l, r, x, y, false) {
                return false;
            }
            x += CELL;
        }
        true
    }
    pub fn visible(l: &Ledges, s: &Stack, b: &Ball) -> bool {
        l.roof(s.roof)
            .is_some_and(|r| Self::inside(l, b.x, b.y) && !l.occluded(b.x, b.y, r.z))
    }
    pub fn has_man(&self, r: &Roof, span: Option<usize>) -> bool {
        self.stacks
            .iter()
            .any(|s| s.roof == r.id && s.man() && span.is_none_or(|i| r.span_index(s.lx) == i))
    }
    pub fn has_plow_target(&self, r: &Roof, span: Option<usize>) -> bool {
        self.stacks.iter().any(|s| {
            s.roof == r.id && (s.man() || s.loose()) && span.is_none_or(|i| r.span_index(s.lx) == i)
        })
    }
    pub fn stack(&self, id: u64) -> Option<&Stack> {
        self.stacks.iter().find(|s| s.id == id)
    }
    fn index(&self, id: u64) -> Option<usize> {
        self.stacks.iter().position(|s| s.id == id)
    }
    pub fn count(&self) -> usize {
        self.stacks.iter().map(|s| s.balls.len()).sum::<usize>() + usize::from(self.drag.is_some())
    }
    fn single(&mut self, roof: u64, lx: f64, b: Ball, fall: Option<Fall>) -> usize {
        self.next_stack += 1;
        self.stacks.push(Stack {
            id: self.next_stack,
            roof,
            lx,
            balls: vec![b],
            fall,
            ..Default::default()
        });
        self.stacks.len() - 1
    }
    pub fn roll(
        &mut self,
        l: &mut Ledges,
        roof: u64,
        lx: f64,
        dir: f64,
        prior: Option<u64>,
        y: f64,
    ) -> Option<u64> {
        let r = l.roof(roof)?;
        let span = r.span(lx);
        if self.drag.is_some() || span.plow.is_some_and(|p| p.active) {
            return None;
        }
        let current = prior
            .and_then(|id| self.stack(id))
            .filter(|s| s.roof == roof && s.loose())
            .or_else(|| {
                self.stacks.iter().find(|s| {
                    s.roof == roof
                        && s.loose()
                        && (s.lx - lx).abs() <= s.balls[0].r + 5.
                        && Self::visible(l, s, &s.balls[0])
                        && Self::connected(l, r, s.lx, lx, y)
                })
            });
        if current.is_some_and(|s| r.span_index(s.lx) != r.span_index(lx)) {
            return None;
        }
        let id = current.map(|s| s.id);
        let radius = current.map_or(0., |s| s.balls[0].r);
        let mass = current.map_or(0., |s| s.balls[0].mass);
        if id.is_none() && self.count() >= MAX_BALLS {
            let parked = self.stacks.iter().position(|s| l.roof(s.roof).is_none())?;
            self.stacks.remove(parked);
        }
        let edge = r.radius.max(radius).max(5.);
        if lx < edge || lx > r.w - edge || !Self::inside(l, r.x + lx, r.surface(lx) - radius) {
            return None;
        }
        if self.stacks.iter().any(|s| {
            Some(s.id) != id && s.roof == roof && (s.lx - lx).abs() < radius + s.balls[0].r + 3.
        }) {
            return id;
        }
        let col = (lx / CELL).round() as isize - dir as isize;
        if col < span.first as isize || col >= span.limit as isize {
            return None;
        }
        let col = col as usize;
        let u = r.col(col);
        let reserve = (r.snow_y(u, 0.) - y - CELL).max(0.);
        let limit = (MAX_MASS - mass).min((r.h[col] as f64 - reserve) * CELL);
        let take = if radius < MAX_RADIUS && limit > 0. && Self::visible_snow(l, r, u, y) {
            l.roof_mut(roof)?
                .scoop(u, u, 1. - (1_f64 - 0.38).powi(3), limit, |_| true)
        } else {
            0.
        };
        let idx = if let Some(id) = id {
            self.index(id)?
        } else {
            if take <= 0. {
                return None;
            }
            self.serial += 1;
            self.single(
                roof,
                lx,
                Ball {
                    id: self.serial,
                    ..Default::default()
                },
                None,
            )
        };
        let s = &mut self.stacks[idx];
        let b = &mut s.balls[0];
        b.mass = mass + take;
        b.r = if b.mass as f32 >= MAX_MASS as f32 {
            MAX_RADIUS
        } else {
            (b.mass / PI).sqrt()
        };
        let travel = lx - s.lx;
        if travel * dir > 0. {
            s.roll_from.get_or_insert(s.lx);
            b.angle += travel / ((radius + b.r) * 0.5).max(1.);
            s.lx = lx;
        }
        s.place(l.roof(roof)?);
        Some(s.id)
    }
    pub fn blockers(
        &mut self,
        l: &Ledges,
        dodo: Option<Point>,
        cars: impl IntoIterator<Item = Rect>,
    ) {
        self.cover.clear();
        if self.stacks.is_empty() {
            return;
        }
        if let Some(p) = dodo {
            self.cover.push(Rect::new(p.x - 34., p.y - 66., 68., 70.))
        }
        self.cover.extend(cars);
        for s in &self.stacks {
            if !s.man() || l.roof(s.roof).is_none() {
                continue;
            }
            let base = s.balls[0];
            let head = s.balls[2];
            let w = base.r * 1.6;
            let h = (s.foot - head.y) / 2. + head.r * 2.;
            self.cover.push(Rect::new(
                base.x - w,
                (s.foot + head.y) / 2. - h,
                w * 2.,
                h * 2.,
            ));
        }
    }
    pub fn target(&mut self, l: &Ledges, cursor: Option<Point>) -> Option<Target> {
        self.hover = None;
        let c = cursor?;
        if self.drag.is_some() {
            return None;
        }
        for s in &self.stacks {
            if s.fall.is_some() || s.man() {
                continue;
            }
            let Some(r) = l.roof(s.roof) else { continue };
            for b in &s.balls {
                let half = (b.r * FRAC_1_SQRT_2 - 0.5).floor().min(19.);
                if half < 3.
                    || (b.x - c.x).abs() > half
                    || (b.y - c.y).abs() > half
                    || !Self::visible(l, s, b)
                {
                    continue;
                }
                let (x, y) = (b.x.round(), b.y.round());
                let t = Target::ball(b.id, x, y, half);
                if self.cover.iter().any(|o| o.overlaps(t.rect))
                    || !Self::inside(l, x - half, y - half)
                    || !Self::inside(l, x + half, y + half)
                    || l.area.dock.is_some_and(|d| t.rect.overlaps(d.rect))
                    || l.windows
                        .iter()
                        .any(|w| w.z < r.z && w.rect.overlaps(t.rect))
                {
                    continue;
                }
                self.hover = Some(b.id);
                return Some(t);
            }
        }
        None
    }
    pub fn begin(&mut self, l: &Ledges, id: u64, point: Point) -> bool {
        if self.drag.is_some() || self.target(l, Some(point)).is_none_or(|t| t.id != id) {
            return false;
        }
        self.hover = None;
        let Some((i, j)) = self
            .stacks
            .iter()
            .enumerate()
            .find_map(|(i, s)| s.balls.iter().position(|b| b.id == id).map(|j| (i, j)))
        else {
            return false;
        };
        let b = self.stacks[i].balls.remove(j);
        let source = if self.stacks[i].balls.is_empty() {
            self.stacks.remove(i)
        } else {
            let s = &mut self.stacks[i];
            s.place(l.roof(s.roof).unwrap());
            s.clone()
        };
        self.drag = Some(Drag {
            ball: b,
            source,
            index: j,
            dx: b.x - point.x,
            dy: b.y - point.y,
            start: point,
            moved: false,
            snap: None,
        });
        true
    }
    pub fn move_to(&mut self, l: &Ledges, point: Option<Point>) {
        let Some(d) = self.drag.as_mut() else { return };
        let Some(p) =
            point.filter(|p| Self::inside(l, p.x, p.y) && l.roof(d.source.roof).is_some())
        else {
            self.cancel(l);
            return;
        };
        let b = &mut d.ball;
        b.x = p.x + d.dx;
        b.y = p.y + d.dy;
        d.moved |= p.distance(d.start) >= 4.;
        d.snap = None;
        let mut best = f64::INFINITY;
        for s in &self.stacks {
            if s.fall.is_some() || s.man() {
                continue;
            }
            let top = s.balls.last().unwrap();
            let x = top.x;
            let y = top.y - top.r * 0.82 - b.r * 0.93;
            if !Self::visible(l, s, top)
                || !Self::inside(l, x, y)
                || l.occluded(x, y, l.roof(s.roof).unwrap().z)
            {
                continue;
            }
            let dist = (b.x - x).hypot(b.y - y);
            if b.y <= top.y + 2. && dist <= (top.r + b.r).max(18.) && dist < best {
                d.snap = Some(Snap { id: s.id, x, y });
                best = dist
            }
        }
    }
    pub fn cancel(&mut self, l: &Ledges) {
        let Some(d) = self.drag.take() else { return };
        let i = self.index(d.source.id).unwrap_or_else(|| {
            // 拆叠后留下的底球可能已被铲走，取消只归还仍握在手里的球。
            self.stacks.push(Stack {
                balls: vec![],
                ..d.source
            });
            self.stacks.len() - 1
        });
        let s = &mut self.stacks[i];
        s.balls.insert(d.index.min(s.balls.len()), d.ball);
        if let Some(r) = l.roof(s.roof).or_else(|| l.parked.get(&s.roof)) {
            s.place(r);
        }
    }
    pub fn release(&mut self, l: &Ledges, point: Point, p: &mut Particles) -> Option<u64> {
        self.move_to(l, Some(point));
        if !self.drag.as_ref()?.moved {
            self.cancel(l);
            return None;
        }
        let d = self.drag.as_ref()?;
        let b = d.ball;
        if let Some(i) = d.snap.and_then(|snap| self.index(snap.id)) {
            self.drag = None;
            let s = &mut self.stacks[i];
            let r = l.roof(s.roof)?;
            s.balls.push(b);
            if s.man() {
                let base = (s.balls.iter().map(|b| b.mass).sum::<f64>()
                    / (1. + 0.78_f64.powi(2) + 0.62_f64.powi(2))
                    / PI)
                    .sqrt();
                for (b, k) in s.balls.iter_mut().zip([1., 0.78, 0.62]) {
                    b.r = base * k;
                }
                s.age = Some(0.);
                p.powder(b.x, b.y, 0., -34., 68., 12, r.depth, 1.5);
            }
            s.place(r);
            return s.man().then_some(s.id);
        }
        if !Self::inside(l, b.x, b.y) {
            self.cancel(l);
            return None;
        }
        self.drag = None;
        self.single(
            GROUND,
            b.x - l.ground.x,
            b,
            Some(Fall {
                y: b.y,
                ..Default::default()
            }),
        );
        None
    }
    pub fn kick(&mut self, l: &Ledges, id: u64, lx: f64, vx: f64) -> bool {
        if self.drag.is_some() {
            return false;
        }
        let Some(i) = self.index(id) else {
            return false;
        };
        let s = &mut self.stacks[i];
        if !s.loose() {
            return false;
        }
        let Some(r) = l.roof(s.roof) else {
            return false;
        };
        s.balls[0].angle += (lx - s.lx) / s.balls[0].r;
        s.lx = lx;
        s.place(r);
        s.fall = Some(Fall {
            kick: true,
            y: s.balls[0].y,
            vy: -235.,
            vx,
            rebounds: 0,
        });
        true
    }
    fn bounce(&mut self, i: usize, r: &Roof, dt: f64, p: &mut Particles) {
        let s = &self.stacks[i];
        let span = r.span(s.lx);
        let radius = s.balls[0].r;
        let (mut lo, mut hi) = (span.start + radius, span.end - radius);
        for other in &self.stacks {
            if other.id == s.id || other.roof != s.roof || other.fall.is_some() {
                continue;
            }
            let gap = other.balls[0].r + radius + 1.;
            if other.lx > s.lx {
                hi = hi.min(other.lx - gap)
            } else {
                lo = lo.max(other.lx + gap)
            }
        }
        let s = &mut self.stacks[i];
        let f = s.fall.as_mut().unwrap();
        let next = s.lx + f.vx * dt;
        let x = next.clamp(lo.min(s.lx), hi.max(s.lx));
        s.balls[0].angle += (x - s.lx) / radius;
        s.lx = x;
        if x != next {
            f.vx = 0.;
        }
        f.y += (f.vy + 380. * dt) * dt;
        f.vy += 760. * dt;
        let floor = r.surface(x) - radius * 0.93;
        if f.y < floor {
            return;
        }
        f.y = floor;
        if f.vy < 0. {
            return;
        }
        p.powder(r.x + x, floor + radius, 0., -30., 48., 6, r.depth, 1.);
        if f.rebounds >= 2 || f.vy < 70. {
            s.fall = None
        } else {
            f.rebounds += 1;
            f.vy *= -0.43;
            f.vx *= 0.72;
        }
    }
    pub fn step(&mut self, l: &Ledges, dt: f64, p: &mut Particles) {
        for i in (0..self.stacks.len()).rev() {
            let s = &mut self.stacks[i];
            let Some(r) = l.roof(s.roof) else {
                if !l.parked.contains_key(&s.roof) {
                    self.stacks.remove(i);
                }
                continue;
            };
            s.dx = s.roll_from.take().map_or(0., |from| s.lx - from);
            if s.fall.is_some_and(|f| f.kick) {
                self.bounce(i, r, dt, p)
            } else if let Some(f) = s.fall.as_mut() {
                let b = s.balls[0];
                let old = f.y + if f.vy == 0. { 0. } else { b.r };
                f.vy += dt * 1250.;
                f.y += dt * f.vy;
                let hit = l.hit(b.x, old, f.y + b.r);
                if hit.is_some() || f.y >= l.ground.y {
                    s.roof = hit.map_or(GROUND, |h| h.roof);
                    s.lx = b.x - l.roof(s.roof).unwrap().x;
                    s.fall = None;
                }
            }
            let s = &mut self.stacks[i];
            if let Some(age) = &mut s.age {
                *age += dt;
            }
            s.place(l.roof(s.roof).unwrap());
        }
    }
    pub fn collide(&mut self, r: &Roof, span: usize, blade: Rect, dir: f64, p: &mut Particles) {
        for i in (0..self.stacks.len()).rev() {
            let s = &mut self.stacks[i];
            if s.roof != r.id
                || !(s.man() || s.loose() && s.roll_from.is_none())
                || r.span_index(s.lx) != span
            {
                continue;
            }
            s.place(r);
            if !s.balls.iter().any(|b| {
                let dx = b.x - b.x.clamp(blade.x, blade.right());
                let dy = b.y - b.y.clamp(blade.y, blade.bottom());
                dx.hypot(dy) <= b.r + 1e-9
            }) {
                continue;
            }
            let s = self.stacks.remove(i);
            if let Some(d) = &mut self.drag
                && d.snap.is_some_and(|snap| snap.id == s.id)
            {
                d.snap = None;
            }
            if self.festive && s.man() {
                let head = s.balls[2];
                for i in 0..12 {
                    let angle = i as f64 * 2.4;
                    let before = p.items.len();
                    p.spark(
                        head.x,
                        head.y,
                        dir * 52. + angle.cos() * 104.,
                        -88. + angle.sin() * 90.,
                        11.,
                        0.85,
                        r.depth,
                    );
                    if let Some(spark) = p.items.get_mut(before) {
                        spark.tex = 10;
                    }
                }
            }
            for b in s.balls {
                if self.hover == Some(b.id) {
                    self.hover = None;
                }
                p.powder(b.x, b.y, dir * 75., -88., 215., 36, r.depth, 2.4);
                for k in 0..9 {
                    let a = k as f64 * 2.4;
                    let v = 55. + p.rng.unit() * 155.;
                    p.clump(
                        b.x + a.cos() * b.r * 0.6,
                        b.y + a.sin() * b.r * 0.6,
                        dir * 85. + a.cos() * v,
                        -130. + a.sin() * v,
                        (b.mass / 9.).min(24.),
                        r.depth,
                    );
                }
            }
        }
    }
}
