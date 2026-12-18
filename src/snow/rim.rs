//! 物理接触和绘制共享圆角、雪檐和接缝轮廓。左右独立判断，车道仍由 Span 划分。
use super::{Rim, Roof, Side};
use crate::companion::motion::ramp;

#[derive(Clone, Copy)]
pub(crate) struct Join {
    pub merged: bool,
    pub bottom: f64,
    pub overhang: f64,
    pub height: f64,
    weight: f64,
    wing_y: f64,
    dock_y: f64,
    radius: f64,
}
fn mix(a: f64, b: f64, k: f64) -> f64 {
    a + (b - a) * k
}
fn shoulder(t: f64) -> f64 {
    (1. - (1. - t).powi(2)).max(0.).sqrt()
}

impl Rim {
    pub(crate) fn join(&self, g: &Roof, i: usize) -> Join {
        let top = g.spans[1];
        let wing = g.spans[2 * i];
        let height = if top.first < top.limit {
            g.crust_height(if i == 0 { top.first } else { top.limit - 1 })
        } else {
            0.
        };
        let present = wing.first < wing.limit && wing.width() >= 2.;
        let wing_y = g.y
            - if present {
                g.crust_height(if i == 0 { wing.limit - 1 } else { wing.first })
            } else {
                0.
            };
        let dock_y = g.y + self.step.drop;
        let corner = dock_y + self.radius;
        let contact = present && height > 1.;
        let merged = contact && wing_y <= corner + 2.;
        let room = wing.width();
        let cap = if room >= 10. {
            11_f64.min(self.radius * 0.55).min(room * 0.35)
                * ramp(height, 8., 110.)
                * ramp(wing_y, corner + 2., corner + 18.)
        } else {
            0.
        };
        Join {
            merged,
            height,
            wing_y,
            dock_y,
            radius: self.radius,
            overhang: self.sides[i].overhang.min(cap),
            weight: if merged {
                ramp(wing_y, corner + 2., dock_y - 10.)
            } else {
                0.
            },
            bottom: if contact {
                ramp(wing_y, corner + 20., corner + 2.)
            } else {
                0.
            },
        }
    }
    pub(crate) fn surface(&self, g: &Roof, x: f64, h: f64, on_dock: bool) -> f64 {
        let i = usize::from(x - self.step.start > self.step.end - x);
        let side = self.sides[i];
        let d = (side.edge - x) * side.dir;
        if on_dock && d >= self.radius {
            return g.y + self.step.drop - h;
        }
        if !on_dock && (-d >= self.radius || h <= 0.) {
            return g.y - h;
        }
        let join = self.join(g, i);
        if on_dock {
            join.profile(d, h).0
        } else {
            join.wing(-d, g.y - h)
        }
    }
}
impl Join {
    fn seam(self) -> f64 {
        (self.radius * 0.7).min(13.)
    }
    pub fn wing(self, d: f64, top: f64) -> f64 {
        let w = self.seam();
        if self.merged {
            mix(
                top,
                self.dock_y - self.height,
                self.weight * ramp(-d, -w, w),
            )
        } else if top < self.dock_y && d < self.radius.min(18.) {
            mix(self.dock_y, top, shoulder(d / self.radius.min(18.)))
        } else {
            top
        }
    }
    // d 是向内的水平距离。外伸段沿圆角下缘收口，只有从上方落下才会击中。
    pub fn profile(self, d: f64, h: f64) -> (f64, f64) {
        let y = self.dock_y;
        let r = self.radius;
        if d >= r {
            return (y - h, y);
        }
        let ov = self.overhang;
        let deep = ramp(h, 6., 26.);
        let tip = y + r - (r + h * 0.42) * deep * ramp(ov, 0.5, 4.);
        let base = if d >= 0. {
            y + r - (r * r - (r - d).powi(2)).max(0.).sqrt()
        } else {
            mix(tip, y + r, (1. + d / ov.max(1e-9)).max(0.).powf(1.85))
        };
        if h <= 0.01 {
            return (base, base);
        }
        let u = ((d + ov) / (r + ov)).clamp(0., 1.);
        let thin = base - h * ramp(u, 0., 1.);
        let thick = mix(tip, y - h, shoulder(u));
        let top = mix(thin, thick, deep).min(base);
        let w = self.seam();
        let fused = mix(self.wing_y, y - h, ramp(d, -w, w));
        (mix(top, fused, self.weight).min(base), base)
    }
}
impl Side {
    pub(super) fn grow(&mut self, h: f64, radius: f64) {
        if h <= 0.5 {
            self.overhang = 0.;
            self.previous = 0.;
        } else if h > self.last_height {
            self.overhang = (self.overhang + (h - self.last_height) * 0.16)
                .min(11.)
                .min(radius * 0.55);
        } else if h < self.last_height {
            self.overhang = self.overhang.min(h * 0.16);
        }
        self.last_height = h;
    }
}

impl Roof {
    /// 用同一条休止坡线配平两侧真实雪柱。只在可承雪的列之间搬运，空隙仍由雪檐和滑落雪团处理。
    pub(super) fn settle_edge(&mut self, side: usize, dt: f64) {
        use super::CELL;
        let top = self.spans[1];
        let wing = self.spans[2 * side];
        if top.limit <= top.first + 1 || wing.limit <= wing.first + 1 {
            return;
        }
        let edge = if side == 0 { top.first } else { top.limit };
        let (mut left, mut right) = if side == 0 {
            (wing.limit - wing.first, (top.limit - top.first) / 2)
        } else {
            ((top.limit - top.first) / 2, wing.limit - wing.first)
        };
        // 车身覆盖的列仍归铲车独占，不能通过沉降把雪填回铲刃下。
        for wall in [top, wing]
            .into_iter()
            .filter_map(|s| s.plow.filter(|w| w.active))
        {
            let start = (wall.front.min(wall.rear) / CELL).floor() as usize;
            let end = (wall.front.max(wall.rear) / CELL).ceil() as usize;
            if start < edge {
                left = left.min(edge.saturating_sub(end + 1));
            }
            if end >= edge {
                right = right.min(start.saturating_sub(edge));
            }
        }
        if left == 0 || right == 0 {
            return;
        }
        let elevation = |i: usize| (self.h[i] - self.drop[i]) as f64;
        let a = elevation(edge - 1);
        let b = elevation(edge);
        let high_left = a > b;
        let from_top = high_left == (side == 1);
        let source = if high_left { edge - 1 } else { edge };
        if (a - b).abs() <= CELL * 0.62
            || from_top && self.h[source] <= 26. && a.min(b) < -self.drop[source] as f64
        {
            return;
        }
        let (supply, room) = if high_left {
            (left, right)
        } else {
            (right, left)
        };
        let column = |out: bool, k: usize| {
            if high_left == out {
                edge - 1 - k
            } else {
                edge + k
            }
        };
        // 高差对应的临界斜率与地面松弛一致。坡脚和坡肩只移动能支持的那部分雪。
        let band = ((a - b).abs() * 0.085).clamp(0.01, 24.);
        let shoulder = |d: f64| {
            if d >= band {
                d
            } else {
                (d + band).max(0.).powi(2) / (4. * band)
            }
        };
        let amount = |g: &Roof, out: bool, k: usize, level: f64| {
            let i = column(out, k);
            let h = g.h[i] as f64;
            let dist = (k as f64 + 0.5) * CELL;
            let target = level + g.drop[i] as f64;
            if out {
                shoulder(h - target - dist * 0.48).min((h - if from_top { 9. } else { 0. }).max(0.))
            } else {
                shoulder(target - dist * 0.48 - h).min((g.max_h * g.cap_at(i) - h).max(0.))
            }
        };
        let budget = |out: bool, level: f64| {
            let mut total = 0.;
            for k in 0..if out { supply } else { room } {
                let dh = amount(self, out, k, level);
                if dh <= 0. {
                    break;
                }
                total += dh;
            }
            total
        };
        let (mut lo, mut hi) = (a.min(b), a.max(b));
        for _ in 0..18 {
            let mid = (lo + hi) * 0.5;
            if budget(true, mid) > budget(false, mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let level = (lo + hi) * 0.5;
        let take = budget(true, level);
        let fill = budget(false, level);
        let flow = take.min(fill) * (1. - (-18. * dt).exp());
        if flow < 1e-5 {
            return;
        }
        for (out, n, factor) in [(true, supply, -flow / take), (false, room, flow / fill)] {
            for k in 0..n {
                let dh = amount(self, out, k, level);
                if dh <= 0. {
                    break;
                }
                let i = column(out, k);
                self.h[i] = (self.h[i] as f64 + factor * dh) as f32;
            }
        }
    }
}
