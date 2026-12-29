use xueqi_rust::{
    companion::{clips::Clip, events::Ink, motion::SCALE},
    draw::{Actors, Sprite},
    geometry::{Area, Point, Rect, Window},
    hit::{DODO, DragEvent, Input, Key, Owner},
    scene::Scene,
    settings::Settings,
};

fn input(s: &mut Scene, kind: Input, p: Point) {
    assert!(s.drag(DragEvent {
        key: Key {
            owner: Owner {
                screen: 1,
                epoch: 1,
            },
            token: 42,
            id: DODO,
        },
        kind,
        local: Some(p),
    }));
}

fn lifted(dir: f64) -> (Scene, Point) {
    let mut s = Scene::new(
        Area::full(1400., 800.),
        Settings::default(),
        42,
        true,
        false,
    );
    s.settings.snowfall = 0.;
    s.intro = 0.;
    s.dodo.visible = true;
    s.dodo.dir = dir;
    s.dodo.lx = 700.;
    s.dodo.goal = 700.;
    s.dodo.events.ink = Some(Ink {
        left: -68.,
        right: 80.,
        top: -190.,
        bottom: 6.,
    });
    let mut p = Point::new(704., s.dodo.y(&s.ledges.ground) - 58.);
    input(&mut s, Input::Down, p);
    p.y -= 420.;
    input(&mut s, Input::Move, p);
    (s, p)
}

fn draw(s: &Scene) -> (Sprite, Sprite) {
    let mut actors = Actors {
        festive: true,
        ..Default::default()
    };
    actors.companion(&s.ledges.ground, &s.dodo);
    let frame = actors.pose.unwrap().original.unwrap();
    assert_eq!((frame.name, frame.index), (Clip::Drag, 6));
    let [body, hat]: [_; 2] = actors.sprites.try_into().unwrap();
    assert_eq!((body.name, hat.name), ("inkHead", "santa"));
    (body, hat)
}

fn angle(s: &Scene) -> f64 {
    (draw(s).0.angle - s.dodo.dir * 0.08).to_degrees()
}

#[test]
fn vertical_hold_and_pointer_jitter_never_start_a_swing() {
    let (mut s, p) = lifted(1.);
    for i in 0..240 {
        let cursor = Point::new(p.x + if i % 2 == 0 { 1. } else { -1. }, p.y + i as f64);
        s.step(1. / 60., s.ledges.area, &[], Some(cursor));
        assert_eq!(angle(&s), 0.);
    }
}

#[test]
fn speed_stop_and_reversal_follow_the_hand_at_each_frame_rate() {
    for fps in [15, 30, 60, 120] {
        let dt = 1. / fps as f64;
        for dir in [-1., 1.] {
            let (mut s, mut p) = lifted(dir);
            let mut slow = s.clone();
            for i in 1..=fps / 5 {
                p.x += 700. * dt;
                input(&mut s, Input::Move, p);
                s.step(dt, s.ledges.area, &[], Some(p));
                let q = Point::new(704. + 100. * dt * i as f64, p.y);
                slow.step(dt, slow.ledges.area, &[], Some(q));
            }
            assert!((2.0..5.0).contains(&angle(&slow)));
            assert!((22.0..27.0).contains(&angle(&s)));
            let mut reverse = s.clone();
            for i in 1..=fps / 5 {
                s.step(dt, s.ledges.area, &[], Some(p));
                let q = Point::new(p.x - 700. * dt * i as f64, p.y);
                reverse.step(dt, reverse.ledges.area, &[], Some(q));
                assert!(angle(&reverse).abs() < 90.);
                if i == fps / 15 {
                    assert!(angle(&reverse) < angle(&s) - 8.);
                }
            }
            assert!(angle(&s) < -24.);
            for _ in 0..fps {
                s.step(dt, s.ledges.area, &[], None);
            }
            assert!(angle(&s).abs() < 0.5);
        }
    }
}

// 逐帧累计实际转过的角度，避免把跨过 ±180° 的一次换算误判成整圈。
fn turn(s: &mut Scene, dt: f64, cursor: Option<Point>) -> f64 {
    let before = angle(s);
    s.step(dt, s.ledges.area, &[], cursor);
    let delta = (angle(s) - before + 180.).rem_euclid(360.) - 180.;
    assert!(delta.abs() < 110.);
    delta
}

#[test]
fn a_flick_can_turn_either_way_and_repeated_flicks_keep_spinning() {
    for fps in [15, 30, 60, 120] {
        let dt = 1. / fps as f64;
        for sign in [-1., 1.] {
            for strokes in [1, 8] {
                let (mut s, mut p) = lifted(-sign);
                let mut rotation = 0.;
                for stroke in 0..strokes {
                    let direction = if stroke % 2 == 0 { sign } else { -sign };
                    for _ in 0..2 * fps / 15 {
                        p.x += direction * 2400. * dt;
                        rotation += turn(&mut s, dt, Some(p));
                    }
                }
                for _ in 0..fps / 3 {
                    rotation += turn(&mut s, dt, Some(p));
                }
                let expected = if strokes == 1 { 360. } else { 720. };
                assert!(
                    rotation * sign >= expected,
                    "{fps} fps, {strokes} strokes: {rotation}"
                );
                for _ in 0..fps * 3 {
                    turn(&mut s, dt, None);
                }
                assert_eq!(angle(&s), 0.);
            }
        }
    }
}

#[test]
fn rotation_keeps_grip_and_hat_attached_through_release_and_regrab() {
    for dir in [-1., 1.] {
        let (mut s, mut p) = lifted(dir);
        let (body, hat) = draw(&s);
        let start = p;
        for _ in 0..8 {
            p.x -= 40.;
            s.step(1. / 60., s.ledges.area, &[], Some(p));
        }
        let (lean, tilted_hat) = draw(&s);
        let delta = lean.angle - body.angle;
        assert!(delta < -2. && lean.x > p.x && lean.y < p.y);
        for (before, after) in [(&body, &lean), (&hat, &tilted_hat)] {
            let (dx, dy) = (before.x - start.x, before.y - start.y);
            let (sin, cos) = delta.sin_cos();
            assert!((after.x - p.x - dx * cos + dy * sin).abs() < 1e-8);
            assert!((after.y - p.y - dx * sin - dy * cos).abs() < 1e-8);
            assert!((after.angle - before.angle - delta).abs() < 1e-8);
        }
        input(&mut s, Input::Up, p);
        let (released, _) = draw(&s);
        assert_eq!(
            (released.x, released.y, released.angle),
            (lean.x, lean.y, lean.angle)
        );
        let mut falling = s.clone();
        assert!(turn(&mut falling, 1. / 60., None) < -3.);
        let g = &s.ledges.ground;
        let bounds = s.dodo.bounds(g).unwrap();
        assert!(bounds.w <= 104. && bounds.h <= 104.);
        let foot = Point::new(
            lean.x - 86. * SCALE * lean.angle.sin(),
            lean.y + 86. * SCALE * lean.angle.cos(),
        );
        assert!(s.dodo.target(g, Some(foot)).is_some());
        input(&mut s, Input::Down, foot);
        input(&mut s, Input::Move, Point::new(foot.x, foot.y - 10.));
        let (caught, _) = draw(&s);
        assert!((caught.x - released.x).abs() < 1e-8);
        assert!((caught.y - released.y + 10.).abs() < 1e-8);
        assert_eq!(caught.angle, released.angle);
        input(&mut s, Input::Cancel, foot);
        for _ in 0..50 {
            s.step(1. / 60., s.ledges.area, &[], None);
        }
        assert_eq!(s.dodo.events.current.unwrap().name, Clip::Fall);
        assert!(s.dodo.events.air.is_none() && s.dodo.events.grab.is_none());
        let mut actors = Actors::default();
        actors.companion(&s.ledges.ground, &s.dodo);
        assert_eq!(actors.sprites[0].angle, 0.);
    }
}

fn stroke(fps: usize, vx: f64, vy: f64) -> (Scene, Point) {
    let (mut s, mut p) = lifted(1.);
    let dt = 1. / fps as f64;
    for _ in 0..fps / 5 {
        s.step(dt, s.ledges.area, &[], Some(p));
    }
    for _ in 0..2 * fps / 15 {
        p.x += vx * dt;
        p.y += vy * dt;
        s.step(dt, s.ledges.area, &[], Some(p));
    }
    (s, p)
}

#[test]
fn throws_follow_release_speed_and_gravity_at_each_frame_rate() {
    for fps in [15, 30, 60, 120] {
        let dt = 1. / fps as f64;
        for sign in [-1., 1.] {
            let mut distances = vec![];
            for speed in [450., 900.] {
                let (mut s, p) = stroke(fps, sign * speed, 0.);
                input(&mut s, Input::Up, p);
                let from = s.dodo.position(&s.ledges.ground);
                for _ in 0..fps / 5 {
                    s.step(dt, s.ledges.area, &[], None);
                }
                let now = s.dodo.position(&s.ledges.ground);
                assert!((now.y - from.y - 37.).abs() < 0.01);
                assert!((now.x - from.x) * sign > 30.);
                for _ in 0..fps {
                    s.step(dt, s.ledges.area, &[], None);
                }
                assert!(s.dodo.events.air.is_none());
                distances.push((s.dodo.lx - from.x) * sign);
            }
            assert!(distances[1] > distances[0] * 1.7);
        }

        let (mut s, p) = stroke(fps, 500., -850.);
        let from = s.dodo.position(&s.ledges.ground);
        input(&mut s, Input::Up, p);
        for _ in 0..fps / 5 {
            s.step(dt, s.ledges.area, &[], None);
        }
        let rising = s.dodo.position(&s.ledges.ground);
        assert!(rising.y < from.y - 40. && rising.x > from.x + 30.);
        for _ in 0..fps * 2 {
            s.step(dt, s.ledges.area, &[], None);
            assert!(s.dodo.y(&s.ledges.ground) >= 68.);
        }
        assert!(s.dodo.events.air.is_none() && s.dodo.lx > rising.x);
    }
}

#[test]
fn pausing_canceling_and_regrabbing_clear_throw_velocity() {
    for kind in [Input::Up, Input::Cancel] {
        let (mut s, p) = stroke(60, 1200., -900.);
        if kind == Input::Up {
            for _ in 0..12 {
                s.step(1. / 60., s.ledges.area, &[], Some(p));
            }
        }
        input(&mut s, kind, p);
        let at = s.dodo.position(&s.ledges.ground);
        s.step(1. / 60., s.ledges.area, &[], None);
        assert_eq!(s.dodo.lx, at.x);
        assert!(s.dodo.y(&s.ledges.ground) > at.y);
    }
    let (mut s, p) = stroke(60, -1200., -550.);
    input(&mut s, Input::Up, p);
    for _ in 0..6 {
        s.step(1. / 60., s.ledges.area, &[], None);
    }
    let (body, _) = draw(&s);
    let grab = Point::new(body.x, body.y);
    assert!(s.dodo.target(&s.ledges.ground, Some(grab)).is_some());
    input(&mut s, Input::Down, grab);
    let moved = Point::new(grab.x, grab.y + 8.);
    input(&mut s, Input::Move, moved);
    input(&mut s, Input::Up, moved);
    let at = s.dodo.lx;
    for _ in 0..45 {
        s.step(1. / 60., s.ledges.area, &[], None);
    }
    assert_eq!(s.dodo.lx, at);
}

#[test]
fn a_throw_can_clear_a_nearby_ledge_and_land_on_another_window() {
    let (mut s, p) = stroke(15, 900., -700.);
    let from = s.dodo.position(&s.ledges.ground);
    let end = Point::new(p.x + 60., p.y - 46.);
    let windows = [
        Window {
            id: 7,
            z: 0,
            rect: Rect::new(from.x - 90., from.y - 46., 180., 130.),
        },
        Window {
            id: 8,
            z: 0,
            rect: Rect::new(from.x + 100., from.y + 110., 490., 150.),
        },
    ];
    s.step(1. / 15., s.ledges.area, &windows, Some(end));
    input(&mut s, Input::Up, end);
    assert!(s.dodo.events.perch.is_none());
    for _ in 0..20 {
        s.step(1. / 15., s.ledges.area, &windows, None);
    }
    assert_eq!(s.dodo.events.perch.unwrap().roof, 8);
}

#[test]
fn last_pointer_move_can_reverse_the_throw_before_the_next_frame() {
    let (mut s, p) = stroke(60, 900., 0.);
    input(&mut s, Input::Up, Point::new(p.x - 28., p.y));
    let at = s.dodo.lx;
    for _ in 0..6 {
        s.step(1. / 60., s.ledges.area, &[], None);
    }
    assert!(s.dodo.lx < at - 20.);
}

#[test]
fn fast_throws_stay_inside_the_display_and_clear_when_landed() {
    for sign in [-1., 1.] {
        let (mut s, p) = stroke(60, sign * 2500., -1800.);
        let mut area = s.ledges.area;
        area.top_limit = 30.;
        input(&mut s, Input::Up, p);
        let start = s.dodo.y(&s.ledges.ground);
        let mut peak = start;
        for _ in 0..100 {
            s.step(1. / 60., area, &[], None);
            let at = s.dodo.position(&s.ledges.ground);
            assert!((34. ..=area.w - 34.).contains(&at.x));
            assert!(at.y >= area.top_limit + 68. - 1e-6);
            peak = peak.min(at.y);
        }
        assert!(peak < start - 20.);
        assert!(s.dodo.events.air.is_none());
        assert_eq!(s.dodo.lx, if sign > 0. { area.w - 34. } else { 34. });
    }
}
