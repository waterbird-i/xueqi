use super::events::Grab;
use crate::geometry::Point;
use std::f64::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Swing {
    pivot: Point,
    grip: Point,
    last: Point,
    sample_dt: f64,
    velocity: f64,
    throw_velocity: Point,
    angle: f64,
    omega: f64,
}

impl Swing {
    // 原作第 7 帧最接近悬垂，脸仍向右偏 0.08 弧度，镜像时只反转这部分校正。
    pub(super) const FRAME: usize = 6;
    // 限制角速度，保证即使每秒只有 15 帧，相邻两帧也不会转过半圈。
    const MAX_OMEGA: f64 = 28.;

    pub(super) fn new(grab: Grab, ground_x: f64, dir: f64, previous: Option<Self>) -> Self {
        let pivot = Point::new(grab.start.x - ground_x - grab.lx, grab.start.y - grab.foot);
        let mut swing = Self {
            pivot,
            grip: pivot,
            last: Point::new(grab.lx, grab.foot),
            ..Self::default()
        };
        if let Some(old) = previous {
            // 半空换抓点时反算手指下的原图坐标，保留当时的倾斜和角速度。
            let inverse = old.rotation(Point::default(), dir).inverse();
            swing.grip = inverse.apply(pivot.x, pivot.y);
            swing.angle = old.angle;
            swing.omega = old.omega;
        }
        swing
    }

    fn travel(&self, at: Point) -> Point {
        let axis = |d: f64| d - d.clamp(-1., 1.);
        Point::new(axis(at.x - self.last.x), axis(at.y - self.last.y))
    }

    fn filtered_velocity(&self, travel: Point, dt: f64) -> Point {
        // 最近几十毫秒的位移决定出手速度，反向甩动时不带入上一个方向的速度。
        let blend = 1. - (-dt / 0.035).exp();
        let axis = |v: f64, d: f64| {
            let v = if v * d < 0. { 0. } else { v };
            (v + (d / dt - v) * blend).clamp(-2800., 2800.)
        };
        Point::new(
            axis(self.throw_velocity.x, travel.x),
            axis(self.throw_velocity.y, travel.y),
        )
    }

    pub(super) fn release_velocity(&self, at: Point) -> Point {
        if self.sample_dt <= 0. {
            return Point::default();
        }
        // 松手坐标可能比最近一帧更新。相同坐标不能重复算作一次急停。
        let travel = self.travel(at);
        let v = if travel == Point::default() {
            self.throw_velocity
        } else {
            self.filtered_velocity(travel, self.sample_dt)
        };
        let launch = |v: f64| v.signum() * (v.abs() - 90.).max(0.) * 0.65;
        Point::new(
            launch(v.x).clamp(-1350., 1350.),
            launch(v.y).clamp(-1100., 1100.),
        )
    }

    pub(super) fn advance(&mut self, dt: f64, held: Option<Point>) {
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        let dt = dt.min(1. / 15.);
        // 只采样本帧最终支点，忽略 1 个逻辑像素内的抖动。松手后不再施加指针冲量。
        let speed = held.map(|at| {
            let travel = self.travel(at);
            // 首帧从抓起到当前位置没有可靠的用时，只作为抛飞测速的起点。
            if self.sample_dt > 0. {
                self.throw_velocity = self.filtered_velocity(travel, dt);
            }
            self.last.x += travel.x;
            self.last.y += travel.y;
            self.sample_dt = dt;
            travel.x / dt
        });
        if held.is_none() {
            // 换抓点留下的偏移随下落消退，接回原来的落脚位置。
            let settle = 1. - (-dt * 16.).exp();
            self.grip.x += (self.pivot.x - self.grip.x) * settle;
            self.grip.y += (self.pivot.y - self.grip.y) * settle;
        }
        // 场景步长最多 1/15 秒。拆成小步，让不同刷新率下的阻尼和换向手感一致。
        let steps = (dt * 240.).ceil() as usize;
        let h = dt / steps as f64;
        let blend = 1. - (-h / 0.02).exp();
        for _ in 0..steps {
            if let Some(speed) = speed {
                let next = (self.velocity + (speed - self.velocity) * blend).clamp(-2800., 2800.);
                // 画布向下为正，向右加速时顺时针转动，脚滞后在左侧。
                self.omega += (next - self.velocity) * self.angle.cos() / 64.;
                self.velocity = next;
            }
            // 轻摆沿用原来的阻尼，快速甩动时减小阻尼，让惯性足够的摆动越过最高点。
            let damping = 2.5 + 7.5 / (1. + (self.omega / 16.).powi(4));
            self.omega -= (125. * self.angle.sin() + damping * self.omega) * h;
            self.omega = self.omega.clamp(-Self::MAX_OMEGA, Self::MAX_OMEGA);
            self.angle += self.omega * h;
        }
        if self.angle.abs() > PI {
            self.angle = (self.angle + PI).rem_euclid(TAU) - PI;
        }
        if self.angle.abs() < 0.002 && self.omega.abs() < 0.02 {
            self.angle = 0.;
            self.omega = 0.;
        }
    }

    pub(crate) fn rotation(self, origin: Point, dir: f64) -> Rotation {
        Rotation {
            from: Point::new(origin.x + self.grip.x, origin.y + self.grip.y),
            to: Point::new(origin.x + self.pivot.x, origin.y + self.pivot.y),
            angle: self.angle + dir * 0.08,
        }
    }
}

pub(crate) struct Rotation {
    from: Point,
    to: Point,
    pub(crate) angle: f64,
}

impl Rotation {
    fn inverse(self) -> Self {
        Self {
            from: self.to,
            to: self.from,
            angle: -self.angle,
        }
    }

    pub(crate) fn apply(&self, x: f64, y: f64) -> Point {
        let (s, c) = self.angle.sin_cos();
        let (dx, dy) = (x - self.from.x, y - self.from.y);
        Point::new(self.to.x + dx * c - dy * s, self.to.y + dx * s + dy * c)
    }
}
