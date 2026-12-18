//! 路径留在原生侧。窗口客户区使用 DIP，布局变化、换页、隐藏都会撤销旧区域的事件。
use crate::geometry::{Point, Rect};
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
struct Zone {
    revision: u64,
    visible: Option<Rect>,
}
thread_local! {
    static ZONE:Cell<Zone>=Cell::new(Zone::default());
}
pub(crate) fn set_zone(rect: Option<Rect>) {
    let visible = rect.filter(|r| {
        r.valid() && r.x >= 0. && r.y >= 0. && r.right() <= 4096. && r.bottom() <= 4096.
    });
    let old = ZONE.get();
    if old.visible != visible {
        ZONE.set(Zone {
            revision: old.revision.wrapping_add(1).max(1),
            visible,
        });
    }
}
pub(crate) fn drop_ticket(p: Point) -> Option<u64> {
    let z = ZONE.get();
    z.visible.filter(|r| r.contains(p)).map(|_| z.revision)
}
pub(crate) fn drop_center() -> Option<Point> {
    ZONE.get()
        .visible
        .map(|r| Point::new(r.x + r.w * 0.5, r.y + r.h * 0.5))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drop_requires_same_visible_region_and_half_open_bounds() {
        let area = Rect::new(10., 30., 250., 72.);
        let center = Point::new(102., 56.);
        set_zone(Some(area));
        assert_eq!(drop_center(), Some(Point::new(135., 66.)));
        let before = drop_ticket(center).unwrap();
        assert_eq!(drop_ticket(Point::new(10., 30.)), Some(before));
        for p in [
            Point::new(260., 60.),
            Point::new(40., 102.),
            Point::new(-1., 50.),
            Point::new(f64::NAN, 55.),
        ] {
            assert!(drop_ticket(p).is_none());
        }
        set_zone(Some(area));
        assert_eq!(Some(before), drop_ticket(center));
        set_zone(None);
        assert!(drop_center().is_none());
        assert!(drop_ticket(center).is_none());
        set_zone(Some(area));
        assert_ne!(Some(before), drop_ticket(center));
        set_zone(Some(Rect::new(-10., 0., 200., 400.)));
        assert!(drop_ticket(center).is_none());
    }
}
