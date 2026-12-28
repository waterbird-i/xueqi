use xueqi_rust::{
    companion::{clips::Clip, events::Ink, motion::SCALE},
    draw::{Actors, Sprite},
    geometry::{Area, Point},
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
                assert!(angle(&reverse).abs() <= 35.0001);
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

#[test]
fn repeated_flicks_stay_bounded_and_settle_without_new_input() {
    let (mut s, mut p) = lifted(1.);
    for i in 0..12 {
        let sign = if i % 2 == 0 { 1. } else { -1. };
        for _ in 0..6 {
            p.x += sign * 40.;
            s.step(1. / 60., s.ledges.area, &[], Some(p));
            assert!(angle(&s).abs() <= 35.0001);
        }
        assert!(angle(&s) * sign > 20.);
    }
    for _ in 0..120 {
        s.step(1. / 60., s.ledges.area, &[], None);
    }
    assert_eq!(angle(&s), 0.);
}

#[test]
fn rotation_keeps_grip_and_hat_attached_through_release_and_regrab() {
    for dir in [-1., 1.] {
        let (mut s, mut p) = lifted(dir);
        let (body, hat) = draw(&s);
        let start = p;
        for _ in 0..8 {
            p.x -= 15.;
            s.step(1. / 60., s.ledges.area, &[], Some(p));
        }
        let (lean, tilted_hat) = draw(&s);
        let delta = lean.angle - body.angle;
        assert!(delta < -0.45 && lean.x > p.x);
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
