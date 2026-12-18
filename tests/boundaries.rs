//! 57347c13 定向边界。保留真实雪柱、每帧沉降和派车顺序，单独测量临界条件。
use xueqi_rust::{
    geometry::{Area, Point, Rect, Window},
    particles::Particles,
    play::Play,
    plow::{Fleet, Reason},
    scene::Scene,
    settings::Settings,
    snow::{GROUND, Ledges},
    stroke::Stroke,
};

fn window(id: u64, x: f64, w: f64) -> Window {
    Window {
        id,
        rect: Rect::new(x, 180., w, 150.),
        z: (id - 1) as i32,
    }
}

fn sync(l: &mut Ledges, windows: &[Window], dt: f64) {
    l.sync(windows, dt, l.area, 24., 64., &mut vec![]);
}

// engine/roofs.js L285–338，数量及年龄都需严格超过门槛。
#[test]
fn parked_roofs_must_cross_both_the_count_and_age_limits() {
    for (count, age, left) in [(64, 2001., 64), (65, 1800., 65), (65, 1800.01, 0)] {
        let mut ledges = Ledges::new(Area::full(1200., 800.));
        let windows: Vec<_> = (1..=count).map(|id| window(id, 25., 212.)).collect();
        sync(&mut ledges, &windows, 0.);
        ledges.list[0].deposit(70., 180., 6.);
        let mass = ledges.list[0].actual_mass();
        assert!(mass > 0.);
        sync(&mut ledges, &[], age);
        assert_eq!(ledges.parked.len(), left);
        sync(&mut ledges, &[window(1, 600., 212.)], 1. / 60.);
        assert_eq!(
            ledges.list[0].actual_mass(),
            if left == 0 { 0. } else { mass }
        );
        assert_eq!(ledges.list[0].vx, 0.);
    }
}

// 同一距离分为刚好 220、刚好超过 220，同一帧比较摇落开关。
#[test]
fn inertia_distinguishes_shaking_from_a_window_teleport() {
    fn slide(dx: f64, enabled: bool) -> (f64, f64) {
        let area = Area::full(1200., 800.);
        let settings = Settings {
            shake_to_shed: enabled,
            snowfall: 0.,
            dodo: false,
            ..Settings::default()
        };
        let mut scene = Scene::new(area, settings, 38298, true, false);
        scene.intro = 0.;
        let dt = 1. / 60.;
        scene.step(dt, area, &[window(1, 30., 300.)], None);
        let r = &mut scene.ledges.list[0];
        r.h.fill(12.);
        r.relax(dt, &mut vec![]);
        scene.step(dt, area, &[window(1, 30. + dx, 300.)], None);
        let r = &scene.ledges.list[0];
        (r.vx, r.actual_mass())
    }
    let stationary = slide(0., true);
    let normal = slide(220., true);
    assert!(normal.0 > 420. && normal.1 < stationary.1);
    assert_eq!(slide(220.01, true), stationary);
    assert_eq!(slide(220., false).1, stationary.1);
    assert_eq!(slide(1., true).1, stationary.1);
}

// app.js L129–144，开场及暴雪优先于空闲阈值，清空优先于暴雪。
#[test]
fn idle_smoothstep_and_weather_have_explicit_priority() {
    let options = Settings {
        idle_only: true,
        idle_boost: true,
        snowfall: 0.5,
        idle_threshold_min: 2,
        ..Settings::default()
    };
    let mut world = Scene::new(Area::full(720., 288.), options, 38298, true, true);
    assert_eq!(world.target_intensity(), 1.1);
    world.intro = 0.;
    for (seconds, expected) in [
        (119., 0.),
        (120., 0.),
        (240., 0.425),
        (360., 1.2),
        (400., 1.2),
    ] {
        world.idle_sec = seconds;
        assert!((world.target_intensity() - expected).abs() < 1e-12);
    }
    world.bury = 21.;
    assert_eq!(world.target_intensity(), 3.4);
    world.clearing = 1.;
    assert_eq!(world.target_intensity(), 0.);
}

fn deploy(l: &mut Ledges, reason: Reason) -> Fleet {
    let mut fleet = Fleet::default();
    let mut p = Particles::new(14000, 38298);
    fleet.trigger(l, &Play::default(), None, reason, &mut p);
    fleet
}

// app.js L162–211，用 12 个等距样本判断是否看得见，恰好四分之一不足以派车。
#[test]
fn timer_requires_a_visible_quarter_plus_mass_and_width() {
    for (x, width, mass, eligible) in [
        (-180., 240., 80., false),
        (-160., 240., 80., true),
        (0., 150., 80., false),
        (0., 151., 60., false),
        (0., 151., 60.625, true),
    ] {
        let mut l = Ledges::new(Area::full(900., 720.));
        sync(&mut l, &[window(1, x, width)], 0.);
        let r = &mut l.list[0];
        r.h[8..16].fill((mass / 20.) as f32);
        r.mass = r.actual_mass();
        assert_eq!(r.mass, mass);
        assert_eq!(!deploy(&mut l, Reason::Timer).cars.is_empty(), eligible);
    }
}

#[test]
fn only_eight_window_plows_dispatch_in_front_order_then_stagger() {
    let mut l = Ledges::new(Area::full(2200., 900.));
    let windows: Vec<_> = (1..=10)
        .map(|id| window(id, (id - 1) as f64 * 210., 180.))
        .collect();
    sync(&mut l, &windows, 0.);
    for r in &mut l.list {
        r.h.fill(5.);
        r.relax(1. / 60., &mut vec![]);
    }
    let fleet = deploy(&mut l, Reason::Timer);
    assert_eq!(
        fleet.cars.iter().map(|c| c.roof).collect::<Vec<_>>(),
        (1..=8).collect::<Vec<_>>()
    );
    assert_eq!(fleet.cars[0].delay, 0.15);
    for pair in fleet.cars.windows(2) {
        assert!((0.35..=0.7).contains(&(pair[1].delay - pair[0].delay)));
    }
}

#[test]
fn plow_chooses_the_side_without_a_lower_window() {
    for (x, dir) in [(80., 1.), (445., -1.)] {
        let mut l = Ledges::new(Area::full(960., 780.));
        let mut lower = window(2, x, 180.);
        lower.rect.y = 460.;
        sync(&mut l, &[window(1, 200., 250.), lower], 0.);
        let fleet = deploy(&mut l, Reason::Manual);
        assert_eq!(fleet.cars.iter().find(|c| c.roof == 1).unwrap().dir, dir);
    }
}

// engine/plow.js L13–45，单段刚好 144 DIP 允许，空段不应派车。
#[test]
fn dock_segment_width_and_independent_snow_thresholds_are_strict() {
    for (width, eligible) in [(143.9, false), (144., true), (145., true)] {
        let mut l = Ledges::new(Area::full(720., 288.).with_dock(width, 320., 96.));
        l.ground.h[12] = 1.;
        let fleet = deploy(&mut l, Reason::Manual);
        assert_eq!(fleet.cars.len(), usize::from(eligible));
        assert!(fleet.cars.iter().all(|c| c.roof == GROUND && c.span == 0));
    }
    for reason in [Reason::Timer, Reason::Storm, Reason::Manual] {
        let mut l = Ledges::new(Area::full(720., 288.).with_dock(180., 360., 96.));
        // 左、顶、右阈值分别是 100、200、100，三处的实际质量为 100、200、102.5。
        l.ground.h[8..12].fill(10.);
        l.ground.h[90..98].fill(10.);
        l.ground.h[240..244].fill(10.25);
        let fleet = deploy(&mut l, reason);
        let spans: Vec<_> = fleet.cars.iter().map(|v| v.span).collect();
        assert_eq!(
            spans,
            if reason == Reason::Manual {
                vec![0, 1, 2]
            } else {
                vec![2]
            }
        );
    }
}

// engine/stroke.js L66–78，手势时间用真实间隔，长帧绝不能跨空档取雪。
#[test]
fn interrupted_strokes_need_a_new_origin_after_input_gaps() {
    let area = Area::full(1200., 800.);
    let mut s = Scene::new(area, Settings::default(), 38298, true, false);
    s.ledges.ground.h.fill(40.);
    s.step(1. / 60., area, &[], Some(Point::new(110., 770.)));
    let start = s.time;
    s.step(0.25001, area, &[], Some(Point::new(700., 770.)));
    assert!((s.time - start - 1. / 15.).abs() < 1e-12);
    assert!(s.cursor.is_none());
    s.step(1. / 60., area, &[], Some(Point::new(900., 770.)));
    assert_eq!(s.cursor.unwrap().vx, 0.);
    assert!(!s.stroke.sweeping && s.play.count() == 0);
}

#[test]
fn low_and_high_refresh_rolling_stays_on_one_ball() {
    for hz in [30, 144] {
        for direction in [-1., 1.] {
            let mut ledges = Ledges::new(Area::full(1600., 800.));
            ledges.ground.h.fill(40.);
            let mut stroke = Stroke::default();
            let mut play = Play::default();
            let mut particles = Particles::new(14000, 38298);
            let dt = 1. / hz as f64;
            let mut id = None;
            for frame in 0..=2 * hz {
                let x = 800. + direction * 300. * (frame as f64 * dt);
                stroke.sample(
                    Some(Point::new(x, 770.)),
                    dt,
                    &mut ledges,
                    &mut play,
                    &mut particles,
                );
                ledges.ground.relax(dt, &mut vec![]);
                play.step(&ledges, dt, &mut particles);
                assert!(!stroke.sweeping && play.count() <= 1);
                if let Some(stack) = play.stacks.first() {
                    let current = stack.balls[0].id;
                    assert_eq!(*id.get_or_insert(current), current);
                }
            }
            assert!(id.is_some());
        }
    }
}
