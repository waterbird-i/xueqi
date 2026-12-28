use super::events::Grab;
use crate::geometry::Point;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Swing {
    pivot: Point,
    grip: Point,
    last_x: f64,
    velocity: f64,
    angle: f64,
    omega: f64,
}

impl Swing {
    // 原作第 7 帧最接近悬垂，脸仍向右偏 0.08 弧度，镜像时只反转这部分校正。
    pub(super) const FRAME: usize = 6;
    const LIMIT: f64 = 35_f64.to_radians();

    pub(super) fn new(grab: Grab, ground_x: f64, dir: f64, previous: Option<Self>) -> Self {
        let pivot = Point::new(grab.start.x - ground_x - grab.lx, grab.start.y - grab.foot);
        let mut swing = Self {
            pivot,
            grip: pivot,
            last_x: grab.lx,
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

    pub(super) fn advance(&mut self, dt: f64, held_x: Option<f64>) {
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        let dt = dt.min(1. / 15.);
        // 只采样本帧最终支点，忽略 1 个逻辑像素内的抖动。松手后不再施加指针冲量。
        let speed = held_x.map(|x| {
            let dx = x - self.last_x;
            let travel = dx - dx.clamp(-1., 1.);
            self.last_x += travel;
            travel / dt
        });
        if held_x.is_none() {
            // 换抓点留下的偏移随下落消退，接回原来的落脚位置。
            let settle = 1. - (-dt * 16.).exp();
            self.grip.x += (self.pivot.x - self.grip.x) * settle;
            self.grip.y += (self.pivot.y - self.grip.y) * settle;
        }
        // 场景步长最多 1/15 秒。拆成小步，让不同刷新率下的阻尼和换向手感一致。
        let steps = (dt * 240.).ceil() as usize;
        let h = dt / steps as f64;
        let blend = 1. - (-h / 0.03).exp();
        for _ in 0..steps {
            if let Some(speed) = speed {
                let next = (self.velocity + (speed - self.velocity) * blend).clamp(-1600., 1600.);
                // 画布向下为正，向右加速时顺时针转动，脚滞后在左侧。
                self.omega += (next - self.velocity) * self.angle.cos() / 64.;
                self.velocity = next;
            }
            self.omega -= (125. * self.angle.sin() + 10. * self.omega) * h;
            self.angle += self.omega * h;
            if self.angle.abs() > Self::LIMIT {
                self.angle = self.angle.clamp(-Self::LIMIT, Self::LIMIT);
                self.omega = 0.;
            }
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
