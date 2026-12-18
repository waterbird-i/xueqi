//! 窗沿只保存本屏活动窗的编号和相对落点。雪层的离屏缓存不能作为支撑。
use super::{Companion, clips::Clip, events::Air, jump::safe_foot};
use crate::{
    geometry::{Edge, Point, Rect},
    snow::{Ledges, Roof},
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Perch {
    roof: u64,
    ratio: f64,
    from: Point,
    elapsed: f64,
    pub y: f64,
    pub ledge: f64,
}

fn seat(l: &Ledges, r: &Roof, x: f64) -> Option<Point> {
    let g = &l.ground;
    let a = l.area;
    let margin = r.radius.max(19.);
    let lo = (r.x + margin).max(g.x.max(a.clip.x) + 30.);
    let hi = (r.x + r.w - margin).min((g.x + g.w).min(a.clip.right()) - 30.);
    if hi < lo || r.y >= a.clip.bottom() {
        return None;
    }
    let x = x.clamp(lo, hi);
    let y = r.crust(x - r.x);
    let body = Rect::edges(x - 30., y - 64., x + 30., r.y + 0.5);
    if body.y < a.top_limit.max(a.clip.y)
        || y >= g.crust(x - g.x)
        || a.dock.is_some_and(|d| body.overlaps(d.rect))
        || l.windows.iter().any(|w| w.z < r.z && body.overlaps(w.rect))
    {
        return None;
    }
    Some(Point::new(x, y))
}
impl Companion {
    pub fn drop_at(&mut self, l: &mut Ledges, point: Point) {
        self.move_to(&mut l.ground, Some(point));
        let moved = self.events.grab.is_some_and(|g| g.moved);
        self.release(&mut l.ground, None);
        if !moved {
            return;
        }
        let from = self.position(&l.ground);
        let mut best = f64::INFINITY;
        for r in &l.list {
            if from.x < r.x || from.x > r.x + r.w {
                continue;
            }
            let Some(p) = seat(l, r, from.x) else {
                continue;
            };
            let dy = (from.y - r.y)
                .abs()
                .min((from.y - p.y).abs())
                .min((point.y - r.y).abs() + 9.);
            if p.x != from.x || dy > 24. || dy >= best {
                continue;
            }
            best = dy;
            self.events.air = None;
            self.events.perch = Some(Perch {
                roof: r.id,
                ratio: (p.x - r.x) / r.w,
                from,
                elapsed: 0.,
                y: from.y,
                ledge: r.y,
            });
        }
    }
    // 每帧只检查脚底经过的线段。窗口顺序表示遮挡关系，不代表接触先后。
    pub(super) fn land_on_window(&mut self, l: &Ledges, from: Point) {
        let to = self.position(&l.ground);
        if to.y <= from.y {
            return;
        }
        let mut first = None;
        let mut best = f64::INFINITY;
        for r in &l.list {
            if r.y < from.y || from.x.max(to.x) < r.x || from.x.min(to.x) > r.x + r.w {
                continue;
            }
            let crust = |x: f64| r.crust((x - r.x).clamp(0., r.w));
            if from.y > crust(from.x) || to.y < crust(to.x) {
                continue;
            }
            // 靠近 Dock 边缘时原有落地轨迹会略微横移，按线段与积雪表面求交。
            let mut x = from.x;
            if from.x != to.x {
                let (mut low, mut high) = (0., 1.);
                for _ in 0..16 {
                    let t = (low + high) * 0.5;
                    x = from.x + (to.x - from.x) * t;
                    if from.y + (to.y - from.y) * t < crust(x) {
                        low = t;
                    } else {
                        high = t;
                    }
                }
            }
            let Some(spot) = seat(l, r, x) else { continue };
            if spot.x != x || spot.y >= best || spot.y < from.y || spot.y > to.y {
                continue;
            }
            best = spot.y;
            first = Some((r, spot));
        }
        if let Some((r, spot)) = first {
            self.lx = spot.x - l.ground.x;
            self.goal = self.lx;
            self.events.air = None;
            self.events.perch = Some(Perch {
                roof: r.id,
                ratio: (spot.x - r.x) / r.w,
                from: spot,
                elapsed: 0.14,
                y: spot.y,
                ledge: r.y,
            });
            self.events.play(Clip::Fall);
        }
    }
    pub(super) fn follow(&mut self, l: &Ledges, dt: f64) {
        if self.events.perch.is_none() && self.events.air.is_none() {
            return;
        }
        let mut lo = l.area.clip.x - l.ground.x;
        let mut hi = l.area.clip.right() - l.ground.x;
        if let Some(d) = l.area.dock {
            match d.edge {
                Edge::Left => lo = lo.max(d.rect.right() - l.ground.x),
                Edge::Right => hi = hi.min(d.rect.x - l.ground.x),
                Edge::Bottom => {}
            }
        }
        let landing = |x: f64| safe_foot(&l.ground, x).max(lo + 34.).min(hi - 34.);
        if let Some(air) = &mut self.events.air {
            air.to = landing(air.to);
        }
        let Some(p) = &mut self.events.perch else {
            return;
        };
        let Some((spot, ledge)) = l
            .roof(p.roof)
            .and_then(|r| seat(l, r, r.x + p.ratio * r.w).map(|s| (s, r.y)))
        else {
            self.events.air = Some(Air {
                y: p.y,
                start_y: p.y,
                from: self.lx,
                to: landing(self.lx),
                vy: 0.,
            });
            self.events.perch = None;
            self.events.play(Clip::Drag);
            return;
        };
        let settling = p.elapsed < 0.14;
        p.elapsed += dt;
        let u = (p.elapsed / 0.14).min(1.);
        let k = u * u * (3. - 2. * u);
        self.lx = p.from.x + (spot.x - p.from.x) * k - l.ground.x;
        self.goal = self.lx;
        p.y = p.from.y + (spot.y - p.from.y) * k;
        p.ledge = ledge;
        if settling && u == 1. {
            self.events.play(Clip::Fall);
        }
    }
}
