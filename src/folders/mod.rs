//! 图标替换事务在主控制器内串行化。首份备份、待处理记录都同步落盘后才允许系统改图。
//! 恢复前重验目录身份、备份摘要与现有图标。未验证的旧路径不能发起任何修改。
use crate::{
    profile::wall_ms,
    runtime::{Store, atomic_write},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Cursor, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

#[cfg(target_os = "macos")]
mod mac;
pub mod sandbox;
#[cfg(windows)]
mod win;
#[cfg(any(windows, test))]
mod win_policy;
pub const STYLES: [&str; 8] = [
    "snowcap",
    "lights",
    "gift",
    "cabin",
    "frost",
    "evergreen",
    "candy",
    "gingerbread",
];
pub const SIZES: [u32; 4] = [256, 48, 32, 16];
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn changed() -> io::Error {
    io::ErrorKind::AlreadyExists.into()
}
pub fn regular(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !meta.is_symlink() && meta.len() <= 32 * 1024 * 1024 => {
            // 图标、原件、ini 及恢复记录都不能通过硬链接越过被选择的目录。
            #[cfg(unix)]
            if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
                return Err(invalid());
            }
            #[cfg(windows)]
            win::single_file(path)?;
            Ok(true)
        }
        Ok(_) => Err(invalid()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
pub fn decode(value: &str) -> io::Result<Vec<u8>> {
    STANDARD.decode(value).map_err(|_| invalid())
}
pub fn validate_png(bytes: &[u8], size: u32) -> io::Result<()> {
    if bytes.len() > 8 * 1024 * 1024 || bytes.len() < 33 {
        return Err(invalid());
    }
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_limits(png::Limits {
        bytes: 16 * 1024 * 1024,
    });
    let mut reader = decoder.read_info().map_err(|_| invalid())?;
    if reader.info().width != size || reader.info().height != size {
        return Err(invalid());
    }
    let len = reader.output_buffer_size().ok_or_else(invalid)?;
    let mut buf = vec![0; len];
    reader.next_frame(&mut buf).map_err(|_| invalid())?;
    reader.finish().map_err(|_| invalid())?;
    Ok(())
}
#[derive(Debug, Clone)]
pub struct Images {
    pub png: Vec<u8>,
    pub ico: Vec<u8>,
}
impl Images {
    pub fn parse(images: &Value) -> io::Result<Self> {
        let decode_png = |url: &Value, size| -> io::Result<Vec<u8>> {
            let value = url
                .as_str()
                .and_then(|v| v.strip_prefix("data:image/png;base64,"))
                .ok_or_else(invalid)?;
            let bytes = decode(value)?;
            validate_png(&bytes, size)?;
            Ok(bytes)
        };
        let png = decode_png(&images["png1024"], 1024)?;
        let mut sizes = vec![];
        for size in SIZES {
            sizes.push(decode_png(&images["sizes"][size.to_string()], size)?)
        }
        Ok(Self {
            png,
            ico: ico(&sizes)?,
        })
    }
}
pub fn ico(images: &[Vec<u8>]) -> io::Result<Vec<u8>> {
    if images.len() != SIZES.len() {
        return Err(invalid());
    }
    let mut out = vec![0, 0, 1, 0, 4, 0];
    let mut offset = 6 + 16 * images.len() as u32;
    for (png, size) in images.iter().zip(SIZES) {
        if png.len() < 24 || png[16..20] != size.to_be_bytes() || png[20..24] != size.to_be_bytes()
        {
            return Err(invalid());
        }
        out.extend_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for png in images {
        out.extend_from_slice(png)
    }
    Ok(out)
}
pub fn desktop_ini(name: &str) -> io::Result<Vec<u8>> {
    if !owned_name(name) {
        return Err(invalid());
    }
    let body = format!(
        "[.ShellClassInfo]\r\nIconResource={name},0\r\nIconFile={name}\r\nIconIndex=0\r\n[ViewState]\r\nMode=\r\nVid=\r\nFolderType=Generic\r\n"
    );
    Ok(std::iter::once(0xfeff_u16)
        .chain(body.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect())
}
pub fn owned_name(name: &str) -> bool {
    name.strip_prefix(".xueqi-rust-")
        .and_then(|s| s.strip_suffix(".ico"))
        .is_some_and(|s| {
            !s.is_empty() && s.len() <= 80 && s.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        })
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub volume: u64,
    pub file: u64,
    #[cfg(windows)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extended: Option<(u64, [u8; 16])>,
}
#[cfg(target_os = "macos")]
pub(crate) fn hold_workspace(dir: &Path, profile: &Path) -> io::Result<(Identity, Vec<fs::File>)> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let identity = mac::identity(dir)?;
    // 目录句柄在改名后仍指向原目录，不能只凭句柄判断当前路径是否安全。
    let file = fs::File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(dir)?;
    let meta = file.metadata()?;
    if identity.volume != meta.dev() || identity.file != meta.ino() {
        return Err(invalid());
    }
    for parent in profile.ancestors().filter(|p| p.parent().is_some()) {
        if mac::identity(parent)? == identity {
            return Err(invalid());
        }
    }
    if mac::identity(dir)? != identity {
        return Err(invalid());
    }
    Ok((identity, vec![file]))
}
#[cfg(windows)]
pub(crate) fn hold_workspace(dir: &Path, profile: &Path) -> io::Result<(Identity, Vec<fs::File>)> {
    let handles = win::hold(dir)?;
    let identity = win::identity(dir)?;
    // 通过身份比较覆盖大小写、短文件名和路径别名，配置目录不能位于可写根下。
    for parent in profile.ancestors().filter(|p| p.parent().is_some()) {
        if win::identity(parent)? == identity {
            return Err(invalid());
        }
    }
    Ok((identity, handles))
}
impl Identity {
    fn matches(&self, original: &Self) -> bool {
        if self.file != original.file || self.volume != original.volume {
            return false;
        }
        #[cfg(windows)]
        if self.extended != original.extended {
            // 仅当卷上的完整 ID 确实是旧 NTFS 64 位 ID 的零扩展，才兼容早期记录。
            return original.extended.is_none()
                && self
                    .extended
                    .is_some_and(|(_, id)| u128::from_le_bytes(id) == original.file as u128);
        }
        true
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacIcon {
    pub png: String,
    pub data: String,
    pub resource: Option<String>,
    pub finder: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "platform", rename_all = "lowercase")]
pub enum Original {
    Mac {
        icon: Option<MacIcon>,
        finder: Option<String>,
    },
    Windows {
        ini: Option<String>,
        ini_attrs: Option<u32>,
        dir_attrs: u32,
    },
    Sandbox {
        image: Option<String>,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Backup {
    identity: Identity,
    original: Original,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Owned {
    pub name: String,
    pub sha256: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    backup: String,
    style_id: String,
    applied_at: u64,
    expected: String,
    original: String,
    owned: Vec<Owned>,
    pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    planned: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    checkpoints: Vec<String>,
}
pub trait IconOps {
    fn identity(&self, dir: &Path) -> io::Result<Identity>;
    fn snapshot(&self, dir: &Path) -> io::Result<Original>;
    fn fingerprint(&self, dir: &Path) -> io::Result<String>;
    /// 已知写入结果的平台在调用系统之前记录目标摘要。NSWorkspace 的编码结果只能回读。
    fn planned(
        &self,
        _dir: &Path,
        _images: &Images,
        _owned: &[Owned],
    ) -> io::Result<Option<String>> {
        Ok(None)
    }
    /// Windows 的写入意图只比较可写属性。历史凭据与原件仍绑定完整字节和原始属性。
    fn intent_hash(&self, _dir: &Path, fingerprint: &str) -> io::Result<String> {
        Ok(fingerprint.into())
    }
    fn checkpoints(
        &self,
        _dir: &Path,
        _restore: Option<&Original>,
        _owned: &[Owned],
    ) -> io::Result<Vec<String>> {
        Ok(vec![])
    }
    fn restored(&self, dir: &Path, _backup: &Original, expected: &str) -> io::Result<bool> {
        Ok(self.fingerprint(dir)? == expected)
    }
    fn install(&self, dir: &Path, images: &Images, owned: &[Owned]) -> io::Result<()>;
    fn restore(&self, dir: &Path, backup: &Original, owned: &[Owned]) -> io::Result<()>;
}
fn check_dir(dir: &Path) -> io::Result<()> {
    if !dir.is_absolute()
        || dir.parent().is_none()
        || dir
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(invalid());
    }
    #[cfg(windows)]
    {
        win::identity(dir)?;
    }
    #[cfg(unix)]
    {
        let meta = fs::symlink_metadata(dir)?;
        if meta.is_symlink() || fs::canonicalize(dir)? != dir {
            return Err(invalid());
        }
        if !meta.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
    }
    Ok(())
}
fn vault(store: &Store) -> io::Result<PathBuf> {
    let base = store.root.join("folder-icons-rust");
    if base.is_symlink() {
        return Err(invalid());
    }
    fs::create_dir_all(&base)?;
    Ok(base)
}
fn persist_backup(store: &Store, backup: &Backup) -> io::Result<String> {
    let bytes = serde_json::to_vec(backup)?;
    let key = digest(&bytes);
    let path = vault(store)?.join(format!("{key}.json"));
    if !regular(&path)? {
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut f = options.open(&path)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    if !regular(&path)? || fs::read(path)? != bytes {
        return Err(invalid());
    }
    Ok(key)
}
fn backup(store: &Store, record: &Record) -> io::Result<Backup> {
    let hash = &record.backup;
    if hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        || record.owned.iter().any(|item| !owned_name(&item.name))
    {
        return Err(invalid());
    }
    let path = vault(store)?.join(format!("{hash}.json"));
    if !regular(&path)? {
        return Err(invalid());
    }
    let bytes = fs::read(path)?;
    if digest(&bytes) != *hash {
        return Err(invalid());
    }
    Ok(serde_json::from_slice(&bytes)?)
}
fn checksum(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
/// 仅接受本程序的记录结构。旧版绝对备份路径不进入菜单，也不触发存在性检查。
pub(crate) fn recover_index(entries: &mut BTreeMap<PathBuf, Value>, journal: Value) {
    let valid = |dir: &Path, item: &Value| {
        dir.is_absolute()
            && dir.parent().is_some()
            && !dir
                .components()
                .any(|p| matches!(p, std::path::Component::ParentDir))
            && serde_json::from_value::<Record>(item.clone()).is_ok_and(|r| {
                STYLES.contains(&r.style_id.as_str())
                    && checksum(&r.backup)
                    && checksum(&r.expected)
                    && checksum(&r.original)
                    && r.planned.as_deref().is_none_or(checksum)
                    && r.checkpoints.len() <= 4
                    && r.checkpoints.iter().all(|v| checksum(v))
                    && !r.owned.is_empty()
                    && r.owned
                        .iter()
                        .all(|v| owned_name(&v.name) && checksum(&v.sha256))
            })
    };
    entries.retain(|p, v| valid(p, v));
    if let Some(index) = journal.as_object() {
        for (path, item) in index {
            let dir = PathBuf::from(path);
            if valid(&dir, item) {
                entries.entry(dir).or_insert_with(|| item.clone());
            }
        }
    }
}
fn record(store: &Store, dir: &Path) -> io::Result<Record> {
    let raw = store.state.folders.get(dir).ok_or_else(invalid)?;
    serde_json::from_value(raw.clone()).map_err(|_| invalid())
}
fn save(store: &mut Store, dir: &Path, record: Option<&Record>) -> io::Result<()> {
    let old = store.state.folders.get(dir).cloned();
    if let Some(v) = record {
        store
            .state
            .folders
            .insert(dir.to_owned(), serde_json::to_value(v)?);
    } else {
        store.state.folders.remove(dir);
    }
    let persist = store.flush_state().and_then(|()| {
        atomic_write(
            &store.root.join("folder-index-rust.json"),
            &serde_json::to_vec(&store.state.folders)?,
        )
    });
    if let Err(e) = persist {
        if let Some(v) = old {
            store.state.folders.insert(dir.to_owned(), v);
        } else {
            store.state.folders.remove(dir);
        }
        // 备份索引未能持久化时不得发起后续系统写入。尽力使主记录也回到旧状态。
        let _ = store.flush_state();
        return Err(e);
    }
    Ok(())
}
// 系统写入后的结果先落独立凭据。若进程停在最终索引提交前，只认可仍在进行的同一笔事务。
fn receipt_path(store: &Store, rec: &Record) -> io::Result<PathBuf> {
    if !checksum(&rec.backup) {
        return Err(invalid());
    }
    Ok(vault(store)?.join(format!("{}.receipt", rec.backup)))
}
fn receipt(store: &Store, rec: &Record, value: &str) -> io::Result<()> {
    let transaction = digest(&serde_json::to_vec(rec)?);
    atomic_write(
        &receipt_path(store, rec)?,
        format!("{transaction} {value}").as_bytes(),
    )
}
fn received(store: &Store, rec: &Record, value: &str) -> io::Result<bool> {
    let path = receipt_path(store, rec)?;
    if !regular(&path)? {
        return Ok(false);
    }
    let transaction = digest(&serde_json::to_vec(rec)?);
    Ok(fs::read(path)? == format!("{transaction} {value}").as_bytes())
}
fn verify(
    store: &Store,
    sys: &dyn IconOps,
    dir: &Path,
    r: &Record,
    b: &Backup,
) -> io::Result<String> {
    check_dir(dir)?;
    if !sys.identity(dir)?.matches(&b.identity) {
        return Err(changed());
    }
    let current = sys.fingerprint(dir)?;
    if current != r.expected && current != r.original {
        if !r.pending {
            return Err(changed());
        }
        let intent = sys.intent_hash(dir, &current)?;
        if r.planned.as_ref() != Some(&intent)
            && !r.checkpoints.contains(&intent)
            && !received(store, r, &current)?
        {
            // 非确定性平台在写后崩溃而又没有凭据时，无法区分系统重编码与用户后来更换。
            // 不追认未知的当前图标，也不把它写进下一笔覆盖授权。
            return Err(changed());
        }
    }
    Ok(current)
}
fn apply(
    store: &mut Store,
    sys: &dyn IconOps,
    dir: &Path,
    selected: &Identity,
    style: &str,
    images: &Images,
) -> io::Result<()> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    if !STYLES.contains(&style) {
        return Err(invalid());
    }
    #[cfg(windows)]
    let _handles = win::hold(dir)?;
    check_dir(dir)?;
    if sys.identity(dir)? != *selected {
        return Err(changed());
    }
    let mut rec = if store.state.folders.contains_key(dir) {
        record(store, dir)?
    } else {
        let identity = selected.clone();
        let before = sys.fingerprint(dir)?;
        let original = sys.snapshot(dir)?;
        if sys.identity(dir)? != identity || sys.fingerprint(dir)? != before {
            return Err(changed());
        }
        let hash = persist_backup(store, &Backup { identity, original })?;
        Record {
            backup: hash,
            original: before.clone(),
            expected: before,
            applied_at: 0,
            style_id: style.into(),
            owned: vec![],
            pending: false,
            planned: None,
            checkpoints: vec![],
        }
    };
    let original = backup(store, &rec)?;
    rec.expected = verify(store, sys, dir, &rec, &original)?;
    rec.style_id = style.into();
    rec.applied_at = wall_ms();
    rec.pending = true;
    let name = format!(
        ".xueqi-rust-{}-{}-{}.ico",
        rec.applied_at,
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    );
    rec.owned.push(Owned {
        name,
        sha256: digest(&images.ico),
    });
    rec.planned = sys.planned(dir, images, &rec.owned)?;
    rec.checkpoints = sys.checkpoints(dir, None, &rec.owned)?;
    save(store, dir, Some(&rec))?;
    if verify(store, sys, dir, &rec, &original)? != rec.expected {
        return Err(changed());
    }
    // 系统报告失败时保留写前记录和有限的中间状态，绝不为失败后的未知内容签发凭据。
    sys.install(dir, images, &rec.owned)?;
    if !sys.identity(dir)?.matches(&original.identity) {
        return Err(changed());
    }
    let after = sys.fingerprint(dir)?;
    if let Some(plan) = &rec.planned
        && *plan != sys.intent_hash(dir, &after)?
    {
        return Err(changed());
    }
    if sys.fingerprint(dir)? != after || !sys.identity(dir)?.matches(&original.identity) {
        return Err(changed());
    }
    // 若凭据写入失败，仍优先尝试同时完成主记录和索引。
    let _ = receipt(store, &rec, &after);
    rec.expected = after;
    rec.planned = None;
    rec.checkpoints.clear();
    rec.pending = false;
    if rec.owned.len() > 1 {
        rec.owned = rec.owned.split_off(rec.owned.len() - 1)
    }
    save(store, dir, Some(&rec))
}
fn restore(store: &mut Store, sys: &dyn IconOps, dir: &Path) -> io::Result<()> {
    let mut rec = record(store, dir)?;
    #[cfg(windows)]
    let _handles = win::hold(dir)?;
    // 脱机、改名或移动均不等于还原成功。只有明确点击「移除记录」才能放弃重试。
    check_dir(dir)?;
    let original = backup(store, &rec)?;
    rec.expected = verify(store, sys, dir, &rec, &original)?;
    // Apple 与沙箱没有单独待回收的 ICO。若原件已在，结束未完成的索引提交，不二次写图。
    if rec.expected == rec.original && !matches!(original.original, Original::Windows { .. }) {
        return save(store, dir, None);
    }
    rec.pending = true;
    rec.planned = None;
    rec.checkpoints = sys.checkpoints(dir, Some(&original.original), &rec.owned)?;
    save(store, dir, Some(&rec))?;
    if verify(store, sys, dir, &rec, &original)? != rec.expected {
        return Err(changed());
    }
    sys.restore(dir, &original.original, &rec.owned)?;
    if !sys.identity(dir)?.matches(&original.identity)
        || !sys.restored(dir, &original.original, &rec.original)?
    {
        return Err(changed());
    }
    save(store, dir, None)
}
fn missing(dir: &Path) -> bool {
    #[cfg(windows)]
    let status = win::identity(dir);
    #[cfg(unix)]
    let status = fs::symlink_metadata(dir);
    status.is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}
fn forget_missing(store: &mut Store, dir: &Path, key: &str) -> io::Result<()> {
    let entry = store.state.folders.get(dir).ok_or_else(invalid)?;
    // 不接受过期列表的移除请求。即使原路径重连的是另一个目录，也不能改它或丢掉原备份。
    if digest(&serde_json::to_vec(entry)?) != key || !missing(dir) {
        return Err(changed());
    }
    save(store, dir, None)
}
fn error_text(error: &io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "没有权限修改这个文件夹。",
        io::ErrorKind::NotFound => "找不到文件夹，请移回原处或重新连接磁盘后重试。",
        io::ErrorKind::NotADirectory => "请选择文件夹。",
        io::ErrorKind::StorageFull => "磁盘空间不足。",
        io::ErrorKind::ReadOnlyFilesystem => "文件夹所在磁盘为只读。",
        io::ErrorKind::AlreadyExists => "文件夹或图标已在外部变化，已保留原备份。",
        io::ErrorKind::InvalidData => "图标、目录或备份无法通过校验，未清除原图标。",
        _ => "请检查文件夹是否可用，然后重试。",
    }
}
fn answer(r: io::Result<()>) -> Value {
    match r {
        Ok(()) => json!({"ok":true}),
        Err(e) => json!({"ok":false,"error":error_text(&e)}),
    }
}
pub fn list(store: &Store) -> Value {
    let mut items = store
        .state
        .folders
        .iter()
        .map(|(dir, r)| {
            let absent = missing(dir);
            let forget_key = absent.then(|| digest(r.to_string().as_bytes()));
            json!({
                "path":dir,"name":dir.file_name().and_then(|n|n.to_str()).unwrap_or_default(),
                "styleId":r["styleId"],"appliedAt":r["appliedAt"],"exists":!absent,
                "pending":r["pending"],"forgetKey":forget_key
            })
        })
        .collect::<Vec<_>>();
    items.sort_by_key(|a| std::cmp::Reverse(a["appliedAt"].as_u64()));
    Value::Array(items)
}
struct Selected {
    path: PathBuf,
    identity: io::Result<Identity>,
}
#[derive(Default)]
pub struct Folders {
    grants: BTreeMap<u64, Vec<Selected>>,
    next: u64,
}
impl Folders {
    /// 文件选择和系统拖放是唯一的授权来源。路径留在原生层，每批只消费一次。
    pub fn authorize(&mut self, sys: &dyn IconOps, paths: &[PathBuf]) -> Option<u64> {
        if paths.is_empty() {
            return None;
        }
        self.next += 1;
        let selected = paths
            .iter()
            .map(|p| Selected {
                path: p.clone(),
                identity: sys.identity(p),
            })
            .collect();
        self.grants.insert(self.next, selected);
        Some(self.next)
    }
    pub fn forget(&mut self, grant: u64) {
        self.grants.remove(&grant);
    }
    pub fn revoke(&mut self) {
        self.grants.clear();
    }
    pub fn request(
        &mut self,
        store: &mut Store,
        sys: &dyn IconOps,
        msg: &Value,
    ) -> io::Result<Value> {
        match msg["op"].as_str() {
            Some("list") => Ok(list(store)),
            Some("apply") => {
                let grant = msg["grant"].as_u64().ok_or_else(invalid)?;
                let selected = self.grants.remove(&grant).ok_or_else(invalid)?;
                let style = msg["styleId"].as_str().ok_or_else(invalid)?;
                // 页面不能补入、替换或复用目录。每个授权都绑定选择瞬间的卷和目录 ID。
                if msg.get("paths").is_some() || !STYLES.contains(&style) {
                    return Err(invalid());
                }
                let images = Images::parse(&msg["images"])?;
                Ok(Value::Array(
                    selected
                        .into_iter()
                        .map(|item| {
                            answer(item.identity.and_then(|identity| {
                                apply(store, sys, &item.path, &identity, style, &images)
                            }))
                        })
                        .collect(),
                ))
            }
            Some("restore") => {
                let path: PathBuf = serde_json::from_value(msg["path"].clone())?;
                Ok(answer(restore(store, sys, &path)))
            }
            Some("forgetMissing") => {
                let path: PathBuf = serde_json::from_value(msg["path"].clone())?;
                let key = msg["forgetKey"].as_str().ok_or_else(invalid)?;
                Ok(answer(forget_missing(store, &path, key)))
            }
            Some("restoreAll") => {
                let keys: Vec<_> = store.state.folders.keys().cloned().collect();
                Ok(Value::Array(
                    keys.into_iter()
                        .map(|p| answer(restore(store, sys, &p)))
                        .collect(),
                ))
            }
            _ => Err(invalid()),
        }
    }
}
pub fn save_style(store: &Store, style: &str) -> io::Result<()> {
    if !STYLES.contains(&style) {
        return Err(invalid());
    }
    atomic_write(&store.root.join("folder-style"), style.as_bytes())
}
pub fn load_style(store: &Store) -> String {
    let path = store.root.join("folder-style");
    if !regular(&path).unwrap_or(false) {
        return STYLES[0].into();
    }
    fs::read_to_string(path)
        .ok()
        .filter(|s| STYLES.contains(&s.as_str()))
        .unwrap_or_else(|| STYLES[0].into())
}
