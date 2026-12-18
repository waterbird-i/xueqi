//! 同一笔只记每列最强的一次命中，沉降、折返和渲染频率都不追加额度。
use crate::{
    particles::{Cursor, Particles},
    play::Play,
    snow::{CELL, Ledges, Roof},
};
use std::ops::Range;

const SWEEP_MIN: f64 = 8.;
const SWEEP_SHARE: f64 = 0.6;
const SWEEP_RADIUS: f64 = 24.;
const SWEEP_TAPER: f64 = 30.;
const SWEEP_SLOPE: f64 = 0.5;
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

#[derive(Clone, Debug, Default)]
struct Column {
    wanted: f64,
    spent: f64,
    goal: f64,
    y: f64,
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
    pub(super) fn mark(&mut self, l: &Ledges, r: &Roof, lx: f64, y: f64, frac: f64) {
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
        for i in cols {
            let c = &mut self.columns[i];
            let distance = (r.col(i) - lx).abs();
            let weight = if distance <= CELL / 2. {
                1.
            } else {
                smoothstep(1. - distance / SWEEP_RADIUS)
            };
            let initial = self.initial[i] as f64;
            let cut = initial * weight * if initial <= SWEEP_MIN { 1. } else { frac };
            if cut > c.wanted {
                c.y = y;
                c.wanted = cut;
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
                    && self.columns[i].wanted > 0.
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
        for (i, c) in cols.iter_mut().enumerate() {
            let edge = i.min(len - i - 1) as f64 * CELL;
            let h0 = initial[i] as f64;
            let cap = SWEEP_MIN.max(SWEEP_SHARE * h0);
            c.goal = h0.max(heights[i] as f64 + c.spent)
                - c.wanted.min(cap * smoothstep(edge / SWEEP_TAPER));
        }
        // 厚雪只靠 30 点收口仍会形成陡壁。从两边抬高目标雪面，不额外削低相邻列。
        for i in 1..len {
            cols[i].goal = cols[i].goal.max(cols[i - 1].goal - CELL * SWEEP_SLOPE);
        }
        for i in (1..len).rev() {
            cols[i - 1].goal = cols[i - 1].goal.max(cols[i].goal - CELL * SWEEP_SLOPE);
        }
    }
}
