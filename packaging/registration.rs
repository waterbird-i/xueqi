//! 当前用户的单个卸载项。注册值只用于比对，不会成为程序路径或执行参数。
use super::*;
#[path = "../src/platform/windows/user_key.rs"]
pub(super) mod user_key;
use user_key::{Key, Value};
const KEY: &str = "io.github.waterbird-i.xueqi.rust";
const UNINSTALL: &str = "Uninstall";
const PROOF: &str = "XueqiRustProof";
const LEGACY_VERSIONS: [&str; 4] = ["0.3.0", "0.3.1", "0.3.2", "0.3.3"];
const NAMES: [&str; 8] = [
    "DisplayName",
    "DisplayVersion",
    "DisplayIcon",
    "InstallLocation",
    "UninstallString",
    "NoModify",
    "NoRepair",
    PROOF,
];
fn sz(s: impl AsRef<OsStr>) -> Value {
    Value(
        REG_SZ,
        wide(s).into_iter().flat_map(u16::to_le_bytes).collect(),
    )
}
fn fields(root: &Path, proof: &Proof) -> io::Result<[Value; 8]> {
    let uninstall = root.join(install::REMOVE);
    let cmd = format!("\"{}\"", uninstall.to_str().ok_or_else(denied)?);
    let one = Value(REG_DWORD, 1u32.to_le_bytes().to_vec());
    let link = proof.link();
    let version = match (link, proof.legacy_version) {
        (install::LEGACY_LINK, Some(v)) if LEGACY_VERSIONS.contains(&v) => v,
        (install::LINK, None) => env!("CARGO_PKG_VERSION"),
        _ => return Err(denied()),
    };
    Ok([
        sz(link.trim_end_matches(".lnk")),
        sz(version),
        sz(root.join(EXE)),
        sz(root),
        sz(cmd),
        one.clone(),
        one,
        Value(REG_BINARY, serde_json::to_vec(proof)?),
    ])
}
fn existing(write: bool) -> io::Result<Option<Key>> {
    let Some(parent) = Key::branch(UNINSTALL, 0, false)? else {
        return Ok(None);
    };
    let key = parent.child(KEY, if write { KEY_SET_VALUE } else { 0 })?;
    if let Some(k) = &key {
        current_user(k.0, SE_REGISTRY_KEY)?;
    }
    Ok(key)
}
fn create() -> io::Result<Key> {
    let parent = Key::branch(UNINSTALL, KEY_CREATE_SUB_KEY, true)?.ok_or_else(denied)?;
    let key = parent.create(KEY)?;
    current_user(key.0, SE_REGISTRY_KEY)?;
    key.count(0)?;
    Ok(key)
}
impl Key {
    fn count(&self, n: usize) -> io::Result<()> {
        let (mut children, mut values) = (0, 0);
        ok(unsafe {
            RegQueryInfoKeyW(
                self.0,
                null_mut(),
                null_mut(),
                null(),
                &mut children,
                null_mut(),
                null_mut(),
                &mut values,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        })?;
        require(children == 0 && values as usize == n)
    }
    fn verify(&self, root: &Path) -> io::Result<Proof> {
        self.count(NAMES.len())?;
        let Value(t, data) = self.read(PROOF)?.ok_or_else(denied)?;
        require(t == REG_BINARY)?;
        let mut proof: Proof = serde_json::from_slice(&data)?;
        if proof.link() == install::LEGACY_LINK {
            let version = self.read("DisplayVersion")?.ok_or_else(denied)?;
            proof.legacy_version = LEGACY_VERSIONS.into_iter().find(|v| sz(v) == version);
        }
        for (name, value) in NAMES.into_iter().zip(fields(root, &proof)?) {
            require(self.read(name)? == Some(value))?;
        }
        Ok(proof)
    }
    fn remove_ours(&self, values: &[Value]) -> io::Result<()> {
        // 只撤本次核验过的值。遇到新增子项或额外值立即停止，不递归删除注册表树。
        self.count(values.len())?;
        for (name, value) in NAMES.iter().zip(values) {
            require(self.read(name)?.as_ref() == Some(value))?;
        }
        let mut removed = 0;
        let result = (|| {
            for (name, value) in NAMES.iter().zip(values) {
                removed += 1;
                self.remove(name, value)?;
            }
            let parent = Key::branch(UNINSTALL, 0, false)?.ok_or_else(denied)?;
            let empty = parent.child(KEY, 0)?.ok_or_else(denied)?;
            current_user(empty.0, SE_REGISTRY_KEY)?;
            self.count(0)?;
            empty.count(0)?;
            ok(unsafe { RegDeleteKeyExW(parent.0, wide(KEY).as_ptr(), KEY_WOW64_64KEY, 0) })
        })();
        if result.is_err() {
            for (name, v) in NAMES.iter().zip(values).take(removed) {
                if self.read(name)?.is_none() {
                    self.write(name, v)?;
                }
            }
        }
        result
    }
}
pub(super) fn read(root: &Path) -> io::Result<Option<Proof>> {
    existing(false)?.map(|k| k.verify(root)).transpose()
}
pub(super) fn publish(
    root: &Path,
    prior: Option<&Proof>,
    desired: Option<&Proof>,
) -> io::Result<()> {
    match (prior, desired) {
        (None, Some(after)) => {
            let values = fields(root, after)?;
            let k = create()?;
            let mut written = 0;
            let result = (|| {
                for (name, value) in NAMES.iter().zip(&values) {
                    require(k.read(name)?.is_none())?;
                    k.write(name, value)?;
                    written += 1;
                }
                require(k.verify(root)? == *after)
            })();
            if result.is_err() {
                k.remove_ours(&values[..written])?;
            }
            result
        }
        (Some(before), desired) => {
            let k = existing(true)?.ok_or_else(denied)?;
            require(k.verify(root)? == *before)?;
            if let Some(after) = desired {
                let old = fields(root, before)?;
                let next = fields(root, after)?;
                let mut written = Vec::new();
                let result = (|| {
                    for (i, name) in NAMES.iter().enumerate() {
                        if old[i] != next[i] {
                            require(k.read(name)?.as_ref() == Some(&old[i]))?;
                            k.write(name, &next[i])?;
                            written.push(i);
                        }
                    }
                    require(k.verify(root)? == *after)
                })();
                if result.is_err() {
                    for i in written.into_iter().rev() {
                        if k.read(NAMES[i])?.as_ref() == Some(&next[i]) {
                            k.write(NAMES[i], &old[i])?;
                        }
                    }
                }
                result
            } else {
                k.remove_ours(&fields(root, before)?)
            }
        }
        _ => Err(denied()),
    }
}
pub(super) fn remove_login(root: &Path) -> io::Result<bool> {
    Ok(user_key::login(root.join(EXE).to_str().ok_or_else(denied)?, false)? == Some(true))
}
pub(super) fn reattach_login(root: &Path) -> io::Result<()> {
    require(user_key::login(root.join(EXE).to_str().ok_or_else(denied)?, true)?.is_some())
}
