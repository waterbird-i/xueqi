use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[repr(C)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    pub fn distance(self, p: Self) -> f64 {
        (self.x - p.x).hypot(self.y - p.y)
    }
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[repr(C)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn edges(x: f64, y: f64, right: f64, bottom: f64) -> Self {
        Self::new(x, y, right - x, bottom - y)
    }
    pub fn right(self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(self) -> f64 {
        self.y + self.h
    }
    pub fn valid(self) -> bool {
        self.w > 0.
            && self.h > 0.
            && [self.x, self.y, self.right(), self.bottom()]
                .iter()
                .all(|v| v.is_finite())
    }
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }
    pub fn covers(self, r: Rect) -> bool {
        r.valid()
            && r.x >= self.x
            && r.y >= self.y
            && r.right() <= self.right()
            && r.bottom() <= self.bottom()
    }
    pub fn overlaps(self, r: Rect) -> bool {
        self.x < r.right() && self.right() > r.x && self.y < r.bottom() && self.bottom() > r.y
    }
    pub fn intersect(self, r: Rect) -> Self {
        Self::edges(
            self.x.max(r.x),
            self.y.max(r.y),
            self.right().min(r.right()),
            self.bottom().min(r.bottom()),
        )
    }
    pub fn translate(self, x: f64, y: f64) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            ..self
        }
    }
    pub fn scale(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s, self.w * s, self.h * s)
    }
    pub fn inset_int(self) -> Self {
        Self::edges(
            self.x.ceil(),
            self.y.ceil(),
            self.right().floor(),
            self.bottom().floor(),
        )
    }
}

/// 输入坐标始终在同一个原生全局空间。Windows 是物理像素，macOS 是翻转过 y 的点。
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    pub id: u64,
    pub bounds: Rect,
    pub work: Rect,
    pub dpi: f64,
    pub windows: bool,
    #[serde(default)]
    pub primary: bool,
}
impl Monitor {
    pub fn ratio(self) -> f64 {
        if self.windows { self.dpi.max(0.25) } else { 1. }
    }
    pub fn local(self, r: Rect) -> Rect {
        r.translate(-self.bounds.x, -self.bounds.y)
            .scale(self.ratio().recip())
    }
    pub fn global(self, r: Rect) -> Rect {
        r.scale(self.ratio())
            .translate(self.bounds.x, self.bounds.y)
    }
    pub fn point(self, p: Point) -> Point {
        Point::new(
            (p.x - self.bounds.x) / self.ratio(),
            (p.y - self.bounds.y) / self.ratio(),
        )
    }
    pub fn local_windows(self, raw: &[Window]) -> Vec<Window> {
        let extent = self.local(self.bounds);
        raw.iter()
            .enumerate()
            .filter_map(|(i, w)| {
                let b = self.local(w.rect);
                if !b.valid()
                    || b.x > extent.w + 40.
                    || b.y > extent.h + 40.
                    || b.right() < -40.
                    || b.bottom() < -40.
                {
                    return None;
                }
                Some(Window {
                    id: w.id,
                    rect: b,
                    z: i as i32,
                })
            })
            .collect()
    }
    pub fn area(self, measured: Result<Option<Dock>, ()>, bars: &[Taskbar]) -> Area {
        let all = self.local(self.bounds);
        let work = self.local(self.work);
        let mut a = Area::full(all.w, all.h);
        a.top_limit = work.y;
        if !self.windows {
            if work.y > 4. {
                a.top_limit -= 9.
            }
            match measured {
                Ok(Some(mut d)) => {
                    d.rect = self.local(d.rect).intersect(all);
                    if d.rect.valid() {
                        a.dock = Some(d)
                    }
                }
                Ok(None) => {}
                Err(()) => {
                    a.clip = Rect::edges(
                        work.x.max(0.),
                        0.,
                        all.w.min(work.right()),
                        all.h.min(work.bottom()),
                    )
                }
            }
        } else {
            a.radius = 8.;
            let bars = bars
                .iter()
                .map(|b| Taskbar {
                    rect: self.local(b.rect),
                    topmost: b.topmost,
                })
                .filter(|b| all.overlaps(b.rect))
                .collect::<Vec<_>>();
            let local = work.intersect(all);
            if local.w >= all.w * 0.5
                && local.h >= all.h * 0.5
                && (bars.is_empty() || bars.iter().any(|b| b.topmost))
            {
                a.clip = local;
                a.ground = local;
            }
            let mut x = a.clip.x;
            let mut y = a.clip.y;
            let mut right = a.clip.right();
            let mut bottom = a.clip.bottom();
            for bar in bars.iter().filter(|b| b.topmost) {
                let b = bar.rect.intersect(all);
                if b.w <= 3. || b.h <= 3. {
                    continue;
                }
                if b.w >= b.h {
                    if b.y + b.h / 2. > all.h / 2. {
                        bottom = bottom.min(b.y)
                    } else {
                        y = y.max(b.bottom())
                    }
                } else if b.x + b.w / 2. > all.w / 2. {
                    right = right.min(b.x)
                } else {
                    x = x.max(b.right())
                }
            }
            a.clip = Rect::edges(x, y, right, bottom);
        }
        a
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub id: u64,
    #[serde(flatten)]
    pub rect: Rect,
    #[serde(default)]
    pub z: i32,
}
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct Taskbar {
    #[serde(flatten)]
    pub rect: Rect,
    pub topmost: bool,
}
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Bottom,
    Left,
    Right,
}
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dock {
    #[serde(flatten)]
    pub rect: Rect,
    pub edge: Edge,
}
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub w: f64,
    pub h: f64,
    pub top_limit: f64,
    pub radius: f64,
    pub ground: Rect,
    pub clip: Rect,
    pub dock: Option<Dock>,
}
impl Area {
    pub fn full(w: f64, h: f64) -> Self {
        let r = Rect::new(0., 0., w, h);
        Self {
            w,
            h,
            top_limit: 0.,
            radius: 12.,
            ground: r,
            clip: r,
            dock: None,
        }
    }
    pub fn with_dock(mut self, x: f64, width: f64, height: f64) -> Self {
        self.dock = Some(Dock {
            rect: Rect::new(x, self.h - height, width, height),
            edge: Edge::Bottom,
        });
        self
    }
}

/// 把测量失败和确实隐藏区分开。只通过窗口编号判断，不读取任何屏幕像素。
pub fn measure_dock(b: Rect, a: Rect, mut contains: impl FnMut(Point) -> bool) -> Option<Dock> {
    fn boundary(mut inside: f64, mut outside: f64, mut test: impl FnMut(f64) -> bool) -> f64 {
        while (outside - inside).abs() > 0.5 {
            let mid = (inside + outside) * 0.5;
            if test(mid) {
                inside = mid
            } else {
                outside = mid
            }
        }
        ((inside + outside) * 0.5).round()
    }
    for (edge, inset) in [
        (Edge::Bottom, b.bottom() - a.bottom()),
        (Edge::Left, a.x - b.x),
        (Edge::Right, b.right() - a.right()),
    ] {
        let horizontal = edge == Edge::Bottom;
        let (span, depth) = if horizontal { (b.w, b.h) } else { (b.h, b.w) };
        let mut hit = |u: f64, v: f64| {
            contains(match edge {
                Edge::Bottom => Point::new(b.x + u, b.bottom() - v),
                Edge::Left => Point::new(b.x + v, b.y + u),
                Edge::Right => Point::new(b.right() - v, b.y + u),
            })
        };
        let mid = span * 0.5;
        let mut probe = (inset / 2.).max(4.);
        if !hit(mid, probe) {
            if probe == 4. || !hit(mid, 4.) {
                continue;
            }
            probe = 4.;
        }
        let size = boundary(probe, depth, |d| hit(mid, d));
        if size >= depth || !hit(mid, size * 0.5) {
            continue;
        }
        let start = boundary(mid, 0., |u| hit(u, size * 0.5));
        let end = boundary(mid, span, |u| hit(u, size * 0.5));
        if end <= start {
            continue;
        }
        let rect = if horizontal {
            Rect::new(b.x + start, b.bottom() - size, end - start, size)
        } else {
            Rect::new(
                if edge == Edge::Left {
                    b.x
                } else {
                    b.right() - size
                },
                b.y + start,
                size,
                end - start,
            )
        };
        return Some(Dock { edge, rect });
    }
    None
}
