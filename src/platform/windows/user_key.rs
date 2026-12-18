//! 仅打开当前用户的固定路径。逐段打开并拒绝注册表链接，不使用传入的任意子键路径。
//! 安装管理器和程序登录开关共用，设备替身直接复用本文件。
use super::registry_api::*;
use std::{
    io,
    ptr::{null, null_mut},
};

const NOT_FOUND: u32 = 2; // ERROR_FILE_NOT_FOUND
const RUN: &str = "Run";
const START: &str = "XueqiRustDesktop";
const BASE: [&str; 4] = ["Software", "Microsoft", "Windows", "CurrentVersion"];

pub(super) struct Key(pub(super) HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
#[derive(Debug, PartialEq, Eq, Clone)]
pub(super) struct Value(pub(super) u32, pub(super) Vec<u8>);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
fn require(valid: bool) -> io::Result<()> {
    valid
        .then_some(())
        .ok_or_else(|| io::ErrorKind::PermissionDenied.into())
}
fn ok(code: u32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}
impl Key {
    fn open(h: HKEY, leaf: &str, rights: u32) -> io::Result<Option<Self>> {
        let mut out = null_mut();
        let code = unsafe {
            RegOpenKeyExW(
                h,
                wide(leaf).as_ptr(),
                REG_OPTION_OPEN_LINK,
                KEY_READ | KEY_WOW64_64KEY | rights,
                &mut out,
            )
        };
        if code == NOT_FOUND {
            return Ok(None);
        }
        ok(code)?;
        let key = Key(out);
        require(key.read("SymbolicLinkValue")?.is_none())?;
        Ok(Some(key))
    }
    pub(super) fn child(&self, name: &str, rights: u32) -> io::Result<Option<Self>> {
        require(!name.is_empty() && !name.contains(['\\', '\0']))?;
        Self::open(self.0, name, rights)
    }
    pub(super) fn create(&self, leaf: &str) -> io::Result<Self> {
        require(self.child(leaf, 0)?.is_none())?;
        let mut out = null_mut();
        let mut disposition = 0;
        ok(unsafe {
            RegCreateKeyExW(
                self.0,
                wide(leaf).as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_SET_VALUE | KEY_WOW64_64KEY,
                null(),
                &mut out,
                &mut disposition,
            )
        })?;
        let key = Key(out);
        // 如果检查后路径被抢占，现存键即使同名也不能写入。
        require(disposition == REG_CREATED_NEW_KEY && key.read("SymbolicLinkValue")?.is_none())?;
        Ok(key)
    }
    pub(super) fn branch(leaf: &str, rights: u32, create: bool) -> io::Result<Option<Self>> {
        let mut current = None;
        for (i, name) in BASE.into_iter().enumerate() {
            let h = current.as_ref().map_or(HKEY_CURRENT_USER, |k: &Key| k.0);
            let extra = if create && i + 1 == BASE.len() {
                KEY_CREATE_SUB_KEY
            } else {
                0
            };
            current = Self::open(h, name, extra)?;
            require(current.is_some())?;
        }
        let parent = current.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        match parent.child(leaf, rights)? {
            None if create => {
                let _created = parent.create(leaf)?;
                let opened = parent.child(leaf, rights)?;
                require(opened.is_some())?;
                Ok(opened)
            }
            other => Ok(other),
        }
    }
    pub(super) fn read(&self, name: &str) -> io::Result<Option<Value>> {
        let mut t = 0;
        let mut n = 0;
        let name = wide(name);
        let code =
            unsafe { RegQueryValueExW(self.0, name.as_ptr(), null(), &mut t, null_mut(), &mut n) };
        if code == NOT_FOUND {
            return Ok(None);
        }
        ok(code)?;
        require(n <= 64 * 1024)?;
        let mut bytes = vec![0u8; n as usize];
        ok(unsafe {
            RegQueryValueExW(
                self.0,
                name.as_ptr(),
                null(),
                &mut t,
                bytes.as_mut_ptr(),
                &mut n,
            )
        })?;
        require(n as usize == bytes.len())?;
        Ok(Some(Value(t, bytes)))
    }
    pub(super) fn write(&self, name: &str, to: &Value) -> io::Result<()> {
        ok(unsafe {
            RegSetValueExW(
                self.0,
                wide(name).as_ptr(),
                0,
                to.0,
                to.1.as_ptr(),
                to.1.len() as u32,
            )
        })
    }
    pub(super) fn remove(&self, name: &str, expected: &Value) -> io::Result<()> {
        require(self.read(name)?.as_ref() == Some(expected))?;
        ok(unsafe { RegDeleteValueW(self.0, wide(name).as_ptr()) })?;
        require(self.read(name)?.is_none())
    }
}

// None 表示同名值不属于这个程序。Some(true) 才是实际改动，用于卸载失败时的精确回滚。
pub(crate) fn login(executable: &str, enabled: bool) -> io::Result<Option<bool>> {
    require(!executable.is_empty() && !executable.contains(['"', '\0']))?;
    let expected = Value(
        REG_SZ,
        wide(&format!("\"{executable}\""))
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect(),
    );
    let Some(run) = Key::branch(RUN, KEY_SET_VALUE, enabled)? else {
        return Ok(Some(false));
    };
    let old = run.read(START)?;
    if old.as_ref().is_some_and(|v| *v != expected) {
        return Ok(None);
    }
    if enabled && old.is_none() {
        require(run.read(START)?.is_none())?;
        run.write(START, &expected)?;
        require(run.read(START)? == Some(expected))?;
    } else if !enabled && old.is_some() {
        run.remove(START, &expected)?;
    }
    Ok(Some(enabled != old.is_some()))
}
