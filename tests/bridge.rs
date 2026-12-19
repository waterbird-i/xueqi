//! 生产帧调度、跨屏隔离、异步回执与图鉴。所有时间和输入均由测试给定。
mod common;
use serde_json::{Value, json};
use std::time::Instant;
use xueqi_rust::{
    companion::{Character, events::Ink},
    geometry::{Area, Monitor, Point, Rect},
    panel::Panel,
    platform::Display,
    preview::{self, Preview},
    runtime::Store,
    scene::{Scene, Stats},
    settings::{Quality, Settings},
    surface::{Batch, Receipt, Surface},
};

fn surface(id: u64, dpr: f64, quality: Quality) -> Surface {
    let b = Rect::new(-160., -288., 720., 288.);
    let monitor = Monitor {
        id,
        bounds: b,
        work: b,
        windows: false,
        dpi: dpr,
        primary: id == 1,
    };
    let area = Area::full(b.w, b.h).with_dock(240., 240., 96.);
    let scene = Scene::new(
        area,
        Settings {
            quality,
            ..Default::default()
        },
        38298_u64.wrapping_add(id),
        true,
        true,
    );
    let mut s = Surface::new(id, Display { monitor, hz: 120. }, area, scene, 0.);
    s.ready = true;
    s.visible = true;
    s
}
fn submit(s: &mut Surface, dt: f64) -> Receipt {
    let packet = s
        .submit(Batch {
            start: Instant::now(),
            dt,
            missed: 0,
            windows: &[],
            cursor: None,
            capture: None,
            draw_delay: None,
            delay_ack: None,
        })
        .unwrap();
    let f = s.waiting.as_ref().unwrap();
    assert_eq!(packet.len(), f.bytes);
    let content: Value = serde_json::from_str(&packet).unwrap();
    assert_eq!(content["epoch"], f.epoch);
    assert_eq!(content["seq"], f.seq);
    assert_eq!(
        (content["dpr"].as_f64().unwrap() * content["w"].as_f64().unwrap()).round() as u32,
        f.expected_width
    );
    Receipt {
        reply_parse_ms: 0.,
        reply_serialize_ms: 0.,
        reply_bytes: 230,
        epoch: f.epoch,
        seq: f.seq,
        ink: Some(Ink {
            left: -70.,
            right: 70.,
            top: -168.,
            bottom: 10.,
        }),
        submitted: 22.,
        submitted_wall_ms: 1000.,
        draws: 8,
        draw_ms: 0.5,
        decode_ms: 0.,
        parse_ms: 0.,
        width: f.expected_width,
        height: f.expected_height,
        capture: None,
    }
}
#[test]
fn preserving_a_surface_requires_the_same_full_display_and_actual_bounds() {
    let mut s = surface(2, 1., Quality::High);
    let reference = s.display;
    let rect = reference.monitor.bounds;
    assert!(s.aligned(reference, Some(rect)));
    assert!(!s.aligned(reference, None));
    assert!(!s.aligned(reference, Some(rect.translate(1., 0.))));
    for change in 0..7 {
        let mut changed = reference;
        match change {
            0 => changed.monitor.dpi = 2.,
            1 => changed.monitor.work.y -= 1.,
            2 => changed.monitor.bounds.w += 1.,
            3 => changed.monitor.id += 1,
            4 => changed.monitor.primary = true,
            5 => changed.hz = 75.,
            _ => changed.monitor.bounds.x -= 1.,
        }
        assert!(!s.aligned(changed, Some(changed.monitor.bounds)));
    }
    s.visible = false;
    assert!(s.aligned(reference, None));
    assert!(!s.view(None, None, None).enabled);
    s.owner.screen = 7;
    assert!(!s.aligned(reference, Some(rect)));
}

#[test]
fn frame_receipt_preserves_the_actual_clock_across_resets_and_step_limits() {
    let mut s = surface(1, 2., Quality::High);
    let before = s.scene.time;
    let frame = submit(&mut s, 0.18);
    s.invalidate(0.19);
    let receipt = s.receive(&frame, 0.2).unwrap();
    assert_eq!(receipt.rejected, Some("epoch"));
    assert_eq!(receipt.frame.scene_elapsed, before + 1. / 15.);
    let next = submit(&mut s, 0.01);
    let shown = s.receive(&next, 0.21).unwrap();
    assert!(shown.accepted);
    assert_eq!(
        shown.frame.scene_elapsed,
        receipt.frame.scene_elapsed + 0.01
    );
    assert_eq!(shown.frame.scene_elapsed, s.scene.time);
}

#[test]
fn one_flight_per_screen_rejects_mismatched_seq_epoch_size_and_stale_ink() {
    let mut s = surface(1, 2., Quality::High);
    let mut other = surface(2, 1., Quality::High);
    let mut a = submit(&mut s, 1. / 120.);
    let b = submit(&mut other, 1. / 75.);
    assert_eq!((a.width, a.height), (1440, 576));
    assert_eq!((b.width, b.height), (720, 288));
    assert_eq!(s.outstanding(), 1);
    assert!(s.due(0.2).is_none());
    assert!(other.receive(&b, 0.02).unwrap().accepted);
    assert_eq!(other.outstanding(), 0);
    a.seq += 1;
    assert!(s.receive(&a, 0.03).is_none());
    a.seq -= 1;
    a.epoch += 1;
    assert!(s.receive(&a, 0.04).is_none());
    assert_eq!(s.outstanding(), 1);
    a.epoch -= 1;
    let record = s.receive(&a, 0.05).unwrap();
    assert_eq!(
        (record.accepted, record.in_flight, record.queue),
        (true, 1, 0)
    );
    assert!(s.scene.dodo.events.ink.is_some());
    assert!(s.receive(&a, 0.06).is_none());
    let mut changed = submit(&mut s, 1. / 120.);
    changed.width -= 1;
    assert!(!s.receive(&changed, 0.07).unwrap().accepted);
    assert!(s.scene.dodo.events.ink.is_none());
    assert_eq!(s.outstanding(), 0);
    let prior = submit(&mut s, 1. / 120.);
    s.invalidate(0.08);
    assert!(!s.receive(&prior, 0.09).unwrap().accepted);
    assert_eq!(s.outstanding(), 0);
    assert!(s.scene.dodo.events.ink.is_none());
    assert!(other.scene.dodo.events.ink.is_some());
}
#[test]
fn stalled_drawing_retires_once_then_accepts_only_the_replacement() {
    let mut s = surface(3, 2., Quality::Balanced);
    let old = submit(&mut s, 1. / 60.);
    let sent = s.waiting.as_ref().unwrap().sent;
    assert!(!s.lost(sent + 0.419));
    assert!(s.lost(sent + 0.421));
    assert!(!s.should_rebuild(sent + 1.799));
    assert!(s.should_rebuild(sent + 1.801));
    s.invalidate(sent + 0.421);
    s.stalled = true;
    assert!(s.due(sent + 0.6).is_none());
    s.restart(55, sent + 1.81);
    assert_eq!((s.web, s.retired, s.outstanding()), (55, 1, 0));
    assert!(!s.ready);
    assert!(s.receive(&old, 2.).is_none());
    s.ready = true;
    assert!(s.due(2.).is_none());
    assert!(!s.view(Some(s.display.monitor.bounds), None, None).enabled);
    s.repaired(2.);
    let mut new = submit(&mut s, 1. / 60.);
    assert_ne!(new.epoch, old.epoch);
    assert!(s.receive(&old, 2.01).is_none());
    new.ink.as_mut().unwrap().top = -500.;
    let sent = s.waiting.as_ref().unwrap().sent;
    let report = s.receive(&new, sent + 0.001).unwrap();
    assert!(report.accepted);
    assert_eq!(s.outstanding(), 0);
    assert_eq!((s.receipts, s.retired, s.late), (1, 1, 2));
    assert!(s.scene.dodo.events.ink.is_none());
    let timed_out = submit(&mut s, 0.016);
    let sent = s.waiting.as_ref().unwrap().sent;
    assert!(!s.receive(&timed_out, sent + 0.425).unwrap().accepted);
    assert_eq!(s.outstanding(), 0);
    assert_eq!(s.restart_count, 0);
}
#[test]
fn invalid_bounds_or_hidden_overlay_never_enables_local_hits() {
    let mut s = surface(3, 2., Quality::Balanced);
    let cursor = Some(Point::new(-90., -211.));
    assert!(!s.view(None, cursor, None).enabled);
    assert!(
        !s.view(Some(Rect::new(720., 0., 600., 500.)), cursor, None)
            .enabled
    );
    let bounds = s.display.monitor.bounds;
    for mismatch in [
        bounds.translate(1., 0.),
        bounds.translate(0., -1.),
        Rect {
            w: bounds.w - 1.,
            ..bounds
        },
        Rect {
            h: bounds.h + 1.,
            ..bounds
        },
    ] {
        assert!(!s.view(Some(mismatch), cursor, None).enabled);
    }
    let actual = Some(bounds);
    assert!(s.view(actual, cursor, None).enabled);
    s.stalled = true;
    assert!(!s.view(actual, cursor, None).enabled);
    s.stalled = false;
    s.visible = false;
    assert!(!s.view(actual, cursor, None).enabled);
    s.visible = true;
    s.scene.suspend(true);
    assert!(!s.view(actual, cursor, None).enabled);
}
#[test]
fn quality_caps_physics_ceiling_and_stats_keep_distinct_units() {
    for (quality, expected_width, rate) in [
        (Quality::High, 2160, 120),
        (Quality::Balanced, 1440, 60),
        (Quality::Battery, 900, 30),
    ] {
        let mut s = surface(5, 3., quality);
        let count = (0..120)
            .filter(|_| s.scene.frame_due(1. / 120.).is_some())
            .count();
        assert_eq!(count, rate);
        let original = s.scene.time;
        let ack = submit(&mut s, 0.37);
        assert_eq!(ack.width, expected_width);
        assert!((s.scene.time - original - 1. / 15.).abs() < 1e-12);
        assert_eq!(s.waiting.as_ref().unwrap().dt, 0.37);
    }
    let stats = Stats::sum([
        Stats {
            area: 21.,
            max_depth: 7.,
            flakes: 1259,
            plows: 2,
            fps: 120.,
            displays: 1,
        },
        Stats {
            area: 39.,
            max_depth: 12.,
            flakes: 337,
            plows: 1,
            fps: 75.,
            displays: 1,
        },
    ]);
    assert_eq!(
        (
            stats.area,
            stats.max_depth,
            stats.flakes,
            stats.plows,
            stats.fps,
            stats.displays
        ),
        (60., 12., 1596, 3, 97.5, 2)
    );
    assert_eq!(Stats::sum([]).fps, 0.);
}
#[test]
fn previews_have_private_randomness_snow_and_turns_with_reduced_motion() {
    let mut panel = Panel::default();
    let mut store = Store::open(common::fresh("gallery"));
    let mut s = surface(1, 2., Quality::High);
    let mut control = s.scene.clone();
    panel.init(&store, 0);
    panel.mounted = true;
    panel.show(true, 100);
    let mut rev = 1u64;
    assert_eq!(preview::entries(Character::Dodo).len(), 14);
    assert_eq!(preview::entries(Character::Bird).len(), 4);
    for character in [Character::Dodo, Character::Bird] {
        store.settings.dodo_character = character;
        for &entry in preview::entries(character) {
            let mut message = json!({"revision":rev,"visible":true,"animate":false,"character":character,"id":entry.id});
            panel.book(&message, &store);
            let original = entry.info()["file"].is_string();
            assert_eq!(panel.still.is_none(), original);
            assert!(panel.preview.is_none());
            if !original {
                let still: Value = serde_json::from_str(&panel.frame(rev as f64).unwrap()).unwrap();
                assert_eq!(still["stage"]["id"], entry.id);
                assert!(panel.ack(still["seq"].as_u64().unwrap()));
                assert!(panel.still.is_none());
            }
            rev += 1;
            message["revision"] = json!(rev);
            message["animate"] = json!(true);
            panel.book(&message, &store);
            assert_eq!(panel.preview.is_some(), !original);
            if !original {
                let preview = panel.preview.as_mut().unwrap();
                let mut n = 0;
                while !preview.done() && n < 900 {
                    let stage = preview.tick(1. / 60.);
                    assert_eq!(stage.id, entry.id);
                    assert_eq!(stage.character, character);
                    n += 1;
                }
                assert!((1..900).contains(&n));
                let other = Preview::still(entry, true);
                assert_eq!(
                    serde_json::to_value(other).unwrap(),
                    serde_json::to_value(Preview::still(entry, true)).unwrap()
                );
            }
            rev += 1;
            s.scene.step(1. / 60., s.area, &[], None);
            control.step(1. / 60., s.area, &[], None);
            assert_eq!(s.scene.particles.rng.draws, control.particles.rng.draws);
            assert_eq!(s.scene.ledges.ground.h, control.ledges.ground.h);
            assert_eq!(
                s.scene.particles.rng.clone().next_int(),
                control.particles.rng.clone().next_int()
            );
            assert_eq!(s.scene.stats().flakes, control.stats().flakes);
        }
    }
    panel.show(false, 300);
    assert!(panel.preview.is_none());
    assert!(panel.frame(8.).is_none());
}
#[test]
fn hidden_panel_stops_snow_and_old_ack_does_not_open_another_slot() {
    let mut panel = Panel::default();
    panel.mounted = true;
    assert!(panel.frame(1.).is_none());
    panel.show(true, 1000);
    let packet: Value = serde_json::from_str(&panel.frame(1.2).unwrap()).unwrap();
    let seq = packet["seq"].as_u64().unwrap();
    assert!(panel.frame(1.25).is_none());
    panel.ack(seq - 1);
    assert_eq!(panel.waiting, Some(seq));
    panel.ack(seq);
    assert!(panel.frame(1.26).is_some());
    assert!(panel.waiting.is_some());
    panel.show(false, 1360);
    let second = panel.waiting.unwrap();
    assert_eq!(panel.outstanding(), 1);
    assert_eq!(panel.queued(), 0);
    assert!(panel.frame(3.).is_none());
    panel.show(true, 3010);
    assert!(panel.frame(3.02).is_none());
    assert!(!panel.ack(second));
    assert_eq!(panel.outstanding(), 0);
    assert!(panel.frame(3.03).is_some());
    assert!(!panel.ack(second));
    assert_eq!(panel.waiting, Some(second + 1));
    assert!(panel.ack(second + 1));
    assert_eq!(panel.seq, panel.replies);
}

#[test]
fn panel_rapid_selection_stale_receipt_retirement_and_next_frame_are_isolated() {
    let store = Store::open(common::fresh("panel-flow"));
    let mut panel = Panel::default();
    panel.restart(0.);
    assert!(!panel.needs_rebuild(7.999));
    assert!(panel.needs_rebuild(8.01));
    panel.init(&store, 0);
    panel.mounted = true;
    panel.show(true, 10);
    assert!(panel.frame(0.05).is_some());
    let slow = panel.waiting.unwrap();
    for (revision, id) in [(1, "step"), (2, "kick"), (3, "spring"), (2, "hum")] {
        panel.book(
            &json!({"id":id,"character":"dodo","revision":revision,
            "visible":true,"animate":false}),
            &store,
        );
    }
    assert!(panel.frame(0.6).is_none());
    assert_eq!(panel.still.unwrap().id, "spring");
    assert_eq!(panel.outstanding(), 1);
    assert_eq!(panel.queued(), 0);
    assert!(panel.ack(slow));
    let packet: Value = serde_json::from_str(&panel.frame(0.7).unwrap()).unwrap();
    assert_eq!(packet["stage"]["id"], "spring");
    assert_eq!(packet["revision"], 3);
    let retired = packet["seq"].as_u64().unwrap();
    assert!(!panel.needs_rebuild(2.49));
    assert!(panel.needs_rebuild(2.51));
    panel.restart(2.52);
    assert_eq!((panel.retired, panel.outstanding()), (1, 0));
    assert!(!panel.ack(retired));
    panel.init(&store, 3);
    panel.mounted = true;
    let packet: Value = serde_json::from_str(&panel.frame(2.9).unwrap()).unwrap();
    assert!(packet["stage"].is_null());
    assert_eq!(panel.waiting, Some(retired + 1));
    assert!(!panel.ack(retired));
    assert!(panel.ack(retired + 1));
    assert_eq!(panel.outstanding(), 0);
    assert_eq!(panel.seq, panel.replies + panel.retired);
}

#[test]
fn statistics_are_published_on_the_one_second_boundary_only() {
    let mut s = surface(1, 2., Quality::High);
    assert!(s.published_stats.is_none());
    for n in 0..16 {
        let ack = submit(&mut s, 0.0625);
        let now = s.waiting.as_ref().unwrap().sent + 0.001;
        assert!(s.receive(&ack, now).unwrap().accepted);
        assert_eq!(s.published_stats.is_some(), n == 15);
    }
    let cached = s.published_stats.unwrap();
    assert_eq!(cached.fps, 16.);
    assert_eq!(cached.flakes, s.scene.stats().flakes);
    let mut old = submit(&mut s, 0.05);
    old.width += 2;
    assert!(!s.receive(&old, 0.06).unwrap().accepted);
    assert_eq!(s.published_stats.unwrap().flakes, cached.flakes);
    s.restart(88, 2.);
    assert!(s.published_stats.is_none());
}

#[test]
fn manual_isolation_keeps_real_input_and_blocks_side_effects() {
    use xueqi_rust::platform::SessionMode;
    for (isolation, plan, expected) in [
        (false, false, SessionMode::Normal),
        (false, true, SessionMode::Normal),
        (true, false, SessionMode::Preview),
        (true, true, SessionMode::Scripted),
    ] {
        let mode = SessionMode::from_options(isolation, plan);
        assert_eq!(mode, expected);
        assert_eq!(mode.isolated(), isolation);
        assert_eq!(mode.scripted(), isolation && plan);
    }
}

#[test]
fn compiled_views_are_offline_and_only_scripted_panel_has_input_driver() {
    use xueqi_rust::view;
    let normal = view::panel(false);
    let test_panel = view::panel(true);
    let overlay = view::overlay();
    for (name, html) in [
        ("overlay", overlay),
        ("normal", &normal),
        ("scenario", &test_panel),
    ] {
        let units = html.encode_utf16().count() + 1;
        eprintln!(
            "{name} {} bytes, {units} UTF-16 units including terminator",
            html.len()
        );
        assert!(units * 2 < 2 * 1024 * 1024);
        assert_eq!(html.matches("<script ").count(), 1);
        assert_eq!(html.matches("</script>").count(), 1);
        assert_eq!(html.matches("Content-Security-Policy").count(), 1);
        assert!(html.contains("default-src 'none'") && html.contains("form-action 'none'"));
        assert!(html.contains("script-src 'nonce-xueqiLocalOnly'"));
        assert!(!html.contains("unsafe-eval") && !html.contains("src=\"./"));
        assert!(!html.contains("fetch(") && !html.contains("XMLHttpRequest"));
        assert!(!html.contains("require(") && !html.contains("ipcRenderer"));
        assert!(!html.contains("import ") && !html.contains("src=\"http"));
        assert_eq!(html.contains("window.xqLab = packet"), name == "scenario");
        assert_eq!(
            html.contains("window.matchMedia = query"),
            name == "scenario"
        );
    }
    assert!(overlay.contains("pointer-events:none"));
    assert!(!overlay.contains("requestAnimationFrame("));
    assert!(!overlay.contains("localStorage"));
}

#[test]
fn suspect_topology_must_not_retire_live_displays_or_publish_a_partial_scan() {
    let a = surface(1, 2., Quality::High).display;
    let mut b = surface(2, 1., Quality::High).display;
    b.monitor.bounds = b.monitor.bounds.translate(0., -288.);
    b.monitor.work = b.monitor.bounds;
    assert!(Display::complete(&[a, b]));
    assert!(!Display::complete(&[]));
    assert!(!Display::complete(&[b]));
    for mutation in 0..10 {
        let mut bad = b;
        match mutation {
            0 => bad.monitor.primary = true,
            1 => bad.monitor.id = a.monitor.id,
            2 => bad.monitor.id = 0,
            3 => bad.monitor.dpi = 0.,
            4 => bad.monitor.work.h = 0.,
            5 => bad.monitor.bounds.w = f64::NAN,
            6 => bad.monitor.dpi = f64::INFINITY,
            7 => bad.hz = f64::NAN,
            8 => bad.hz = 0.,
            _ => bad.monitor.work.x += 3000.,
        }
        assert!(!Display::complete(&[a, bad]));
    }
}
#[test]
fn quarantined_frame_cannot_rearm_and_dead_pages_back_off_without_touching_other_screens() {
    let mut a = surface(1, 2., Quality::High);
    let b = surface(2, 1., Quality::Balanced);
    let ack = submit(&mut a, 0.01);
    let old = a.owner;
    a.quarantine(0.11);
    for t in 0..938 {
        a.quarantine(t as f64 / 100.);
    }
    assert_eq!(a.owner.epoch, old.epoch + 1);
    assert_eq!(a.last_tick, 0.11);
    assert_eq!(a.receive(&ack, 0.2).unwrap().rejected, Some("epoch"));
    assert!(!a.view(Some(a.display.monitor.bounds), None, None).enabled);
    assert!(a.due(1.).is_none());
    a.retry_repair(1.);
    assert_eq!(a.recovery.retry_at, 2.);
    a.retry_repair(2.);
    assert_eq!(a.recovery.retry_at, 4.);
    a.repaired(4.);
    assert!(a.view(Some(a.display.monitor.bounds), None, None).enabled);
    assert_eq!(a.recovery.attempts, 0);
    for n in 1..=10 {
        let now = n as f64 * 40.;
        a.restart(100 + n, now);
        a.defer_rebuild(now);
        let delay = (1u64 << (n - 1).min(5)) as f64;
        a.defer_rebuild(now + 0.5);
        assert!(!a.should_rebuild(now + delay - 0.01));
        assert!(a.should_rebuild(now + delay));
    }
    assert_eq!(b.owner.epoch, 1);
    assert!(b.view(Some(b.display.monitor.bounds), None, None).enabled);
}
#[test]
fn clearing_input_does_not_submit_an_empty_hidden_frame() {
    let mut a = surface(1, 2., Quality::High);
    a.visible = false;
    a.running = false;
    a.invalidate(1.);
    a.activate(2.);
    assert!(!a.running);
    assert!(a.due(3.).is_none());
    assert_eq!(a.callbacks, 0);
}

#[test]
fn picker_completions_are_single_use_and_bound_to_the_live_folder_page() {
    let mut panel = Panel::default();
    assert!(panel.pick().is_none());
    panel.restart(0.);
    panel.show(true, 1);
    panel.folder_view = true;
    assert!(panel.pick().is_none());
    panel.mounted = true;
    let initial = panel.pick().unwrap();
    assert!(panel.pick().is_none());
    assert!(!panel.picked(initial + 1));
    assert!(panel.choosing);
    assert!(panel.picked(initial));
    assert!(!panel.picked(initial));
    for event in ["hidden", "rebuild", "screen", "exit", "tab", "power"] {
        let before = panel.pick().unwrap();
        match event {
            "hidden" => panel.show(false, 2),
            "rebuild" => panel.restart(4.),
            _ => panel.leave_folders(),
        }
        assert!(!panel.choosing && !panel.folder_view);
        assert!(!panel.picked(before));
        panel.show(true, 5);
        panel.mounted = true;
        panel.folder_view = true;
        let next = panel.pick().unwrap();
        assert!(!panel.picked(before), "{event}");
        assert!(panel.choosing);
        assert!(panel.picked(next));
        assert!(!panel.choosing);
    }
}

#[test]
fn a_disconnected_panel_never_reopens_hidden_or_retires_the_same_frame_twice() {
    let mut panel = Panel::default();
    panel.restart(0.);
    panel.disconnected(1.);
    assert!(!panel.needs_rebuild(1000.));
    panel.show(true, 1001);
    assert!(panel.needs_rebuild(1.001));
    let mut now = 2.;
    for delay in [1., 2., 4., 8., 16., 32., 32.] {
        panel.restart(now);
        panel.disconnected(now + 0.01);
        panel.disconnected(now + 0.011);
        assert!(!panel.needs_rebuild(now + delay - 0.0001));
        assert!(panel.needs_rebuild(now + delay));
        now += delay;
    }
    panel.show(false, 9000);
    assert!(!panel.needs_rebuild(1000.));
    assert_eq!(panel.outstanding(), 0);
}

#[test]
fn idle_panel_releases_once_without_retry_or_stale_authority() {
    let store = Store::open(common::fresh("panel-idle"));
    let mut panel = Panel::default();
    assert!(!panel.resident && !panel.idle(60000) && !panel.needs_rebuild(60.));
    panel.restart(60.);
    panel.init(&store, 60000);
    panel.mounted = true;
    panel.show(true, 60000);
    panel.folder_view = true;
    let ticket = panel.pick().unwrap();
    assert!(!panel.idle(70000));
    panel.frame(70.).unwrap();
    let seq = panel.waiting.unwrap();
    panel.show(false, 70000);
    assert!(!panel.picked(ticket) && !panel.idle(74999));
    panel.show(true, 74999);
    assert!(!panel.idle(80000));
    panel.show(false, 80000);
    assert!(panel.idle(85000));
    panel.release();
    assert!(!panel.idle(90000) && !panel.retrying() && !panel.resident);
    assert!(!panel.mounted && !panel.ready && !panel.folder_view);
    assert_eq!((panel.retired, panel.outstanding()), (1, 0));
    panel.restart(90.);
    assert!(!panel.ack(seq) && !panel.picked(ticket));
    assert!(panel.needs_rebuild(98.01));
}

#[test]
fn panel_restores_only_bounded_ui_state_across_recreation() {
    let store = Store::open(common::fresh("panel-position"));
    let mut panel = Panel::default();
    panel.restart(0.);
    assert!(panel.init(&store, 0)["position"].is_null());
    panel.mounted = true;
    let position =
        json!({"tab":1,"scroll":[0.,45.5,80.,0.],"action":"kick","tip":false,"snooze":true});
    let mut message = position.clone();
    message["grant"] = json!(99);
    panel.remember(message);
    panel
        .remember(json!({"tab":8,"scroll":[0.,0.,0.,0.],"action":"bad","tip":true,"snooze":false}));
    panel.release();
    panel.restart(10.);
    assert_eq!(panel.init(&store, 10000)["position"], position);
}
