use super::*;
use crate::{festive::Stage, settings::Quality};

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
            anchor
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
    pub(super) fn snow_details(&mut self, s: &Scene) {
        let l = &s.ledges;
        if self.festive {
            let pulse = if s.settings.quality == Quality::Battery {
                0.86
            } else {
                0.76 + 0.23 * (s.holiday.clock * 2. * PI / 5.).cos()
            };
            for r in l.list.iter().rev().chain([&l.ground]) {
                if r.peak < 0.6 {
                    continue;
                }
                for lane in &r.spans {
                    if r.ground() && !lane.on_dock {
                        continue;
                    }
                    let mut x = lane.start + 16.;
                    let mut last: Option<Point> = None;
                    while x < lane.end - 10. && self.sprites.len() < 2400 {
                        let world = r.x + x;
                        let y = r.base(x) - if lane.on_dock { 4. } else { 0. };
                        if world >= 0.
                            && world <= l.area.w
                            && r.height(x) >= 0.6
                            && !l.occluded(world, y - 1., r.z)
                        {
                            let p = Point::new(world, y);
                            if let Some(prev) = last
                                && r.height(x - 16.) > 0.3
                            {
                                self.paint(
                                    "wire",
                                    Point::new(world - 16., (y + prev.y) * 0.5 - 2.),
                                    32.,
                                    6.,
                                    (y - prev.y).atan2(32.),
                                    r.depth,
                                    0.7,
                                    WHITE,
                                    false,
                                );
                            }
                            self.square("bulb", p, 20., r.depth, 0., pulse);
                            last = Some(p);
                        } else {
                            last = None;
                        }
                        x += 32.;
                    }
                }
            }
        }
        for p in &s.tracks.prints {
            if let Some(r) = l.roof(p.roof) {
                self.paint(
                    "footprint",
                    Point::new(r.x + p.x, r.crust(p.x) + 1.7 + p.side * 0.6),
                    10.,
                    5.,
                    p.side * 0.18,
                    r.depth,
                    0.65 * p.alpha,
                    WHITE,
                    false,
                );
            }
        }
    }
    pub(super) fn celebration(&mut self, s: &Scene) {
        if !self.festive {
            return;
        }
        let h = &s.holiday;
        let l = &s.ledges;
        let a = l.area;
        if let Some(t) = h.sleigh {
            let u = t / 3.;
            let p = Point::new(
                -96. + (a.w + 192.) * u,
                a.top_limit + 49. - 16. * (PI * u).sin(),
            );
            self.paint(
                "sleigh",
                p,
                168.,
                48.,
                -0.05 * (PI * u).cos(),
                0.,
                0.91,
                WHITE,
                false,
            );
            for i in 1..=5 {
                let k = i as f64;
                self.paint(
                    "sparkle",
                    Point::new(p.x - 79. - k * 11., p.y + 11. + (k * 2.4).sin() * 5.),
                    8.,
                    8.,
                    k,
                    0.,
                    0.9 - k * 0.13,
                    [1., 0.78, 0.34],
                    false,
                );
            }
        }
        if let Some(gift) = h.gift
            && gift.stage == Stage::Found
        {
            let mut p = gift.center(&l.ground);
            let k = h.rise / 0.38;
            self.shadow(p.x, p.y + 13., 36., 6., 0., 0.45);
            p.y += k * 12. - (PI * k).sin() * 11.;
            self.square("present", p, 32., 0., -k * 1.4, 1. - k);
        }
        if let Some(r) = h.reward {
            let fade = (r.age * 6.).min(1.).min((5. - r.age) * 1.6);
            if r.hug {
                let k = (r.age / 2.5).min(1.);
                let angle = 2. * PI * k;
                let p = Point::new(
                    r.at.x + 4. * angle.sin(),
                    r.at.y - 15. - 9. * (angle * 2.).sin().abs(),
                );
                self.shadow(r.at.x, r.at.y + 13., 44., 6., 0., 0.45 * fade);
                for side in [-1., 1.] {
                    let glint = Point::new(p.x + side * 28., p.y - 10. + side * angle.sin() * 8.);
                    self.paint(
                        "sparkle",
                        glint,
                        11.,
                        11.,
                        angle,
                        0.,
                        fade * 0.9,
                        [1., 0.74, 0.24],
                        false,
                    );
                }
                self.paint(
                    "hug",
                    p,
                    64.,
                    64.,
                    0.12 * angle.sin(),
                    0.,
                    fade,
                    WHITE,
                    false,
                );
            }
            if let Some(id) = r.note {
                let names = [
                    "note0", "note1", "note2", "note3", "note4", "note5", "note6",
                ];
                let width = 268_f64.min(a.clip.w);
                let x =
                    r.at.x
                        .clamp(a.clip.x + width / 2., a.clip.right() - width / 2.);
                let y = r.at.y - if r.hug { 82. } else { 36. };
                self.paint(
                    names[id],
                    Point::new(x, y),
                    width,
                    40.,
                    0.,
                    0.,
                    fade,
                    WHITE,
                    false,
                );
            }
        }
    }
}
