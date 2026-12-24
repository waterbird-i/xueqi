//! 保留生产的逐段打开、登记、校验和回滚。替身只提供内存键值，任何宿主均不链接真实注册表 API。
use std::{
    ffi::OsStr,
    io,
    path::Path,
    ptr::{null, null_mut},
};
#[allow(dead_code)]
#[path = "../packaging/install.rs"]
mod install;
use install::{EXE, Proof, Stamp, denied, require};
#[path = "../packaging/registration.rs"]
mod registration;
use registration::user_key::login;
use registry_api::*;

fn wide(v: impl AsRef<OsStr>) -> Vec<u16> {
    v.as_ref()
        .to_str()
        .unwrap()
        .encode_utf16()
        .chain(Some(0))
        .collect()
}
fn ok(code: u32) -> io::Result<()> {
    require(code == 0)
}
const SE_REGISTRY_KEY: i32 = 4;
fn current_user(h: HKEY, kind: i32) -> io::Result<()> {
    require(h as usize == APP && kind == SE_REGISTRY_KEY && state(|s| s.owned))
}

#[allow(non_snake_case, clippy::too_many_arguments)]
mod registry_api {
    use std::{
        cell::RefCell,
        collections::{BTreeMap, BTreeSet},
        ptr,
    };
    pub(super) use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_CREATE_SUB_KEY, KEY_READ, KEY_SET_VALUE, KEY_WOW64_64KEY,
        REG_BINARY, REG_CREATED_NEW_KEY, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_OPTION_OPEN_LINK,
        REG_SZ,
    };
    pub const APP: usize = 7;
    pub const RUN: usize = 6;
    pub const LAUNCH: &str = "XueqiRustDesktop";
    const KEYS: [&str; 8] = [
        "",
        "Software",
        "Microsoft",
        "Windows",
        "CurrentVersion",
        "Uninstall",
        "Run",
        "io.github.waterbird-i.xueqi.rust",
    ];
    type Data = BTreeMap<(usize, String), (u32, Vec<u8>)>;
    #[derive(Default)]
    pub struct Device {
        pub values: Data,
        pub keys: BTreeSet<usize>,
        pub owned: bool,
        pub writes: usize,
        pub fail: usize,
        pub opens: usize,
        pub denied: usize,
        pub stolen: bool,
        pub linked: usize,
        pub active: usize,
        pub mutate: Option<Vec<u8>>,
        pub readbacks: usize,
    }
    thread_local! {static DB:RefCell<Device>=RefCell::default();}
    pub fn state<T>(f: impl FnOnce(&mut Device) -> T) -> T {
        DB.with_borrow_mut(f)
    }
    pub fn reset() {
        state(|s| {
            *s = Device {
                owned: true,
                keys: (1..=4).collect(),
                ..Default::default()
            }
        });
    }
    fn string(p: *const u16) -> String {
        let mut out = vec![];
        for i in 0..100 {
            let c = unsafe { p.add(i).read() };
            if c == 0 {
                return String::from_utf16(&out).unwrap();
            }
            out.push(c);
        }
        panic!("键名异常")
    }
    fn route(h: HKEY, key: *const u16) -> usize {
        let name = string(key);
        let id = KEYS.iter().position(|x| *x == name).unwrap();
        let parent = match id {
            1 => HKEY_CURRENT_USER as usize,
            5 | 6 => 4,
            7 => 5,
            _ => id - 1,
        };
        assert_eq!(h as usize, parent);
        id
    }
    fn gate(s: &mut Device) -> bool {
        s.writes += 1;
        s.fail != s.writes
    }
    pub unsafe fn RegOpenKeyExW(
        h: HKEY,
        name: *const u16,
        options: u32,
        rights: u32,
        out: &mut HKEY,
    ) -> u32 {
        assert_eq!(options, REG_OPTION_OPEN_LINK);
        assert_eq!(
            rights & (KEY_READ | KEY_WOW64_64KEY),
            KEY_READ | KEY_WOW64_64KEY
        );
        let id = route(h, name);
        state(|s| {
            s.opens += 1;
            if s.denied == id {
                return 5;
            }
            if !s.keys.contains(&id) {
                return 2;
            }
            *out = id as HKEY;
            s.active += 1;
            0
        })
    }
    pub unsafe fn RegCreateKeyExW(
        h: HKEY,
        name: *const u16,
        _: u32,
        _: *const u16,
        _: u32,
        _: u32,
        _: *const u8,
        out: &mut HKEY,
        d: &mut u32,
    ) -> u32 {
        let id = route(h, name);
        assert!(id >= 5);
        state(|s| {
            if !gate(s) {
                return 5;
            }
            *d = if s.keys.insert(id) && !s.stolen {
                REG_CREATED_NEW_KEY
            } else {
                2
            };
            *out = id as HKEY;
            s.active += 1;
            0
        })
    }
    pub unsafe fn RegCloseKey(_: HKEY) -> u32 {
        state(|s| s.active -= 1);
        0
    }
    pub unsafe fn RegQueryValueExW(
        h: HKEY,
        name: *const u16,
        _: *const u32,
        kind: &mut u32,
        data: *mut u8,
        size: &mut u32,
    ) -> u32 {
        let k = (h as usize, string(name));
        state(|s| {
            if k.0 == s.linked && k.1 == "SymbolicLinkValue" {
                *kind = 6;
                *size = 0;
                return 0;
            }
            if k.1 == LAUNCH && data.is_null() {
                s.readbacks += 1;
                if s.readbacks == 2
                    && let Some(v) = s.mutate.take()
                {
                    s.values.insert(k.clone(), (REG_SZ, v));
                }
            }
            let Some((t, b)) = s.values.get(&k) else {
                return 2;
            };
            *kind = *t;
            if !data.is_null() {
                if *size < b.len() as u32 {
                    return 234;
                }
                unsafe {
                    ptr::copy_nonoverlapping(b.as_ptr(), data, b.len());
                }
            }
            *size = b.len() as u32;
            0
        })
    }
    pub unsafe fn RegSetValueExW(
        h: HKEY,
        name: *const u16,
        _: u32,
        t: u32,
        data: *const u8,
        n: u32,
    ) -> u32 {
        let key = (h as usize, string(name));
        let bytes = unsafe { std::slice::from_raw_parts(data, n as usize) }.to_vec();
        state(|s| {
            if !gate(s) {
                return 5;
            }
            s.values.insert(key, (t, bytes));
            0
        })
    }
    pub unsafe fn RegDeleteValueW(h: HKEY, name: *const u16) -> u32 {
        let key = (h as usize, string(name));
        state(|s| {
            if !gate(s) {
                return 5;
            }
            if s.values.remove(&key).is_some() {
                0
            } else {
                2
            }
        })
    }
    pub unsafe fn RegQueryInfoKeyW(
        h: HKEY,
        _: *mut u16,
        _: *mut u32,
        _: *const u32,
        children: &mut u32,
        _: *mut u32,
        _: *mut u32,
        values: &mut u32,
        _: *mut u32,
        _: *mut u32,
        _: *mut u32,
        _: *mut u32,
    ) -> u32 {
        assert_eq!(h as usize, APP);
        *children = 0;
        *values = state(|s| s.values.keys().filter(|(id, _)| *id == APP).count() as u32);
        0
    }
    pub unsafe fn RegDeleteKeyExW(h: HKEY, name: *const u16, flags: u32, _: u32) -> u32 {
        assert_eq!(flags, KEY_WOW64_64KEY);
        let id = route(h, name);
        assert_eq!(id, APP);
        state(|s| {
            if !gate(s) {
                return 5;
            }
            assert!(!s.values.keys().any(|(key, _)| *key == APP));
            assert!(s.keys.remove(&id));
            0
        })
    }
}
const PROGRAM: &str = r"C:\用户\测试 路径\XueqiRust.exe";
fn token() -> Proof {
    Proof {
        schema: 1,
        legacy_version: None,
        manager: "a".repeat(64),
        root: Stamp {
            volume: 2,
            id: [1; 16],
            attrs: 16,
            sha256: String::new(),
        },
        members: Default::default(),
    }
}
fn bytes(s: &str) -> Vec<u8> {
    wide(s).into_iter().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn login_at_own_exact_path_is_idempotent_and_closes_all_handles() {
    reset();
    assert_eq!(login(PROGRAM, false).unwrap(), Some(false));
    assert_eq!(state(|s| s.writes), 0);
    for on in [true, true, false, false] {
        assert!(login(PROGRAM, on).unwrap().is_some());
    }
    assert_eq!(state(|s| (s.writes, s.active, s.values.len())), (3, 0, 0));
}

#[test]
fn never_touches_foreign_type_command_or_changed_target() {
    for (kind, content) in [
        (REG_BINARY, bytes(&format!("\"{PROGRAM}\""))),
        (REG_SZ, bytes(PROGRAM)),
        (REG_SZ, bytes(&format!("\"{PROGRAM}\" --unsafe"))),
        (REG_SZ, vec![1, 2, 3]),
        (REG_SZ, bytes("other.exe")),
    ] {
        reset();
        state(|s| {
            s.keys.insert(RUN);
            s.values.insert((RUN, LAUNCH.into()), (kind, content));
        });
        let snapshot = state(|s| s.values.clone());
        for on in [true, false] {
            assert!(login(PROGRAM, on).unwrap().is_none());
        }
        assert_eq!(
            state(|s| (s.writes, s.active, s.values.clone())),
            (0, 0, snapshot)
        );
    }
    for enable in [false, true] {
        reset();
        state(|s| {
            s.keys.insert(RUN);
            if !enable {
                s.values.insert(
                    (RUN, LAUNCH.into()),
                    (REG_SZ, bytes(&format!("\"{PROGRAM}\""))),
                );
            }
            s.mutate = Some(bytes("changed.exe"));
        });
        assert!(login(PROGRAM, enable).is_err());
        assert_eq!(state(|s| s.writes), 0);
        assert_eq!(
            state(|s| s.values[&(RUN, LAUNCH.into())].1.clone()),
            bytes("changed.exe")
        );
    }
}

#[test]
fn registry_links_races_and_partial_access_are_never_accepted() {
    let root = Path::new("owned");
    for index in 1..=7 {
        for link in [true, false] {
            reset();
            state(|s| {
                s.keys.extend(5..=7);
                if link {
                    s.linked = index;
                } else {
                    s.denied = index;
                }
            });
            if index <= 4 || index == RUN {
                assert!(login(PROGRAM, true).is_err());
            }
            if index != RUN {
                assert!(registration::read(root).is_err());
            }
            assert_eq!(state(|s| (s.writes, s.active)), (0, 0));
        }
    }
    reset();
    state(|s| s.stolen = true);
    assert!(login(PROGRAM, true).is_err());
    assert_eq!(state(|s| (s.values.len(), s.active)), (0, 0));
}

#[test]
fn proof_publishes_updates_and_retires_only_matching_values() {
    reset();
    let root = Path::new("owned");
    let a = token();
    let mut b = a.clone();
    b.manager = "c".repeat(64);
    assert!(registration::read(root).unwrap().is_none());
    registration::publish(root, None, Some(&a)).unwrap();
    assert_eq!(registration::read(root).unwrap().unwrap(), a);
    assert!(registration::publish(root, Some(&b), None).is_err());
    registration::publish(root, Some(&a), Some(&b)).unwrap();
    assert_eq!(registration::read(root).unwrap().unwrap(), b);
    state(|s| s.owned = false);
    assert!(registration::publish(root, Some(&b), None).is_err());
    state(|s| {
        s.owned = true;
        s.values
            .insert((APP, "Unrelated".into()), (REG_SZ, bytes("x")));
    });
    assert!(registration::publish(root, Some(&b), None).is_err());
    state(|s| {
        assert!(s.values.remove(&(APP, "Unrelated".into())).is_some());
    });
    registration::publish(root, Some(&b), None).unwrap();
    assert!(registration::read(root).unwrap().is_none());
    assert!(!registration::remove_login(root).unwrap());
    registration::reattach_login(root).unwrap();
    assert!(registration::remove_login(root).unwrap());
    assert!(!registration::remove_login(root).unwrap());
    assert_eq!(state(|s| (s.values.len(), s.active)), (0, 0));
}

#[test]
fn display_name_and_receipt_change_together_on_upgrade() {
    let root = Path::new("owned");
    let mut old = token();
    let mut next = token();
    old.members
        .insert(install::LEGACY_LINK.into(), old.root.clone());
    next.members.insert(install::LINK.into(), next.root.clone());
    for version in ["0.3.0", "0.3.1", "0.3.2", "0.3.3"] {
        old.legacy_version = Some(version);
        for fail in [1, 2, 3, 0] {
            reset();
            registration::publish(root, None, Some(&old)).unwrap();
            assert_eq!(registration::read(root).unwrap().unwrap(), old);
            assert_eq!(
                state(|s| s.values[&(APP, "DisplayVersion".into())].clone()),
                (REG_SZ, bytes(version))
            );
            let before = state(|s| {
                s.writes = 0;
                s.fail = fail;
                s.values.clone()
            });
            let result = registration::publish(root, Some(&old), Some(&next));
            if fail != 0 {
                assert!(result.is_err());
                assert_eq!(state(|s| s.values.clone()), before);
                assert_eq!(registration::read(root).unwrap().unwrap(), old);
            } else {
                result.unwrap();
                assert_eq!(registration::read(root).unwrap().unwrap(), next);
                assert_eq!(
                    state(|s| s.values[&(APP, "DisplayName".into())].clone()),
                    (REG_SZ, bytes("雪栖"))
                );
                assert_eq!(
                    state(|s| s.values[&(APP, "DisplayVersion".into())].clone()),
                    (REG_SZ, bytes(env!("CARGO_PKG_VERSION")))
                );
                registration::publish(root, Some(&next), Some(&old)).unwrap();
                assert_eq!(state(|s| s.values.clone()), before);
            }
        }
    }
    state(|s| {
        s.values
            .insert((APP, "DisplayVersion".into()), (REG_SZ, bytes("9.9.9")));
    });
    assert!(registration::read(root).is_err());
}

#[test]
fn every_new_proof_write_and_retirement_failure_rolls_back() {
    let root = Path::new("owned");
    let token = token();
    for i in 1..=10 {
        reset();
        state(|s| s.fail = i);
        assert!(
            registration::publish(root, None, Some(&token)).is_err(),
            "{i}"
        );
        assert!(registration::read(root).unwrap().is_none());
        assert_eq!(state(|s| (s.values.len(), s.active)), (0, 0));
    }
    for i in 1..=9 {
        reset();
        registration::publish(root, None, Some(&token)).unwrap();
        state(|s| {
            s.writes = 0;
            s.fail = i;
        });
        assert!(
            registration::publish(root, Some(&token), None).is_err(),
            "{i}"
        );
        assert_eq!(registration::read(root).unwrap().unwrap(), token);
        assert_eq!(state(|s| s.active), 0);
    }
}
