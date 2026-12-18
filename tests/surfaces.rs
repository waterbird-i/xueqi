use xueqi_rust::{geometry::*, hit::*, snow::*};
fn mass(g: &Roof, s: Span) -> f64 {
    g.h[s.first..s.limit].iter().map(|v| *v as f64).sum::<f64>() * CELL
}
fn dock() -> Area {
    Area::full(1200., 700.).with_dock(301., 607., 72.)
}

#[test]
fn measure_offset_dock_hidden_and_sides() {
    let b = Rect::new(-2132., -1340., 1913., 1221.);
    for (edge, r) in [
        (Edge::Bottom, Rect::new(-1725., -178., 987., 59.)),
        (Edge::Bottom, Rect::new(-1943., -213., 1520., 94.)),
        (Edge::Left, Rect::new(-2132., -1101., 47., 848.)),
        (Edge::Right, Rect::new(-284., -1204., 65., 983.)),
    ] {
        for work in [
            b,
            Rect {
                h: b.h - if edge == Edge::Bottom { r.h } else { 0. },
                ..b
            },
        ] {
            assert_eq!(
                measure_dock(b, work, |p| r.contains(p)),
                Some(Dock { edge, rect: r })
            );
        }
    }
    assert_eq!(measure_dock(b, b, |_| true), None);
    assert_eq!(measure_dock(b, b, |p| p.y >= b.bottom() - 2.), None);
    let screen = Monitor {
        id: 1,
        bounds: b,
        work: Rect { h: b.h - 90., ..b },
        windows: false,
        dpi: 2.,
        primary: true,
    };
    assert_eq!(screen.area(Ok(None), &[]).clip.h, b.h);
    let fallback = screen.area(Err(()), &[]);
    assert_eq!(fallback.clip.h, b.h - 90.);
    assert_eq!(fallback.ground.h, b.h);
}
#[test]
fn mixed_dpi_workarea_and_autohide() {
    let bounds = Rect::new(-2000., -300., 2000., 1250.);
    let m = Monitor {
        id: 3,
        bounds,
        work: Rect { h: 1200., ..bounds },
        windows: true,
        dpi: 1.25,
        primary: false,
    };
    assert_eq!(m.point(Point::new(-1000., -50.)), Point::new(800., 200.));
    assert_eq!(
        m.local_windows(&[
            Window {
                id: 1,
                rect: Rect::new(51., 0., 150., 60.),
                z: 0
            },
            Window {
                id: 2,
                rect: Rect::new(50., 0., 150., 60.),
                z: 1
            }
        ])[0]
            .z,
        1
    );
    let mut bar = Taskbar {
        rect: Rect::new(-2000., 850., 2000., 100.),
        topmost: true,
    };
    let a = m.area(Ok(None), &[bar]);
    assert_eq!((a.ground.h, a.clip.h), (960., 920.));
    bar.topmost = false;
    assert_eq!(m.area(Ok(None), &[bar]).ground.h, 1000.);
    let m = Monitor { work: bounds, ..m };
    for (r, clip) in [
        (
            Rect::new(-2000., 947., 2000., 3.),
            Rect::new(0., 0., 1600., 1000.),
        ),
        (
            Rect::new(-2000., -300., 50., 1250.),
            Rect::new(40., 0., 1560., 1000.),
        ),
        (
            Rect::new(-50., -300., 50., 1250.),
            Rect::new(0., 0., 1560., 1000.),
        ),
        (
            Rect::new(-2000., -300., 2000., 50.),
            Rect::new(0., 40., 1600., 960.),
        ),
    ] {
        assert_eq!(
            m.area(
                Ok(None),
                &[Taskbar {
                    rect: r,
                    topmost: true
                }]
            )
            .clip,
            clip
        );
    }
}
#[test]
fn front_occlusion_park_and_restore() {
    let mut l = Ledges::new(dock());
    let mut spills = vec![];
    let a = Window {
        id: 8,
        rect: Rect::new(10., 250., 450., 200.),
        z: 0,
    };
    let b = Window {
        id: 7,
        rect: Rect::new(300., 350., 420., 120.),
        z: 1,
    };
    l.sync(&[a, b], 1. / 60., dock(), 24., 60., &mut spills);
    l.list[1].deposit(80., 100., 6.);
    assert!(l.hit(380., 300., 370.).is_none());
    assert_eq!(l.hit(550., 300., 370.).unwrap().roof, b.id);
    let before = l.list[1].actual_mass();
    l.sync(&[a], 1. / 60., dock(), 24., 60., &mut spills);
    assert_eq!(l.parked[&b.id].actual_mass(), before);
    l.sync(&[b], 1. / 60., dock(), 24., 60., &mut spills);
    assert_eq!(l.list[0].actual_mass(), before);
    assert_eq!(l.list[0].vx, 0.);
    let moved = Window {
        rect: b.rect.translate(12., 0.),
        ..b
    };
    l.sync(&[moved], 1. / 60., dock(), 24., 60., &mut spills);
    assert!(l.list[0].vx > l.list[0].svx);
}
#[test]
fn rounded_step_and_float_debit() {
    let mut l = Ledges::new(dock());
    let g = &mut l.ground;
    g.h.fill(7.);
    assert_eq!(
        [300.99, 301., 907.99, 908.].map(|x| g.base(x)),
        [700., 628., 628., 700.]
    );
    assert_eq!(g.surface(301.), g.rim.unwrap().base(g.y, 301.));
    assert!(g.surface(310.) > g.surface(325.));
    let before = g.actual_mass();
    let removed = g.scoop(301., 530., 0.38, 1.234567, |_| true);
    assert_eq!(before - g.actual_mass(), removed);
    assert!(l.hit(305., 670., 690.).is_none());
    assert_eq!(l.hit(510., 610., 628.).unwrap().sy, 621.);
    assert!(l.occluded(500., 655., -1));
    assert!(!l.occluded(301., 629., -1));
}
#[test]
fn rim_same_side_and_mass_per_frame() {
    for hz in [15, 60, 120] {
        let mut l = Ledges::new(dock());
        let g = &mut l.ground;
        let (left, top, right) = (g.spans[0], g.spans[1], g.spans[2]);
        g.h[top.first..top.limit].fill(6.);
        g.relax(1. / hz as f64, &mut vec![]);
        assert_eq!(g.in_flight(), 0.);
        g.h[top.first..top.limit].fill(18.);
        let before = g.actual_mass();
        let mut counts = [0; 2];
        let mut falls = [0; 2];
        for _ in 0..hz * 12 {
            g.relax(1. / hz as f64, &mut vec![]);
            for (j, side) in g.rim.unwrap().sides.iter().enumerate() {
                if let Some(s) = side.slide {
                    if s.age == 0. {
                        counts[j] += 1;
                    }
                    if s.vy > 0. {
                        falls[j] += 1;
                        assert!((s.x - side.edge) * side.dir >= s.radius - 1e-6);
                    }
                    assert!(s.mass <= 24.001);
                }
            }
            assert!((g.mass + g.in_flight() - before).abs() < 0.002);
        }
        assert_eq!(counts, [1, 1]);
        assert!(falls.iter().all(|&n| n > 0));
        for span in [left, right] {
            assert!((mass(g, span) - 24.).abs() < 0.002);
        }
    }
}
#[test]
fn hiding_mid_slide_settles_exactly_once() {
    for side in [0, 2] {
        let mut l = Ledges::new(dock());
        let g = &mut l.ground;
        let top = g.spans[1];
        let first = if side == 0 { top.first } else { top.limit - 25 };
        let wing = g.spans[side];
        let other = g.spans[2 - side];
        g.h[first..first + 25].fill(26.);
        let before = g.actual_mass();
        g.relax(1. / 60., &mut vec![]);
        assert!(g.in_flight() > 0.);
        for _ in 0..2 {
            l.sync(
                &[],
                1. / 60.,
                Area::full(1200., 700.),
                46.,
                220.,
                &mut vec![],
            );
        }
        let g = &l.ground;
        assert!((mass(g, wing) - 24.).abs() < 0.001);
        assert_eq!(mass(g, other), 0.);
        assert!((g.actual_mass() - before).abs() < 0.001);
    }
}
#[derive(Default)]
struct Host {
    key: Option<Key>,
    bad: Option<ArmResult>,
    retired: bool,
}
impl HitWindow for Host {
    fn arm(&mut self, key: Key, _: Rect) -> ArmResult {
        self.key = Some(key);
        self.bad.unwrap_or(ArmResult::Ready)
    }
    fn health(&self, key: Key, _: Rect) -> ArmResult {
        assert_eq!(self.key, Some(key));
        self.bad.unwrap_or(ArmResult::Ready)
    }
    fn disarm(&mut self, retire: bool) {
        self.key = None;
        self.retired = retire;
    }
}
fn view() -> View {
    let bounds = Rect::new(0., 0., 1600., 900.);
    View {
        owner: Owner {
            screen: 1,
            epoch: 3,
        },
        monitor: Monitor {
            id: 1,
            bounds,
            work: bounds,
            dpi: 2.,
            windows: false,
            primary: true,
        },
        actual: bounds,
        cursor: Some(Point::new(50., 60.)),
        dock: None,
        panel: None,
        enabled: true,
        farewell: false,
    }
}
#[test]
fn native_gate_rejects_stale_and_releases_before_up() {
    let mut h = Host::default();
    let mut gate = HitGate::default();
    let mut v = view();
    let t = Target::ball(1, 50., 60., 15.);
    gate.update(&mut h, v, Some(t), 0);
    let k = h.key.unwrap();
    assert!(
        gate.input(
            &mut h,
            v,
            Key {
                token: k.token + 1,
                ..k
            },
            Input::Down,
            0
        )
        .is_none()
    );
    assert_eq!(
        gate.input(&mut h, v, k, Input::Down, 1).unwrap().kind,
        Input::Down
    );
    v.cursor = Some(Point::new(220., 400.));
    assert_eq!(
        gate.input(&mut h, v, k, Input::Up, 3).unwrap().kind,
        Input::Up
    );
    assert!(h.key.is_none());
    assert!(gate.input(&mut h, v, k, Input::Cancel, 4).is_none());
    assert!(v.checked(Target::ball(1, 220., 400., 20.)).is_none());
    v.panel = Some(Rect::new(203., 386., 4., 8.));
    assert!(v.checked(Target::ball(1, 220., 400., 15.)).is_none());
    let t = Target {
        id: DODO,
        rect: Rect::new(190., 380., 70., 75.),
    };
    assert_eq!(v.checked(t).unwrap().y, 394.);
}
#[test]
fn watchdog_timeout_hold_and_space_backoff() {
    let v = view();
    let t = Target::ball(1, 50., 60., 15.);
    let mut h = Host::default();
    let mut gate = HitGate::default();
    gate.update(&mut h, v, Some(t), 0);
    let k = h.key.unwrap();
    gate.input(&mut h, v, k, Input::Down, 0);
    assert_eq!(gate.inspect(&mut h, v, 421).unwrap().kind, Input::Cancel);
    assert!(h.retired);
    gate.update(&mut h, v, Some(t), 500);
    let k = h.key.unwrap();
    gate.input(&mut h, v, k, Input::Down, 500);
    for i in (600..=30500).step_by(100) {
        gate.update(&mut h, v, Some(t), i);
        gate.input(&mut h, v, k, Input::Pulse, i);
    }
    assert_eq!(gate.inspect(&mut h, v, 30501).unwrap().kind, Input::Cancel);
    h.bad = Some(ArmResult::WrongSpace);
    gate.update(&mut h, v, Some(t), 31000);
    assert!(h.key.is_none() && h.retired);
    h.bad = None;
    gate.update(&mut h, v, Some(t), 31249);
    assert!(h.key.is_none());
    gate.update(&mut h, v, Some(t), 31250);
    assert!(h.key.is_some());
}
