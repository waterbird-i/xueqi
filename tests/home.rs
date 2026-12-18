use xueqi_rust::{
    draw::Painter,
    geometry::{Area, Monitor, Point, Rect, Window},
    hit::{DODO, DragEvent, Input, Key, Owner},
    particles::{CLUMP, POWDER},
    play::{Ball, Fall, Stack},
    plow::{Reason, Route},
    scene::Scene,
    settings::Settings,
    snow::GROUND,
};

fn scene() -> Scene {
    let mut s = Scene::new(
        Area::full(1000., 600.).with_dock(300., 400., 70.),
        Settings::default(),
        38298,
        true,
        false,
    );
    s.settings.snowfall = 0.;
    s
}
fn single(s: &mut Scene, x: f64) -> u64 {
    let g = &mut s.ledges.ground;
    let mid = (x / 2.5) as usize;
    g.h[mid - 14..=mid + 1].fill(14.);
    let y = g.base(x) - 3.;
    let mut id = None;
    for i in (0..12).rev() {
        id = s
            .play
            .roll(&mut s.ledges, GROUND, x - i as f64 * 2.5, 1., id, y);
    }
    let id = id.unwrap();
    s.ledges.ground.h.fill(0.);
    s.play.step(&s.ledges, 1. / 60., &mut s.particles);
    id
}
#[test]
fn rolled_balls_swept_both_ways_every_lane() {
    for span in 0..3 {
        for dir in [-1., 1.] {
            for count in [1, 3] {
                let mut s = scene();
                let start = s.ledges.ground.spans[span].start;
                for i in 0..count {
                    single(&mut s, start + 55. + i as f64 * 90.);
                }
                let other = single(&mut s, if span == 0 { 400. } else { 120. });
                assert_eq!(s.play.count(), count + 1);
                s.fleet
                    .dispatch(
                        &mut s.ledges.ground,
                        Route {
                            dir,
                            span,
                            speed: 230.,
                            scale: 1.3,
                            delay: 0.,
                            full_pass: true,
                            lead_in: 0.,
                        },
                        &mut s.particles,
                    )
                    .unwrap();
                for _ in 0..60 {
                    // 匀速跨过整颗球，避免测试中不真实的瞬间加速把铲刃抬离地面。
                    let car = &mut s.fleet.cars[0];
                    if count == 3 && car.phase == xueqi_rust::plow::Phase::Drive {
                        car.speed = 1500.;
                        car.vmax = 1500.;
                    }
                    s.fleet
                        .update(&mut s.ledges, 1. / 15., &mut s.particles, &mut s.play);
                    s.play.step(&s.ledges, 1. / 15., &mut s.particles);
                }
                assert_eq!(s.play.count(), 1, "span {span} dir {dir} count {count}");
                assert!(s.play.stack(other).is_some());
                assert!(s.particles.counts[CLUMP as usize] >= 9 * count);
            }
        }
    }
}
#[test]
fn blade_tangency_hover_airborne_and_pairs() {
    let mut s = scene();
    let id = single(&mut s, 160.);
    let b = s.play.stack(id).unwrap().balls[0];
    let c = Point::new(b.x, b.y);
    let blade = |gap: f64| Rect::new(b.x + b.r + gap, b.y - 2., 4., 4.);
    let g = &s.ledges.ground;
    assert!(s.play.target(&s.ledges, Some(c)).is_some());
    for gap in [1., 0.00001] {
        s.play.collide(g, 0, blade(gap), 1., &mut s.particles);
    }
    assert_eq!(s.play.count(), 1);
    s.play.stacks[0].fall = Some(Fall {
        kick: true,
        ..Default::default()
    });
    s.play.collide(g, 0, blade(-1.), 1., &mut s.particles);
    assert_eq!(s.play.count(), 1);
    s.play.stacks[0].fall = None;
    s.play.stacks[0].balls.push(Ball { id: 99, ..b });
    s.play.collide(g, 0, blade(-1.), 1., &mut s.particles);
    assert_eq!(s.play.count(), 2);
    s.play.stacks[0].balls.pop();
    s.play.collide(g, 0, blade(0.), 1., &mut s.particles);
    assert!(s.play.stack(id).is_none());
    assert_eq!(s.play.hover, None);
    assert!(s.play.target(&s.ledges, Some(c)).is_none());
    assert_eq!(
        s.particles
            .items
            .iter()
            .filter(|v| v.kind == POWDER)
            .count(),
        36
    );
}
#[test]
fn manual_dispatch_on_bare_lanes_and_window() {
    let mut s = scene();
    for x in [110., 420., 910.] {
        single(&mut s, x);
    }
    let a = s.ledges.area;
    let win = window(7, 200., 210., 300.);
    s.ledges.sync(&[win], 0.01, a, 24., 60., &mut vec![]);
    s.play.stacks.push(Stack {
        id: 77,
        roof: 7,
        lx: 22.,
        balls: vec![Ball {
            id: 78,
            r: 10.,
            mass: 314.,
            ..Default::default()
        }],
        ..Default::default()
    });
    s.trigger(Reason::Manual);
    assert_eq!(s.fleet.cars.len(), 4);
    for _ in 0..420 {
        s.fleet
            .update(&mut s.ledges, 1. / 60., &mut s.particles, &mut s.play);
    }
    assert_eq!(s.play.count(), 0);
}
#[test]
fn held_ball_does_not_collide_or_resurrect_its_source() {
    let mut s = scene();
    single(&mut s, 150.);
    let b = s.play.stacks[0].balls[0];
    s.play.stacks[0].balls.push(Ball { id: 81, ..b });
    s.play.stacks[0].place(&s.ledges.ground);
    let top = s.play.stacks[0].balls[1];
    assert!(s.play.begin(&s.ledges, 81, Point::new(top.x, top.y)));
    s.play.collide(
        &s.ledges.ground,
        0,
        Rect::new(138., 560., 24., 40.),
        1.,
        &mut s.particles,
    );
    assert_eq!(s.play.count(), 1);
    assert!(s.play.drag.is_some());
    s.play.cancel(&s.ledges);
    assert_eq!(s.play.count(), 1);
    assert_eq!(s.play.stacks[0].balls[0].id, 81);
}
fn window(id: u64, x: f64, y: f64, w: f64) -> Window {
    Window {
        id,
        rect: Rect::new(x, y, w, 150.),
        z: 0,
    }
}
fn advance(s: &mut Scene, windows: &[Window], n: usize) {
    for _ in 0..n {
        s.step(1. / 60., s.ledges.area, windows, None);
    }
}
fn drag(s: &mut Scene, x: f64, y: f64) {
    let d = s.dodo.position(&s.ledges.ground);
    for (kind, local) in [
        (Input::Down, Point::new(d.x, d.y - 26.)),
        (Input::Move, Point::new(x, y - 26.)),
        (Input::Up, Point::new(x, y - 26.)),
    ] {
        assert!(s.drag(DragEvent {
            key: Key {
                owner: Owner {
                    screen: 1,
                    epoch: 1
                },
                token: 3,
                id: DODO
            },
            kind,
            local: Some(local)
        }));
    }
}
#[test]
fn perch_follow_resize_switch_detach_and_fallback() {
    let mut s = scene();
    let a = window(9, 200., 210., 400.);
    let b = window(7, 650., 360., 320.);
    advance(&mut s, &[a, b], 1);
    drag(&mut s, 300., 210.);
    advance(&mut s, &[a, b], 240);
    assert_eq!(s.dodo.position(&s.ledges.ground), Point::new(300., 210.));
    let moved = window(9, 110., 230., 600.);
    advance(&mut s, &[moved, b], 1);
    assert_eq!(s.dodo.position(&s.ledges.ground), Point::new(260., 230.));
    drag(&mut s, 800., 386.);
    advance(&mut s, &[moved, b], 40);
    assert_eq!(s.dodo.position(&s.ledges.ground), Point::new(800., 360.));
    let mut covered = b;
    covered.z = 1;
    advance(&mut s, &[window(4, 730., 260., 165.), covered], 90);
    assert_eq!(s.dodo.y(&s.ledges.ground), s.ledges.ground.crust(s.dodo.lx));
    advance(&mut s, &[a], 1);
    drag(&mut s, 400., 210.);
    advance(&mut s, &[a], 20);
    assert_eq!(s.dodo.y(&s.ledges.ground), 210.);
    advance(&mut s, &[], 90);
    assert_eq!(s.dodo.y(&s.ledges.ground), 530.);
    advance(&mut s, &[a], 1);
    drag(&mut s, 360., 210.);
    advance(&mut s, &[a], 20);
    drag(&mut s, 825., 160.);
    advance(&mut s, &[a], 90);
    assert_eq!(s.dodo.y(&s.ledges.ground), s.ledges.ground.crust(s.dodo.lx));
}
#[test]
fn window_scale_and_cross_screen() {
    for (windows, dpi) in [(false, 2.), (true, 1.25), (true, 1.5), (true, 2.)] {
        let mut s = scene();
        let ratio = if windows { dpi } else { 1. };
        let bounds = Rect::new(-1000. * ratio, 80., 1000. * ratio, 600. * ratio);
        let m = Monitor {
            id: 3,
            bounds,
            work: bounds,
            dpi,
            windows,
            primary: false,
        };
        let mut w = window(2, 110., 220., 400.);
        w.rect = m.global(w.rect);
        let local = m.local_windows(&[w]);
        advance(&mut s, &local, 2);
        drag(&mut s, 210., 220.);
        advance(&mut s, &local, 20);
        assert!((s.dodo.y(&s.ledges.ground) - 220.).abs() < 1e-6);
        w.rect.x = 240.;
        advance(&mut s, &m.local_windows(&[w]), 90);
        assert_eq!(s.dodo.y(&s.ledges.ground), s.ledges.ground.crust(s.dodo.lx));
    }
}
#[test]
fn dock_one_strip_only_where_wings_touch() {
    for (left, right, n) in [(3., 3., 3), (110., 4., 2), (4., 110., 2), (110., 120., 1)] {
        let mut s = scene();
        let g = &mut s.ledges.ground;
        g.h[..120].fill(left);
        g.h[120..280].fill(78.);
        g.h[280..].fill(right);
        g.peak = 120.;
        let frame = Painter::default().frame(&s, 2., 1, 1, false);
        assert_eq!(frame.ranges.len(), n * 2, "wings {left} {right}");
        assert_eq!(
            frame.ranges.chunks_exact(2).map(|r| r[1]).sum::<usize>(),
            (401 - 3 + n) * 2
        );
    }
}

#[test]
fn high_drop_uses_first_crossed_ledge_at_low_fps() {
    let upper = window(9, 100., 412., 480.);
    let lower = window(3, 100., 444., 480.);
    for windows in [[upper, lower], [lower, upper]] {
        let mut s = scene();
        advance(&mut s, &windows, 1);
        drag(&mut s, 210., 78.);
        let mut last = 78.;
        for _ in 0..15 {
            s.step(1. / 15., s.ledges.area, &windows, None);
            let now = s.dodo.y(&s.ledges.ground);
            assert!(
                (last..=412.).contains(&now) && now - last < 85.,
                "{last}->{now}"
            );
            last = now;
        }
        assert_eq!(last, 412.);
        assert!(s.dodo.events.perch.is_some());
        advance(&mut s, &[lower], 50);
        assert_eq!(s.dodo.y(&s.ledges.ground), 444.);
    }
}
#[test]
fn falling_rechecks_window_geometry_never_snaps_sideways_or_up() {
    let upper = window(1, 100., 300., 360.);
    let lower = window(2, 120., 465., 360.);
    let side = window(1, 211., 300., 360.);
    let behind = window(1, 100., 110., 360.);
    for windows in [
        vec![side, lower],
        vec![behind, lower],
        vec![lower],
        vec![side],
        vec![],
    ] {
        let mut s = scene();
        advance(&mut s, &[upper, lower], 1);
        drag(&mut s, 210., 80.);
        advance(&mut s, &[upper, lower], 15);
        assert!((110.0..300.0).contains(&s.dodo.y(&s.ledges.ground)));
        advance(&mut s, &windows, 70);
        let y = if windows.iter().any(|w| w.id == 2) {
            465.
        } else {
            s.ledges.ground.crust(210.)
        };
        assert_eq!(s.dodo.position(&s.ledges.ground), Point::new(210., y));
    }
}
#[test]
fn midair_regrab_and_occluded_ledge() {
    let mut s = scene();
    let mut upper = window(1, 100., 310., 360.);
    upper.z = 1;
    let lower = window(2, 120., 480., 360.);
    let blocker = window(3, 60., 190., 340.);
    advance(&mut s, &[upper, lower], 1);
    drag(&mut s, 800., 70.);
    advance(&mut s, &[upper, lower], 20);
    assert!(s.dodo.events.air.is_some());
    drag(&mut s, 210., 82.);
    advance(&mut s, &[upper, lower], 23);
    assert!((190.0..310.0).contains(&s.dodo.y(&s.ledges.ground)));
    advance(&mut s, &[blocker, upper, lower], 80);
    assert_eq!(s.dodo.y(&s.ledges.ground), 480.);
    assert!(s.dodo.events.perch.is_some());
}
#[test]
fn three_slow_strokes_on_bare_window_clear_one_at_a_time() {
    let mut s = scene();
    s.settings.dodo = false;
    let win = window(9, 80., 240., 800.);
    advance(&mut s, &[win], 1);
    s.ledges.list[0].h.fill(14.);
    for x in [150., 370., 590.] {
        for i in 0..=48 {
            s.step(
                1. / 60.,
                s.ledges.area,
                &[win],
                Some(Point::new(x + i as f64 * 2.5, 235.)),
            );
        }
        advance(&mut s, &[win], 9);
    }
    assert_eq!(s.play.count(), 3);
    assert!(s.play.stacks.iter().all(|v| v.loose() && v.roof == 9));
    s.ledges.list[0].h.fill(0.);
    advance(&mut s, &[win], 1);
    assert_eq!(s.ledges.list[0].peak, 0.);
    let balls = s.play.stacks.iter().map(|v| v.balls[0]).collect::<Vec<_>>();
    s.command(xueqi_rust::scene::Command::Plow);
    assert!(s.fleet.cars.iter().any(|c| c.roof == 9));
    let mut counts = vec![3];
    for _ in 0..540 {
        advance(&mut s, &[win], 1);
        let count = s.play.count();
        if counts.last() != Some(&count) {
            counts.push(count);
            for b in &balls {
                let target = s.play.target(&s.ledges, Some(Point::new(b.x, b.y)));
                assert_eq!(
                    target.is_some(),
                    s.play.stacks.iter().any(|v| v.balls[0].id == b.id)
                );
            }
        }
    }
    assert_eq!(counts, [3, 2, 1, 0]);
}

#[test]
fn route_height_is_per_pass_including_remote_peak_and_roof() {
    for dir in [-1., 1.] {
        let mut s = scene();
        let a = Area::full(2100., 1200.).with_dock(570., 900., 82.);
        let w = window(17, 260., 320., 540.);
        s.ledges.sync(&[w], 1. / 60., a, 46., 550., &mut vec![]);
        s.ledges.list[0].h[42] = 29.;
        for (span, depth) in s.ledges.ground.spans.iter().zip([44., 390., 108.]) {
            let i = if dir > 0. {
                span.limit - 2
            } else {
                span.first + 2
            };
            s.ledges.ground.h[i] = depth;
        }
        s.trigger(Reason::Manual);
        assert_eq!(s.fleet.cars.len(), 4);
        for c in &s.fleet.cars {
            let expected = if c.roof == 17 {
                29.
            } else {
                [44., 390., 108.][c.span]
            };
            println!(
                "lane={} roof={} peak={expected} height={:.2}",
                c.span,
                c.roof,
                c.s * 33.8
            );
            assert!((c.s * 33.8 - expected).abs() < 0.01);
        }
        for r in s.ledges.iter_mut() {
            r.h.fill(5.);
        }
        for _ in 0..800 {
            s.fleet
                .update(&mut s.ledges, 1. / 60., &mut s.particles, &mut s.play);
            for c in &s.fleet.cars {
                if !c.sweeping() {
                    continue;
                }
                let r = s.ledges.roof(c.roof).unwrap();
                let expected = if c.roof == 17 {
                    29.
                } else {
                    [44., 390., 108.][c.span]
                };
                let bottom = c.world(r, 13.5, 28.).y + 6. * c.s;
                assert!((bottom - r.base(r.spans[c.span].start.max(r.radius))).abs() < 0.01);
                assert!((bottom - c.world(r, 26.3, 0.2).y - expected).abs() < 0.01);
                assert!((c.world(r, 63.5, 14.).x - r.x - c.front).abs() < 1e-6);
            }
            s.fleet.retry(&mut s.ledges, &s.play, &mut s.particles);
        }
        assert!(s.fleet.cars.is_empty());
        for r in s.ledges.iter_mut() {
            r.h.fill(22.);
        }
        s.trigger(Reason::Manual);
        assert_eq!(s.fleet.cars.len(), 4);
        assert!(s.fleet.cars.iter().all(|c| (c.s * 33.8 - 22.).abs() < 0.01));
    }
}
#[test]
fn extreme_peak_only_limited_by_physical_lane_width() {
    let mut s = scene();
    let g = &mut s.ledges.ground;
    g.h[21] = 400.;
    g.h[220] = 173.;
    s.trigger(Reason::Manual);
    for c in &s.fleet.cars {
        let lane = s.ledges.ground.spans[c.span];
        assert!(
            (c.s - ((if c.span == 0 { 400. } else { 173. }) / 33.8_f64).min(lane.width() / 64.))
                .abs()
                < 1e-6
        );
    }
}

#[test]
fn full_size_plow_has_clearance_for_dodo_in_both_directions() {
    for dir in [-1., 1.] {
        let a = Area::full(1550., 1000.);
        let mut s = Scene::new(a, Settings::default(), 38298, true, false);
        s.intro = 0.;
        s.settings.snowfall = 0.;
        s.bury_level = 1.;
        s.ledges.ground.h.fill(180.);
        s.dodo.lx = 760.;
        s.dodo.goal = 760.;
        s.dodo.visible = true;
        s.dodo.walk_at = 30.;
        s.fleet
            .dispatch(
                &mut s.ledges.ground,
                Route {
                    dir,
                    scale: 180. / 33.8,
                    speed: 252.,
                    full_pass: true,
                    lead_in: 0.,
                    delay: 0.,
                    span: 0,
                },
                &mut s.particles,
            )
            .unwrap();
        let mut cleared = false;
        for _ in 0..600 {
            advance(&mut s, &[], 1);
            let Some(car) = s.fleet.cars.first() else {
                break;
            };
            let g = &s.ledges.ground;
            let b = car.bounds(g, false);
            if car.sweeping() && s.dodo.lx >= b.x && s.dodo.lx <= b.right() {
                assert!(s.dodo.reaction.as_ref().is_some_and(|r| r.dodging()));
                assert!(s.dodo.y(g) < b.y);
                cleared = true;
            }
        }
        assert!(cleared);
    }
}
#[test]
fn rolling_ball_is_protected_until_release_and_no_hover_after_contact() {
    let mut s = scene();
    let id = single(&mut s, 150.);
    let b = s.play.stacks[0].balls[0];
    let blade = Rect::new(b.x - 1., b.y - 1., 2., 2.);
    s.play.stacks[0].roll_from = Some(148.);
    s.play
        .collide(&s.ledges.ground, 0, blade, 1., &mut s.particles);
    assert!(s.play.stack(id).is_some());
    s.play.step(&s.ledges, 1. / 60., &mut s.particles);
    s.play
        .collide(&s.ledges.ground, 0, blade, 1., &mut s.particles);
    assert!(s.play.stack(id).is_none());
}
