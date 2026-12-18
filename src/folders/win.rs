//! Win32 文件夹事务。保留 desktop.ini 完整字节、双方属性和原生文件 ID。
//! 只回收与本次授权、记录名称和散列完全匹配的文件。
use super::win_policy as policy;
use super::*;
use crate::platform::Native;
use std::{
    os::windows::{ffi::OsStrExt, io::AsRawHandle},
    ptr::null_mut,
};
use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::{
            FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_RECYCLEONDELETE,
            FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName,
        },
    },
    core::PCWSTR,
};
use windows_sys::Win32::{Storage::FileSystem::*, UI::Shell::*};

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}
fn open(path: &Path, access: u32, hold: bool) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | if hold { 0 } else { FILE_SHARE_DELETE };
    OpenOptions::new()
        .access_mode(access | FILE_READ_ATTRIBUTES)
        .share_mode(share)
        .custom_flags(
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL,
        )
        .open(path)
}
fn file_info(f: &fs::File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let h = f.as_raw_handle();
    if unsafe { GetFileInformationByHandle(h, &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let attrs = info.dwFileAttributes;
    let tag = if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        let mut detail = FILE_ATTRIBUTE_TAG_INFO::default();
        if unsafe {
            GetFileInformationByHandleEx(
                h,
                FileAttributeTagInfo,
                (&mut detail as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
                size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if detail.FileAttributes != attrs {
            return Err(changed());
        }
        Some(detail.ReparseTag)
    } else {
        None
    };
    if !policy::local(attrs, tag) {
        return Err(invalid());
    }
    Ok(info)
}
fn attributes(path: &Path) -> io::Result<u32> {
    Ok(file_info(&open(path, 0, false)?)?.dwFileAttributes)
}
fn flags(path: &Path, attrs: u32) -> io::Result<()> {
    let f = open(path, FILE_WRITE_ATTRIBUTES, true)?;
    let current = file_info(&f)?;
    if current.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 && current.nNumberOfLinks != 1 {
        return Err(invalid());
    }
    let value = policy::writable(attrs);
    if policy::writable(current.dwFileAttributes) == value {
        return Ok(());
    }
    // 不把压缩、加密、云同步等系统位传给可写属性接口。句柄全程不跟随重解析点。
    let info = FILE_BASIC_INFO {
        FileAttributes: value,
        ..Default::default()
    };
    if unsafe {
        SetFileInformationByHandle(
            f.as_raw_handle(),
            FileBasicInfo,
            (&info as *const FILE_BASIC_INFO).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let actual = file_info(&f)?.dwFileAttributes;
    if policy::writable(actual) != value
        || (actual ^ current.dwFileAttributes) & policy::STORAGE != 0
    {
        return Err(changed());
    }
    Ok(())
}
pub(super) fn hold(dir: &Path) -> io::Result<Vec<fs::File>> {
    use std::path::{Component, Prefix};
    if !dir.is_absolute()
        || dir.parent().is_none()
        || dir.components().any(|part| match part {
            Component::Prefix(prefix) => !matches!(
                prefix.kind(),
                Prefix::Disk(_)
                    | Prefix::VerbatimDisk(_)
                    | Prefix::UNC(..)
                    | Prefix::VerbatimUNC(..)
            ),
            Component::Normal(name) => name
                .to_str()
                .is_none_or(|s| s.contains([':', '\0']) || s.ends_with(['.', ' '])),
            Component::RootDir => false,
            _ => true,
        })
    {
        return Err(invalid());
    }
    // 从父到子逐级检查并保持不共享删除的句柄，直到事务结束，避免目录改名后落入替代路径。
    let mut chain = dir
        .ancestors()
        .filter(|p| p.parent().is_some())
        .collect::<Vec<_>>();
    chain.reverse();
    let mut handles = Vec::with_capacity(chain.len());
    for item in chain {
        let f = open(item, 0, true)?;
        if file_info(&f)?.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        handles.push(f);
    }
    Ok(handles)
}
pub(super) fn identity(dir: &Path) -> io::Result<Identity> {
    let guard = hold(dir)?;
    let f = guard.last().ok_or_else(invalid)?;
    let info = file_info(f)?;
    let mut full = FILE_ID_INFO::default();
    let extended = if unsafe {
        GetFileInformationByHandleEx(
            f.as_raw_handle(),
            FileIdInfo,
            (&mut full as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } != 0
    {
        if full.FileId.Identifier == [0; 16] {
            return Err(invalid());
        }
        Some((full.VolumeSerialNumber, full.FileId.Identifier))
    } else {
        None
    };
    let file = (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64;
    if (file == 0 || file == u64::MAX) && extended.is_none() {
        return Err(invalid());
    }
    Ok(Identity {
        volume: info.dwVolumeSerialNumber as u64,
        file,
        extended,
    })
}
pub(super) fn single_file(path: &Path) -> io::Result<()> {
    let info = file_info(&open(path, 0, false)?)?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 || info.nNumberOfLinks != 1 {
        return Err(invalid());
    }
    Ok(())
}
fn recycle(path: &Path) -> io::Result<()> {
    let path = wide(path);
    let perform = || unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)?;
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        op.SetOperationFlags(
            FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_SILENT | FOF_NOERRORUI | FOF_NOCONFIRMATION,
        )?;
        op.DeleteItem(&item, None)?;
        op.PerformOperations()?;
        op.GetAnyOperationsAborted()
    };
    if perform().map_err(io::Error::other)?.as_bool() {
        return Err(io::Error::other("系统回收未完成"));
    }
    Ok(())
}
fn check_owned(dir: &Path, owned: &[Owned]) -> io::Result<()> {
    for icon in owned {
        if !owned_name(&icon.name) {
            return Err(invalid());
        }
        let path = dir.join(&icon.name);
        if regular(&path)? && digest(&fs::read(&path)?) != icon.sha256 {
            return Err(changed());
        }
    }
    Ok(())
}
fn retire_icons(dir: &Path, owned: &[Owned]) -> io::Result<()> {
    for icon in owned {
        if !owned_name(&icon.name) {
            return Err(invalid());
        }
        let p = dir.join(&icon.name);
        if regular(&p)? {
            if digest(&fs::read(&p)?) != icon.sha256 {
                return Err(changed());
            }
            let old = attributes(&p)?;
            if old & FILE_ATTRIBUTE_READONLY != 0 {
                flags(&p, old & !FILE_ATTRIBUTE_READONLY)?;
            }
            recycle(&p)?;
        }
    }
    Ok(())
}
fn notify(dir: &Path) {
    let wide_dir = wide(dir);
    let parent = wide(dir.parent().unwrap_or(dir));
    let flags = SHCNF_PATHW | SHCNF_FLUSHNOWAIT;
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEITEM as i32,
            flags,
            wide_dir.as_ptr().cast(),
            null_mut(),
        );
        SHChangeNotify(
            SHCNE_UPDATEDIR as i32,
            flags,
            parent.as_ptr().cast(),
            null_mut(),
        );
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_FLUSHNOWAIT,
            null_mut(),
            null_mut(),
        );
    }
}
fn stage(path: &Path, bytes: &[u8], attributes: u32) -> io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let root = path.parent().ok_or_else(invalid)?;
    let temp = root.join(format!(
        ".xueqi-rust-{}-{}-{}.tmp",
        wall_ms(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    if !regular(&temp)? || fs::read(&temp)? != bytes {
        return Err(changed());
    }
    flags(&temp, attributes & !FILE_ATTRIBUTE_READONLY)?;
    Ok(temp)
}
fn put_new(path: &Path, bytes: &[u8], goal: u32) -> io::Result<()> {
    let temp = stage(path, bytes, goal)?;
    // MoveFileW 不替换已存在的目标。用户在选择后新增的 ini 或同名 ico 不能被静默覆盖。
    if unsafe { MoveFileW(wide(&temp).as_ptr(), wide(path).as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if !regular(path)? || fs::read(path)? != bytes {
        return Err(changed());
    }
    flags(path, goal)
}
fn replace_ini(path: &Path, bytes: &[u8], goal: u32) -> io::Result<()> {
    if !regular(path)? {
        return put_new(path, bytes, goal);
    }
    let old = attributes(path)?;
    let previous = fs::read(path)?;
    let temp = stage(path, bytes, goal)?;
    if !regular(path)? || attributes(path)? != old || fs::read(path)? != previous {
        return Err(changed());
    }
    if old & FILE_ATTRIBUTE_READONLY != 0 {
        flags(path, old & !FILE_ATTRIBUTE_READONLY)?;
    }
    // 不忽略 ACL 或属性合并失败。替换已有文件用系统保留元数据的路径，不能简单 rename 覆盖。
    if unsafe {
        ReplaceFileW(
            wide(path).as_ptr(),
            wide(&temp).as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    } == 0
    {
        let failure = io::Error::last_os_error();
        if old & FILE_ATTRIBUTE_READONLY != 0 && regular(path)? && fs::read(path)? == previous {
            flags(path, old)?;
        }
        return Err(failure);
    }
    if !regular(path)?
        || fs::read(path)? != bytes
        || (attributes(path)? ^ old) & policy::STORAGE != 0
    {
        return Err(changed());
    }
    flags(path, goal)
}
impl IconOps for Native {
    fn identity(&self, dir: &Path) -> io::Result<Identity> {
        identity(dir)
    }
    fn snapshot(&self, dir: &Path) -> io::Result<Original> {
        let ini = dir.join("desktop.ini");
        let (ini, ini_attrs) = if regular(&ini)? {
            (
                Some(STANDARD.encode(fs::read(&ini)?)),
                Some(attributes(&ini)?),
            )
        } else {
            (None, None)
        };
        Ok(Original::Windows {
            ini,
            ini_attrs,
            dir_attrs: attributes(dir)?,
        })
    }
    fn fingerprint(&self, dir: &Path) -> io::Result<String> {
        Ok(digest(&serde_json::to_vec(&self.snapshot(dir)?)?))
    }
    fn planned(&self, dir: &Path, _: &Images, owned: &[Owned]) -> io::Result<Option<String>> {
        Ok(Some(policy::intent(&policy::destination(
            attributes(dir)?,
            owned,
        )?)?))
    }
    fn intent_hash(&self, dir: &Path, fingerprint: &str) -> io::Result<String> {
        let snapshot = self.snapshot(dir)?;
        if digest(&serde_json::to_vec(&snapshot)?) != fingerprint {
            return Err(changed());
        }
        policy::intent(&snapshot)
    }
    fn checkpoints(
        &self,
        dir: &Path,
        restore: Option<&Original>,
        owned: &[Owned],
    ) -> io::Result<Vec<String>> {
        let before = self.snapshot(dir)?;
        if let Some(to) = restore {
            policy::checkpoints(&before, to)
        } else {
            policy::checkpoints(&before, &policy::destination(attributes(dir)?, owned)?)
        }
    }
    fn restored(&self, dir: &Path, backup: &Original, _expected: &str) -> io::Result<bool> {
        policy::restored(&self.snapshot(dir)?, backup)
    }
    fn install(&self, dir: &Path, images: &Images, owned: &[Owned]) -> io::Result<()> {
        if self.isolated() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let (next, old) = owned.split_last().ok_or_else(invalid)?;
        check_owned(dir, old)?;
        let ini = desktop_ini(&next.name)?;
        let path = dir.join(&next.name);
        if digest(&images.ico) != next.sha256 {
            return Err(invalid());
        }
        put_new(&path, &images.ico, policy::ICON_ATTRS)?;
        replace_ini(&dir.join("desktop.ini"), &ini, policy::ICON_ATTRS)?;
        flags(dir, attributes(dir)? | FILE_ATTRIBUTE_READONLY)?;
        retire_icons(dir, old)?;
        notify(dir);
        Ok(())
    }
    fn restore(&self, dir: &Path, old: &Original, owned: &[Owned]) -> io::Result<()> {
        if self.isolated() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let Original::Windows {
            ini,
            ini_attrs,
            dir_attrs,
        } = old
        else {
            return Err(invalid());
        };
        check_owned(dir, owned)?;
        let path = dir.join("desktop.ini");
        match (ini, ini_attrs) {
            (Some(bytes), Some(attrs)) => replace_ini(&path, &decode(bytes)?, *attrs)?,
            (None, None) => {
                if regular(&path)? {
                    let live = fs::read(&path)?;
                    if !owned
                        .iter()
                        .any(|o| desktop_ini(&o.name).is_ok_and(|v| v == live))
                    {
                        return Err(changed());
                    }
                    let attrs = attributes(&path)?;
                    if attrs & FILE_ATTRIBUTE_READONLY != 0 {
                        flags(&path, attrs & !FILE_ATTRIBUTE_READONLY)?;
                    }
                    recycle(&path)?;
                }
            }
            _ => return Err(invalid()),
        }
        retire_icons(dir, owned)?;
        flags(dir, *dir_attrs)?;
        notify(dir);
        Ok(())
    }
}
