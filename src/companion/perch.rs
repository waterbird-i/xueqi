//! 窗沿只保存本屏活动窗的编号和相对落点。雪层的离屏缓存不能作为支撑。
use super::{Companion, clips::Clip, events::Air, jump::safe_foot};
use crate::{
    geometry::{Edge, Point, Rect},
    snow::{Ledges, Roof},
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Perch {
    pub roof: u64,
    pub walk: Option<super::motion::Walk>,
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
        // 只有主动松手才抛出。取消拖拽仍走 release，慢放仍可吸附到窗沿。
        if let (Some(swing), Some(air)) = (self.events.swing, &mut self.events.air) {
            let velocity = swing.release_velocity(Point::new(self.lx, air.y));
            if velocity != Point::default() {
                self.events.flight_vx = velocity.x;
                air.vy = velocity.y;
                return;
            }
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
                walk: None,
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
            // 横飞时按脚底经过的线段与积雪表面求交。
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
                walk: None,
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
            if air.vy < 0. {
                // 按头顶剩余空间限制上抛速度，让弧线在屏幕内自然到达最高点。
                let ceiling = l.area.top_limit.max(l.area.clip.y) + 68.;
                let height = (air.y - ceiling).max(0.);
                air.vy = air.vy.max(-(2. * Air::GRAVITY * height).sqrt());
            }
            let vx = &mut self.events.flight_vx;
            if *vx != 0. {
                // 对水平阻力做时间积分。先更新轨迹，step_events 再移动脚底，保留窗沿检测起点。
                let decay = (-0.85 * dt).exp();
                air.from = (air.from + *vx * (1. - decay) / 0.85)
                    .max(lo + 34.)
                    .min(hi - 34.);
                *vx *= decay;
                air.to = landing(air.from);
            } else {
                air.to = landing(air.to);
            }
        }
        let Some(p) = &mut self.events.perch else {
            return;
        };
        // 先沿窗沿走一小步，再由 seat 校验支撑。窗口平移和缩放只改变世界坐标。
        self.walking = false;
        if p.elapsed >= 0.14
            && let Some(r) = l.roof(p.roof)
            && self.events.current.is_none_or(|a| a.name == Clip::Idle)
        {
            let x = p.ratio * r.w;
            if p.walk.is_none() && self.time >= self.walk_at && r.height(x) > 0.5 {
                self.walk_at = self.time + 14.;
                let to = x + if x < r.w / 2. { 36. } else { -36. };
                if seat(l, r, r.x + to).is_some_and(|s| (s.x - r.x - to).abs() < 0.01) {
                    self.dir = (to - x).signum();
                    p.walk = Some(super::motion::Walk::plan(0, x, to));
                }
            }
            if let Some(w) = &mut p.walk {
                let step = dt.min(w.duration - w.elapsed);
                let next = x + (w.to - w.from) * step / w.duration;
                if r.height(next) > 0.5
                    && seat(l, r, r.x + next).is_some_and(|s| (s.x - r.x - next).abs() < 0.01)
                {
                    p.ratio = next / r.w;
                    w.elapsed += step;
                    self.walking = true;
                    self.events.current = None;
                    self.events.idle_at = None;
                }
                if !self.walking || w.elapsed >= w.duration {
                    p.walk = None;
                }
            }
        }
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
