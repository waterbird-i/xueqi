use xueqi_rust::{
    draw::Painter,
    frost::{FROST_POLL_MS, Protection, THAW_SEC, preview_idle},
    geometry::{Area, Monitor, Rect},
    platform::Display,
    scene::{Command, Scene},
    settings::{Quality, Settings},
    surface::Surface,
};

fn scene() -> Scene {
    Scene::new(Area::full(1440., 900.), Settings::default(), 42, true, false)
}

fn step(s: &mut Scene, idle: f64, dt: f64) {
    s.idle_sec = idle;
    s.step(dt, s.ledges.area, &[], None);
}

#[test]
fn threshold_corners_spread_and_full_are_relative_to_preference() {
    for minutes in [1, 2, 5, 10] {
        let mut s = scene();
        s.settings.idle_threshold_min = minutes;
        let threshold = minutes as f64 * 60.;
        for dt in [-1., 0., 60., 120., 300., 600.] {
            step(&mut s, threshold + dt, 0.016);
            let ice = s.frost;
            assert_eq!(ice.visible(), dt > 0.);
            assert_eq!(ice.spread > 0., dt > 120.);
            assert_eq!(ice.frozen(), dt == 600.);
            if dt == 60. {
                assert_eq!(ice.amount, 0.425);
            }
            if dt == 300. {
                assert_eq!(ice.spread, 0.375);
            }
        }
    }
}

#[test]
fn weather_cannot_fill_the_screen_and_switch_clears_all_sources() {
    let mut s = scene();
    s.command(Command::Bury);
    step(&mut s, 0., 10.);
    assert!(s.frost.weather > 0. && s.frost.weather <= 0.55);
    assert_eq!((s.frost.amount, s.frost.spread), (0., 0.));
    s.bury = 0.;
    step(&mut s, 0., 60.);
    assert!(s.frost.weather > 0. && s.frost.weather <= 0.3);
    assert_eq!(s.frost.spread, 0.);
    step(&mut s, 720., 0.016);
    assert!(s.frost.frozen());
    let mut settings = s.settings.clone();
    settings.frost = false;
    s.apply(&settings);
    s.command(Command::Bury);
    step(&mut s, 720., 0.016);
    assert!(!s.frost.visible());
    assert_eq!(s.frost.spread, 0.);
}

#[test]
fn either_protection_caps_growth_and_does_not_bank_idle_time() {
    for (display_awake, fullscreen) in [(true, false), (false, true), (true, true)] {
        let mut s = scene();
        s.frost_protection = Protection { display_awake, fullscreen };
        step(&mut s, 3600., 0.016);
        assert_eq!((s.frost.amount, s.frost.spread), (0.85, 0.));
        s.frost_protection = Protection::default();
        step(&mut s, 3600.2, 0.016);
        assert!(s.frost.spread < 0.001);
        step(&mut s, 4200., 0.016);
        assert!(s.frost.frozen());
        s.frost_protection.fullscreen = true;
        step(&mut s, 4201., THAW_SEC);
        assert_eq!(s.frost.spread, 0.);
    }
}

#[test]
fn thaw_uses_elapsed_time_and_refreezes_from_current_boundary() {
    let mut s = scene();
    step(&mut s, 720., 0.016);
    for (dt, elapsed) in [(0.5, 0.5), (1., 1.5), (1.5, 3.)] {
        step(&mut s, 0., dt);
        assert!((s.frost.thaw - elapsed / 3.5).abs() < 1e-9);
        assert_eq!(s.frost.spread, 1.);
    }
    let mut resumed = s.clone();
    step(&mut resumed, 120.2, 0.016);
    assert!(resumed.frost.thaw < s.frost.thaw);
    assert!(s.frost.thaw - resumed.frost.thaw < 0.0001);
    assert_eq!(resumed.frost.spread, s.frost.spread);
    step(&mut resumed, 720., 600.);
    assert!(resumed.frost.frozen());
    step(&mut s, 0., 0.5);
    assert!(!s.frost.visible());
}

#[test]
fn frozen_submission_cap_yields_to_input_on_each_display() {
    let b = Rect::new(0., 0., 1440., 900.);
    for id in [1, 2] {
        let monitor = Monitor {
            id,
            bounds: b,
            work: b,
            dpi: 2.,
            windows: false,
            primary: id == 1,
        };
        let mut s = scene();
        step(&mut s, 720., 0.016);
        let mut surface = Surface::new(id, Display { monitor, hz: 120. }, s.ledges.area, s, 0.);
        surface.ready = true;
        surface.visible = true;
        let frames = (1..=120)
            .filter(|i| surface.due(*i as f64 / 120.).is_some())
            .count();
        assert!((8..=10).contains(&frames));
        let sample = 1. + FROST_POLL_MS as f64 / 1000.;
        surface.sample_idle(sample, 0.2);
        let (dt, _) = surface.due(sample).unwrap();
        surface.scene.step(dt, surface.area, &[], None);
        assert!(surface.scene.frost.thaw > 0.);
        assert!(surface.next_tick - 1. < 0.5);
        assert!(surface.next_tick - sample < 0.01);
    }
}

#[test]
fn battery_disables_shimmer_and_uses_the_clipped_work_area() {
    let mut s = scene();
    s.settings.quality = Quality::Battery;
    s.ledges.area.clip = Rect::new(40., 0., 1400., 900.);
    step(&mut s, 720., 0.016);
    let frame = Painter::default().frame(&s, 2., 1, 1, false);
    assert!(frame.frost_static);
    assert!(frame.frost.frozen());
    assert_eq!(frame.dpr, 1.25);
    assert_eq!((frame.clip.x0 + frame.clip.x1) / 2., 740.);
}

#[test]
fn isolated_preview_scales_only_the_wait_for_ice() {
    assert_eq!(preview_idle(0.1, 120.), 0.1);
    assert!(preview_idle(4., 120.) < 120.);
    assert_eq!(preview_idle(20., 120.), 720.);
    assert_eq!(preview_idle(20., 600.), 1200.);
}
