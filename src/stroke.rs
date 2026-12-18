//! 鼠标时间独立于物理 dt。按实耗时间拟合速度，起步先保留完整轨迹，确认后只处理一次。
use crate::{
    geometry::Point,
    particles::{Cursor, Particles},
    play::Play,
    snow::{CELL, Ledges},
};
use serde::Serialize;
use std::collections::BTreeMap;
mod sweep;
const DEAD: f64 = 18.;
const SWEEP: f64 = 380.;
const EXIT: f64 = 310.;
const SWEEP_SCALE: f64 = 1550.;
const SWEEP_LOW: f64 = 0.045;
const SWEEP_HIGH: f64 = 0.75;
const START: f64 = 22.;
const WINDOW: f64 = 0.1;
const MAX_SAMPLES: usize = 32;
const GAP: f64 = 1. / 60.;

#[derive(Clone, Copy, Debug)]
struct Sample {
    prev: Cursor,
    cur: Cursor,
    time: f64,
    dt: f64,
    length: f64,
}
#[derive(Clone, Copy, Debug, Default)]
struct Measure {
    time: f64,
    distance: f64,
    speed: f64,
    spread: f64,
}
fn measure(trail: &[Sample], first: usize) -> Measure {
    let mut m = Measure::default();
    let (mut t, mut d, mut tt, mut td, mut lo, mut hi) = (0., 0., 0., 0., 0_f64, 0_f64);
    for s in trail.iter().skip(first) {
        m.time += s.dt;
        m.distance += s.length;
        t += m.time;
        d += m.distance;
        tt += m.time * m.time;
        td += m.time * m.distance;
        let delta = m.distance - SWEEP * m.time;
        lo = lo.min(delta);
        hi = hi.max(delta);
    }
    let n = (trail.len() + 1 - first) as f64;
    if m.time != 0. {
        m.speed = (n * td - t * d) / (n * tt - t * t);
    }
    m.spread = hi - lo;
    m
}
fn robust_speed(trail: &[Sample], m: Measure) -> f64 {
    let (mut first, mut second, mut outlier) = (0., 0_f64, None);
    for s in trail.iter().skip(1) {
        let error = (s.length - m.speed * s.dt).abs();
        if error > first {
            second = first;
            first = error;
            outlier = Some(s);
        } else {
            second = second.max(error)
        }
    }
    if first - second <= 2. || trail.len() < 5 {
        return m.speed;
    }
    let o = outlier.unwrap();
    (m.speed + (m.distance - o.length) / (m.time - o.dt)) / 2.
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Run {
    pub roof: u64,
    pub dir: f64,
    pub level: f64,
    pub distance: f64,
    pub stack: Option<u64>,
    pub sent: bool,
}
#[derive(Debug, Clone)]
pub struct Stroke {
    pub rolled: Vec<f64>,
    pub swept: Vec<(u64, f64)>,
    pub cursor: Option<Cursor>,
    trail: Vec<Sample>,
    sweep_roof: Option<u64>,
    sweeps: BTreeMap<u64, sweep::Sweep>,
    history: sweep::History,
    pub sweeping: bool,
    pub starting: bool,
    base: f64,
    excess: f64,
    evidence_time: f64,
    idle: f64,
    pub run: Option<Run>,
    pub carry: f64,
}
impl Default for Stroke {
    fn default() -> Self {
        Self {
            rolled: vec![],
            swept: vec![],
            cursor: None,
            trail: Vec::with_capacity(MAX_SAMPLES),
            sweep_roof: None,
            sweeps: BTreeMap::new(),
            history: sweep::History::default(),
            sweeping: false,
            starting: true,
            base: 0.,
            excess: 0.,
            evidence_time: 0.,
            idle: 0.,
            run: None,
            carry: 0.,
        }
    }
}
impl Stroke {
    fn follows(&self, prev: Cursor, cur: Cursor) -> bool {
        self.run.is_some_and(|r| {
            (cur.x - prev.x) * r.dir >= 0.
                && (cur.y - prev.y).abs() <= 1.
                && (cur.y - r.level).abs() <= 1.
                && prev.vx * r.dir >= DEAD.max(1.6 * prev.vy.abs())
        })
    }
    pub fn reset(&mut self) {
        // 暂停、切换设置或拖拽会中断采样，恢复后不沿用旧的连划记录。
        self.history = sweep::History::default();
        self.end_stroke();
    }
    fn end_stroke(&mut self) {
        self.cursor = None;
        self.trail.clear();
        self.sweeping = false;
        self.starting = true;
        self.base = 0.;
        self.excess = 0.;
        self.evidence_time = 0.;
        self.idle = 0.;
        self.stop();
    }
    fn stop(&mut self) {
        self.sweep_roof = None;
        self.sweeps.clear();
        self.run = None;
        self.carry = 0.;
    }
    pub fn sample(
        &mut self,
        pos: Option<Point>,
        dt: f64,
        l: &mut Ledges,
        play: &mut Play,
        p: &mut Particles,
    ) -> Option<Cursor> {
        self.history.advance(dt);
        self.rolled.clear();
        self.swept.clear();
        let Some(pos) = pos.filter(|v| dt > 0. && dt <= 0.25 && Play::inside(l, v.x, v.y)) else {
            self.end_stroke();
            return None;
        };
        let mut cur = Cursor {
            x: pos.x,
            y: pos.y,
            vx: 0.,
            vy: 0.,
        };
        let Some(prev) = self.cursor.replace(cur) else {
            return Some(cur);
        };
        let dx = cur.x - prev.x;
        let dy = cur.y - prev.y;
        let a = 1. - (-dt / 0.04).exp();
        cur.vx = prev.vx + (dx / dt - prev.vx) * a;
        cur.vy = prev.vy + (dy / dt - prev.vy) * a;
        self.cursor = Some(cur);
        if play.drag.is_some() {
            self.reset();
            return Some(cur);
        }
        let wobble = dx == 0.
            && dy != 0.
            && self.follows(prev, cur)
            && self
                .run
                .and_then(|r| l.roof(r.roof))
                .is_some_and(|r| Play::on_snow(l, r, cur.x - r.x, cur.y, false));
        let length = if wobble { 0. } else { dx.hypot(dy) };
        let elapsed = self.idle + dt;
        if length == 0. {
            if self.trail.is_empty() && self.starting {
                return Some(cur);
            }
            self.idle += dt;
            if self.starting
                && self.trail.len() > 1
                && self.trail.last().is_some_and(|s| s.length != 0.)
            {
                let m = measure(&self.trail, 1);
                if m.time >= 0.05
                    && m.distance >= START
                    && m.speed >= SWEEP
                    && m.spread <= 1. + 1e-7
                {
                    self.commit(true, m.speed, l, play, p);
                }
            }
            if self.idle >= 1. / DEAD {
                if self.starting {
                    while self.trail.last().is_some_and(|s| s.length == 0.) {
                        self.trail.pop();
                    }
                    let m = measure(&self.trail, usize::from(self.trail.len() > 1));
                    self.commit(
                        m.speed >= SWEEP && (self.run.is_none() || m.distance >= START),
                        m.speed,
                        l,
                        play,
                        p,
                    );
                }
                self.end_stroke();
                self.cursor = Some(cur);
                return Some(cur);
            }
        } else {
            self.idle = 0.;
        }
        if !self.starting
            && !self.sweeping
            && self.base < SWEEP / 2.
            && length + 1. >= SWEEP * elapsed
            && length > self.base * elapsed + 1.
        {
            self.trail.clear();
            self.starting = true;
        }
        self.trail.push(Sample {
            prev,
            cur,
            time: self.history.now,
            dt,
            length,
        });
        if self.starting {
            if length == 0. && self.trail.len() < MAX_SAMPLES {
                return Some(cur);
            }
            let first = self.trail[0];
            let m = measure(&self.trail, 1);
            if m.distance + first.length - 1. > SWEEP * (m.time + first.dt + GAP) {
                self.commit(
                    true,
                    (m.distance + first.length) / (m.time + first.dt),
                    l,
                    play,
                    p,
                );
            } else if m.distance + 1. < SWEEP * (m.time - GAP) {
                self.commit(false, m.speed, l, play, p);
            } else if self.trail.len() >= MAX_SAMPLES
                || m.time >= WINDOW - 1e-8 && (self.trail.len() >= 4 || m.time >= 0.15)
            {
                let near = (m.speed - SWEEP).abs() * m.time <= 1.;
                let noisy = m.spread > 3. && m.spread > (m.distance - SWEEP * m.time).abs() + 1.;
                if (near || noisy) && m.time < 0.15 && self.trail.len() < MAX_SAMPLES {
                    return Some(cur);
                }
                let speed = robust_speed(&self.trail, m);
                self.commit(
                    speed * m.time + 0.5 >= SWEEP * m.time || m.spread < 1. - 1e-7,
                    speed,
                    l,
                    play,
                    p,
                );
            }
        } else {
            let margin = (self.base - EXIT).clamp(0., 2. / WINDOW);
            let threshold = if self.sweeping { EXIT } else { SWEEP + margin };
            let diff = length - threshold * dt;
            self.excess = (self.excess + if self.sweeping { -diff } else { diff }).max(0.);
            self.evidence_time = if self.excess != 0. {
                self.evidence_time + dt
            } else {
                0.
            };
            if length != 0. {
                let change = self.excess > 1. + threshold * GAP;
                let estimate = if self.sweeping && change {
                    EXIT - self.excess / self.evidence_time
                } else {
                    self.base
                };
                self.commit(self.sweeping ^ change, estimate, l, play, p);
            } else {
                self.trail.clear();
            }
        }
        Some(cur)
    }
    fn commit(
        &mut self,
        fast: bool,
        speed: f64,
        l: &mut Ledges,
        play: &mut Play,
        p: &mut Particles,
    ) {
        let changed = fast != self.sweeping;
        if changed {
            self.stop()
        }
        for i in 0..self.trail.len() {
            let step = self.trail[i];
            if step.length != 0. {
                self.paint(step, fast, l, play, p);
            }
        }
        self.trail.clear();
        if self.starting || changed {
            self.base = if fast { 0. } else { speed };
            self.excess = 0.;
            self.evidence_time = 0.;
        }
        self.sweeping = fast;
        self.starting = false;
    }
    fn paint(
        &mut self,
        Sample {
            prev,
            cur,
            time,
            dt,
            length,
        }: Sample,
        fast: bool,
        l: &mut Ledges,
        play: &mut Play,
        p: &mut Particles,
    ) {
        let (dx, dy) = (cur.x - prev.x, cur.y - prev.y);
        let speed = cur.vx.hypot(cur.vy);
        let horizontal = dx.abs() >= 1.6 * dy.abs();
        if !fast && (speed < DEAD || dx == 0. || !horizontal && !self.follows(prev, cur)) {
            self.stop();
            return;
        }
        let dir = if dx == 0. { 0. } else { dx.signum() };
        if self.run.is_some_and(|r| r.dir != dir) {
            self.stop();
        }
        let span = if fast { length } else { dx.abs() };
        let stride = CELL.max(span / 2048.);
        if fast && self.sweeps.is_empty() {
            self.history.retain(l);
            self.sweeps
                .extend(l.iter().map(|r| (r.id, sweep::Sweep::new(r))));
        }
        let frac = ((speed.max(length / dt) - EXIT) / SWEEP_SCALE).clamp(SWEEP_LOW, SWEEP_HIGH);
        let mut d = stride - self.carry;
        while d <= span + 1e-7 {
            let x = prev.x + dx * d / span;
            let y = prev.y + dy * d / span;
            d += stride;
            let mut hit = std::iter::once(&l.ground)
                .chain(l.list.iter())
                .find(|r| Play::on_snow(l, r, x - r.x, y, fast));
            if fast {
                hit = hit.or_else(|| {
                    l.roof(self.sweep_roof?)
                        .filter(|r| sweep::continues(l, r, x, y, dir))
                });
                self.sweep_roof = hit.map(|r| r.id);
            }
            let Some(r) = hit else {
                self.run = None;
                continue;
            };
            let lx = x - r.x;
            let roof = r.id;
            if fast {
                self.sweeps
                    .entry(roof)
                    .or_insert_with(|| sweep::Sweep::new(r))
                    .mark(l, r, Point::new(lx, y), frac, time, &mut self.history);
                continue;
            }
            if self.run.is_none_or(|r| r.roof != roof) {
                self.run = Some(Run {
                    roof,
                    dir,
                    level: cur.y,
                    distance: 0.,
                    stack: None,
                    sent: false,
                });
            }
            let run = self.run.as_mut().unwrap();
            run.distance += stride;
            if run
                .stack
                .and_then(|id| play.stack(id))
                .and_then(|s| s.fall)
                .is_some_and(|f| f.kick)
            {
                run.sent = true;
            }
            if !run.sent && run.distance >= START {
                run.stack = play.roll(l, roof, lx, dir, run.stack, y);
                if roof == crate::snow::GROUND
                    && run
                        .stack
                        .and_then(|id| play.stack(id))
                        .is_some_and(|s| (s.lx - lx).abs() < CELL)
                {
                    self.rolled.push(lx);
                }
            }
        }
        if fast {
            for (&id, sweep) in &mut self.sweeps {
                sweep.apply(l, id, cur, p, &mut self.swept);
            }
        }
        if horizontal && let Some(run) = self.run.as_mut() {
            run.level = cur.y;
        }
        self.carry = (span + self.carry + 1e-7) % stride;
    }
}
