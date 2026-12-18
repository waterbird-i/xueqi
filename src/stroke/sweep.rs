//! 同一笔只记每列最强的一次命中，沉降、折返和渲染频率都不追加额度。
use crate::{
    geometry::Point,
    particles::{Cursor, Particles},
    play::Play,
    snow::{CELL, Ledges, Roof},
};
use std::{collections::BTreeMap, ops::Range};

const SWEEP_MIN: f64 = 8.;
const SWEEP_REPEAT_SEC: f64 = 3.;
const SWEEP_SHARE: [f64; 3] = [0.6, 0.8, 1.];
const SWEEP_RADIUS: f64 = 24.;
const SWEEP_TAPER: f64 = 30.;
const SWEEP_BLEND: f64 = 30.;
const SWEEP_SLOPE: [f64; 3] = [0.5, 1., f64::INFINITY];
const SWEEP_LOOKAHEAD: f64 = 15.;

fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(super) fn continues(l: &Ledges, r: &Roof, x: f64, y: f64, dir: f64) -> bool {
    // 前方积雪只用于判断能否接续，不扩大取雪范围。
    let lx = x - r.x;
    let edge = lx + dir * SWEEP_LOOKAHEAD;
    let (a, b) = (lx.min(edge), lx.max(edge));
    dir != 0.
        && a >= 0.
        && b <= r.w
        && r.span_index(lx) == r.span_index(edge)
        && Play::on_snow(l, r, edge, y, true)
        && Play::visible_snow(l, r, lx, y)
        && r.span(lx).columns(a, b).all(|i| {
            let u = r.col(i);
            u <= a || u >= b || Play::visible_snow(l, r, u, y)
        })
}

#[derive(Clone, Copy, Debug, Default)]
struct Hit {
    last_sweep: f64,
    streak: usize,
}
impl Hit {
    fn touch(&mut self, now: f64, first: bool) -> usize {
        // 同一笔折返只刷新时间。按实耗时间计入空帧和停顿，容许累加误差。
        if first {
            self.streak = if now - self.last_sweep <= SWEEP_REPEAT_SEC + 1e-9 {
                (self.streak + 1).min(SWEEP_SHARE.len())
            } else {
                1
            };
        }
        self.last_sweep = now;
        self.streak - 1
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct History {
    pub(super) now: f64,
    roofs: BTreeMap<u64, Vec<Hit>>,
}
impl History {
    pub(super) fn advance(&mut self, dt: f64) {
        if dt.is_finite() && dt > 0. {
            self.now += dt;
        }
    }
    pub(super) fn retain(&mut self, ledges: &Ledges) {
        self.roofs.retain(|&id, hits| {
            if let Some(r) = ledges.roof(id) {
                hits.truncate(r.n());
                true
            } else {
                false
            }
        });
    }
}

#[derive(Clone, Debug, Default)]
struct Column {
    level: usize,
    wanted: [f64; SWEEP_SHARE.len()],
    spent: f64,
    goal: f64,
    y: f64,
}
impl Column {
    fn depth(cols: &[Self], i: usize, h0: f64) -> f64 {
        let col = &cols[i];
        let edge = i.min(cols.len() - i - 1) as f64 * CELL;
        let taper = smoothstep(edge / SWEEP_TAPER);
        let cut = |level: usize| {
            let cap = SWEEP_MIN.max(SWEEP_SHARE[level] * h0);
            col.wanted[level].min(cap * taper)
        };
        let full = cut(col.level);
        if col.level == 0 {
            return full;
        }
        // 仅在高等级一侧过渡，低等级列仍守住原有额度。邻域不跨分段和遮挡。
        let n = (SWEEP_BLEND / CELL) as usize;
        let mut depth = full;
        for j in i.saturating_sub(n)..=(i + n).min(cols.len() - 1) {
            if cols[j].level < col.level {
                let t = smoothstep(i.abs_diff(j) as f64 * CELL / SWEEP_BLEND);
                let low = cut(cols[j].level);
                depth = depth.min(low + (full - low) * t);
            }
        }
        depth
    }
    fn step(&self, neighbor: &Self) -> f64 {
        CELL * SWEEP_SLOPE[self.level.min(neighbor.level)]
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Sweep {
    initial: Vec<f32>,
    columns: Vec<Column>,
    touched: Option<Range<usize>>,
    dirty: bool,
}
impl Sweep {
    pub(super) fn new(r: &Roof) -> Self {
        Self {
            initial: r.h.clone(),
            ..Default::default()
        }
    }
    pub(super) fn mark(
        &mut self,
        l: &Ledges,
        r: &Roof,
        Point { x: lx, y }: Point,
        frac: f64,
        time: f64,
        history: &mut History,
    ) {
        if r.n() > self.initial.len() {
            self.initial.extend_from_slice(&r.h[self.initial.len()..]);
        }
        self.columns
            .resize_with(self.initial.len(), Column::default);
        let mut cols = r.span(lx).columns(lx - SWEEP_RADIUS, lx + SWEEP_RADIUS);
        // 即使遮挡比笔刷窄，也只保留与指针连通的可见雪柱。
        for i in cols.clone() {
            let u = r.col(i);
            if !Play::visible_snow(l, r, u, y) {
                if u < lx {
                    cols.start = i + 1;
                } else {
                    cols.end = i;
                    break;
                }
            }
        }
        let hits = history.roofs.entry(r.id).or_default();
        hits.resize(self.initial.len(), Hit::default());
        for i in cols {
            let c = &mut self.columns[i];
            let distance = (r.col(i) - lx).abs();
            let weight = if distance <= CELL / 2. {
                1.
            } else {
                smoothstep(1. - distance / SWEEP_RADIUS)
            };
            let initial = self.initial[i] as f64;
            if initial == 0. || weight == 0. {
                continue;
            }
            c.level = hits[i].touch(time, c.wanted[0] == 0.);
            // 保留首笔速度曲线。各级按额度同比放大，满速可达到八成和整列。
            let previous = c.wanted[c.level];
            for (level, wanted) in c.wanted[..=c.level].iter_mut().enumerate() {
                let strength = if initial <= SWEEP_MIN {
                    1.
                } else {
                    (frac * (SWEEP_SHARE[level] / SWEEP_SHARE[0])).min(1.)
                };
                *wanted = wanted.max(initial * weight * strength);
            }
            if c.wanted[c.level] > previous {
                c.y = y;
                self.dirty = true;
                let range = self.touched.get_or_insert(i..i + 1);
                range.start = range.start.min(i);
                range.end = range.end.max(i + 1);
            }
        }
    }
    pub(super) fn apply(
        &mut self,
        l: &mut Ledges,
        id: u64,
        cur: Cursor,
        p: &mut Particles,
        swept: &mut Vec<(u64, f64)>,
    ) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let Some(r) = l.roof(id) else { return };
        let Some(range) = &self.touched else { return };
        for span in &r.spans {
            let mut i = range.start.max(span.first);
            let end = range.end.min(span.limit);
            while i < end {
                let start = i;
                // 地面清空后雪面恰好落在屏幕外，不能把它误判为一段新的遮挡。
                while i < end
                    && self.columns[i].wanted[0] > 0.
                    && (r.h[i] == 0. || Play::visible_snow(l, r, r.col(i), self.columns[i].y))
                {
                    i += 1;
                }
                Self::shape(
                    &mut self.columns[start..i],
                    &self.initial[start..i],
                    &r.h[start..i],
                );
                if i < end {
                    self.columns[i].goal = r.h[i] as f64;
                    i += 1;
                }
            }
        }
        let r = l.roof_mut(id).unwrap();
        let vx = (cur.vx * 0.12).clamp(-115., 115.);
        let vy = (cur.vy * 0.08).clamp(-35., 35.) - 105.;
        let mut mass = 0.;
        for i in range.start..range.end.min(r.n()) {
            let c = &mut self.columns[i];
            let h = r.h[i] as f64;
            let take = h - c.goal;
            if take <= 0. {
                continue;
            }
            let u = r.col(i);
            let y = r.surface(u);
            let actual = r.scoop(u, u, 1., take * CELL, |_| true);
            if actual == 0. {
                continue;
            }
            c.spent += actual / CELL;
            swept.push((id, u));
            mass += actual;
            if mass > 1.6 {
                p.sweep(r.x + u, y - 2., vx, vy, mass * 0.25);
                mass = 0.;
            }
        }
    }
    fn shape(cols: &mut [Column], initial: &[f32], heights: &[f32]) {
        let len = cols.len();
        for i in 0..len {
            let h0 = initial[i] as f64;
            cols[i].goal = h0.max(heights[i] as f64 + cols[i].spent) - Column::depth(cols, i, h0);
        }
        // 厚雪只靠 30 点收口仍会形成陡壁。从两边抬高目标雪面，不额外削低相邻列。
        for i in 1..len {
            cols[i].goal = cols[i]
                .goal
                .max(cols[i - 1].goal - cols[i].step(&cols[i - 1]));
        }
        for i in (1..len).rev() {
            cols[i - 1].goal = cols[i - 1]
                .goal
                .max(cols[i].goal - cols[i].step(&cols[i - 1]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_sweep_uses_last_contact_and_includes_exactly_three_seconds() {
        let mut hit = Hit::default();
        assert_eq!(hit.touch(10., true), 0);
        assert_eq!(hit.touch(11., false), 0);
        assert_eq!(hit.touch(14., true), 1);
        assert_eq!(hit.touch(17., true), 2);
        assert_eq!(hit.touch(18., true), 2);
        assert_eq!(hit.touch(21.001, true), 0);
    }
}
