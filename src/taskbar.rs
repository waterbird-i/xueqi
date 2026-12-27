//! The native HWND stays fixed. Only the world-space floor follows the shell.
use crate::geometry::Area;

#[derive(Clone, Debug, Default)]
pub(crate) struct FloorMotion {
    pub windows: bool,
    pub reduced: bool,
    pub pending: bool,
    last_height: Option<f64>,
    lift: f64,
    settling: Option<(f64, f64)>,
}
impl FloorMotion {
    pub fn resting_at_bottom(&self) -> bool {
        self.lift == 0.
    }
    pub fn active(&self) -> bool {
        self.pending || self.settling.is_some()
    }

    // clip is always the true exclusion area for input. Never ease through it.
    // Native intermediate positions already have Windows' own timing curve.
    pub fn step(&mut self, area: &mut Area, dt: f64) -> f64 {
        if !self.windows {
            return 0.;
        }
        self.pending = false;
        let height = area.ground.bottom();
        let measured = (height - area.clip.bottom()).clamp(0., area.ground.h.max(0.));
        let reset = self.last_height.replace(height) != Some(height) || self.reduced;
        let before = self.lift;
        if reset || measured > 0. {
            self.lift = measured;
            self.settling = None;
        } else {
            // A shell that only reports the hidden endpoint can skip the
            // entire descent. Ease just that discontinuity over 120 ms.
            if self.settling.is_none() && before > 14. {
                self.settling = Some((before, 0.));
            }
            if let Some((from, elapsed)) = self.settling {
                let t = (elapsed + dt / 0.12).min(1.);
                self.lift = from * (1. - t * t * (3. - 2. * t));
                self.settling = (t < 1.).then_some((from, t));
            } else {
                self.lift = 0.;
            }
        }
        area.ground.h -= self.lift;
        if reset { 0. } else { self.lift - before }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        companion::clips::Clip,
        geometry::{Monitor, Point, Rect, Taskbar, Window},
        platform::Display,
        play::{Ball, Stack},
        scene::Scene,
        settings::Settings,
        snow::GROUND,
        surface::Surface,
    };
    fn area(lift: f64) -> Area {
        let mut a = Area::full(480., 260.);
        a.clip.h -= lift;
        a
    }
    fn scene() -> Scene {
        let mut s = Scene::new(
            area(0.),
            Settings {
                snowfall: 0.,
                ..Default::default()
            },
            42,
            true,
            false,
        );
        s.floor.windows = true;
        s.intro = 0.;
        s.dodo.visible = true;
        s.dodo.lx = 160.;
        s.dodo.goal = 160.;
        s.dodo.walk_at = 1e6;
        s.dodo.next = 1e6;
        s.dodo.events.play(Clip::Idle);
        s.ledges.ground.h.fill(17.);
        s.play.stacks.push(Stack {
            id: 77,
            roof: GROUND,
            lx: 330.,
            balls: vec![Ball {
                r: 9.,
                mass: 254.,
                ..Default::default()
            }],
            ..Default::default()
        });
        s.step(1. / 60., area(0.), &[], None);
        s
    }
    #[test]
    fn ground_and_stack_follow_without_losing_snow_or_moving_window() {
        let mut s = scene();
        let w = [Window {
            id: 8,
            rect: Rect::new(16., 105., 270., 93.),
            z: 1,
        }];
        s.step(1. / 60., area(0.), &w, None);
        // Identical stationary control includes natural snow relaxation and slope changes.
        let mut control = s.clone();
        let max = s.ledges.ground.max_h;

        for h in [
            4., 11., 20., 34., 44., 36., 27., 34., 43., 36., 24., 12., 3., 0.,
        ] {
            s.step(1. / 60., area(h), &w, None);
            control.step(1. / 60., area(0.), &w, None);
            let ball = control.play.stacks[0].balls[0].y;
            let foot = control.dodo.y(&control.ledges.ground);
            assert_eq!(s.ledges.ground.y, 260. - h);
            assert_eq!(s.ledges.roof(8).unwrap().y, 105.);
            assert_eq!(s.ledges.ground.max_h, max);
            assert_eq!(s.ledges.ground.h, control.ledges.ground.h);
            assert!((s.play.stacks[0].balls[0].y + h - ball).abs() < 0.01);
            assert!((s.dodo.y(&s.ledges.ground) + h - foot).abs() < 0.01);
        }
    }
    #[test]
    fn cushion_bends_knees_without_moving_boot_anchors_and_settles() {
        for fps in [30., 60., 120.] {
            let mut s = scene();
            s.dodo.originals = false;
            s.dodo.events.current = None;
            let mut control = s.clone();
            let mut dip: f64 = 0.;
            let mut landing: f64 = 0.;
            for i in 0..(fps * 1.6) as usize {
                let t = i as f64 / fps;
                let h = 44. * (t / 0.15).min(1.) * (1. - (t - 0.6) / 0.15).clamp(0., 1.);
                s.step(1. / fps, area(h), &[], None);
                let pose = s.dodo.ink_pose(&s.ledges.ground, None);
                control.step(1. / fps, area(0.), &[], None);
                let flat = control.dodo.ink_pose(&control.ledges.ground, None);
                for (f, base) in pose.feet.iter().zip(flat.feet) {
                    assert!((f.y - base.y).abs() < 0.01);
                }
                let bend = pose.y - flat.y;
                if t < 0.4 {
                    dip = dip.max(bend)
                }
                if t > 0.75 {
                    landing = landing.max(bend)
                }
                assert!(bend.abs() <= 8.4);
                if bend > 0.3 {
                    assert!(pose.feet[0].knee < 0. && pose.feet[1].knee > 0.)
                }
            }
            assert!(dip > 1. && landing > 1., "{fps}: {dip} / {landing}");
            assert!(!s.dodo.cushioning());
        }
    }
    #[test]
    fn discontinuous_hide_reverses_safely_and_reduced_motion_snaps() {
        let mut s = scene();
        s.step(0.016, area(44.), &[], None);
        assert!(s.dodo.cushioning());
        s.step(0.016, area(0.), &[], None);
        assert!(s.ledges.ground.y > 216. && s.ledges.ground.y < 260.);
        s.step(0.016, area(44.), &[], None);
        assert_eq!(s.ledges.ground.y, 216.);
        for _ in 0..10 {
            s.step(0.016, area(0.), &[], None);
        }
        assert_eq!(s.ledges.ground.y, 260.);
        s.floor.reduced = true;
        for h in [44., 0.] {
            s.step(0.016, area(h), &[], None);
            assert_eq!(s.ledges.ground.y, 260. - h);
            assert!(!s.dodo.cushioning());
        }
    }
    #[test]
    fn live_edge_update_keeps_the_drag_epoch_and_perch() {
        let bounds = Rect::new(-720., 0., 720., 390.);
        let m = Monitor {
            id: 1,
            bounds,
            work: bounds,
            dpi: 1.5,
            windows: true,
            primary: true,
        };
        let display = Display {
            monitor: m,
            hz: 60.,
        };
        let mut surf = Surface::new(1, display, area(0.), scene(), 0.);
        surf.visible = true;
        let initial = surf.owner;
        let w = [Window {
            id: 8,
            rect: Rect::new(16., 105., 270., 93.),
            z: 1,
        }];
        let s = &mut surf.scene;
        s.step(0.016, surf.area, &w, None);
        let start = s.dodo.position(&s.ledges.ground);
        assert!(s.dodo.begin(&s.ledges.ground, start, true));
        let drag = Point::new(155., 105.);
        s.dodo.move_to(&mut s.ledges.ground, Some(drag));
        let a = m.area(
            Ok(None),
            &[Taskbar {
                rect: Rect::new(-726., 324., 732., 72.),
                topmost: true,
            }],
        );
        surf.move_floor(a, 0.02);
        assert_eq!(surf.owner, initial);
        let s = &mut surf.scene;
        s.step(0.016, surf.area, &w, Some(drag));
        assert!(s.dodo.events.grab.is_some());
        assert!(!s.dodo.cushioning());
        assert_eq!(s.ledges.ground.y, 216.);
        s.dodo.drop_at(&mut s.ledges, drag);
        assert!(s.dodo.events.perch.is_some());
        for _ in 0..40 {
            s.step(0.016, area(0.), &w, None);
        }
        let y = s.dodo.y(&s.ledges.ground);
        s.step(0.016, area(44.), &w, None);
        assert_eq!(s.dodo.y(&s.ledges.ground), y);
        assert!(!s.dodo.cushioning());
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires WebView2 on an interactive Windows desktop"]
    fn native_taskbar_frames() {
        use crate::{
            draw::Painter,
            platform::{self, Event, Native, SessionMode},
            view,
        };
        use std::time::Instant;
        let path = std::env::current_dir()
            .unwrap()
            .join("target")
            .join("taskbar-preview");
        std::fs::create_dir_all(&path).unwrap();
        let mut native = Native::start(SessionMode::Scripted, &path).unwrap();
        let m = platform::nearest(&native.displays(), None).unwrap();
        let r = Rect::new(m.bounds.x + 36., m.bounds.y + 48., 720., 390.);
        native.create(1, m.id, r, view::overlay()).unwrap();
        native.show(1, r, true, false);
        let mut s = scene();
        let mut painter = Painter::default();
        let heights = [0., 9., 20., 35., 44., 44., 35., 20., 10., 0., 0., 0., 0.];
        let mut n = 0;
        let now = Instant::now();
        while now.elapsed().as_secs() < 12 {
            native.pump(0.005);
            while let Some(event) = platform::next() {
                if let Event::Web(1, raw) = event {
                    let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
                    match v["kind"].as_str() {
                        Some("ready") => {}
                        Some("ack") => {
                            assert!(v["ink"].is_object());
                            let bytes = v["capture"].as_str().unwrap();
                            if [1, 4, 9, 12].contains(&n) {
                                let file =
                                    path.join(format!("sample-{}-{n}.png", std::process::id()));
                                crate::lab::save_png(&file, bytes).unwrap();
                                eprintln!("{}", file.display());
                            }
                            if n == heights.len() {
                                return;
                            }
                        }
                        _ => panic!("unexpected frame event {v}"),
                    }
                    s.step(1. / 60., area(heights[n]), &[], None);
                    n += 1;
                    let frame = painter.frame(&s, 1.5, 1, n as u64, true);
                    native.send(1, &serde_json::to_string(&frame).unwrap());
                }
            }
        }
        panic!("timeout after {n} frames")
    }
}
