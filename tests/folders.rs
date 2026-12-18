mod common;
use base64::{Engine, engine::general_purpose::STANDARD};
use common::fresh;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use xueqi_rust::{
    folders::{
        self, Folders, IconOps, Identity, Images, Original, Owned, SIZES, STYLES, sandbox::Sandbox,
    },
    runtime::Store,
};

fn png(size: u32) -> String {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut pixels = vec![0; size as usize * size as usize * 4];
    pixels[0..4].copy_from_slice(&[213, 225, 255, 255]);
    enc.write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
    format!("data:image/png;base64,{}", STANDARD.encode(out))
}

fn images() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut data = json!({"png1024":png(1024),"sizes":{}});
        for n in SIZES {
            data["sizes"][n.to_string()] = json!(png(n));
        }
        data
    })
}
struct Fixture {
    store: Store,
    folders: Folders,
    disk: Sandbox,
    paths: [PathBuf; 2],
}
impl Fixture {
    fn new() -> Self {
        let tmp = fresh("folders");
        let paths = ["主题·雪花", "雪 山 🐦"].map(|name| tmp.join("folders").join(name));
        for p in &paths {
            fs::create_dir_all(p).unwrap();
        }
        Self {
            store: Store::open(tmp.join("profile")),
            folders: Folders::default(),
            disk: Sandbox::new(tmp),
            paths,
        }
    }
    fn change(&mut self, style: &str) -> Value {
        let grant = self.folders.authorize(&self.disk, &self.paths).unwrap();
        self.folders
            .request(
                &mut self.store,
                &self.disk,
                &json!({
                    "op":"apply","grant":grant,"styleId":style,"images":images()
                }),
            )
            .unwrap()
    }
    fn restore(&mut self, index: usize) -> Value {
        self.folders
            .request(
                &mut self.store,
                &self.disk,
                &json!({"op":"restore","path":self.paths[index]}),
            )
            .unwrap()
    }
    fn restart(&mut self) {
        self.store = Store::open(self.store.root.clone());
        self.folders = Folders::default();
    }
    fn backup(&self, index: usize) -> PathBuf {
        let hash = self.store.state.folders[&self.paths[index]]["backup"]
            .as_str()
            .unwrap();
        self.store
            .root
            .join("folder-icons-rust")
            .join(format!("{hash}.json"))
    }
}
#[test]
fn all_styles_and_multiresolution_ico_are_checked() {
    let data = Images::parse(images()).unwrap();
    assert_eq!(&data.ico[..6], &[0, 0, 1, 0, 4, 0]);
    let mut pos = 70;
    for (i, dim) in SIZES.into_iter().enumerate() {
        let e = &data.ico[6 + i * 16..6 + (i + 1) * 16];
        assert_eq!(&e[..8], &[dim as u8, dim as u8, 0, 0, 1, 0, 32, 0]);
        let size = u32::from_le_bytes(e[8..12].try_into().unwrap()) as usize;
        assert_eq!(
            u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize,
            pos
        );
        folders::validate_png(&data.ico[pos..pos + size], dim).unwrap();
        pos += size;
    }
    assert_eq!(pos, data.ico.len());
    let mut bad = images().clone();
    bad["sizes"]["48"] = bad["sizes"]["32"].clone();
    assert!(Images::parse(&bad).is_err());
    bad["png1024"] = json!("data:image/png;base64,AAAA");
    assert!(Images::parse(&bad).is_err());
    let f = Fixture::new();
    for style in STYLES {
        folders::save_style(&f.store, style).unwrap();
        assert_eq!(folders::load_style(&f.store), style);
    }
    assert!(folders::save_style(&f.store, "../invalid").is_err());
    assert_eq!(folders::load_style(&f.store), "gingerbread");
}
#[test]
fn multi_select_reapply_restart_damaged_state_then_exact_restore() {
    let mut f = Fixture::new();
    let original = Some(STANDARD.encode([0, 124, 193, 0, 255, 9, 74]));
    f.disk.set(&f.paths[0], original.clone()).unwrap();
    assert_eq!(f.change("lights"), json!([{"ok":true},{"ok":true}]));
    let first = f.backup(0);
    let saved = fs::read(&first).unwrap();
    f.restart();
    assert_eq!(f.change("cabin"), json!([{"ok":true},{"ok":true}]));
    assert_eq!(f.backup(0), first);
    assert_eq!(fs::read(&first).unwrap(), saved);
    assert_ne!(f.disk.read(&f.paths[0]).unwrap(), original);
    assert_eq!(f.store.state.folders.len(), 2);
    fs::write(f.store.root.join("state.json"), b"{").unwrap();
    f.restart();
    assert_eq!(f.store.state.folders.len(), 2);
    assert_eq!(f.restore(0), json!({"ok":true}));
    assert_eq!(f.disk.read(&f.paths[0]).unwrap(), original);
    assert_eq!(f.store.state.folders.len(), 1);
    f.restart();
    assert_eq!(f.restore(1), json!({"ok":true}));
    assert_eq!(f.disk.read(&f.paths[1]).unwrap(), None);
    f.restart();
    assert!(f.store.state.folders.is_empty());
    assert_eq!(f.restore(1)["ok"], false);
    for p in f.paths {
        assert_eq!(fs::read_dir(p).unwrap().count(), 0);
    }
}
#[test]
fn partial_restore_keeps_failed_record_no_clear_without_backup_then_retry() {
    let mut f = Fixture::new();
    f.change("snowcap");
    let first = f.backup(0);
    let good = fs::read(&first).unwrap();
    fs::write(&first, b"{\"platform\":\"sandbox\"}").unwrap();
    let before = f.disk.read(&f.paths[0]).unwrap();
    let out = f
        .folders
        .request(&mut f.store, &f.disk, &json!({"op":"restoreAll"}))
        .unwrap();
    assert_eq!(
        out.as_array()
            .unwrap()
            .iter()
            .filter(|v| v["ok"] == true)
            .count(),
        1
    );
    assert!(!out.to_string().contains(f.paths[0].to_str().unwrap()));
    assert_eq!(f.disk.read(&f.paths[0]).unwrap(), before);
    f.restart();
    assert!(f.store.state.folders.contains_key(&f.paths[0]));
    assert!(!f.store.state.folders.contains_key(&f.paths[1]));
    fs::write(&first, &good).unwrap();
    assert_eq!(f.restore(0)["ok"], true);
    assert!(f.store.state.folders.is_empty());
}
#[test]
fn backup_and_index_failures_block_system_mutation() {
    for file in ["folder-icons-rust", "folder-index-rust.json", "state.json"] {
        let mut f = Fixture::new();
        fs::create_dir_all(&f.store.root).unwrap();
        let p = f.store.root.join(file);
        if file == "folder-icons-rust" {
            fs::write(p, b"unavailable").unwrap();
        } else {
            fs::create_dir(p).unwrap();
        }
        let result = f.change("evergreen");
        assert!(result.as_array().unwrap().iter().all(|v| v["ok"] == false));
        for dir in &f.paths {
            assert_eq!(f.disk.read(dir).unwrap(), None);
        }
        assert!(f.store.state.folders.is_empty());
    }
}
#[test]
fn grants_are_single_use_replaced_directories_and_user_edits_are_protected() {
    let mut f = Fixture::new();
    let grant = f.folders.authorize(&f.disk, &f.paths[..1]).unwrap();
    let mut request =
        json!({"op":"apply","styleId":"gift","paths":f.paths,"grant":grant,"images":images()});
    assert!(f.folders.request(&mut f.store, &f.disk, &request).is_err());
    request.as_object_mut().unwrap().remove("paths");
    assert!(f.folders.request(&mut f.store, &f.disk, &request).is_err());
    assert_eq!(f.change("gift")[0]["ok"], true);
    let moved = f.paths[0].with_file_name("moved");
    fs::rename(&f.paths[0], &moved).unwrap();
    fs::create_dir(&f.paths[0]).unwrap();
    f.disk.set(&f.paths[1], Some("manual".into())).unwrap();
    assert_eq!(f.restore(0)["ok"], false);
    assert_eq!(f.restore(1)["ok"], false);
    assert_eq!(f.disk.read(&f.paths[0]).unwrap(), None);
    assert_eq!(f.disk.read(&f.paths[1]).unwrap(), Some("manual".to_owned()));
    assert_eq!(f.store.state.folders.len(), 2);
    fs::rename(&f.paths[0], f.paths[0].with_file_name("replacement")).unwrap();
    assert_eq!(f.restore(0)["ok"], false);
    assert_eq!(f.store.state.folders.len(), 2);
    fs::rename(&moved, &f.paths[0]).unwrap();
    assert_eq!(f.restore(0)["ok"], true);
    assert_eq!(f.store.state.folders.len(), 1);
    assert_eq!(f.disk.read(&f.paths[0]).unwrap(), None);
}
#[test]
fn picker_rejects_file_symlink_and_nonfixture_locations() {
    let mut f = Fixture::new();
    let file = f.paths[0].join("text");
    fs::write(&file, b"no").unwrap();
    let outside = f.disk.root.join("not-granted");
    fs::create_dir(&outside).unwrap();
    let mut paths = vec![file, outside];
    #[cfg(unix)]
    {
        let link = f.paths[0].with_file_name("shortcut");
        std::os::unix::fs::symlink(&f.paths[0], &link).unwrap();
        paths.push(link);
    }
    #[cfg(windows)]
    paths.push(f.disk.root.join("folders"));
    let grant = f.folders.authorize(&f.disk, &paths).unwrap();
    let out = f
        .folders
        .request(
            &mut f.store,
            &f.disk,
            &json!({"op":"apply","grant":grant,"styleId":"candy","images":images()}),
        )
        .unwrap();
    assert!(out.as_array().unwrap().iter().all(|v| v["ok"] == false));
    assert!(f.store.state.folders.is_empty());
}

struct FaultDisk {
    base: Sandbox,
    writes: Cell<usize>,
    fail_backup: Cell<bool>,
    fail_after_write: Cell<bool>,
    data: RefCell<BTreeMap<PathBuf, Original>>,
}
impl IconOps for FaultDisk {
    fn identity(&self, p: &Path) -> io::Result<Identity> {
        self.base.identity(p)
    }
    fn snapshot(&self, p: &Path) -> io::Result<Original> {
        if self.fail_backup.get() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(self.data.borrow()[p].clone())
    }
    fn fingerprint(&self, p: &Path) -> io::Result<String> {
        Ok(folders::digest(&serde_json::to_vec(
            &self.data.borrow()[p],
        )?))
    }
    fn planned(&self, _: &Path, _: &Images, owned: &[Owned]) -> io::Result<Option<String>> {
        let bytes = folders::desktop_ini(&owned.last().unwrap().name)?;
        let plan = Original::Windows {
            ini: Some(STANDARD.encode(bytes)),
            ini_attrs: Some(6),
            dir_attrs: 17,
        };
        Ok(Some(folders::digest(&serde_json::to_vec(&plan)?)))
    }
    fn install(&self, p: &Path, _: &Images, owned: &[Owned]) -> io::Result<()> {
        self.writes.set(self.writes.get() + 1);
        let name = &owned.last().unwrap().name;
        let bytes = folders::desktop_ini(name)?;
        assert_eq!(&bytes[..2], &[255, 254]);
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|a| u16::from_le_bytes([a[0], a[1]]))
            .collect::<Vec<_>>();
        let text = String::from_utf16(&units).unwrap();
        assert!(text.contains(&format!("IconResource={name},0\r\n")));
        assert!(text.contains("[ViewState]\r\n"));
        self.data.borrow_mut().insert(
            p.to_owned(),
            Original::Windows {
                ini: Some(STANDARD.encode(bytes)),
                ini_attrs: Some(6),
                dir_attrs: 17,
            },
        );
        if self.fail_after_write.get() {
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }
    fn restore(&self, p: &Path, b: &Original, _: &[Owned]) -> io::Result<()> {
        if self.fail_after_write.get() {
            return Err(io::ErrorKind::ReadOnlyFilesystem.into());
        }
        self.data.borrow_mut().insert(p.to_owned(), b.clone());
        Ok(())
    }
}
#[test]
fn windows_ini_attributes_and_arbitrary_bytes_survive_partial_failure_and_restart() {
    let mut f = Fixture::new();
    let [a, b] = f.paths.clone();
    let originals = BTreeMap::from([
        (
            a.clone(),
            Original::Windows {
                ini: Some(STANDARD.encode([0, 255, 22, 13, 10, 4, 0, 222, 0])),
                ini_attrs: Some(0x27),
                dir_attrs: 0x11,
            },
        ),
        (
            b.clone(),
            Original::Windows {
                ini: None,
                ini_attrs: None,
                dir_attrs: 0x10,
            },
        ),
    ]);
    let disk = FaultDisk {
        base: Sandbox::new(f.disk.root.clone()),
        writes: Cell::new(0),
        fail_backup: Cell::new(true),
        fail_after_write: Cell::new(true),
        data: RefCell::new(originals.clone()),
    };
    let mut request = json!({"op":"apply","styleId":"frost","images":images()});
    request["grant"] = json!(f.folders.authorize(&disk, &f.paths));
    let result = f.folders.request(&mut f.store, &disk, &request).unwrap();
    assert_eq!(result[0]["ok"], false);
    assert_eq!(disk.writes.get(), 0);
    disk.fail_backup.set(false);
    request["grant"] = json!(f.folders.authorize(&disk, &f.paths));
    let out = f.folders.request(&mut f.store, &disk, &request).unwrap();
    assert_eq!(out[0]["ok"], false);
    assert_eq!(disk.writes.get(), 2);
    assert!(
        f.store
            .state
            .folders
            .values()
            .all(|row| row["pending"] == true)
    );
    f.restart();
    let restore = json!({"op":"restoreAll"});
    let out = f.folders.request(&mut f.store, &disk, &restore).unwrap();
    assert_eq!(out[0]["ok"], false);
    f.restart();
    assert_eq!(f.store.state.folders.len(), 2);
    disk.fail_after_write.set(false);
    let out = f.folders.request(&mut f.store, &disk, &restore).unwrap();
    assert_eq!(out, json!([{"ok":true},{"ok":true}]));
    assert_eq!(*disk.data.borrow(), originals);
    assert!(f.store.state.folders.is_empty());
    for invalid in [
        "../x.ico",
        ".xueqi-rust-1.ico\r\n[bad]",
        ".xueqi-rust-../../.ico",
        "../desktop.ini",
    ] {
        assert!(folders::desktop_ini(invalid).is_err());
    }
}

#[test]
fn concurrent_drop_batches_are_single_use_and_cannot_switch_directory_between_pick_and_apply() {
    let mut f = Fixture::new();
    let a = f.folders.authorize(&f.disk, &f.paths[..1]).unwrap();
    let b = f.folders.authorize(&f.disk, &f.paths[1..]).unwrap();
    let packet = |grant| json!({"op":"apply","styleId":"gift","grant":grant,"images":images()});
    assert_ne!(a, b);
    fs::rename(&f.paths[0], f.paths[0].with_file_name("moved-before-apply")).unwrap();
    fs::create_dir(&f.paths[0]).unwrap();
    let changed = f
        .folders
        .request(&mut f.store, &f.disk, &packet(a))
        .unwrap();
    assert_eq!(changed[0]["ok"], false);
    assert_eq!(f.disk.read(&f.paths[0]).unwrap(), None);
    assert_eq!(
        f.folders
            .request(&mut f.store, &f.disk, &packet(b))
            .unwrap()[0]["ok"],
        true
    );
    assert!(
        f.folders
            .request(&mut f.store, &f.disk, &packet(b))
            .is_err()
    );
    assert_eq!(f.store.state.folders.len(), 1);
    let outside = f.folders.authorize(&f.disk, &f.paths).unwrap();
    f.folders.forget(outside);
    let stale = f.folders.authorize(&f.disk, &f.paths).unwrap();
    f.folders.revoke();
    for id in [outside, stale] {
        assert!(
            f.folders
                .request(&mut f.store, &f.disk, &packet(id))
                .is_err()
        );
    }
    assert!(f.folders.authorize(&f.disk, &[]).is_none());
}

#[test]
fn valid_json_with_partial_index_and_foreign_records_recovers_only_our_own_grants() {
    let mut f = Fixture::new();
    f.change("gift");
    let state = f.store.root.join("state.json");
    let mut current: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    let entries = current["folders"].as_object_mut().unwrap();
    entries.remove(f.paths[0].to_str().unwrap());
    entries.get_mut(f.paths[1].to_str().unwrap()).unwrap()["backup"] = json!("../lost");
    entries.insert(
        "/foreign/folder".into(),
        json!({"backup":"/prior-app/icons/prior.png"}),
    );
    fs::write(&state, serde_json::to_vec(&current).unwrap()).unwrap();
    f.restart();
    assert_eq!(f.store.state.folders.len(), 2);
    assert!(!folders::list(&f.store).to_string().contains("foreign"));
    assert_eq!(f.restore(0)["ok"], true);
    f.restart();
    assert_eq!(f.store.state.folders.len(), 1);
    assert_eq!(f.restore(1)["ok"], true);
    f.restart();
    assert!(f.store.state.folders.is_empty());
}

#[test]
fn hardlinked_icons_and_profile_copies_are_not_read_or_changed() {
    let mut f = Fixture::new();
    let p = f.disk.system_file(&f.paths[0]).unwrap();
    let unrelated = f.disk.root.join("other-link.json");
    fs::write(&unrelated, b"\"unrelated\"").unwrap();
    fs::hard_link(&unrelated, &p).unwrap();
    assert!(folders::regular(&p).is_err());
    assert!(xueqi_rust::runtime::read_json(&p).is_null());
    let results = f.change("evergreen");
    assert_eq!(results[0]["ok"], false);
    assert_eq!(results[1]["ok"], true);
    assert_eq!(fs::read(&unrelated).unwrap(), b"\"unrelated\"");
    assert!(!f.store.state.folders.contains_key(&f.paths[0]));
    let backup = f.backup(1);
    fs::hard_link(&backup, f.disk.root.join("mirror.json")).unwrap();
    assert_eq!(f.restore(1)["ok"], false);
    assert!(f.store.state.folders.contains_key(&f.paths[1]));
}

struct Interrupted<'a> {
    base: &'a Sandbox,
    profile: PathBuf,
    predict: bool,
}
impl IconOps for Interrupted<'_> {
    fn identity(&self, p: &Path) -> io::Result<Identity> {
        self.base.identity(p)
    }
    fn snapshot(&self, p: &Path) -> io::Result<Original> {
        self.base.snapshot(p)
    }
    fn fingerprint(&self, p: &Path) -> io::Result<String> {
        self.base.fingerprint(p)
    }
    fn planned(&self, p: &Path, images: &Images, owned: &[Owned]) -> io::Result<Option<String>> {
        if self.predict {
            self.base.planned(p, images, owned)
        } else {
            Ok(None)
        }
    }
    fn install(&self, p: &Path, images: &Images, owned: &[Owned]) -> io::Result<()> {
        self.base.install(p, images, owned)?;
        let index = self.profile.join("folder-index-rust.json");
        fs::rename(&index, self.profile.join("before-interruption"))?;
        fs::create_dir(index)?;
        Ok(())
    }
    fn restore(&self, p: &Path, old: &Original, owned: &[Owned]) -> io::Result<()> {
        self.base.restore(p, old, owned)
    }
}
#[test]
fn post_install_interruption_requires_the_exact_intent_or_same_transaction_receipt() {
    for predict in [false, true] {
        let mut f = Fixture::new();
        let home = f.store.root.clone();
        let disk = Interrupted {
            base: &f.disk,
            profile: home.clone(),
            predict,
        };
        let original = Some(STANDARD.encode([4, 0, 6, 7, 8]));
        f.disk.set(&f.paths[0], original.clone()).unwrap();
        let grant = f.folders.authorize(&disk, &f.paths[..1]);
        let msg = json!({"op":"apply","styleId":"lights","grant":grant,"images":images()});
        let out = f.folders.request(&mut f.store, &disk, &msg).unwrap();
        assert_eq!(out[0]["ok"], false);
        let installed = f.disk.read(&f.paths[0]).unwrap();
        assert_ne!(installed, original);
        let index = home.join("folder-index-rust.json");
        fs::rename(&index, home.join("interrupted-directory")).unwrap();
        fs::rename(home.join("before-interruption"), index).unwrap();
        let checkpoint = f.backup(0).with_extension("receipt");
        let receipt = fs::read(&checkpoint).unwrap();
        fs::write(&checkpoint, b"another-transaction").unwrap();
        f.restart();
        assert_eq!(f.store.state.folders[&f.paths[0]]["pending"], true);
        f.disk.set(&f.paths[0], Some("unrelated".into())).unwrap();
        assert_eq!(f.restore(0)["ok"], false);
        f.disk.set(&f.paths[0], installed).unwrap();
        if !predict {
            assert_eq!(f.restore(0)["ok"], false);
            fs::write(&checkpoint, receipt).unwrap();
            f.restart();
        }
        assert_eq!(f.restore(0)["ok"], true);
        assert_eq!(f.disk.read(&f.paths[0]).unwrap(), original);
        assert!(f.store.state.folders.is_empty());
    }
}

fn forget_request(f: &Fixture, index: usize) -> Value {
    let items = folders::list(&f.store);
    let item = items
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["path"] == json!(f.paths[index]))
        .unwrap();
    assert_eq!(item["exists"], false);
    assert_eq!(item["forgetKey"].as_str().unwrap().len(), 64);
    json!({"op":"forgetMissing","path":f.paths[index],"forgetKey":item["forgetKey"]})
}
#[test]
fn missing_batch_retains_backup_then_retries_after_rename_or_remount() {
    for whole_volume in [false, true] {
        let mut f = Fixture::new();
        let original = Some("prior-icon".to_owned());
        f.disk.set(&f.paths[0], original.clone()).unwrap();
        f.change("gift");
        let bytes = fs::read(f.backup(0)).unwrap();
        let vanished = if whole_volume {
            f.paths[0].parent().unwrap().to_owned()
        } else {
            f.paths[0].clone()
        };
        let moved = vanished.with_file_name("temporarily-missing");
        fs::rename(&vanished, &moved).unwrap();
        f.restart();
        let batch = f
            .folders
            .request(&mut f.store, &f.disk, &json!({"op":"restoreAll"}))
            .unwrap();
        let failed: Vec<_> = batch
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["ok"] == false)
            .collect();
        assert_eq!(failed.len(), if whole_volume { 2 } else { 1 });
        assert!(
            failed
                .iter()
                .all(|v| v["error"].as_str().unwrap().contains("重新连接"))
        );
        assert!(!batch.to_string().contains("temporarily-missing"));
        f.restart();
        assert_eq!(f.store.state.folders.len(), failed.len());
        assert_eq!(fs::read(f.backup(0)).unwrap(), bytes);
        assert_eq!(f.restore(0)["ok"], false);
        let stale = forget_request(&f, 0);
        fs::rename(&moved, &vanished).unwrap();
        let changed = f.disk.read(&f.paths[0]).unwrap();
        assert_ne!(changed, original);
        let denied = f.folders.request(&mut f.store, &f.disk, &stale).unwrap();
        assert_eq!(denied["ok"], false);
        assert_eq!(f.disk.read(&f.paths[0]).unwrap(), changed);
        let result = f
            .folders
            .request(&mut f.store, &f.disk, &json!({"op":"restoreAll"}))
            .unwrap();
        assert!(result.as_array().unwrap().iter().all(|v| v["ok"] == true));
        assert_eq!(f.disk.read(&f.paths[0]).unwrap(), original);
        assert_eq!(f.disk.read(&f.paths[1]).unwrap(), None);
        f.restart();
        assert!(f.store.state.folders.is_empty());
    }
}
#[test]
fn explicit_forget_only_accepts_the_same_still_missing_record() {
    let mut f = Fixture::new();
    f.change("lights");
    let moved = f.paths[0].with_file_name("renamed");
    fs::rename(&f.paths[0], &moved).unwrap();
    let request = forget_request(&f, 0);
    fs::create_dir(&f.paths[0]).unwrap();
    f.disk.set(&f.paths[0], Some("replacement".into())).unwrap();
    assert_eq!(
        f.folders.request(&mut f.store, &f.disk, &request).unwrap()["ok"],
        false
    );
    assert_eq!(f.restore(0)["ok"], false);
    assert_eq!(f.disk.read(&f.paths[0]).unwrap().unwrap(), "replacement");
    fs::rename(&f.paths[0], f.paths[0].with_file_name("other")).unwrap();
    fs::rename(&moved, &f.paths[0]).unwrap();
    f.change("frost");
    fs::rename(&f.paths[0], &moved).unwrap();
    assert_eq!(
        f.folders.request(&mut f.store, &f.disk, &request).unwrap()["ok"],
        false
    );
    let backup = f.backup(0);
    let expected = f.disk.read(&moved).unwrap();
    let fresh = forget_request(&f, 0);
    assert_eq!(
        f.folders.request(&mut f.store, &f.disk, &fresh).unwrap()["ok"],
        true
    );
    f.restart();
    assert!(backup.is_file());
    assert_eq!(f.store.state.folders.len(), 1);
    assert_eq!(f.disk.read(&moved).unwrap(), expected);
    assert_eq!(
        f.folders.request(&mut f.store, &f.disk, &fresh).unwrap()["ok"],
        false
    );
    assert_eq!(f.restore(1)["ok"], true);
}

/// 模拟不可预测编码的系统写入。可分别在 setIcon 成功、首次回读前和失败回读时插入变化。
struct NoReceipt<'a> {
    disk: &'a Sandbox,
    poison: Cell<bool>,
    fail_install: bool,
    other: bool,
}
impl IconOps for NoReceipt<'_> {
    fn identity(&self, path: &Path) -> io::Result<Identity> {
        self.disk.identity(path)
    }
    fn snapshot(&self, path: &Path) -> io::Result<Original> {
        self.disk.snapshot(path)
    }
    fn fingerprint(&self, path: &Path) -> io::Result<String> {
        if self.poison.replace(false) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.disk.fingerprint(path)
    }
    fn install(&self, path: &Path, images: &Images, owned: &[Owned]) -> io::Result<()> {
        self.disk.install(path, images, owned)?;
        if self.other {
            self.disk.set(path, Some("user-new-art".into()))?;
        }
        if self.fail_install {
            return Err(io::ErrorKind::StorageFull.into());
        }
        self.poison.set(true);
        Ok(())
    }
    fn restore(&self, path: &Path, _: &Original, _: &[Owned]) -> io::Result<()> {
        self.disk
            .set(path, Some("external-during-restore".into()))?;
        Err(io::ErrorKind::Interrupted.into())
    }
}

#[test]
fn before_receipt_crash_and_failed_write_never_authorize_an_unknown_icon() {
    for (failure, external) in [(false, false), (false, true), (true, true)] {
        let mut f = Fixture::new();
        let dir = f.paths[0].clone();
        let original = Some(STANDARD.encode([2, 3, 4]));
        f.disk.set(&dir, original.clone()).unwrap();
        let disk = NoReceipt {
            disk: &f.disk,
            poison: Cell::new(false),
            fail_install: failure,
            other: external,
        };
        let grant = f.folders.authorize(&disk, &f.paths[..1]);
        let result = f
            .folders
            .request(
                &mut f.store,
                &disk,
                &json!({"op":"apply","styleId":"lights","grant":grant,"images":images()}),
            )
            .unwrap();
        assert_eq!(result[0]["ok"], false);
        let backup = f.backup(0);
        assert!(backup.is_file());
        assert!(!backup.with_extension("receipt").exists());
        let unknown = f.disk.read(&dir).unwrap();
        assert_ne!(unknown, original);
        f.restart();
        assert_eq!(f.store.state.folders[&dir]["pending"], true);
        assert_eq!(f.restore(0)["ok"], false);
        assert_eq!(f.disk.read(&dir).unwrap(), unknown);
        assert!(f.store.state.folders.contains_key(&dir));
        // 即使凭据缺失，原件已由用户安全放回时可结清索引，不必再调用写图 API。
        f.disk.set(&dir, original.clone()).unwrap();
        assert_eq!(f.restore(0)["ok"], true);
        assert_eq!(f.disk.read(&dir).unwrap(), original);
        assert!(!f.store.state.folders.contains_key(&dir));
    }
}

#[test]
fn interrupted_restore_cannot_turn_an_unrelated_edit_into_an_accepted_receipt() {
    let mut f = Fixture::new();
    assert_eq!(f.change("gift")[0]["ok"], true);
    let dir = f.paths[0].clone();
    let installed = f.disk.read(&dir).unwrap();
    let receipt = f.backup(0).with_extension("receipt");
    let before = fs::read(&receipt).unwrap();
    let disk = NoReceipt {
        disk: &f.disk,
        poison: Cell::new(false),
        fail_install: false,
        other: true,
    };
    let result = f
        .folders
        .request(&mut f.store, &disk, &json!({"op":"restore","path":dir}))
        .unwrap();
    assert_eq!(result["ok"], false);
    assert_eq!(fs::read(&receipt).unwrap(), before);
    f.restart();
    assert_eq!(f.restore(0)["ok"], false);
    assert_eq!(
        f.disk.read(&dir).unwrap().as_deref(),
        Some("external-during-restore")
    );
    f.disk.set(&dir, installed).unwrap();
    assert_eq!(f.restore(0)["ok"], true);
}

#[test]
fn scripted_drop_may_only_create_one_real_child_in_its_own_lab() {
    let root = fresh("safe-drops");
    let sandbox = Sandbox::new(root.clone());
    let child = sandbox.fixture_folder("新雪").unwrap();
    assert_eq!(child, root.join("folders/新雪"));
    assert_eq!(sandbox.fixture_folder("新雪").unwrap(), child);
    for part in [
        "", ".", "..", "../x", ".other", "a/b", "a\\b", "a:b", "one.", "other ", "\0abc",
    ] {
        assert!(sandbox.fixture_folder(part).is_err(), "{part:?}");
    }
    #[cfg(unix)]
    {
        let external = fresh("drop-unrelated");
        let attacked = fresh("drop-host");
        let test = Sandbox::new(attacked.clone());
        std::os::unix::fs::symlink(&external, attacked.join("folders")).unwrap();
        assert!(test.fixture_folder("escaped").is_err());
        std::os::unix::fs::symlink(&external, root.join("simulated-icons")).unwrap();
        assert!(sandbox.system_file(&child).is_err());
        assert!(fs::read_dir(&external).unwrap().next().is_none());
    }
}
