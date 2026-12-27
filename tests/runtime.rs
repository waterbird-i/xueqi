mod common;
use common::fresh;
use serde_json::{Value, json};
use std::fs;
use xueqi_rust::{
    companion::Character,
    geometry::{Monitor, Point, Rect},
    platform::{Display, nearest, panel_position},
    profile::{Instance, inside},
    runtime::{Effect, Lifecycle, State, Store, atomic_write, read_json},
    scene::Command,
    settings::{IDLE_THRESHOLDS, PLOW_INTERVALS, Quality, Settings},
};

const NOW: u64 = 1_798_290_000_000;

#[test]
fn production_default_keys_values_and_per_platform_quality() {
    let expected = json!({
        "festive":"auto","enabled":true,"snowfall":0.42,"accumulation":0.5,"wind":0.3,"plowIntervalMin":60,
        "idleBoost":true,"idleOnly":false,"idleThresholdMin":2,"backgroundSnow":true,
        "frost":true,"cursorInteraction":true,"dodo":true,"dodoCharacter":"dodo",
        "shakeToShed":true,"quality":"high","launchAtLogin":false,"autoUpdate":true
    });
    assert_eq!(expected.as_object().unwrap().len(), 18);
    assert_eq!(
        serde_json::to_value(Settings::platform(false)).unwrap(),
        expected
    );
    let mut win = expected;
    win["quality"] = json!("balanced");
    assert_eq!(serde_json::to_value(Settings::platform(true)).unwrap(), win);
    assert_eq!(
        serde_json::to_value(State::default()).unwrap(),
        json!({"firstRun":true,"folders":{},"snoozedUntil":0,"nextPlowAt":0})
    );
    for (q, ratio, cap, mul, far) in [
        (Quality::High, 2.5, 0., 1., true),
        (Quality::Balanced, 2., 60., 0.8, true),
        (Quality::Battery, 1.25, 30., 0.5, false),
    ] {
        let r = q.rendering(2.5);
        assert_eq!((r.dpr, r.cap, r.mul, r.far), (ratio, cap, mul, far));
        assert_eq!(q.rendering(1.).dpr, 1.);
    }
}
#[test]
fn all_controls_validate_without_damaging_other_options() {
    let mut s = Settings::default();
    for name in [
        "enabled",
        "idleBoost",
        "idleOnly",
        "backgroundSnow",
        "frost",
        "cursorInteraction",
        "dodo",
        "shakeToShed",
        "launchAtLogin",
        "autoUpdate",
    ] {
        for v in [true, false] {
            assert!(s.apply(name, &json!(v)));
            assert_eq!(serde_json::to_value(&s).unwrap()[name], v);
        }
        assert!(!s.apply(name, &json!("false")));
    }
    for name in ["snowfall", "wind", "accumulation"] {
        for step in 0..=100 {
            let v = step as f64 / 100.;
            assert!(s.apply(name, &json!(v)));
            assert_eq!(serde_json::to_value(&s).unwrap()[name], v);
        }
        for invalid in [
            json!(-0.01),
            json!(1.01),
            json!(false),
            json!("1"),
            Value::Null,
        ] {
            assert!(!s.apply(name, &invalid));
        }
    }
    for minutes in PLOW_INTERVALS {
        assert!(s.apply("plowIntervalMin", &json!(minutes)));
    }
    for minutes in IDLE_THRESHOLDS {
        assert!(s.apply("idleThresholdMin", &json!(minutes)));
    }
    assert!(!s.apply("plowIntervalMin", &json!(14)));
    assert!(!s.apply("idleThresholdMin", &json!(6)));
    for q in ["high", "balanced", "battery"] {
        assert!(s.apply("quality", &json!(q)));
    }
    assert!(!s.apply("quality", &json!("low")));
    assert!(!s.apply("unknown", &json!(true)));
    assert!(s.apply("dodoCharacter", &json!("bird")));
    assert_eq!(s.dodo_character, Character::Bird);
    assert!(s.apply("dodoCharacter", &json!("DODO")));
    assert_eq!(s.dodo_character, Character::Dodo);
}
#[test]
fn first_open_debounce_corrupt_settings_and_legacy_copy_are_isolated() {
    let path = fresh("state");
    let mut store = Store::open(path.clone());
    let mut life = Lifecycle::new(NOW);
    assert!(life.startup(&mut store, NOW + 899).is_empty());
    assert_eq!(life.startup(&mut store, NOW + 900), vec![Effect::Show]);
    assert!(life.startup(&mut store, NOW + 4999).is_empty());
    assert!(store.state.first_run);
    assert!(life.startup(&mut store, NOW + 5000).is_empty());
    assert!(!store.state.first_run);
    let effects = store.setting("dodoCharacter", &json!("bird"), NOW + 5200);
    assert!(effects.contains(&Effect::Reset));
    assert!(!store.flush_if_due(NOW + 5449).unwrap());
    assert!(!path.join("settings.json").exists());
    assert!(store.flush_if_due(NOW + 5450).unwrap());
    assert!(!store.flush_if_due(NOW + 6000).unwrap());
    let mut reopened = Store::open(path.clone());
    assert_eq!(reopened.settings.dodo_character, Character::Bird);
    assert!(
        Lifecycle::new(NOW)
            .startup(&mut reopened, NOW + 6000)
            .is_empty()
    );
    let own = path.join("folder");
    reopened
        .state
        .folders
        .insert(own.clone(), json!({"own":true}));
    reopened.import_copy(&json!({"snowfall":0.7,"launchAtLogin":true,"wind":"corrupt"}),
        &json!({"folders":{"outside-profile":{"style":"snowcap"}},"firstRun":false,"snoozedUntil":NOW+400}), NOW);
    assert!(!reopened.settings.launch_at_login);
    assert_eq!(reopened.settings.snowfall, 0.7);
    assert_eq!(reopened.settings.wind, 0.3);
    assert_eq!(reopened.settings.dodo_character, Character::Dodo);
    assert_eq!(reopened.state.folders.len(), 1);
    assert!(reopened.state.folders.contains_key(&own));
    assert!(reopened.snoozed(NOW));
    assert!(!reopened.panel_state(NOW).to_string().contains("folder"));
    reopened.flush().unwrap();
    assert!(
        !fs::read_to_string(path.join("state.json"))
            .unwrap()
            .contains("outside-profile")
    );
    fs::write(path.join("settings.json"), b"{truncated").unwrap();
    fs::write(path.join("state.json"), b"{truncated").unwrap();
    let clean = Store::open(path);
    assert_eq!(clean.settings, Settings::default());
    assert_eq!(clean.state, State::default());
}
#[test]
fn second_instance_only_wakes_its_own_namespace() {
    let path = fresh("instance");
    let a = path.join("a");
    let b = path.join("b");
    let mut first = Instance::claim(&a).unwrap().unwrap();
    let mut other = Instance::claim(&b).unwrap().unwrap();
    assert!(!first.requested());
    assert!(Instance::claim(&a).unwrap().is_none());
    assert!(first.requested());
    assert!(!first.requested());
    assert!(!other.requested());
    drop(first);
    assert!(Instance::claim(&a).unwrap().is_some());
}
#[test]
fn instance_refuses_linked_lock_and_wake_files_before_and_after_claim() {
    let root = fresh("instance-links");
    let other = root.join("other");
    fs::write(&other, b"foreign").unwrap();
    for name in ["xueqi-rust.instance", "show-panel"] {
        let profile = root.join(name);
        fs::create_dir(&profile).unwrap();
        fs::hard_link(&other, profile.join(name)).unwrap();
        assert!(Instance::claim(&profile).is_err());
    }
    let active = root.join("active");
    let mut owner = Instance::claim(&active).unwrap().unwrap();
    fs::hard_link(&other, active.join("show-panel")).unwrap();
    assert!(!owner.requested());
    assert!(Instance::claim(&active).is_err());
    assert_eq!(fs::read(&other).unwrap(), b"foreign");
}
#[test]
fn scheduler_across_days_expiration_and_six_hour_threshold() {
    let mut store = Store::open(fresh("scheduler"));
    assert!(store.tick(NOW).is_empty());
    assert_eq!(store.state.next_plow_at, NOW + 3_600_000);
    store.setting("plowIntervalMin", &json!(15), NOW + 20);
    assert_eq!(store.state.next_plow_at, NOW + 20 + 900_000);
    store.setting("plowIntervalMin", &json!(180), NOW + 30);
    assert_eq!(store.state.next_plow_at, NOW + 20 + 900_000);
    for (arg, ms) in [
        (json!(15), 900_000),
        (json!("60"), 3_600_000),
        (json!("tomorrow"), 81_000_000),
    ] {
        let until = NOW + ms;
        let effects = store.action("snooze", &arg, NOW, NOW + 81_000_000, 4);
        assert_eq!(effects, vec![Effect::Send(Command::Snooze), Effect::Panel]);
        assert_eq!(store.state.snoozed_until, until);
        assert!(!store.active(until - 1));
        assert!(store.tick(until - 1).is_empty());
        assert_eq!(
            store.action("dodo", &Value::Null, NOW, 0, 42),
            vec![Effect::Notice("请先恢复降雪")]
        );
        store.flush().unwrap();
        store = Store::open(store.root.clone());
        assert!(store.tick(until).contains(&Effect::Send(Command::Wake)));
        assert!(store.active(until));
        assert_eq!(store.state.snoozed_until, 0);
    }
    for age in [0, 6 * 3_600_000, 6 * 3_600_000 + 1] {
        store.state.next_plow_at = NOW - age;
        let effects = store.tick(NOW);
        assert_eq!(
            effects.contains(&Effect::Send(Command::Timer)),
            age <= 6 * 3_600_000
        );
        assert_eq!(effects.contains(&Effect::Panel), age <= 6 * 3_600_000);
        assert_eq!(store.state.next_plow_at, NOW + 180 * 60_000);
    }
}
#[test]
fn commands_respect_master_switch_wake_and_single_display_throw() {
    let mut store = Store::open(fresh("commands"));
    for name in ["bury", "plow"] {
        store.action("snooze", &json!(15), NOW, 0, 1);
        let out = store.action(name, &Value::Null, NOW + 1, 0, 7);
        assert_eq!(out[0], Effect::Send(Command::Wake));
        assert_eq!(
            out[1],
            Effect::Send(if name == "bury" {
                Command::Bury
            } else {
                Command::Plow
            })
        );
        assert!(store.active(NOW + 1));
    }
    assert_eq!(store.state.next_plow_at, NOW + 1 + 3_600_000);
    assert_eq!(
        store.action("dodo", &Value::Null, NOW, 0, 77),
        vec![Effect::Throw(77)]
    );
    store.setting("dodo", &json!(false), NOW);
    assert_eq!(
        store.action("dodo", &Value::Null, NOW, 0, 77),
        vec![Effect::Notice("请先打开伙伴开关")]
    );
    let effects = store.setting("enabled", &json!(false), NOW);
    assert!(effects.contains(&Effect::Send(Command::Snooze)));
    for name in ["dodo", "plow", "bury"] {
        assert_eq!(
            store.action(name, &Value::Null, NOW, 0, 7),
            vec![Effect::Notice("请先开启降雪")]
        );
    }
    assert_eq!(
        store.action("clear", &Value::Null, NOW, 0, 7),
        vec![Effect::Send(Command::Clear)]
    );
    let effects = store.setting("launchAtLogin", &json!(true), NOW);
    assert!(effects.contains(&Effect::Login(true)));
}
#[test]
fn nested_pause_then_farewell_barrier_and_failsafe() {
    let store = Store::open(fresh("power"));
    let mut life = Lifecycle::new(NOW);
    assert!(life.power("sleep", true));
    assert!(life.power("lock", true));
    assert!(life.power("session", true));
    assert!(life.power("sleep", false));
    assert!(life.power("sleep", false));
    assert!(life.power("lock", false));
    assert!(life.quit(&store, [1, 2], NOW));
    assert!(!life.power("session", false));
    assert!(!life.quit(&store, [1, 2, 2], NOW));
    life.finished(1);
    life.finished(1);
    life.finished(22);
    assert!(!life.can_exit(NOW + 1499));
    assert!(life.can_exit(NOW + 1500));
    assert!(life.quit(&store, [2], NOW));
    life.finished(2);
    assert!(life.can_exit(NOW + 50));
}
#[test]
fn panel_anchor_workarea_and_mixed_dpi_negative_origins() {
    let left = Display {
        monitor: Monitor {
            id: 20,
            bounds: Rect::new(-1920., 0., 1920., 1080.),
            work: Rect::new(-1920., 0., 1920., 1024.),
            windows: true,
            primary: false,
            dpi: 1.5,
        },
        hz: 75.,
    };
    let main = Display {
        monitor: Monitor {
            id: 17,
            bounds: Rect::new(0., 0., 1800., 1169.),
            work: Rect::new(0., 42., 1800., 1063.),
            windows: false,
            primary: true,
            dpi: 2.,
        },
        hz: 120.,
    };
    let ds = [left, main];
    assert_eq!(nearest(&ds, None).unwrap().id, 17);
    assert_eq!(nearest(&ds, Some(Point::new(-1., -12.))).unwrap().id, 20);
    let r = panel_position(&ds, Some(Rect::new(-32., 1032., 24., 24.)), None).unwrap();
    assert_eq!((r.x, r.w, r.h), (-588., 576., 1000.));
    assert!(left.monitor.work.covers(r));
    let upper = panel_position(&ds, Some(Rect::new(-1910., 0., 24., 24.)), None).unwrap();
    assert_eq!((upper.x, upper.y), (-1908., 12.));
    let m = panel_position(&ds, None, Some(Point::new(40., 400.))).unwrap();
    assert_eq!(m, Rect::new(1404., 50., 384., 716.));
}
#[test]
fn isolated_paths_do_not_follow_links_or_parent_components() {
    let root = fresh("boundary");
    let inside_dir = root.join("work");
    fs::create_dir(&inside_dir).unwrap();
    let file = inside_dir.join("copy.json");
    atomic_write(&file, b"{}").unwrap();
    assert!(inside(&inside_dir, &file).is_ok());
    assert!(inside(&inside_dir, &inside_dir).is_err());
    // PathBuf::join on a Windows verbatim path normalizes ".." before inside() sees it.
    let mut parent = inside_dir.as_os_str().to_owned();
    let sep = std::path::MAIN_SEPARATOR;
    parent.push(format!("{sep}..{sep}work{sep}copy.json"));
    assert!(inside(&inside_dir, std::path::Path::new(&parent)).is_err());
    assert!(inside(&inside_dir, &root).is_err());
    assert_eq!(read_json(&file), json!({}));
    #[cfg(unix)]
    {
        let link = inside_dir.join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(inside(&inside_dir, &link).is_err());
        assert!(read_json(&link).is_null());
        assert!(atomic_write(&link, b"bad").is_err());
        assert_eq!(read_json(&file), json!({}));
    }
}
