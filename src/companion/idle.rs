//! 歇脚动作共用桌面和图鉴的时钟、骨架与鞋底坐标。原作眨眼仍按 GIF 帧播放。
use super::{
    clips::Clip,
    motion::{Pose, ramp, unit, wave, window},
};
use serde::Serialize;
use std::f64::consts::TAU;

/// 只在角色图块内绘制，不参与桌面积雪和碰撞。
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Snowflake {
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub size: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Idle {
    #[default]
    Blink,
    Peek,
    Listen,
    Stretch,
    Doze,
    Tap,
    Hum,
    Sneeze,
    Spin,
    Snow,
}

impl Idle {
    pub const ALL: [Self; 10] = [
        Self::Blink,
        Self::Peek,
        Self::Listen,
        Self::Stretch,
        Self::Doze,
        Self::Tap,
        Self::Hum,
        Self::Sneeze,
        Self::Spin,
        Self::Snow,
    ];

    pub const fn duration(self) -> f64 {
        match self {
            Self::Blink => 4.25,
            Self::Doze | Self::Snow => 4.,
            _ => 3.2,
        }
    }

    pub(super) fn pose(self, t: f64) -> Pose {
        let mut p = Pose::idle(0.);
        // 动态姿势需要逐帧更新，即使仅有眼神和天线在动。
        p.clock = (self != Self::Blink).then_some(t);
        match self {
            Self::Blink => p.original = Some(Clip::Idle.frame(t)),
            Self::Peek => {
                // 眼睛先看过去，脑袋跟上，天线稍晚才回正。
                let gaze = window(t, 0.1, 0.34, 1.1, 1.42) - window(t, 1.2, 1.48, 2.4, 2.72);
                let lean = window(t, 0.22, 0.7, 1.14, 1.64) - window(t, 1.39, 1.9, 2.38, 2.95);
                p.look = 9. * gaze;
                p.down = Some(-3. * gaze);
                p.x = 12. * lean;
                p.tilt = 0.21 * lean;
                p.tip_x = -13. * lean + 5. * wave((t - 2.7) / 0.45);
                p.blink = (1.19..1.33).contains(&t);
            }
            Self::Listen => {
                let listen = window(t, 0.15, 0.61, 1.73, 2.15);
                let ping = wave((t - 1.74) / 0.64);
                let flick = window(t, 0.3, 0.62, 1.8, 2.53) * (TAU * (t - 0.3) * 1.65).sin();
                p.tilt = -0.24 * listen + 0.09 * ping;
                p.x = -6. * listen;
                p.y = 4. * listen - 8. * ping;
                p.look = 5. * listen;
                p.down = Some(-5. * listen);
                p.tip_x = 19. * flick;
                p.tip_y += 6. * flick.abs() - 8. * ping;
                p.startle = (1.81..2.38).contains(&t);
                p.bang = window(t, 1.8, 1.98, 2.28, 2.6);
                p.blink = (2.43..2.58).contains(&t);
            }
            Self::Stretch => {
                let bend = window(t, 0.09, 0.56, 0.6, 0.93) + 0.42 * wave((t - 2.23) / 0.56);
                let reach = window(t, 0.58, 1.15, 1.97, 2.53);
                p.y = 12. * bend - 15. * reach;
                p.squish = 0.11 * bend - 0.085 * reach;
                p.tilt = -0.1 * reach;
                p.tip_y += 8. * bend - 4. * reach;
                p.proud = reach > 0.55;
                p.blink = bend > 0.3;
                for f in &mut p.feet {
                    f.knee = f.side * 9. * bend;
                }
            }
            Self::Doze => {
                let drowsy = window(t, 0.12, 1.16, 2.92, 3.26);
                let nod = wave((t - 0.57) / 1.27) + 1.4 * wave((t - 1.85) / 1.31);
                let wake = wave((t - 2.98) / 0.5);
                p.blink = (0.33..0.51).contains(&t) || (0.83..3.09).contains(&t);
                p.startle = (3.09..3.48).contains(&t);
                p.down = Some(6. * nod);
                p.tilt = 0.13 * drowsy + 0.1 * nod - 0.09 * wake;
                p.y = 5. * drowsy + 7. * nod - 6. * wake;
                p.squish = 0.045 * nod;
                p.tip_x = 10. * nod;
                p.tip_y += 5. * nod - 5. * wake;
            }
            Self::Tap => {
                let shift = window(t, 0.08, 0.56, 2.26, 2.91);
                let lift = window(t, 0.51, 0.83, 0.91, 1.23) + window(t, 1.39, 1.73, 1.87, 2.22);
                let beat = wave((t - 1.17) / 0.33) + wave((t - 2.16) / 0.38);
                p.x = -10. * shift;
                p.y = 5. * beat;
                p.look = 6. * shift;
                p.down = Some(8. * shift);
                p.tilt = 0.14 * shift + 0.06 * beat;
                p.tip_y += 6. * beat;
                let f = &mut p.feet[1];
                f.x += 13. * lift;
                f.y -= 10. * lift;
                f.angle = -0.46 * lift;
                f.knee = 5. * lift;
                f.stance = lift == 0.;
            }
            Self::Hum => {
                let amount = window(t, 0.14, 0.64, 2.54, 3.06);
                let phase = TAU * (t - 0.6);
                let sway = amount * phase.sin();
                p.hum = (0.6..2.6).contains(&t);
                p.clock = Some(t + 0.4);
                p.x = 8. * sway;
                p.tilt = 0.18 * sway;
                p.y = 5. * amount * (2. * phase).cos();
                p.tip_x = -10. * amount * (phase - 0.45).sin();
            }
            Self::Sneeze => {
                let sniff = wave((t - 0.12) / 0.58);
                let inhale = window(t, 0.67, 1.31, 1.43, 1.66);
                let burst = window(t, 1.42, 1.66, 1.72, 2.07);
                let bounce = wave((t - 1.94) / 0.51);
                p.y = -5. * sniff - 11. * inhale + 16. * burst - 5. * bounce;
                p.x = -8. * inhale + 13. * burst;
                p.tilt = -0.1 * sniff - 0.2 * inhale + 0.38 * burst - 0.1 * bounce;
                p.squish = -0.06 * inhale + 0.15 * burst;
                p.tip_x = 8. * inhale - 18. * burst + 11. * bounce;
                p.tip_y += 10. * burst;
                p.startle = inhale > 0.34;
                p.blink = sniff > 0.67 || (1.43..2.16).contains(&t) || (2.49..2.65).contains(&t);
                if (1.47..2.06).contains(&t) {
                    p.puff = Some((t - 1.47) / 0.59);
                }
                for foot in &mut p.feet {
                    foot.knee = foot.side * 9. * burst;
                }
            }
            Self::Spin => {
                let wind = window(t, 0.09, 0.46, 0.48, 0.86);
                let turn = ramp(t, 0.48, 2.31);
                let stop = wave((t - 2.09) / 0.57);
                let yaw = TAU * turn - 0.48 * wind + 0.32 * stop;
                let side = yaw.sin();
                let step = (2. * TAU * turn).sin();
                p.yaw = (0.09..2.66).contains(&t).then_some(yaw);
                p.x = 5. * side;
                p.y = 8. * wind - 6. * step.abs() + 7. * stop;
                p.squish = 0.08 * wind + 0.06 * stop;
                p.tilt = -0.15 * wind + 0.12 * side + 0.17 * stop;
                p.tip_x = -16. * side + 9. * stop;
                p.blink = stop > 0.6;
                p.proud = (2.56..2.94).contains(&t);
                // 每半圈换两次支撑脚，转到侧面时收窄鞋尖。
                for f in &mut p.feet {
                    let lift = (step * f.side).max(0.).powi(2);
                    f.x += 5. * side - f.side * 5. * side.abs();
                    f.width -= 0.68 * side.abs();
                    f.y -= 12. * lift;
                    f.angle = -f.side * 0.27 * lift;
                    f.stance = lift < 1e-8;
                }
            }
            Self::Snow => {
                const RELEASE: f64 = 2.08;
                let follow_snow = |p: &mut Pose, t: f64| {
                    let notice = window(t, 0.13, 0.67, 2.28, 3.56);
                    let load = window(t, 1.27, 1.68, 1.82, 2.12);
                    let flick = wave((t - 1.96) / 0.45);
                    let follow = window(t, 2.19, 3.12, 3.32, 3.85);
                    p.look = 6. * (notice + follow).min(1.);
                    p.down = Some(-7. * notice + 8. * follow);
                    p.x = 7. * notice + 10. * follow;
                    p.y = 7. * load - 5. * flick + 6. * follow;
                    p.tilt = -0.12 * notice + 0.24 * follow;
                    p.tip_x = 14. * load + 8. * flick;
                    p.tip_y += 10. * load - 5. * flick;
                };
                follow_snow(&mut p, t);
                p.blink = (1.32..1.5).contains(&t);
                p.proud = (3.33..3.79).contains(&t);

                // 飘落、压弯天线、脱离后沿弧线飞出。接触段使用同一个天线锚点。
                let fall = ramp(t, 0., 1.3);
                let fly = unit((t - RELEASE) / 1.35);
                let size = window(t, 0., 0.31, 3.1, 3.43);
                if size > 0. {
                    let anchor = if t <= RELEASE {
                        p
                    } else {
                        let mut launch = Pose::idle(0.);
                        follow_snow(&mut launch, RELEASE);
                        launch
                    };
                    let tip = anchor.local(anchor.tip_x, anchor.tip_y);
                    p.flake = Some(Snowflake {
                        x: tip.x + 74. * (1. - fall) + 12. * (TAU * fall).sin() + 99. * fly,
                        y: tip.y - 19. - 20. * (1. - fall) + fly * (196. * fly - 88.),
                        angle: 1.9 * fall + 3.6 * fly,
                        size,
                    });
                }
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        companion::{Companion, Request},
        geometry::{Area, Point},
        preview::{DODO, Kind, Preview},
        random::Random,
        snow::Ledges,
    };

    #[test]
    fn idle_rounds_include_the_original_and_never_repeat_across_rounds() {
        let g = Ledges::new(Area::full(480., 280.)).ground;
        let mut d = Companion::default();
        let mut rng = Random::new(38298);
        let mut last = None;
        assert!((Idle::Blink.duration() - Clip::Idle.duration()).abs() < 1e-9);
        for _ in 0..10 {
            let mut remaining = Idle::ALL.to_vec();
            while !remaining.is_empty() {
                d.step_events(&g, 0., &mut rng);
                let start = d.events.idle_at.unwrap();
                assert!((1.5..=5.).contains(&(start - d.time)));
                d.time = start;
                d.step_events(&g, 0., &mut rng);
                let idle = d.events.idle;
                assert_eq!(d.events.current.unwrap().name, Clip::Idle);
                assert_ne!(last, Some(idle));
                remaining.remove(remaining.iter().position(|i| *i == idle).unwrap());
                last = Some(idle);
                d.time += idle.duration();
                d.step_events(&g, idle.duration(), &mut rng);
                assert!(d.events.current.is_none());
            }
        }
    }

    #[test]
    fn spin_has_a_back_view_and_support_on_every_frame() {
        let mut back = false;
        let mut lifted = [false; 2];
        for i in 0..=192 {
            let p = Idle::Spin.pose(i as f64 / 60.);
            back |= p.yaw.is_some_and(|yaw| yaw.cos() < -0.99);
            assert!(p.feet.iter().any(|f| f.stance));
            for (j, foot) in p.feet.iter().enumerate() {
                lifted[j] |= !foot.stance;
                assert!(foot.shoe(0., 22.).y <= 1e-8);
            }
        }
        assert!(back && lifted == [true, true]);
    }

    #[test]
    fn sneeze_and_snow_are_timed_to_the_pose() {
        let sneeze = Idle::Sneeze.pose(1.7);
        assert!(sneeze.blink && sneeze.squish > 0.1 && sneeze.puff.is_some());
        for t in [1.3, 1.65, 1.9, 2.08] {
            let p = Idle::Snow.pose(t);
            let tip = p.local(p.tip_x, p.tip_y);
            let flake = p.flake.unwrap();
            assert!((flake.x - tip.x).abs() < 1e-8);
            assert!((flake.y + 19. - tip.y).abs() < 1e-8);
        }
        let release = Idle::Snow.pose(2.08).flake.unwrap();
        let peak = Idle::Snow.pose(2.38).flake.unwrap();
        let falling = Idle::Snow.pose(3.).flake.unwrap();
        assert!(release.x < peak.x && peak.x < falling.x);
        assert!(peak.y < release.y && falling.y > release.y);
    }

    #[test]
    fn gestures_settle_on_planted_feet_and_yield_to_interactions() {
        let mut rng = Random::new(49);
        for entry in DODO {
            let Kind::Gesture(idle) = entry.kind else {
                continue;
            };
            for t in [0., entry.end] {
                let p = idle.pose(t);
                assert!(p.x.abs() + p.y.abs() + p.tilt.abs() + p.tip_x.abs() < 1e-9);
                assert!(p.feet.iter().all(|f| f.stance && f.y == -22.));
                assert!(!p.blink && !p.hum && !p.startle && !p.proud);
                assert!(p.puff.is_none() && p.yaw.is_none() && p.flake.is_none());
            }
            let mut scene = Preview::new(entry);
            scene.advance(entry.still);
            let g = &mut scene.ledges.ground;
            let d = scene.dodo;
            let p = d.ink_pose(g, None);
            assert!(p.original.is_none() && p.clock.is_some());
            assert!(p.feet.iter().any(|f| f.stance));
            assert!(p.x.abs() + p.y.abs() + p.tilt.abs() > 0.1);

            let mut walking = d.clone();
            walking.goal += 30.;
            walking.step_events(g, 0.02, &mut rng);
            assert!(walking.events.current.is_none());
            let mut throwing = d.clone();
            assert_eq!(throwing.request(g, &mut rng), Request::Ready);
            assert!(throwing.events.current.is_none());
            let mut dragging = d;
            let at = dragging.position(g);
            assert!(dragging.begin(g, at, true));
            dragging.move_to(g, Some(Point::new(at.x + 8., at.y - 20.)));
            assert_eq!(
                dragging.ink_pose(g, None).original.unwrap().name,
                Clip::Drag
            );
        }
    }
}
