//! 实际安装状态机，内存卷、清单和回收站。绝不启动安装器、读取用户路径或操作真实注册表。
#[path = "../packaging/install.rs"]
mod managed;
use managed::*;
use std::{collections::BTreeMap, io};
use windows_sys::Win32::Storage::FileSystem::*;

fn hash(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}
fn source() -> Source {
    Source {
        manager: hash(92),
        pinned: FILES
            .iter()
            .enumerate()
            .map(|(i, n)| (n.to_string(), hash(i as u8 + 1)))
            .collect(),
    }
}
fn stamp(id: u8, dir: bool) -> Stamp {
    Stamp {
        volume: 4,
        id: [id; 16],
        attrs: if dir {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_ARCHIVE
        },
        sha256: if dir { String::new() } else { hash(id) },
    }
}
#[derive(Clone, Default)]
struct Mock {
    state: State,
    fail: Option<usize>,
    step: usize,
    recycled: Vec<String>,
    created: Vec<String>,
    replaced_after_commit: bool,
    replaced_before_rollback: bool,
    replaced_root: bool,
    refuse_read: bool,
    retiring: bool,
    cannot_archive: Option<&'static str>,
    login: Option<&'static str>,
    login_writes: usize,
    replaced_login: bool,
    unrelated: BTreeMap<String, String>,
}
impl Mock {
    fn initial() -> Self {
        Self {
            unrelated: BTreeMap::from([
                ("original-Electron".into(), hash(1)),
                ("profile".into(), hash(2)),
                ("icon-backups".into(), hash(3)),
                ("other-shortcut".into(), hash(4)),
            ]),
            ..Default::default()
        }
    }
    fn gate(&mut self) -> io::Result<()> {
        self.step += 1;
        if self.fail == Some(self.step) {
            if self.replaced_before_rollback {
                self.state.members.insert(EXE.into(), stamp(111, false));
            }
            if self.replaced_login {
                self.login = Some("other");
            }
            if self.replaced_root {
                self.state.root = Some(stamp(201, true));
            }
            Err(io::Error::other("boundary"))
        } else {
            Ok(())
        }
    }
}
impl Host for Mock {
    fn observe(&self) -> io::Result<State> {
        require(!self.refuse_read)?;
        Ok(self.state.clone())
    }
    fn create_root(&mut self) -> io::Result<Stamp> {
        self.gate()?;
        require(self.state.root.is_none())?;
        let s = stamp(191, true);
        self.state.root = Some(s.clone());
        Ok(s)
    }
    fn create_member(&mut self, name: &'static str, root: &Stamp) -> io::Result<Stamp> {
        self.gate()?;
        require(self.state.root.as_ref() == Some(root) && !self.state.members.contains_key(name))?;
        let slot = if name == LEGACY_LINK { LINK } else { name };
        let i = ALL.iter().position(|n| *n == slot).unwrap();
        let mut s = stamp(i as u8 + 1, false);
        s.id = [(30 + self.step) as u8; 16];
        self.created.push(name.into());
        self.state.members.insert(name.into(), s.clone());
        Ok(s)
    }
    fn publish(&mut self, before: Option<&Proof>, after: Option<&Proof>) -> io::Result<()> {
        self.gate()?;
        require(self.state.registered.as_ref() == before)?;
        self.state.registered = after.cloned();
        if self.replaced_after_commit && after.is_some() {
            self.state.members.insert(LINK.into(), stamp(200, false));
        }
        Ok(())
    }
    fn recycle_member(
        &mut self,
        name: &'static str,
        root: &Stamp,
        expected: &Stamp,
    ) -> io::Result<()> {
        require(
            self.state.root.as_ref() == Some(root)
                && self.state.members.get(name) == Some(expected),
        )?;
        if self.retiring {
            self.gate()?;
        }
        self.state.members.remove(name);
        self.recycled.push(name.into());
        Ok(())
    }
    fn recycle_empty(&mut self, root: &Stamp) -> io::Result<()> {
        require(self.state.root.as_ref() == Some(root) && self.state.members.is_empty())?;
        if self.retiring {
            self.gate()?;
        }
        self.state.root = None;
        Ok(())
    }
}
fn installed() -> Mock {
    let mut d = Mock::initial();
    assert_eq!(install(&mut d, &source()).unwrap(), Plan::First);
    assert_eq!(d.created, ALL);
    d.created.clear();
    d.step = 0;
    d
}
#[test]
fn original_install_and_idempotent_second_run_never_touch_other_products() {
    let mut d = installed();
    let before = d.state.clone();
    assert_eq!(install(&mut d, &source()).unwrap(), Plan::Reuse);
    assert_eq!(d.state, before);
    assert_eq!(d.step, 0);
    assert_eq!(d.unrelated, Mock::initial().unrelated);
    assert!(d.recycled.is_empty() && d.created.is_empty());
    let mut uninstaller = source();
    uninstaller.pinned.remove(REMOVE);
    assert_eq!(plan(&uninstaller, &d.state, true).unwrap(), Plan::Retire);
    assert!(plan(&uninstaller, &d.state, false).is_err());
    assert!(plan(&source(), &d.state, true).is_err());
}
#[test]
fn repair_only_proven_missing_members_and_preserve_unchanged_ids() {
    let base = installed();
    for bits in 1..64 {
        let mut d = base.clone();
        let missing = ALL
            .iter()
            .copied()
            .filter(|v| *v != EXE && *v != REMOVE)
            .enumerate()
            .filter(|(i, _)| bits & (1 << i) != 0)
            .map(|(_, v)| v)
            .collect::<Vec<_>>();
        for name in &missing {
            d.state.members.remove(*name);
        }
        let before = d.state.clone();
        assert_eq!(
            install(&mut d, &source()).unwrap(),
            Plan::Repair(missing.clone())
        );
        assert_eq!(d.created, missing);
        assert!(d.recycled.is_empty());
        assert_eq!(plan(&source(), &d.state, false).unwrap(), Plan::Reuse);
        for (name, old) in before.members {
            assert_eq!(d.state.members[&name], old);
        }
        assert_eq!(d.unrelated, base.unrelated);
    }
}
#[test]
fn all_first_install_and_repair_failures_restore_the_previous_state() {
    for step in 1..=10 {
        let mut d = Mock::initial();
        d.fail = Some(step);
        assert!(install(&mut d, &source()).is_err());
        assert_eq!(d.state, State::default(), "{step}");
        assert_eq!(
            d.created.iter().rev().collect::<Vec<_>>(),
            d.recycled.iter().collect::<Vec<_>>()
        );
        assert_eq!(d.unrelated, Mock::initial().unrelated);
    }
    for step in 1..=4 {
        let mut d = installed();
        for n in [LINK, FILES[1], FILES[2]] {
            d.state.members.remove(n);
        }
        let prior = d.state.clone();
        d.fail = Some(step);
        assert!(install(&mut d, &source()).is_err());
        assert_eq!(d.state, prior);
    }
}
#[test]
fn unknown_directory_registry_shortcut_or_incomplete_core_is_never_taken_over() {
    let base = installed();
    for mode in [
        "no_owner",
        "orphan_registry",
        "orphan_link",
        "orphan_folder",
        "extra_member",
        "missing_exe",
        "missing_uninstaller",
        "old_manager",
        "changed_root",
        "volume",
        "old_label",
        "unknown_root_attr",
        "unsafe_link",
        "unreadable",
        "different_package",
    ] {
        let mut d = base.clone();
        let mut src = source();
        match mode {
            "no_owner" => d.state.registered = None,
            "orphan_registry" => {
                d.state.root = None;
                d.state.members.clear();
            }
            "orphan_link" => {
                d.state.registered = None;
                d.state.root = None;
                d.state.members.retain(|k, _| k == LINK);
            }
            "orphan_folder" => {
                d.state.registered = None;
                d.state.members.clear();
            }
            "extra_member" => {
                d.state.members.insert("other.txt".into(), stamp(1, false));
            }
            "missing_exe" => {
                d.state.members.remove(EXE);
            }
            "missing_uninstaller" => {
                d.state.members.remove(REMOVE);
            }
            "old_manager" => d.state.registered.as_mut().unwrap().manager = hash(102),
            "changed_root" => d.state.root.as_mut().unwrap().id = [90; 16],
            "volume" => d.state.root.as_mut().unwrap().volume = 6,
            "old_label" => d.state.registered.as_mut().unwrap().schema = 91,
            "unknown_root_attr" => {
                d.state.root.as_mut().unwrap().attrs |= FILE_ATTRIBUTE_REPARSE_POINT
            }
            "unsafe_link" => {
                d.state.members.get_mut(LINK).unwrap().sha256 = hash(15);
            }
            "unreadable" => d.refuse_read = true,
            "different_package" => {
                src.pinned.insert(EXE.into(), hash(15));
            }
            _ => unreachable!(),
        }
        let old = d.state.clone();
        assert!(install(&mut d, &src).is_err(), "{mode}");
        assert_eq!(d.step, 0);
        assert_eq!(d.state, old);
        assert_eq!(d.unrelated, base.unrelated);
    }
}
#[test]
fn same_name_same_digest_with_a_replaced_file_or_changed_attributes_is_not_a_receipt() {
    let d = installed();
    for name in ALL {
        for mode in 0..4 {
            let mut live = d.state.clone();
            let item = live.members.get_mut(name).unwrap();
            match mode {
                0 => item.id = [88; 16],
                1 => item.volume = 72,
                2 => item.attrs ^= FILE_ATTRIBUTE_HIDDEN,
                _ => item.sha256 = hash(63),
            }
            assert!(plan(&source(), &live, false).is_err(), "{name}");
            let mut remove = source();
            remove.pinned.remove(REMOVE);
            assert!(plan(&remove, &live, true).is_err());
        }
    }
}
#[test]
fn rollback_does_not_remove_a_replacement_even_after_publish() {
    for mode in 0..3 {
        let mut d = Mock::initial();
        match mode {
            0 => {
                d.replaced_before_rollback = true;
                d.fail = Some(7);
            }
            1 => {
                d.replaced_after_commit = true;
            }
            _ => {
                d.replaced_root = true;
                d.fail = Some(9);
            }
        }
        assert!(install(&mut d, &source()).is_err());
        assert!(d.state.registered.is_none());
        match mode {
            0 => assert_eq!(d.state.members.get(EXE), Some(&stamp(111, false))),
            1 => assert_eq!(d.state.members.get(LINK), Some(&stamp(200, false))),
            _ => {
                assert!(d.recycled.is_empty());
                assert_eq!(d.state.root, Some(stamp(201, true)));
            }
        }
        assert_eq!(d.unrelated, Mock::initial().unrelated);
    }
}
#[test]
fn installation_disallows_links_recall_or_storage_substitution() {
    for dir in [true, false] {
        let base = if dir {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_ARCHIVE
        };
        assert!(local(base, 1, dir));
        assert!(!local(base, 1, !dir));
        for f in [
            FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_DEVICE,
        ] {
            assert!(!local(base | f, 1, dir));
        }
        if !dir {
            assert!(!local(base, 2, dir));
        }
    }
    let mut unknown = serde_json::to_value(installed().state.registered.unwrap()).unwrap();
    unknown["target"] = serde_json::json!("other");
    assert!(serde_json::from_value::<Proof>(unknown).is_err());
}

fn retirement_source() -> Source {
    let mut pins = source();
    pins.pinned.remove(REMOVE);
    pins
}
impl Retirement for Mock {
    fn preserve(&self, name: &'static str, expected: &Stamp) -> io::Result<Vec<u8>> {
        require(
            self.cannot_archive != Some(name) && self.state.members.get(name) == Some(expected),
        )?;
        Ok(expected.sha256.as_bytes().to_vec())
    }
    fn recreate(&mut self, name: &'static str, bytes: &[u8], root: &Stamp) -> io::Result<Stamp> {
        let member = self.create_member(name, root)?;
        require(member.sha256.as_bytes() == bytes)?;
        Ok(member)
    }
    fn withdraw_login(&mut self) -> io::Result<bool> {
        self.retiring = true;
        self.gate()?;
        if self.login == Some("owned") {
            self.login = None;
            self.login_writes += 1;
            Ok(true)
        } else {
            Ok(false)
        }
    }
    fn rollback_login(&mut self) -> io::Result<()> {
        require(self.login.is_none())?;
        self.login_writes += 1;
        self.login = Some("owned");
        Ok(())
    }
}

#[test]
fn retirement_preflights_all_members_then_recycles_only_the_current_installation() {
    for name in ALL {
        let mut d = installed();
        let before = d.state.clone();
        d.cannot_archive = Some(name);
        d.login = Some("owned");
        assert!(retire(&mut d, &retirement_source()).is_err());
        assert_eq!(d.state, before);
        assert_eq!(d.login, Some("owned"));
        assert_eq!(d.step, 0);
    }
    for login in [Some("owned"), Some("other"), None] {
        for absent in [true, false] {
            let mut d = installed();
            d.login = login;
            if absent {
                d.state.members.remove(LINK);
            }
            retire(&mut d, &retirement_source()).unwrap();
            assert_eq!(d.state, State::default());
            assert_eq!(d.recycled.len(), ALL.len() - usize::from(absent));
            assert_eq!(d.login_writes, usize::from(login == Some("owned")));
            assert_eq!(d.login, login.filter(|v| *v != "owned"));
            assert_eq!(d.unrelated, Mock::initial().unrelated);
        }
    }
}

#[test]
fn retirement_recovers_after_every_member_proof_and_empty_directory_failure() {
    for login in [Some("owned"), Some("other"), None] {
        for fail in 1..=11 {
            let mut d = installed();
            d.login = login;
            d.fail = Some(fail);
            assert!(retire(&mut d, &retirement_source()).is_err(), "{fail}");
            assert_eq!(plan(&source(), &d.state, false).unwrap(), Plan::Reuse);
            assert_eq!(d.login, login);
            assert_eq!(
                d.login_writes,
                if login == Some("owned") && fail > 1 {
                    2
                } else {
                    0
                }
            );
            assert_eq!(d.created.len(), d.recycled.len());
            assert_eq!(d.unrelated, Mock::initial().unrelated);
            d.fail = None;
            retire(&mut d, &retirement_source()).unwrap();
            assert_eq!(d.state, State::default());
        }
    }
}

#[test]
fn never_reinstates_a_foreign_replacement_after_a_failed_retirement() {
    for mode in 0..3 {
        let mut d = installed();
        d.login = Some("owned");
        d.fail = Some(4);
        match mode {
            0 => d.replaced_login = true,
            1 => d.replaced_root = true,
            _ => d.replaced_before_rollback = true,
        }
        assert!(retire(&mut d, &retirement_source()).is_err());
        assert_eq!(d.login_writes, 1);
        match mode {
            0 => assert_eq!(d.login, Some("other")),
            1 => assert_eq!(d.state.root, Some(stamp(201, true))),
            _ => assert_eq!(d.state.members[EXE], stamp(111, false)),
        }
        assert_eq!(d.unrelated, Mock::initial().unrelated);
    }
}

fn newer() -> Source {
    Source {
        manager: hash(93),
        ..source()
    }
}
fn legacy_install() -> Mock {
    let mut d = installed();
    let link = d.state.members.remove(LINK).unwrap();
    d.state.members.insert(LEGACY_LINK.into(), link);
    d.state.registered.as_mut().unwrap().members = d.state.members.clone();
    d.state.registered.as_mut().unwrap().legacy_version = Some("0.3.3");
    d
}

#[test]
fn upgrade_renames_only_a_verified_shortcut_and_restores_it_on_failure() {
    assert_eq!(LINK, "雪栖.lnk");
    for missing in [false, true] {
        let mut d = legacy_install();
        if missing {
            d.state.members.remove(LEGACY_LINK);
        }
        assert_eq!(plan(&source(), &d.state, false).unwrap(), Plan::Upgrade);
        upgrade(&mut d, &newer()).unwrap();
        assert_eq!(d.recycled.iter().any(|n| n == LEGACY_LINK), !missing);
        assert!(!d.state.members.contains_key(LEGACY_LINK));
        assert!(d.state.members.contains_key(LINK));
        assert_eq!(plan(&newer(), &d.state, false).unwrap(), Plan::Reuse);
    }
    for fail in 1..=9 {
        let mut d = legacy_install();
        d.fail = Some(fail);
        assert!(upgrade(&mut d, &newer()).is_err());
        assert!(d.state.members.contains_key(LEGACY_LINK));
        assert!(!d.state.members.contains_key(LINK));
        assert_eq!(
            d.state.registered.as_ref().unwrap().members,
            d.state.members
        );
    }
}

#[test]
fn upgrade_rejects_an_occupied_new_name_or_a_replaced_old_shortcut() {
    for name in [LINK, LEGACY_LINK] {
        let mut d = legacy_install();
        d.state.members.insert(name.into(), stamp(200, false));
        let before = d.state.clone();
        assert!(upgrade(&mut d, &newer()).is_err());
        assert_eq!(d.state, before);
        assert!(d.recycled.is_empty() && d.created.is_empty());
    }
}

#[test]
fn upgrade_replaces_every_owned_member_and_keeps_login_and_other_products() {
    let mut d = installed();
    d.login = Some("owned");
    let before = d.state.clone();
    assert_eq!(plan(&newer(), &d.state, false).unwrap(), Plan::Upgrade);
    assert!(install(&mut d, &newer()).is_err());
    assert_eq!((d.step, &d.state), (0, &before));
    upgrade(&mut d, &newer()).unwrap();
    assert_eq!(plan(&newer(), &d.state, false).unwrap(), Plan::Reuse);
    assert_eq!(d.state.registered.as_ref().unwrap().manager, hash(93));
    assert_eq!(d.state.root, before.root);
    assert_eq!(d.created, ALL);
    assert_eq!(d.recycled, ALL.iter().rev().copied().collect::<Vec<_>>());
    for name in ALL {
        assert_ne!(d.state.members[name].id, before.members[name].id);
    }
    assert_eq!((d.login, d.login_writes), (Some("owned"), 0));
    assert_eq!(d.unrelated, Mock::initial().unrelated);
    let mut remover = newer();
    remover.pinned.remove(REMOVE);
    assert_eq!(plan(&remover, &d.state, true).unwrap(), Plan::Retire);
    assert!(plan(&retirement_source(), &d.state, true).is_err());
}
#[test]
fn upgrade_failures_and_mismatched_bytes_restore_the_previous_version() {
    for fail in 1..=9 {
        let mut d = installed();
        d.fail = Some(fail);
        assert!(upgrade(&mut d, &newer()).is_err(), "{fail}");
        assert_eq!(
            plan(&source(), &d.state, false).unwrap(),
            Plan::Reuse,
            "{fail}"
        );
        assert_eq!(d.state.registered.as_ref().unwrap().manager, hash(92));
        assert_eq!(d.unrelated, Mock::initial().unrelated);
        d.fail = None;
        upgrade(&mut d, &newer()).unwrap();
        assert_eq!(plan(&newer(), &d.state, false).unwrap(), Plan::Reuse);
    }
    let mut d = installed();
    let mut bad = source();
    bad.pinned.insert(EXE.into(), hash(15));
    assert_eq!(plan(&bad, &d.state, false).unwrap(), Plan::Upgrade);
    assert!(upgrade(&mut d, &bad).is_err());
    assert_eq!(plan(&source(), &d.state, false).unwrap(), Plan::Reuse);
}
#[test]
fn upgrade_never_takes_over_changed_incomplete_or_unarchivable_installs() {
    for mode in 0..4 {
        let mut d = installed();
        match mode {
            0 => d.state.members.get_mut(EXE).unwrap().id = [88; 16],
            1 => drop(d.state.members.remove(REMOVE)),
            2 => drop(d.state.members.insert("other.txt".into(), stamp(1, false))),
            _ => d.state.registered = None,
        }
        let old = d.state.clone();
        assert!(upgrade(&mut d, &newer()).is_err(), "{mode}");
        assert_eq!((d.step, &d.state), (0, &old));
        assert!(d.recycled.is_empty() && d.created.is_empty());
    }
    for name in ALL {
        let mut d = installed();
        d.cannot_archive = Some(name);
        let before = d.state.clone();
        assert!(upgrade(&mut d, &newer()).is_err());
        assert_eq!((d.step, &d.state), (0, &before));
    }
}
