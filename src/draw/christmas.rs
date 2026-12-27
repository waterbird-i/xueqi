use super::*;

// 原作帧按 200 格内的脸部上缘和倾角定位。出场前九帧还没有脸，退场最后几帧已飞出画面。
fn original_brim(frame: crate::companion::clips::Frame) -> Option<(Point, f64)> {
    let i = frame.index;
    let (x, y, tilt) = match frame.name {
        Original::Idle => (-4., 47., 0.),
        Original::Drag => *[
            (-27., 56., 0.26),
            (-27., 56., 0.26),
            (-27., 56., 0.26),
            (-25., 56., 0.24),
            (-21., 58., 0.18),
            (-18., 59., 0.12),
            (3., 61., -0.08),
            (7., 60., -0.13),
            (18., 57., -0.24),
            (3., 61., -0.08),
            (-17., 59., 0.10),
            (-20., 58., 0.16),
            (-23., 57., 0.20),
            (-27., 56., 0.26),
        ]
        .get(i)?,
        Original::Fall => match i {
            0 => (-3., 28., 0.06),
            1 => (-4., 45., 0.04),
            2 => (-4., 58., 0.03),
            3 => (-4., 62., 0.),
            4 | 5 => (-5., 59., 0.),
            6 => (-9., 70., -0.13),
            7 => (-9., 54., -0.08),
            8..=16 => (-9., 58., -0.06),
            17 | 18 => (-13., 58., -0.06),
            _ => (-4., 46., 0.),
        },
        Original::Appear => match i {
            0..=8 => return None,
            9 => (1., 95., 0.1),
            10..=14 => (0., 87., -0.05),
            15 => (-3., 7., -0.08),
            16 => (14., 52., -0.09),
            17..=25 => (16., 41., -0.08),
            26 | 27 => (3., 43., 0.),
            _ => (-4., 44., 0.),
        },
        Original::Exit => match i {
            0..=4 => (-4., 47., 0.),
            5..=13 => (-4., 60., 0.),
            14 | 15 => (-4., 36., 0.),
            16 | 17 => (-4., 11., 0.),
            18 => (-4., -8., 0.),
            19 => (-4., -41., 0.),
            _ => return None,
        },
    };
    Some((Point::new(x + tilt * 36., y + 2. - frame.baseline), tilt))
}
impl Actors {
    pub(super) fn ink_hat(&mut self, pose: &Pose, x: f64, y: f64, dir: f64) {
        let (p, tilt) = if let Some(frame) = pose.original {
            let Some(anchor) = original_brim(frame) else {
                return;
            };
            (Point::new(anchor.0.x, anchor.0.y + pose.y), anchor.1)
        } else {
            (pose.local(0., -42.), pose.tilt)
        };
        let size = 112. * (1. + pose.squish * 0.48);
        let a = tilt - 0.08;
        let offset = size * 0.18;
        self.square(
            "santa",
            Point::new(
                x + dir * (p.x + offset * a.sin()) * SCALE,
                y + (p.y - offset * a.cos()) * SCALE,
            ),
            dir * size * SCALE,
            0.,
            a * dir,
            1.,
        );
    }
}
