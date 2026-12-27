mod common;
use serde_json::json;
use xueqi_rust::{
    draw::Painter,
    festive::Local,
    geometry::{Area, Point, Rect, Window},
    play::{Ball, Stack},
    runtime::{State, Store},
    scene::{Command, Scene},
    settings::{Festive, Quality, Settings},
    snow::GROUND,
};

fn scene() -> Scene {
    let mut s = Scene::new(
        Area::full(1000., 600.).with_dock(300., 400., 70.),
        Settings {
            snowfall: 0.,
            dodo: false,
            ..Default::default()
        },
        38298,
        true,
        false,
    );
    s.intro = 0.;
    s.ledges.ground.h.fill(25.);
    s.ledges.ground.relax(0., &mut vec![]);
    s.local_date = Local::parse("2026-12-24T18:30").unwrap();
    s
}
fn step(s: &mut Scene, p: Option<Point>) {
    s.step(1. / 60., s.ledges.area, &[], p)
}

#[test]
fn local_boundaries_and_legacy_settings() {
    for (time, on) in [
        ("2026-12-19T23:59", false),
        ("2026-12-20T00:00", true),
        ("2026-12-26T23:59", true),
        ("2026-12-27T00:00", false),
        ("2026-11-24T19:00", false),
    ] {
        let local = Local::parse(time).unwrap();
        assert_eq!(local.festive(Festive::Auto), on);
        assert!(!local.festive(Festive::Off));
    }
    for v in [
        json!({"wind":0.73}),
        json!({"wind":0.73,"festive":"bad"}),
        json!({"wind":0.73,"festive":false}),
        json!({"wind":0.73,"festive":null}),
    ] {
        for s in [
            Settings::from_value(&v, false),
            serde_json::from_value(v.clone()).unwrap(),
        ] {
            assert_eq!(s.wind, 0.73);
            assert_eq!(s.festive, Festive::Auto);
        }
    }
    let mut s = Settings::default();
    assert!(s.apply("festive", &json!("off")));
    assert_eq!(s.festive, Festive::Off);
    assert!(s.apply("festive", &json!("invalid")));
    assert_eq!(s.festive, Festive::Auto);
}

#[test]
fn old_album_survives_preferences_save_but_is_no_longer_interactive() {
    let root = common::fresh("old-album");
    let mut store = Store::open(root.clone());
    let album = json!({
        "gifts":{"20261224":{"stage":"found","ratio":0.16}},
        "sleighs":[20261224],"collected":[4,7]
    });
    store.state = State::from_value(&json!({"christmas":album}), false);
    store.flush_state().unwrap();
    let mut store = Store::open(root);
    assert_eq!(store.state.christmas, album);
    let state = store.panel_state(0);
    let runtime = &state["runtime"];
    for key in ["christmas", "festive", "collected", "notes"] {
        assert!(runtime.get(key).is_none());
    }
    assert!(store.action("replayGift", &json!(4), 0, 0, 1).is_empty());
    let panel = xueqi_rust::view::panel(false);
    assert!(!panel.contains("replayGift") && !panel.contains("圣诞限定"));
}

#[test]
fn slow_roll_only_creates_a_draggable_snowball() {
    let mut s = scene();
    for i in 0..45 {
        step(&mut s, Some(Point::new(75. + i as f64 * 3., 595.)));
    }
    for _ in 0..30 {
        step(&mut s, None);
    }
    assert_eq!(s.play.count(), 1);
    let ball = s.play.stacks[0].balls[0];
    step(&mut s, Some(Point::new(ball.x, ball.y)));
    assert_eq!(s.target().unwrap().id, ball.id);
    step(&mut s, Some(Point::new(160., 585.)));
    assert!(s.target().is_none());
}

#[test]
fn plow_displaces_prints() {
    let mut s = scene();
    s.dodo.visible = true;
    s.dodo.walking = true;
    s.dodo.lx = 160.;
    s.tracks.update(&s.ledges, &s.dodo, &[]);
    s.dodo.visible = false;
    assert_eq!(s.tracks.prints.len(), 1);
    s.command(Command::Plow);
    assert!(!s.fleet.cars.is_empty());
    for _ in 0..900 {
        step(&mut s, None);
    }
    assert!(s.tracks.prints.is_empty());
}

#[test]
fn tracks_fade_cap_sweep_and_clear_without_a_holiday() {
    let mut s = scene();
    s.local_date = Local::default();
    s.dodo.visible = true;
    s.dodo.walking = true;
    for i in 0..48 {
        s.dodo.lx = 35. + i as f64 * 18.;
        s.tracks.update(&s.ledges, &s.dodo, &[]);
    }
    assert_eq!(s.tracks.prints.len(), 40);
    assert!(s.tracks.prints[0].alpha < s.tracks.prints[39].alpha);
    s.dodo.walking = false;
    let x = s.tracks.prints[39].x;
    s.tracks.update(&s.ledges, &s.dodo, &[(GROUND, x)]);
    assert_eq!(s.tracks.prints.len(), 39);
    s.ledges.ground.h.fill(26.5);
    s.tracks.update(&s.ledges, &s.dodo, &[]);
    assert!((s.tracks.prints.back().unwrap().alpha - 0.5).abs() < 0.01);
    s.ledges.ground.h.fill(29.);
    s.tracks.update(&s.ledges, &s.dodo, &[]);
    assert!(s.tracks.prints.is_empty());
    s.dodo.walking = true;
    s.tracks.update(&s.ledges, &s.dodo, &[]);
    assert_eq!(s.tracks.prints.len(), 1);
    s.command(Command::Clear);
    assert!(s.tracks.prints.is_empty());
}

#[test]
fn snowy_windows_and_dock_have_no_extra_sprites_or_wakeups() {
    for quality in [Quality::High, Quality::Battery] {
        let mut s = scene();
        s.settings.quality = quality;
        let window = Window {
            id: 1,
            rect: Rect::new(100., 200., 300., 150.),
            z: 1,
        };
        let front = Window {
            id: 2,
            rect: Rect::new(200., 100., 100., 200.),
            z: 0,
        };
        s.ledges
            .sync(&[front, window], 0., s.ledges.area, 24., 64., &mut vec![]);
        let r = s.ledges.roof_mut(1).unwrap();
        r.h.fill(9.);
        r.relax(0., &mut vec![]);
        let frame = Painter::default().frame(&s, 2., 1, 1, false);
        assert!(frame.actors.sprites.is_empty());
        let mut off = s.clone();
        off.settings.festive = Festive::Off;
        let mut frames = 0;
        for _ in 0..120 {
            let due = s.frame_due(1. / 120.);
            assert_eq!(due, off.frame_due(1. / 120.));
            frames += usize::from(due.is_some());
        }
        assert!((10..=15).contains(&frames), "{frames}");
    }
}

#[test]
fn frozen_footprints_keep_eight_fps_until_input() {
    use xueqi_rust::{geometry::Monitor, platform::Display, surface::Surface};
    let mut s = scene();
    // This test drives a 120 Hz surface and requires its first 10 ms wake-up frame.
    // The Windows default (Balanced) caps rendering at 60 Hz.
    s.settings.quality = Quality::High;
    s.idle_sec = 720.;
    step(&mut s, None);
    s.dodo.visible = true;
    s.dodo.walking = true;
    s.dodo.lx = 160.;
    s.tracks.update(&s.ledges, &s.dodo, &[]);
    s.dodo.visible = false;
    s.dodo.walking = false;
    let frame = Painter::default().frame(&s, 2., 1, 1, false);
    assert!(frame.frost.frozen());
    assert!(frame.actors.sprites.iter().any(|v| v.name == "footprint"));
    let bounds = Rect::new(0., 0., 1000., 600.);
    let monitor = Monitor {
        id: 1,
        bounds,
        work: bounds,
        dpi: 2.,
        windows: false,
        primary: true,
    };
    let mut surface = Surface::new(1, Display { monitor, hz: 120. }, s.ledges.area, s, 0.);
    surface.ready = true;
    surface.visible = true;
    let mut frames = 0;
    for i in 0..=120 {
        if let Some((dt, _)) = surface.due(i as f64 / 120.) {
            surface.scene.step(dt, surface.area, &[], None);
            frames += 1;
        }
    }
    assert_eq!(frames, 8);
    surface.sample_idle(1.01, 0.);
    let (dt, _) = surface.due(1.01).unwrap();
    surface.scene.step(dt, surface.area, &[], None);
    assert!(surface.scene.frost.thaw > 0.);
    assert!(surface.next_tick - 1.01 < 0.01);
}

#[test]
fn snowman_keeps_blue_hat_and_breaks_into_ordinary_snow() {
    let mut s = scene();
    s.play.stacks.push(Stack {
        lx: 150.,
        balls: vec![
            Ball {
                r: 12.,
                mass: 100.,
                ..Default::default()
            };
            3
        ],
        ..Default::default()
    });
    let actors = Painter::default().frame(&s, 2., 1, 1, false).actors;
    assert!(actors.sprites.iter().any(|v| v.name == "hat"));
    assert!(actors.sprites.iter().all(|v| v.name != "santa"));
    s.play.collide(
        &s.ledges.ground,
        0,
        Rect::new(120., 470., 80., 130.),
        1.,
        &mut s.particles,
    );
    assert!(s.play.stacks.is_empty());
    assert!(!s.particles.items.is_empty());
    assert!(
        s.particles
            .items
            .iter()
            .all(|v| v.kind != xueqi_rust::particles::SPARK)
    );
}

#[test]
fn christmas_eve_only_adds_one_hat_during_plowing() {
    let mut s = scene();
    s.settings.dodo = true;
    s.dodo.visible = true;
    s.dodo.lx = 210.;
    s.command(Command::Plow);
    for _ in 0..90 {
        step(&mut s, None);
    }
    assert!(!s.fleet.cars.is_empty());
    let render = |s: &Scene| Painter::default().frame(s, 2., 1, 1, false).actors;
    let mut actors = render(&s);
    let total = actors.sprites.len();
    actors.sprites.retain(|v| v.name != "santa");
    assert_eq!(actors.sprites.len() + 1, total);
    let ordinary = serde_json::to_value(actors).unwrap();
    s.settings.festive = Festive::Off;
    assert_eq!(serde_json::to_value(render(&s)).unwrap(), ordinary);
    s.settings.festive = Festive::Auto;
    s.local_date = Local::parse("2026-12-27T00:00").unwrap();
    assert_eq!(serde_json::to_value(render(&s)).unwrap(), ordinary);
}

#[test]
fn prints_need_contact_and_walk_along_a_snowy_perch() {
    let mut s = scene();
    s.settings.dodo = true;
    s.dodo.visible = true;
    s.dodo.walking = true;
    s.dodo.lx = 226.;
    let g = &s.ledges.ground;
    let route = s.dodo.dock_route(g, &s.play).unwrap();
    s.dodo.take_off(g, route, &s.play);
    assert!(s.dodo.jump.is_some());
    s.tracks.update(&s.ledges, &s.dodo, &[]);
    assert!(s.tracks.prints.is_empty());
    s.dodo.jump = None;
    let win = Window {
        id: 42,
        rect: Rect::new(80., 260., 400., 200.),
        z: 0,
    };
    s.ledges
        .sync(&[win], 0., s.ledges.area, 24., 64., &mut vec![]);
    s.ledges.list[0].h.fill(9.);
    let foot = s.dodo.position(&s.ledges.ground);
    assert!(s.dodo.begin(&s.ledges.ground, foot, true));
    s.tracks.update(&s.ledges, &s.dodo, &[]);
    assert!(s.tracks.prints.is_empty());
    s.dodo.drop_at(&mut s.ledges, Point::new(225., 252.));
    s.dodo.walk_at = 0.;
    for _ in 0..300 {
        s.step(1. / 60., s.ledges.area, &[win], None);
    }
    assert!(s.dodo.events.perch.is_some());
    assert!(s.tracks.prints.len() >= 2);
    assert!(s.tracks.prints.iter().all(|p| p.roof == 42));
    let count = s.tracks.prints.len();
    let mut moved = win;
    moved.rect.x += 20.;
    s.settings.shake_to_shed = false;
    s.step(1. / 60., s.ledges.area, &[moved], None);
    assert_eq!(s.tracks.prints.len(), count);
    s.ledges.ground.h.fill(0.);
    s.dodo.events.reset();
    s.dodo.walking = true;
    s.tracks.update(&s.ledges, &s.dodo, &[]);
    assert_eq!(s.tracks.prints.len(), count);
}

#[test]
fn only_black_and_white_dodo_wears_hat_during_drag() {
    use xueqi_rust::companion::{
        Character,
        clips::{Action, Clip},
    };
    let mut s = scene();
    s.settings.dodo = true;
    s.dodo.visible = true;
    s.dodo.lx = 200.;
    let mut painter = Painter::default();
    for &elapsed in Clip::Drag.times() {
        s.dodo.events.current = Some(Action {
            name: Clip::Drag,
            elapsed: elapsed - 0.001,
        });
        for dir in [-1., 1.] {
            s.dodo.dir = dir;
            let actors = painter.frame(&s, 2., 1, 1, false).actors;
            let hats = actors
                .sprites
                .iter()
                .filter(|v| v.name == "santa")
                .collect::<Vec<_>>();
            assert_eq!(hats.len(), 1);
            let hat = hats[0];
            assert_eq!(hat.w.signum(), dir);
            assert!((hat.x - 200.).abs() < 15.);
            assert!((hat.y - s.dodo.y(&s.ledges.ground) + 53.).abs() < 4.);
            assert!(actors.pose.unwrap().original.is_some());
        }
    }
    s.dodo.character = Character::Bird;
    assert!(
        painter
            .frame(&s, 2., 1, 1, false)
            .actors
            .sprites
            .iter()
            .all(|v| v.name != "santa")
    );
    s.dodo.character = Character::Dodo;
    let mut settings = s.settings.clone();
    settings.festive = Festive::Off;
    s.apply(&settings);
    assert!(
        painter
            .frame(&s, 2., 1, 1, false)
            .actors
            .sprites
            .iter()
            .all(|v| v.name != "santa")
    );
}
