//! 为 Metal 和 WebGL 构造每帧的显示列表，包括积雪顶点、粒子和角色姿势。
mod christmas;
use crate::{
    companion::{
        Companion,
        clips::Clip as Original,
        motion::{Pose, SCALE},
        reaction::ReactionKind,
    },
    geometry::{Point, Rect, Window},
    particles::{self, Particles},
    play::{Ball, Play},
    plow::Plow,
    scene::Scene,
    snow::{CELL, Ledges, Roof},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use std::f64::consts::PI;

#[derive(Debug, Clone, Serialize)]
pub struct Sprite {
    pub name: &'static str,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub angle: f64,
    pub z: f64,
    pub alpha: f64,
    pub rgb: [f64; 3],
    pub add: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lane: Option<[f64; 2]>,
}
#[derive(Debug, Default, Clone, Serialize)]
pub struct Actors {
    #[serde(skip)]
    pub festive: bool,
    pub sprites: Vec<Sprite>,
    pub pose: Option<Pose>,
}
const WHITE: [f64; 3] = [1.; 3];
impl Actors {
    #[allow(clippy::too_many_arguments)]
    fn paint(
        &mut self,
        name: &'static str,
        at: Point,
        w: f64,
        h: f64,
        angle: f64,
        z: f64,
        alpha: f64,
        rgb: [f64; 3],
        add: bool,
    ) {
        self.sprites.push(Sprite {
            name,
            x: at.x,
            y: at.y,
            w,
            h,
            angle,
            z,
            alpha,
            rgb,
            add,
            lane: None,
        });
    }
    fn square(&mut self, name: &'static str, at: Point, size: f64, z: f64, angle: f64, alpha: f64) {
        self.paint(name, at, size, size.abs(), angle, z, alpha, WHITE, false);
    }
    fn shadow(&mut self, x: f64, y: f64, w: f64, h: f64, z: f64, alpha: f64) {
        self.paint("shadow", Point::new(x, y), w, h, 0., z, alpha, WHITE, false);
    }
    fn sphere(&mut self, x: f64, y: f64, r: f64, angle: f64, z: f64) {
        let size = r * 64. / 30.;
        let at = Point::new(x, y);
        self.square("snow", at, size, z, 0., 1.);
        self.square("grain", at, size, z, angle, 1.);
    }
    fn ball(&mut self, b: Ball, z: f64) {
        self.sphere(b.x, b.y, b.r, b.angle, z);
    }
    fn bird(&mut self, g: &Roof, d: &Companion) {
        let pose = d.pose(g, None);
        let (x, y, dir) = (d.x(g), d.y(g), d.dir);
        let (bend, wind, swing, stride, bounce, reaching) = (
            pose.bend,
            pose.wind,
            pose.swing,
            pose.stride,
            pose.bounce,
            pose.reaching,
        );
        let lean = bend * 0.48 - wind * 0.28 + swing * 0.24;
        let bx = -3. + 4. * bend - 4. * wind + 4. * swing;
        let by = -21. - bounce + 5. * bend + 2. * wind - 2. * swing;
        let hx = pose.hand_x;
        let hy = pose.hand_y - bounce * (1. - reaching);
        self.shadow(x, y, 65., 9., 0., 0.46);
        let mut part = |name, u: f64, v: f64, size: f64, angle: f64| {
            self.square(
                name,
                Point::new(x + u * dir, y + v),
                size * dir,
                0.,
                angle * dir,
                1.,
            )
        };
        for side in [-1., 1.] {
            part(
                "foot",
                side * (8. + stride * 4.),
                -2.5 - (side * stride * 3.).max(0.),
                17.,
                side * stride * 0.18,
            );
        }
        part(
            "wing",
            bx + 11. + reaching * 8.,
            by + reaching * (hy - by),
            24.,
            0.5 - reaching * 0.9,
        );
        part("body", bx, by, 59., lean);
        part(
            if pose.blink { "closed" } else { "head" },
            bx + 4. + 8. * bend - 3. * wind,
            by - 19. + 8. * bend,
            62.,
            lean * 0.81 - 0.06,
        );
        part("muffler", bx, by + 5. + bend * 3., 59., lean * 0.5);
        if d.held > 0. {
            self.sphere(x + dir * hx, y + hy, d.ball_radius(), -wind, 0.);
        }
        let (base_x, base_y) = (bx - 10., by + 2.);
        let reach_x = (hx - base_x) * reaching;
        let reach_y = (hy + 3. - base_y) * reaching;
        let angle = 0.65 * (1. - reaching) + reach_y.atan2(reach_x.max(1.));
        let size = (reach_x.hypot(reach_y) * 0.93).max(25.);
        self.paint(
            "wing",
            Point::new(
                x + dir * (base_x + reach_x * 0.52),
                y + base_y + reach_y * 0.52,
            ),
            size * dir,
            26.,
            angle * dir,
            0.,
            1.,
            WHITE,
            false,
        );
    }
    fn ink(&mut self, g: &Roof, d: &Companion) {
        let (x, y, dir) = (d.x(g), d.y(g), d.dir);
        let pose = d.ink_pose(g, d.throw_time);
        if pose.original.is_none_or(|f| f.name == Original::Idle) {
            self.shadow(
                x + dir * pose.x * SCALE,
                pose.shadow_y,
                57. - pose.air * 0.4,
                8.,
                0.,
                0.48 - pose.air * 0.009,
            );
        }
        let first = self.sprites.len();
        self.square(
            "inkHead",
            Point::new(x, y - 90. * SCALE),
            dir * 256. * SCALE,
            0.,
            0.,
            1.,
        );
        if d.held > 0. {
            let hand = d.pose(g, None);
            let bx = x + dir * hand.hand_x;
            let by = y + hand.hand_y;
            let t = d.throw_time.unwrap_or(0.);
            self.sphere(bx, by, d.ball_radius(), t * dir, 0.);
            if pose.spark != 0. {
                for i in 0..3 {
                    let a = t * 4. + PI * 2. * i as f64 / 3.;
                    self.square(
                        "flake",
                        Point::new(bx + dir * 10. * a.cos(), by + 10. * a.sin()),
                        4.,
                        0.,
                        a,
                        pose.spark,
                    );
                }
            }
        }
        if self.festive {
            self.ink_hat(&pose, x, y, dir);
        }
        if let Some(swing) = d.events.swing {
            let rotation = swing.rotation(Point::new(x, y), dir);
            for sprite in &mut self.sprites[first..] {
                let at = rotation.apply(sprite.x, sprite.y);
                sprite.x = at.x;
                sprite.y = at.y;
                sprite.angle += rotation.angle;
            }
        }
        self.pose = Some(pose);
    }
    pub fn companion(&mut self, g: &Roof, d: &Companion) {
        if d.bird() {
            self.bird(g, d)
        } else {
            self.ink(g, d)
        }
        if let Some(s) = d.shot {
            for i in (1..=3).rev() {
                let i = i as f64;
                self.square(
                    "flake",
                    Point::new(s.x - s.vx * i * 0.027, s.y - s.vy * i * 0.027),
                    10. - i * 2.,
                    0.,
                    0.,
                    0.75,
                );
            }
            self.sphere(s.x, s.y, s.r, s.angle, 0.);
        }
    }
    fn footprints(&mut self, s: &Scene) {
        let l = &s.ledges;
        for p in &s.tracks.prints {
            if let Some(r) = l.roof(p.roof) {
                self.paint(
                    "footprint",
                    Point::new(r.x + p.x, r.crust(p.x) + 1.7 + p.side * 0.6),
                    10.,
                    5.,
                    p.side * 0.18,
                    r.depth,
                    0.65 * p.alpha,
                    WHITE,
                    false,
                );
            }
        }
    }
    pub fn winter(&mut self, l: &Ledges, play: &Play, d: &Companion, t: f64) {
        let front = d.reaction.as_ref().and_then(|a| match &a.kind {
            ReactionKind::Ball(v) if !v.hit => Some(v.stack),
            _ => None,
        });
        for s in &play.stacks {
            let Some(r) = l.roof(s.roof) else { continue };
            let z = r.depth;
            let base = s.balls[0];
            if s.fall.is_none_or(|f| f.kick) {
                self.shadow(
                    base.x,
                    if s.fall.is_some() {
                        r.surface(s.lx)
                    } else {
                        s.foot
                    },
                    base.r * 3.2,
                    base.r * 0.65,
                    z,
                    if s.fall.is_some() { 0.27 } else { 0.54 },
                );
            }
            if Some(s.id) == front {
                continue;
            }
            if s.man() {
                let mid = s.balls[1];
                self.square(
                    "branches",
                    Point::new(mid.x, mid.y),
                    mid.r * 4.45,
                    z,
                    0.,
                    1.,
                );
            }
            for &b in &s.balls {
                if play.hover == Some(b.id) {
                    self.square("ring", Point::new(b.x, b.y), b.r * 2.65, z, t * 0.32, 0.9);
                }
                self.ball(b, z);
            }
            if s.man() {
                let mid = s.balls[1];
                let head = s.balls[2];
                let age = s.age.unwrap_or(0.);
                let pop = 1. + 0.14 * (-age * 7.).exp() * (age * 18.).sin();
                self.square("buttons", Point::new(mid.x, mid.y), mid.r * 2., z, 0., 1.);
                self.square(
                    "smile",
                    Point::new(head.x, head.y),
                    head.r * 2. * pop,
                    z,
                    0.,
                    1.,
                );
                self.square(
                    "hat",
                    Point::new(head.x - head.r * 0.11, head.y - head.r * 1.06),
                    head.r * 2.25 * pop,
                    z,
                    -0.11,
                    1.,
                );
                self.square(
                    "scarf",
                    Point::new(mid.x, mid.y - mid.r * 0.31),
                    mid.r * 2.06 * pop,
                    z,
                    0.04,
                    1.,
                );
            }
        }
        if d.visible {
            self.companion(&l.ground, d);
        }
        if let Some(s) = front.and_then(|id| play.stack(id))
            && let Some(r) = l.roof(s.roof)
        {
            self.ball(s.balls[0], r.depth);
        }
        if let Some(drag) = &play.drag {
            let b = drag.ball;
            if let Some(s) = drag.snap {
                self.square("ring", Point::new(s.x, s.y), b.r * 2.65, 0., -t * 0.58, 1.);
            }
            self.shadow(b.x + 3., b.y + b.r * 0.82, b.r * 2.8, b.r, 0., 0.32);
            self.ball(b, 0.);
        }
    }
    pub fn plow(&mut self, r: &Roof, c: &Plow) {
        if !c.active || c.pop <= 0.001 || c.done || c.span >= r.spans.len() {
            return;
        }
        let first = self.sprites.len();
        let (s, dir, z, bob) = (c.s, c.dir, r.depth, c.bob());
        let at = |x, y| {
            let mut pt = c.world(r, x, y);
            pt.y += bob;
            pt
        };
        self.paint(
            "shadow",
            c.world(r, 33., 34.4),
            70. * s,
            7. * s,
            0.,
            z,
            0.30,
            [0.; 3],
            false,
        );
        self.paint(
            "beam",
            at(68.6, 18.1),
            32. * s * dir,
            15. * s,
            0.,
            z,
            0.20,
            [1., 0.97, 0.86],
            true,
        );
        self.paint(
            "plow",
            at(32., 18.),
            64. * s * dir,
            36. * s,
            c.tilt,
            z,
            1.,
            WHITE,
            false,
        );
        for x in [13.5, 45.] {
            self.square(
                "wheel",
                c.world(r, x, 28.),
                14. * s,
                z,
                c.wheel_rot * dir,
                1.,
            );
        }
        let ph = c.time * 7.5 + c.seed;
        let flash = ph.sin().max(0.).powi(6) + 0.6 * (ph + 2.2).sin().max(0.).powi(10);
        self.paint(
            "glow",
            at(35.5, 2.6),
            9. * s,
            9. * s,
            0.,
            z,
            0.55 + 0.45 * flash,
            [1., 0.72, 0.2],
            true,
        );
        self.paint(
            "glow",
            at(35.5, 2.6),
            40. * s,
            40. * s,
            0.,
            z,
            0.45 * flash,
            [1., 0.62, 0.12],
            true,
        );
        self.paint(
            "glow",
            at(53.6, 16.6),
            8. * s,
            8. * s,
            0.,
            z,
            0.7,
            [1., 0.95, 0.75],
            true,
        );
        let span = r.spans[c.span];
        for sprite in &mut self.sprites[first..] {
            sprite.lane = Some([r.x + span.start, r.x + span.end]);
            sprite.alpha *= c.pop;
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Clip {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}
impl From<Rect> for Clip {
    fn from(v: Rect) -> Self {
        Self {
            x0: v.x,
            y0: v.y,
            x1: v.right(),
            y1: v.bottom(),
        }
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame<'a> {
    pub seq: u64,
    pub epoch: u64,
    pub w: f64,
    pub h: f64,
    pub dpr: f64,
    pub time: f64,
    pub frost: crate::frost::Frost,
    pub frost_static: bool,
    pub clip: Clip,
    pub dock: Option<Clip>,
    pub radius: f64,
    pub windows: &'a [Window],
    pub piles: String,
    pub ranges: Vec<usize>,
    pub flakes: String,
    pub actors: Actors,
    pub capture: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact: Option<(Original, usize)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay_ack: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draw_delay: Option<u32>,
}
#[derive(Default)]
pub struct Painter {
    piles: Vec<u8>,
    flakes: Vec<u8>,
    strip: Vec<[f64; 3]>,
}
fn put<const N: usize>(out: &mut Vec<u8>, values: [f64; N]) {
    for v in values {
        out.extend_from_slice(&(v as f32).to_le_bytes());
    }
}
impl Painter {
    fn pile(&mut self, r: &Roof, width: f64, ranges: &mut Vec<usize>) {
        if r.peak <= 0.05 || r.n() < 2 {
            return;
        }
        let first = ((-r.x - 4.) / CELL).floor() as usize;
        let last = ((width - r.x + 4.) / CELL).ceil() as usize;
        let last = last.min(r.n() - 1);
        if last <= first {
            return;
        }
        if let Some(rim) = &r.rim {
            let joins = [rim.join(r, 0), rim.join(r, 1)];
            let top = r.spans[1];
            self.strip.clear();
            for (lane, span) in r.spans.iter().enumerate() {
                if lane == 1 && !joins[0].merged || lane == 2 && !joins[1].merged {
                    self.finish_strip(r, ranges);
                }
                if lane == 1 {
                    self.cornice(r, 0);
                }
                for i in span.first..span.limit {
                    if lane == 1
                        && (i == span.first && joins[0].merged
                            || i + 1 == span.limit && joins[1].merged)
                    {
                        continue;
                    }
                    let lx = if i == span.first {
                        span.start
                    } else if i + 1 == span.limit {
                        span.end
                    } else {
                        r.col(i)
                    };
                    let h = r.crust_height(i);
                    let (surface, base) = if lane == 1 {
                        let u = (lx - top.start) / top.width();
                        let j = usize::from(u > 0.5);
                        let dist = (lx - top.start).min(top.end - lx);
                        let (y, base) = joins[j].profile(dist, h);
                        // 融合侧以屏底为着色基准，Dock 实体由最后的圆角蒙版裁去。
                        let blend = joins[0].bottom * (1. - u) + joins[1].bottom * u;
                        (y, base + (r.y - base) * blend)
                    } else {
                        let j = lane / 2;
                        (joins[j].wing((lx - rim.sides[j].edge).abs(), r.y - h), r.y)
                    };
                    self.strip.push([lx, surface, base]);
                }
                if lane == 1 {
                    self.cornice(r, 1);
                }
            }
            self.finish_strip(r, ranges);
            return;
        }
        let start = self.piles.len() / 28;
        for i in first..=last {
            let lx = r.col(i);
            let x = r.x
                + if r.ground() && i + 1 == r.n() {
                    r.w
                } else {
                    lx
                };
            let raw = r.h[i] as f64;
            let hv = r.crust_height(i);
            let base = r.y + r.drop[i] as f64;
            let column = |j: usize| r.h[j] as f64 - r.drop[j] as f64;
            let slope =
                (column((i + 1).min(r.n() - 1)) - column(i.saturating_sub(1))) / (2. * CELL);
            let ov = if !r.ground() && raw > 0.3 {
                let fade = r.radius + 7.;
                (raw * 0.4).min(6.5)
                    * r.drips[i] as f64
                    * (lx / fade).min((r.w - lx) / fade).clamp(0., 1.)
            } else {
                0.
            };
            Self::column(&mut self.piles, r, x - r.x, base - hv, base + ov, slope);
        }
        ranges.extend([start, self.piles.len() / 28 - start]);
    }
    fn column(out: &mut Vec<u8>, r: &Roof, lx: f64, top: f64, base: f64, slope: f64) {
        let th = (base - top).max(0.);
        let x = r.x + lx;
        put(
            out,
            [
                x,
                top - 2.6,
                r.depth,
                -2.6,
                th,
                slope,
                lx,
                x,
                base + 6.,
                r.depth,
                th + 6.,
                th,
                slope,
                lx,
            ],
        );
    }
    fn cornice(&mut self, r: &Roof, i: usize) {
        let rim = r.rim.as_ref().unwrap();
        let j = rim.join(r, i);
        if j.overhang <= 0.25 {
            return;
        }
        let side = rim.sides[i];
        for k in 0..5 {
            let step = if i == 0 { 5 - k } else { k + 1 };
            let out = j.overhang * (step as f64 * PI / 10.).sin();
            let (y, base) = j.profile(-out, j.height);
            self.strip.push([side.edge + side.dir * out, y, base]);
        }
    }
    fn finish_strip(&mut self, r: &Roof, ranges: &mut Vec<usize>) {
        let n = self.strip.len();
        if n > 1 {
            ranges.extend([self.piles.len() / 28, n * 2]);
            for (i, &[x, y, base]) in self.strip.iter().enumerate() {
                let a = self.strip[i.saturating_sub(1)];
                let b = self.strip[(i + 1).min(n - 1)];
                let slope = (a[1] - b[1]) / (b[0] - a[0]).max(0.5);
                Self::column(&mut self.piles, r, x, y, base, slope);
            }
        }
        self.strip.clear();
    }
    fn particles(&mut self, p: &Particles, g: &Roof) {
        use particles::*;
        for v in &p.items {
            let mut size = v.size as f64;
            let mut angle = v.rot as f64;
            let z = v.z as f64;
            let mut a = v.alpha as f64;
            let k = v.life as f64 / v.max as f64;
            let tex = match v.kind {
                FAR => {
                    angle = 0.;
                    9
                }
                MID => {
                    if v.tex == 0 {
                        angle = 0.;
                    }
                    v.tex
                }
                NEAR => {
                    angle = 0.;
                    4
                }
                CLUMP => v.tex,
                POWDER => {
                    a *= 1. - k;
                    angle = 0.;
                    0
                }
                SMOKE => {
                    size += v.grow as f64 * k.sqrt();
                    a *= (1. - k) * (k * 8.).min(1.);
                    7
                }
                SPARK => {
                    a = (1. - k) * (1. - k);
                    size *= 1. - k * 0.5;
                    angle += k;
                    8
                }
                _ => continue,
            };
            put(
                &mut self.flakes,
                [tex as f64, v.x as f64, v.y as f64, size, angle, z, a],
            );
        }
        if let Some(rim) = g.rim {
            for side in rim.sides {
                if let Some(s) = side.slide {
                    put(
                        &mut self.flakes,
                        [
                            5.,
                            g.x + s.x,
                            s.y,
                            s.radius * 2.6,
                            side.dir * s.age * 9.,
                            0.,
                            1.,
                        ],
                    );
                }
            }
        }
    }
    pub fn frame<'a>(
        &mut self,
        s: &'a Scene,
        dpr: f64,
        epoch: u64,
        seq: u64,
        capture: bool,
    ) -> Frame<'a> {
        let mut frame = self.display_list(s, dpr, epoch, seq, capture);
        self.encode(&mut frame);
        frame
    }
    pub(crate) fn encode(&self, frame: &mut Frame<'_>) {
        frame.piles = STANDARD.encode(&self.piles);
        frame.flakes = STANDARD.encode(&self.flakes);
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn vertices(&self) -> (&[u8], &[u8]) {
        (&self.piles, &self.flakes)
    }
    pub(crate) fn display_list<'a>(
        &mut self,
        s: &'a Scene,
        dpr: f64,
        epoch: u64,
        seq: u64,
        capture: bool,
    ) -> Frame<'a> {
        let l = &s.ledges;
        let g = &l.ground;
        let a = l.area;
        let mut ranges = Vec::with_capacity((l.list.len() + 3) * 2);
        self.piles.clear();
        self.flakes.clear();
        for r in l.list.iter().rev().chain([g]) {
            self.pile(r, a.w, &mut ranges);
        }
        self.particles(&s.particles, g);
        let mut actors = Actors {
            festive: s.active
                && s.settings.enabled
                && !s.suspended
                && s.local_date.festive(s.settings.festive),
            ..Default::default()
        };
        actors.footprints(s);
        actors.winter(l, &s.play, &s.dodo, s.time);
        for c in &s.fleet.cars {
            if let Some(r) = l.roof(c.roof) {
                actors.plow(r, c);
            }
        }
        Frame {
            seq,
            epoch,
            w: a.w,
            h: a.h,
            dpr: s.settings.quality.rendering(dpr).dpr,
            time: s.time,
            frost: s.frost,
            frost_static: s.settings.quality == crate::settings::Quality::Battery,
            clip: a.clip.into(),
            dock: a.dock.map(|d| d.rect.into()),
            radius: g.rim.map_or(0., |r| r.radius),
            windows: &l.windows,
            piles: String::new(),
            ranges,
            flakes: String::new(),
            actors,
            capture,
            contact: None,
            delay_ack: None,
            draw_delay: None,
        }
    }
}
