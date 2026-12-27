use std::f64::consts::PI;
use xueqi_rust::{
    companion::{
        Character, Request,
        clips::{CLIPS, Clip},
        events::Ink,
        motion::{Bag, SCALE},
    },
    geometry::{Area, Point, Rect, Window},
    particles::Particles,
    play::{MAX_BALLS, Play},
    plow::{Fleet, Reason, Route},
    random::Random,
    scene::{Command, Scene},
    settings::Settings,
    snow::{CELL, GROUND, Ledges, Step},
    stroke::Stroke,
};

#[test]
fn bot_separates_crown_drag_from_body_click() {
    use xueqi_rust::hit::{DODO, DragEvent, Input, Key, Owner};
    let (mut s, _) = jumping(-1., true, 80.);
    s.bot_enabled = true;
    s.dodo.visible = true;
    let bounds = s.dodo.bounds(&s.ledges.ground).unwrap();
    let body = Point::new(bounds.x + bounds.w / 2., bounds.y + bounds.h / 2.);
    let crown = Point::new(body.x, bounds.y + 7.);
    let key = Key {
        owner: Owner {
            screen: 1,
            epoch: 1,
        },
        token: 42,
        id: DODO,
    };
    let input = |kind, p| DragEvent {
        key,
        kind,
        local: Some(p),
    };
    assert!(s.drag(input(Input::Down, body)));
    s.drag(input(Input::Up, body));
    assert!(s.bot_clicked);
    s.drag(input(Input::Down, body));
    s.drag(input(Input::Move, crown));
    assert!(!s.dodo.events.grab.unwrap().moved);
    s.drag(input(Input::Up, body));
    assert!(!s.bot_clicked);
    s.drag(input(Input::Down, body));
    s.drag(input(Input::Cancel, body));
    assert!(!s.bot_clicked);
    s.drag(input(Input::Down, crown));
    s.drag(input(Input::Up, crown));
    assert!(!s.bot_clicked);
    s.settings.cursor_interaction = false;
    s.drag(input(Input::Down, crown));
    s.drag(input(Input::Move, body));
    assert!(s.dodo.events.grab.unwrap().moved);
    s.drag(input(Input::Up, body));
    assert!(!s.bot_clicked);
}

#[test]
fn bot_scaled_hit_gate_body_and_crown() {
    use xueqi_rust::{
        geometry::Monitor,
        hit::{ArmResult, HitGate, HitWindow, Input, Key, Owner, View},
    };
    struct Native;
    impl HitWindow for Native {
        fn arm(&mut self, _: Key, _: Rect) -> ArmResult {
            ArmResult::Ready
        }
        fn health(&self, _: Key, _: Rect) -> ArmResult {
            ArmResult::Ready
        }
        fn disarm(&mut self, _: bool) {}
    }
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        for snow in [false, true] {
            for trial in ["top", "tap", "out", "cancel", "jitter", "timeout", "panel"] {
                let (mut s, _) = jumping(-1., true, 80.);
                s.bot_enabled = true;
                s.dodo.visible = true;
                s.settings.cursor_interaction = snow;
                let bounds = Rect::new(-2000., -40., 960. * scale, 610. * scale);
                let monitor = Monitor {
                    id: 2,
                    windows: true,
                    dpi: scale,
                    bounds,
                    work: bounds,
                    primary: false,
                };
                let b = s.dodo.bounds(&s.ledges.ground).unwrap();
                let pt = Point::new(
                    (bounds.x + (b.x + b.w / 2.) * scale).round(),
                    (bounds.y
                        + (if trial == "top" {
                            b.y + 8.
                        } else {
                            b.y + b.h * 0.5
                        }) * scale)
                        .round(),
                );
                let view = View {
                    owner: Owner {
                        screen: 2,
                        epoch: 1,
                    },
                    monitor,
                    actual: bounds,
                    cursor: Some(pt),
                    dock: None,
                    panel: (trial == "panel").then_some(bounds),
                    enabled: s.interactive(),
                    farewell: false,
                };
                let target = s.dodo.target(&s.ledges.ground, Some(monitor.point(pt)));
                assert!(target.is_some() && view.enabled);
                let mut gate = HitGate::default();
                let mut win = Native;
                gate.update(&mut win, view, target, 10);
                if trial == "panel" {
                    assert!(gate.lease.is_none());
                    continue;
                }
                let key = gate.lease.unwrap().key;
                assert!(s.drag(gate.input(&mut win, view, key, Input::Down, 11).unwrap()));
                assert_eq!(s.dodo.events.grab.unwrap().body, trial != "top");
                let delta = if trial == "jitter" {
                    2.
                } else {
                    (8.0 * scale).round()
                };
                let shifted = View {
                    cursor: Some(Point::new(pt.x + delta, pt.y)),
                    ..view
                };
                if matches!(trial, "top" | "jitter" | "out") {
                    assert!(s.drag(gate.input(&mut win, shifted, key, Input::Move, 20).unwrap()));
                    assert_eq!(s.dodo.events.grab.unwrap().moved, trial == "top");
                }
                let event = match trial {
                    "timeout" => gate.inspect(&mut win, view, 600),
                    "cancel" => gate.input(&mut win, view, key, Input::Cancel, 30),
                    _ => gate.input(
                        &mut win,
                        if matches!(trial, "top" | "jitter") {
                            shifted
                        } else {
                            view
                        },
                        key,
                        Input::Up,
                        30,
                    ),
                }
                .unwrap();
                assert!(s.drag(event));
                assert_eq!(
                    s.bot_clicked,
                    matches!(trial, "tap" | "jitter"),
                    "scale={scale},snow={snow},trial={trial}"
                );
                assert!(s.dodo.events.grab.is_none() && gate.lease.is_none());
            }
        }
    }
}
#[test]
fn bot_head_and_drag_thresholds() {
    use xueqi_rust::hit::{DODO, DragEvent, Input, Key, Owner};
    for offset in [-0.01, 0., 0.01] {
        for dx in [2.99, 3., 3.01] {
            let (mut s, _) = jumping(-1., true, 80.);
            s.bot_enabled = true;
            s.dodo.visible = true;
            let rect = s.dodo.bounds(&s.ledges.ground).unwrap();
            let p = Point::new(
                rect.x + rect.w / 2.,
                rect.y + 6. + (rect.h - 12.) * 0.2 + offset,
            );
            let ev = |kind, x| DragEvent {
                key: Key {
                    owner: Owner {
                        screen: 1,
                        epoch: 1,
                    },
                    token: 1,
                    id: DODO,
                },
                kind,
                local: Some(Point::new(p.x + x, p.y)),
            };
            assert!(s.drag(ev(Input::Down, 0.)));
            assert_eq!(s.dodo.events.grab.unwrap().body, offset >= 0.);
            assert!(s.drag(ev(Input::Move, dx)));
            assert_eq!(s.dodo.events.grab.unwrap().moved, offset < 0. && dx >= 3.);
            assert!(s.drag(ev(Input::Up, 0.)));
            assert_eq!(s.bot_clicked, offset >= 0. && dx < 3.);
        }
    }
}

#[test]
fn original_clip_delays_and_bag_rounds() {
    for (clip, (n, t)) in
        CLIPS
            .into_iter()
            .zip([(4, 4.25), (34, 3.51), (14, 1.49), (22, 2.15), (22, 0.92)])
    {
        assert_eq!(clip.times().len(), n);
        assert!((clip.duration() - t).abs() < 1e-10);
        for (i, &until) in clip.times().iter().enumerate() {
            assert_eq!(clip.frame(until - 1e-6).index, i);
            assert_eq!(clip.frame(until).index, (i + 1).min(n - 1));
        }
    }
    for seed in [1, 38298, 77, 741, 15] {
        let mut rng = Random::new(seed);
        let mut bag = Bag::default();
        let mut last = None;
        for _ in 0..100 {
            let mut round = [0, 0, 0].map(|_| bag.pick(&mut rng));
            assert_ne!(Some(round[0]), last);
            last = Some(round[2]);
            round.sort();
            assert_eq!(round, [0, 1, 2]);
        }
    }
}
fn rink(w: f64) -> (Ledges, Stroke, Play, Particles) {
    let mut l = Ledges::new(Area::full(w, 800.));
    l.ground.max_h = 220.;
    l.ground.h.fill(40.);
    (
        l,
        Stroke::default(),
        Play::default(),
        Particles::new(14000, 38298),
    )
}
#[test]
fn rolling_deep_real_settlement_asynchronous_input() {
    for (raf, hz, speed, phase) in [
        (60, 60, 300., 0.),
        (60, 125, 150., 0.),
        (120, 125, 120.25, 0.),
        (120, 125, 40., 0.2),
        (120, 500, 80., 0.05),
        (60, 90, 260., 0.4),
        (120, 60, 260., 0.),
    ] {
        for dir in [-1., 1.] {
            for wobble in [0., 1.] {
                let (mut l, mut stroke, mut play, mut p) = rink(1600.);
                let before = l.ground.actual_mass();
                let mut full = None;
                let mut first = None;
                let dt = 1. / raf as f64;
                for f in 0..=2 * raf {
                    let t = (f as f64 * hz as f64 / raf as f64 + 1e-8).floor() / hz as f64;
                    let x =
                        (if dir > 0. { 120. } else { 1480. }) + dir * (t * speed + phase).round();
                    let y = 770. + ((12. * t).sin() * wobble).round();
                    stroke.sample(Some(Point::new(x, y)), dt, &mut l, &mut play, &mut p);
                    l.ground.relax(dt, &mut vec![]);
                    play.step(&l, dt, &mut p);
                    assert!(
                        !stroke.sweeping && p.items.is_empty() && play.count() <= 1,
                        "{raf} {hz} {speed} {dir} {wobble} {f}"
                    );
                    if let Some(s) = play.stacks.first() {
                        let b = s.balls[0];
                        assert_eq!(b.id, *first.get_or_insert(b.id));
                        assert!((PI * b.r * b.r - b.mass).abs() < 0.0002);
                        if b.r == 32. {
                            assert_eq!(b.mass, *full.get_or_insert(b.mass));
                        }
                        if f == raf || f == 2 * raf {
                            assert!((b.x - x).abs() <= CELL + 1e-4);
                            assert_eq!(b.angle.signum(), dir);
                        }
                    }
                }
                if speed == 300. {
                    assert!(full.is_some());
                }
                assert!(
                    (before - l.ground.actual_mass() - play.stacks[0].balls[0].mass).abs() < 0.003
                );
            }
        }
    }
}
#[test]
fn fast_sweep_is_exclusive_and_does_not_dig_under_windows() {
    let (mut l, mut stroke, mut play, mut p) = rink(1600.);
    let a = l.area;
    l.sync(
        &[
            Window {
                id: 1,
                rect: Rect::new(350., 350., 60., 250.),
                z: 0,
            },
            Window {
                id: 2,
                rect: Rect::new(100., 500., 1200., 200.),
                z: 1,
            },
        ],
        1. / 60.,
        a,
        46.,
        200.,
        &mut vec![],
    );
    l.list[1].h.fill(20.);
    for f in 0..=70 {
        stroke.sample(
            Some(Point::new(150. + f as f64 * 12., 490.)),
            1. / 60.,
            &mut l,
            &mut play,
            &mut p,
        );
    }
    assert!(stroke.sweeping && !p.items.is_empty() && play.stacks.is_empty());
    // 连刷头刚好压住的遮挡边界也不能取雪。
    for x in [250., 252.5, 280., 307.5, 310.] {
        assert_eq!(l.list[1].height(x), 20.);
    }
    let remaining = l.list[1].height(450.);
    assert!((remaining - 20. * (1. - (720. - 310.) / 1550.)).abs() < 0.01);
}
#[test]
fn disjoint_ledge_and_gap_break_roll() {
    for mode in ["gap", "cover", "ledge"] {
        for dir in [-1., 1.] {
            let (mut l, mut stroke, mut play, mut p) = rink(1400.);
            let mut windows = vec![Window {
                id: 1,
                rect: Rect::new(40., 450., if mode == "ledge" { 660. } else { 1320. }, 200.),
                z: 0,
            }];
            if mode == "ledge" {
                windows.push(Window {
                    id: 2,
                    rect: Rect::new(700., 450., 660., 200.),
                    z: 1,
                });
            }
            l.sync(&windows, 1. / 60., l.area, 46., 200., &mut vec![]);
            for r in &mut l.list {
                r.h.fill(40.);
            }
            if mode == "gap" {
                l.list[0].h[263..266].fill(0.);
            }
            if mode == "cover" {
                l.list[0].z = 1;
                l.windows.insert(
                    0,
                    Window {
                        id: 3,
                        rect: Rect::new(697.5, 330., 5., 160.),
                        z: 0,
                    },
                );
            }
            for f in 0..=400 {
                stroke.sample(
                    Some(Point::new(700. + dir * (f as f64 * CELL - 500.), 444.)),
                    1. / 60.,
                    &mut l,
                    &mut play,
                    &mut p,
                );
            }
            assert_eq!(play.stacks.len(), 2, "{mode} {dir}");
            assert_eq!(play.stacks[0].roof != play.stacks[1].roof, mode == "ledge");
        }
    }
}
#[test]
fn vertical_and_diagonal_do_not_roll() {
    for dx in [0., 0.8, 1.] {
        let (mut l, mut stroke, mut play, mut p) = rink(1600.);
        let before = l.ground.actual_mass();
        for f in 0..=140 {
            stroke.sample(
                Some(Point::new(200. + dx * f as f64, 790. - f as f64)),
                1. / 60.,
                &mut l,
                &mut play,
                &mut p,
            );
        }
        assert_eq!(play.count(), 0);
        assert_eq!(l.ground.actual_mass(), before);
    }
}
fn make_ball(l: &mut Ledges, play: &mut Play, x: f64) -> u64 {
    let mut id = None;
    for k in 0..14 {
        id = play.roll(l, GROUND, x - 32.5 + k as f64 * CELL, 1., id, 777.);
    }
    id.unwrap()
}
fn stack_on(
    l: &Ledges,
    play: &mut Play,
    p: &mut Particles,
    source: u64,
    dest: u64,
    cancel: bool,
) -> Option<u64> {
    let b = play.stack(source).unwrap().balls[0];
    let t = *play.stack(dest).unwrap().balls.last().unwrap();
    let next = Point::new(t.x, t.y - t.r * 0.82 - b.r * 0.93);
    assert!(play.begin(l, b.id, Point::new(b.x, b.y)));
    play.move_to(l, Some(next));
    assert!(play.drag.as_ref().unwrap().snap.is_some());
    if cancel {
        play.cancel(l);
        None
    } else {
        play.release(l, next, p)
    }
}
#[test]
fn three_ball_area_cancel_retry_and_circular_blade() {
    let (mut l, _, mut play, mut p) = rink(1600.);
    let [a, b, c] = [450., 590., 750.].map(|x| make_ball(&mut l, &mut play, x));
    let total = play.stacks.iter().map(|s| s.balls[0].mass).sum::<f64>();
    assert!(stack_on(&l, &mut play, &mut p, b, a, false).is_none());
    assert!(stack_on(&l, &mut play, &mut p, c, a, true).is_none());
    assert_eq!(play.stacks.len(), 2);
    assert_eq!(stack_on(&l, &mut play, &mut p, c, a, false), Some(a));
    let s = play.stack(a).unwrap();
    assert!(s.man());
    assert!((s.balls.iter().map(|b| PI * b.r * b.r).sum::<f64>() - total).abs() < 1e-7);
    let base = s.balls[0];
    play.collide(
        &l.ground,
        0,
        Rect::new(base.x + base.r - 1., base.y + base.r - 1., 4., 4.),
        1.,
        &mut p,
    );
    assert_eq!(play.count(), 3);
    play.collide(&l.ground, 0, Rect::new(base.x, base.y, 1., 1.), 1., &mut p);
    assert_eq!(play.count(), 0);
    assert!(p.counts[3] > 0);
}
#[test]
fn capacity_no_invisible_debit() {
    let (mut l, _, mut play, _) = rink(3000.);
    for i in 0..MAX_BALLS {
        make_ball(&mut l, &mut play, 100. + i as f64 * 95.);
    }
    let before = l.ground.actual_mass();
    assert!(play.roll(&mut l, GROUND, 2800., 1., None, 777.).is_none());
    assert_eq!(before, l.ground.actual_mass());
}
fn jumping(side: f64, up: bool, height: f64) -> (Scene, f64) {
    let mut s = Scene::new(
        Area::full(960., 610.).with_dock(230.5, 478.25, height),
        Settings::default(),
        38298,
        true,
        false,
    );
    let g = &mut s.ledges.ground;
    g.x = 13.;
    g.h.fill(12.);
    let top = g.spans[1];
    g.h[top.first..top.limit].fill(18.);
    let d = &mut s.dodo;
    d.fixed_walk = Some(0);
    let edge = if side < 0. { 230.5 } else { 708.75 };
    d.lx = edge + side * if up { 101. } else { -66. };
    d.goal = d.lx;
    d.next = f64::INFINITY;
    d.walk_at = 0.;
    d.events.ink = Some(Ink {
        left: -84.,
        right: 84.,
        top: -170.,
        bottom: 3.,
    });
    (s, edge)
}
fn tick_dodo(s: &mut Scene, dt: f64) {
    s.dodo.step(
        &mut s.ledges,
        &s.fleet,
        &mut s.play,
        &mut s.particles,
        dt,
        true,
        true,
    );
}
#[test]
fn four_jump_directions_real_shoe_contact_and_cooldown() {
    for side in [-1., 1.] {
        for up in [false, true] {
            for height in [42., 82., 145.] {
                for fps in [15, 60, 120] {
                    let (mut s, edge) = jumping(side, up, height);
                    let dir = if up { -side } else { side };
                    let mut flight = false;
                    let dt = 1. / fps as f64;
                    for _ in 0..fps * 7 {
                        tick_dodo(&mut s, dt);
                        let d = &mut s.dodo;
                        let g = &s.ledges.ground;
                        if let Some(j) = d.jump.filter(|j| j.y.is_some()) {
                            flight = true;
                            assert_eq!(j.route.up, up);
                            assert_eq!(d.request(g, &mut s.particles.rng), Request::Busy);
                            assert!(
                                d.target(g, Some(Point::new(d.x(g), d.y(g) - 35.)))
                                    .is_some()
                            );
                            for f in d.ink_pose(g, None).feet {
                                assert!(!f.stance);
                                for x in [-9., 0., 33.] {
                                    let toe = f.shoe(x, 21.);
                                    let lx = d.lx + dir * toe.x * SCALE;
                                    if (lx - edge) * side <= 0. {
                                        assert!(d.y(g) + toe.y * SCALE <= g.crust(lx) + 4.);
                                    }
                                }
                            }
                        }
                        if flight && d.jump.is_none() {
                            break;
                        }
                    }
                    assert!(flight && s.dodo.jump.is_none());
                    assert_eq!(s.ledges.ground.span(s.dodo.lx).on_dock, up);
                    assert!(s.dodo.cross_after - s.dodo.time > 19.);
                    assert!(s.dodo.dock_route(&s.ledges.ground, &s.play).is_none());
                }
            }
        }
    }
}
#[test]
fn grab_midflight_and_geometry_cancellation() {
    for side in [-1., 1.] {
        for up in [false, true] {
            for change in [false, true] {
                let (mut s, _) = jumping(side, up, 84.);
                for _ in 0..400 {
                    tick_dodo(&mut s, 1. / 60.);
                    if s.dodo.jump.is_some_and(|j| j.u > 0.4) {
                        break;
                    }
                }
                assert!(s.dodo.jump.is_some());
                let g = &s.ledges.ground;
                let at = s.dodo.position(g);
                if change {
                    s.ledges.ground.geometry(960., 0., None, &mut vec![]);
                    tick_dodo(&mut s, 1. / 60.);
                    assert!((s.dodo.x(&s.ledges.ground) - at.x).abs() < 5.);
                } else {
                    let start = Point::new(at.x + 18., at.y - 29.);
                    assert!(s.dodo.begin(g, start, false));
                    for _ in 0..12 {
                        tick_dodo(&mut s, 1. / 60.);
                    }
                    assert_eq!(s.dodo.position(&s.ledges.ground), at);
                    let next = Point::new(13. + 461. + 18., start.y - 125.);
                    s.dodo.move_to(&mut s.ledges.ground, Some(next));
                    assert_eq!(s.dodo.events.current.unwrap().name, Clip::Drag);
                    s.dodo.release(&mut s.ledges.ground, Some(next));
                    assert!(s.dodo.jump.is_none());
                }
                for _ in 0..150 {
                    tick_dodo(&mut s, 1. / 60.);
                }
                assert!(s.dodo.jump.is_none() && s.dodo.events.air.is_none());
                if !change {
                    assert!((s.dodo.lx - 461.).abs() < 0.001);
                }
            }
        }
    }
}
#[test]
fn every_original_can_be_grabbed_and_padded_hit_is_bounded() {
    for clip in CLIPS {
        let (mut s, _) = jumping(-1., true, 80.);
        s.dodo.events.play(clip);
        s.dodo.visible = true;
        let g = &mut s.ledges.ground;
        let p = Point::new(s.dodo.x(g), s.dodo.y(g) - 25.);
        assert!(s.dodo.begin(g, p, false));
        s.dodo.move_to(g, Some(Point::new(p.x + 190., p.y - 85.)));
        assert_eq!(s.dodo.events.current.unwrap().name, Clip::Drag);
        s.dodo.release(g, None);
        assert!(s.dodo.events.air.is_some());
        for _ in 0..80 {
            tick_dodo(&mut s, 1. / 60.);
        }
        assert_eq!(s.dodo.events.current.unwrap().name, Clip::Fall);
    }
}
#[test]
fn throwing_uses_real_mass_and_interrupt_refunds_held() {
    for (character, kind) in [
        (Character::Dodo, 0),
        (Character::Dodo, 1),
        (Character::Dodo, 2),
        (Character::Bird, 0),
    ] {
        let mut s = Scene::new(
            Area::full(960., 610.),
            Settings::default(),
            38298,
            true,
            false,
        );
        s.dodo.character = character;
        s.dodo.fixed_play = Some(kind);
        assert_eq!(s.command(Command::Dodo), Some(Request::Empty));
        s.ledges.ground.h.fill(14.);
        let before = s.ledges.ground.actual_mass();
        assert_eq!(s.command(Command::Dodo), Some(Request::Ready));
        for _ in 0..90 {
            tick_dodo(&mut s, 1. / 60.);
            if s.dodo.held > 0. {
                break;
            }
        }
        assert!(s.dodo.held > 0. && s.dodo.held <= 132.0001);
        assert!((s.ledges.ground.actual_mass() + s.dodo.held - before).abs() < 1e-5);
        s.dodo.cancel_throw(&mut s.ledges.ground);
        assert!((s.ledges.ground.actual_mass() - before).abs() < 0.001);
        s.command(Command::Dodo);
        let mut fired = false;
        for _ in 0..300 {
            tick_dodo(&mut s, 1. / 60.);
            fired |= s.dodo.shot.is_some();
        }
        assert!(fired && !s.dodo.busy());
        assert!(s.particles.counts[3] > 0);
    }
}
#[test]
fn independent_plows_and_dock_drop_consume_once() {
    let mut l = Ledges::new(Area::full(720., 288.).with_dock(240., 240., 96.));
    let g = &mut l.ground;
    g.max_h = 150.;
    g.h.fill(21.);
    let mut play = Play::default();
    let mut p = Particles::new(14000, 38298);
    let mut fleet = Fleet::default();
    fleet.trigger(&mut l, &play, None, Reason::Manual, &mut p);
    assert_eq!(fleet.cars.len(), 3);
    for (i, c) in fleet.cars.iter().enumerate() {
        assert_eq!(c.span, i);
    }
    let c = &fleet.cars[1];
    let g = &mut l.ground;
    let before = g.actual_mass();
    c.eject(
        g,
        &mut p,
        if c.dir > 0. { 482. } else { 238. },
        186.,
        0.,
        0.,
        22.,
        0.,
    );
    assert_eq!(g.actual_mass(), before);
    assert_eq!(g.in_flight(), 22.);
    assert_eq!(p.counts[3], 0);
    let dir = c.dir;
    for _ in 0..720 {
        l.ground.relax(1. / 120., &mut vec![]);
        fleet.update(&mut l, 1. / 120., &mut p, &mut play);
        for car in &fleet.cars {
            if car.active {
                let b = car.bounds(&l.ground, false);
                let span = l.ground.spans[car.span];
                if span.start > 0. {
                    assert!(b.x >= span.start - 1e-6);
                }
                if span.end < l.ground.w {
                    assert!(b.right() <= span.end + 1e-6);
                }
            }
        }
        fleet.retry(&mut l, &play, &mut p);
    }
    assert!(fleet.cars.is_empty(), "{dir}");
    l.ground.geometry(
        720.,
        0.,
        Some(Step {
            start: 2.,
            end: 3.5,
            drop: -40.,
        }),
        &mut vec![],
    );
    fleet.trigger(&mut l, &play, None, Reason::Manual, &mut p);
    assert!(fleet.cars.iter().all(|c| c.span == 2));
}
#[test]
fn one_plow_stays_on_its_own_columns() {
    let mut l = Ledges::new(Area::full(920., 610.).with_dock(230.5, 408.25, 78.));
    let g = &mut l.ground;
    g.h.fill(18.);
    let saved = g.h.clone();
    let mut fleet = Fleet::default();
    let mut p = Particles::new(14000, 91);
    let mut play = Play::default();
    let span = g.spans[1];
    fleet.dispatch(
        g,
        Route {
            dir: 1.,
            scale: 1.3,
            delay: 0.1,
            speed: 240.,
            full_pass: true,
            lead_in: 0.,
            span: 1,
        },
        &mut p,
    );
    for _ in 0..360 {
        fleet.update(&mut l, 1. / 60., &mut p, &mut play);
        fleet.retry(&mut l, &play, &mut p);
    }
    assert_eq!(&l.ground.h[..span.first], &saved[..span.first]);
    assert_eq!(&l.ground.h[span.limit..], &saved[span.limit..]);
    assert!(l.ground.h[span.first..span.limit].iter().all(|v| *v < 1.));
}
