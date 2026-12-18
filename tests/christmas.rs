mod common;
use serde_json::json;
use xueqi_rust::{
    draw::Painter,
    festive::{Gift, HUG, Local, NOTES, Stage},
    geometry::{Area, Point, Rect, Window},
    hit::{DragEvent, GIFT, Input, Key, Owner},
    play::{Ball, Stack},
    random::Random,
    runtime::{Lifecycle, Store},
    scene::{Command, Scene},
    settings::{Festive, Quality, Settings},
    snow::GROUND,
};

const EVE: u32 = 20261224;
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
    s.holiday.sync(
        Some(EVE),
        Some(Gift {
            stage: Stage::Buried,
            ratio: 0.16,
        }),
        false,
    );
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
fn eve_waits_for_unlock_and_wake_then_survives_restart() {
    let root = common::fresh("eve");
    let mut store = Store::open(root.clone());
    let mut life = Lifecycle::default();
    let eve = Local::parse("2026-12-24T18:00").unwrap();
    for time in ["2026-12-24T17:59", "2026-12-23T23:59", "2026-12-25T00:00"] {
        assert!(
            !store
                .state
                .christmas
                .depart(Local::parse(time).unwrap(), true)
        );
    }
    for (name, on, expected) in [
        ("lock", true, false),
        ("sleep", true, false),
        ("sleep", false, false),
        ("lock", false, true),
    ] {
        let ready = !life.power(name, on);
        assert_eq!(store.state.christmas.depart(eve, ready), expected);
    }
    assert!(!store.state.christmas.depart(eve, true));
    store.flush_state().unwrap();
    let mut store = Store::open(root);
    assert!(
        !store
            .state
            .christmas
            .depart(Local::parse("2026-12-24T23:59").unwrap(), true)
    );
    assert!(
        store
            .state
            .christmas
            .depart(Local::parse("2027-12-24T23:59").unwrap(), true)
    );
}
#[test]
fn daily_position_stage_and_rewards_survive_reopen() {
    let root = common::fresh("gift");
    let mut store = Store::open(root.clone());
    let mut s = scene();
    let mut rng = Random::new(38298);
    let g = &mut s.ledges.ground;
    let a = &mut store.state.christmas;
    assert!(a.bury(EVE, g, &mut rng));
    let mut gift = a.gifts[&EVE];
    assert!(!g.span(gift.x(g)).on_dock);
    assert!(!a.bury(EVE, g, &mut rng));
    assert!(a.bury(EVE + 1, g, &mut rng));
    gift.stage = Stage::Found;
    assert!(a.record(EVE, gift));
    store.flush_state().unwrap();
    let mut store = Store::open(root.clone());
    assert_eq!(store.state.christmas.gifts[&EVE], gift);
    gift.stage = Stage::Opened;
    assert!(store.state.christmas.record(EVE, gift));
    store.flush_state().unwrap();
    let mut a = Store::open(root).state.christmas;
    assert!(!a.bury(EVE, g, &mut rng));
    assert_eq!(a.gifts[&EVE], gift);
    assert!(a.collected.contains(&4) && a.collected.contains(&HUG));
    assert!(NOTES.len() >= 7);
    g.h.fill(0.);
    g.relax(0., &mut vec![]);
    assert!(!a.bury(EVE + 2, g, &mut rng));
}
#[test]
fn only_slow_ground_roll_reveals_and_click_releases_target() {
    for (dx, y, start, reveal) in [
        (10., 595., 75., false),
        (3., 530., 75., false),
        (3., 595., 720., false),
        (3., 595., 75., true),
    ] {
        let mut s = scene();
        assert!(s.holiday.target(&s.ledges.ground).is_none());
        for i in 0..45 {
            step(&mut s, Some(Point::new(start + i as f64 * dx, y)));
        }
        for _ in 0..30 {
            step(&mut s, None);
        }
        let gift = s.holiday.gift.unwrap();
        assert_eq!(gift.stage == Stage::Found, reveal);
        if !reveal {
            continue;
        }
        let p = gift.center(&s.ledges.ground);
        step(&mut s, Some(p));
        assert_eq!(s.target().unwrap().id, GIFT);
        let key = Key {
            owner: Owner {
                screen: 1,
                epoch: 1,
            },
            id: GIFT,
            token: 1,
        };
        for kind in [Input::Down, Input::Up] {
            assert!(s.drag(DragEvent {
                key,
                kind,
                local: Some(p)
            }));
        }
        assert_eq!(s.holiday.gift.unwrap().stage, Stage::Opened);
        assert!(s.target().is_none_or(|t| t.id != GIFT));
        assert!(s.holiday.reward.unwrap().hug);
        s.holiday.step(5.);
        assert!(s.holiday.reward.is_none());
    }
}
#[test]
fn plow_leaves_gifts_alone_and_displaces_prints() {
    for stage in [Stage::Buried, Stage::Found] {
        let mut s = scene();
        s.holiday.gift.as_mut().unwrap().stage = stage;
        let gift = s.holiday.gift;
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
        assert_eq!(gift, s.holiday.gift);
        assert!(s.tracks.prints.is_empty());
        s.holiday.sync(Some(EVE + 1), None, false);
        assert!(s.holiday.target(&s.ledges.ground).is_none());
    }
}
#[test]
fn tracks_fade_cap_sweep_and_clear_without_a_holiday() {
    let mut s = scene();
    s.holiday = Default::default();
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
fn lights_track_occlusion_and_do_not_change_idle_schedule() {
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
        let bulbs = |s: &Scene| {
            Painter::default()
                .frame(s, 2., 1, 1, false)
                .actors
                .sprites
                .into_iter()
                .filter(|v| v.name == "bulb")
                .collect::<Vec<_>>()
        };
        let initial = bulbs(&s);
        assert!(initial.iter().any(|v| v.y < 300.));
        assert!(initial.iter().any(|v| v.y > 500.));
        assert!(
            !initial
                .iter()
                .any(|v| v.y < 300. && (200.0..300.).contains(&v.x))
        );
        s.holiday.step(2.5);
        assert_eq!(
            initial[0].alpha == bulbs(&s)[0].alpha,
            quality == Quality::Battery
        );
        let mut off = s.clone();
        off.holiday = Default::default();
        assert!(bulbs(&off).is_empty());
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
fn frozen_lights_and_footprints_keep_eight_fps_until_input() {
    use xueqi_rust::{geometry::Monitor, platform::Display, surface::Surface};
    let mut s = scene();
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
    for name in ["bulb", "footprint"] {
        assert!(frame.actors.sprites.iter().any(|v| v.name == name));
    }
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
fn snowman_collision_mixes_gold_only_during_christmas() {
    for festive in [true, false] {
        let mut s = scene();
        s.play.festive = festive;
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
        s.play.collide(
            &s.ledges.ground,
            0,
            Rect::new(120., 470., 80., 130.),
            1.,
            &mut s.particles,
        );
        assert!(s.play.stacks.is_empty());
        assert_eq!(s.particles.items.iter().any(|v| v.tex == 10), festive);
    }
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
fn both_characters_keep_original_hit_bounds_and_hat_follows_drag() {
    use xueqi_rust::companion::{
        Character,
        clips::{Action, Clip},
    };
    let mut s = scene();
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
            .any(|v| v.name == "santa")
    );
    let mut settings = s.settings.clone();
    settings.festive = Festive::Off;
    settings.dodo = true;
    settings.dodo_character = Character::Bird;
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
