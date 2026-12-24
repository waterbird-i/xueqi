//! 仅供 NSIS 以当前用户权限调用。只认 Known Folder 派生的两个固定位置和编译期内嵌的包摘要。
//! 任何失败都不会执行注册表中的命令，不访问桌面、历史应用、配置或图标备份。
use super::install::{
    self, EXE, FILES, Host, LEGACY_LINK, LINK, Proof, Source, Stamp, State, denied, require,
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
    process::Command,
    ptr::{null, null_mut},
};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::Shell::{
            FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_RECYCLEONDELETE,
            FOLDERID_LocalAppData, FOLDERID_Programs, FileOperation, IFileOperation, IShellItem,
            IShellLinkW, KF_FLAG_DONT_VERIFY, SHCreateItemFromParsingName, SHGetKnownFolderPath,
            SLGP_RAWPATH, ShellLink,
        },
    },
    core::{GUID, Interface, PCWSTR},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, LocalFree},
    Security::{
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT, SE_REGISTRY_KEY},
        EqualSid, GetTokenInformation, OWNER_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    },
    Storage::FileSystem::*,
    System::{
        Registry::{self as registry_api, *},
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};
#[path = "registration.rs"]
mod registration;

fn wide(v: impl AsRef<OsStr>) -> Vec<u16> {
    v.as_ref().encode_wide().chain(Some(0)).collect()
}
fn com<T>(r: windows::core::Result<T>) -> io::Result<T> {
    r.map_err(io::Error::other)
}
fn known(id: &GUID) -> io::Result<PathBuf> {
    unsafe {
        let p = com(SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None))?;
        let value = OsString::from_wide(p.as_wide());
        CoTaskMemFree(Some(p.0.cast()));
        Ok(PathBuf::from(value))
    }
}
fn ok(code: u32) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}
fn current_user(h: HANDLE, kind: i32) -> io::Result<()> {
    // 使用真实进程令牌，而非用户名环境变量或提升权限后的默认所有者。
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut bytes = 0;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut bytes);
        let mut buf = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        let found = bytes as usize >= size_of::<TOKEN_USER>()
            && GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), bytes, &mut bytes)
                != 0;
        CloseHandle(token);
        require(found)?;
        let user = (*(buf.as_ptr().cast::<TOKEN_USER>())).User.Sid;
        let mut owner = null_mut();
        let mut sd = null_mut();
        ok(GetSecurityInfo(
            h,
            kind,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sd,
        ))?;
        let same = !owner.is_null() && !user.is_null() && EqualSid(owner, user) != 0;
        LocalFree(sd);
        require(same)
    }
}
const SAFE_OPEN: u32 =
    FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL;
fn open(path: &Path, dir: bool, owned: bool) -> io::Result<File> {
    let access = FILE_READ_ATTRIBUTES
        | if dir { 0 } else { FILE_READ_DATA }
        | if owned { READ_CONTROL } else { 0 };
    let share = FILE_SHARE_READ | if dir { FILE_SHARE_WRITE } else { 0 };
    let f = OpenOptions::new()
        .access_mode(access)
        .share_mode(share)
        .custom_flags(SAFE_OPEN)
        .open(path)?;
    identity(&f, dir, owned)?;
    Ok(f)
}
fn identity(f: &File, dir: bool, owned: bool) -> io::Result<Stamp> {
    let handle = f.as_raw_handle();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let mut serial = FILE_ID_INFO::default();
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0
        || unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileIdInfo,
                (&mut serial as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attrs = info.dwFileAttributes;
    require(install::local(attrs, info.nNumberOfLinks, dir))?;
    if owned {
        current_user(handle, SE_FILE_OBJECT)?;
    }
    require(serial.FileId.Identifier != [0; 16])?;
    Ok(Stamp {
        volume: serial.VolumeSerialNumber,
        id: serial.FileId.Identifier,
        attrs,
        sha256: String::new(),
    })
}
fn chain(directory: &Path) -> io::Result<Vec<File>> {
    require(
        directory.is_absolute()
            && directory.parent().is_some()
            && directory.components().all(|c| match c {
                Component::Prefix(p) => {
                    matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
                }
                Component::RootDir => true,
                Component::Normal(p) => p
                    .to_str()
                    .is_some_and(|v| !v.ends_with([' ', '.']) && !v.contains([':', '\0'])),
                _ => false,
            }),
    )?;
    let mut parts = directory
        .ancestors()
        .filter(|p| p.parent().is_some())
        .collect::<Vec<_>>();
    parts.reverse();
    parts.into_iter().map(|p| open(p, true, false)).collect()
}
fn missing<T>(r: io::Result<T>) -> io::Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn read(file: &mut File) -> io::Result<(Stamp, Vec<u8>)> {
    let mut stamp = identity(file, false, true)?;
    require(file.metadata()?.len() <= 128 * 1024 * 1024)?;
    file.rewind()?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes)?;
    require(identity(file, false, true)? == stamp)?;
    stamp.sha256 = digest(&bytes);
    Ok((stamp, bytes))
}
fn snapshot(path: &Path) -> io::Result<Stamp> {
    Ok(read(&mut open(path, false, true)?)?.0)
}
fn recycle(path: &Path) -> io::Result<()> {
    unsafe {
        let op: IFileOperation = com(CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER))?;
        com(op.SetOperationFlags(
            FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_SILENT | FOF_NOERRORUI | FOF_NOCONFIRMATION,
        ))?;
        let item: IShellItem = com(SHCreateItemFromParsingName(
            PCWSTR(wide(path).as_ptr()),
            None,
        ))?;
        com(op.DeleteItem(&item, None))?;
        com(op.PerformOperations())?;
        require(
            !com(op.GetAnyOperationsAborted())?.as_bool()
                && missing(fs::symlink_metadata(path))?.is_none(),
        )
    }
}
fn link_bytes(base: &Path, exe: &Path) -> io::Result<Vec<u8>> {
    // ShellLink 只在安装包私有临时区生成，最终快捷方式和其他文件均走 create_new。
    let path = base.join("current-user.lnk");
    require(missing(fs::symlink_metadata(&path))?.is_none())?;
    unsafe {
        let link: IShellLinkW = com(CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER))?;
        com(link.SetPath(PCWSTR(wide(exe).as_ptr())))?;
        com(link.SetWorkingDirectory(PCWSTR(wide(exe.parent().ok_or_else(denied)?).as_ptr())))?;
        let file: IPersistFile = com(link.cast())?;
        com(file.Save(PCWSTR(wide(&path).as_ptr()), true))?;
    }
    let mut file = open(&path, false, true)?;
    let (_, bytes) = read(&mut file)?;
    check_link(&path, exe)?;
    Ok(bytes)
}
fn check_link(path: &Path, exe: &Path) -> io::Result<()> {
    unsafe {
        let link: IShellLinkW = com(CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER))?;
        let saved: IPersistFile = com(link.cast())?;
        com(saved.Load(PCWSTR(wide(path).as_ptr()), STGM_READ))?;
        let mut buf = vec![0u16; 32768];
        com(link.GetPath(&mut buf, null_mut(), SLGP_RAWPATH.0 as u32))?;
        let n = buf.iter().position(|v| *v == 0).ok_or_else(denied)?;
        require(OsString::from_wide(&buf[..n]) == exe)?;
        buf.fill(0);
        com(link.GetArguments(&mut buf))?;
        require(buf[0] == 0)?;
    }
    Ok(())
}

struct Files {
    root: PathBuf,
    menu: PathBuf,
    source: PathBuf,
    pins: Source,
    _guards: Vec<File>,
    root_pin: Option<File>,
}
fn guard_folder(folder: &Path, create: bool) -> io::Result<Vec<File>> {
    let mut parents = chain(folder.parent().ok_or_else(denied)?)?;
    if create && missing(fs::symlink_metadata(folder))?.is_none() {
        fs::create_dir(folder)?;
    }
    parents.push(open(folder, true, false)?);
    Ok(parents)
}
impl Files {
    fn new(removing: bool) -> io::Result<Self> {
        let executable = std::env::current_exe()?;
        let source = executable.parent().ok_or_else(denied)?.to_owned();
        let mut guards = chain(&source)?;
        let manager_digest = snapshot(&executable)?.sha256;
        let mut hashes: BTreeMap<String, String> =
            serde_json::from_str(option_env!("XQ_PAYLOAD_SHA256").ok_or_else(denied)?)?;
        require(
            hashes.len() == 6
                && FILES[..6]
                    .iter()
                    .all(|n| hashes.get(*n).is_some_and(|s| install::valid_sha(s))),
        )?;
        let manager = match (
            removing,
            option_env!("XQ_UNINSTALLER_SHA256"),
            option_env!("XQ_RETIRE_SHA256"),
        ) {
            (true, None, None) => manager_digest,
            (false, Some(uninstaller), Some(retire)) => {
                require(install::valid_sha(uninstaller) && install::valid_sha(retire))?;
                hashes.insert(install::REMOVE.to_owned(), uninstaller.to_owned());
                guards.extend(chain(&source.join("package"))?);
                for name in FILES {
                    let file = source.join("package").join(name);
                    require(snapshot(&file)?.sha256 == hashes[name])?;
                }
                retire.to_owned()
            }
            _ => return Err(denied()),
        };
        let base = known(&FOLDERID_LocalAppData)?.join("Programs");
        let menu = known(&FOLDERID_Programs)?;
        let root = base.join("XueqiRust");
        let registered = registration::read(&root)?;
        guards.extend(guard_folder(&base, !removing && registered.is_none())?);
        guards.extend(guard_folder(&menu, !removing && registered.is_none())?);
        let root_pin = missing(open(&root, true, true))?;
        Ok(Self {
            root,
            menu,
            source,
            pins: Source {
                pinned: hashes,
                manager,
            },
            _guards: guards,
            root_pin,
        })
    }
    fn path(&self, name: &str) -> io::Result<PathBuf> {
        match name {
            LINK | LEGACY_LINK => Ok(self.menu.join(name)),
            _ if FILES.contains(&name) => Ok(self.root.join(name)),
            _ => Err(denied()),
        }
    }
    fn pin_root(&self, expected: &Stamp) -> io::Result<File> {
        let f = open(&self.root, true, true)?;
        require(identity(&f, true, true)? == *expected)?;
        Ok(f)
    }
    fn supply(&self, name: &'static str) -> io::Result<Vec<u8>> {
        if name == LINK {
            return link_bytes(&self.source, &self.root.join(EXE));
        }
        let (stamp, data) = read(&mut open(
            &self.source.join("package").join(name),
            false,
            true,
        )?)?;
        require(self.pins.pinned.get(name) == Some(&stamp.sha256))?;
        Ok(data)
    }
    fn insert(&self, name: &'static str, bytes: &[u8]) -> io::Result<Stamp> {
        let path = self.path(name)?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(SAFE_OPEN)
            .open(&path)?;
        let original = identity(&file, false, true)?;
        let written = file.write_all(bytes).and_then(|_| file.sync_all());
        let (observed, content) = read(&mut file)?;
        drop(file);
        let finished = snapshot(&path)?;
        require(
            finished.id == original.id
                && finished.volume == original.volume
                && finished.sha256 == observed.sha256,
        )?;
        if written.is_err() || content != bytes {
            // 中途磁盘失败时，只对刚创建且仍能精确回读的这一份采取回收操作。
            if snapshot(&path)? == finished {
                recycle(&path)?;
            }
            written?;
            return Err(denied());
        }
        Ok(finished)
    }
    fn launch(&self) -> io::Result<()> {
        let state = self.observe()?;
        require(install::plan(&self.pins, &state, false)? == install::Plan::Reuse)?;
        let _dir = self.pin_root(state.root.as_ref().ok_or_else(denied)?)?;
        let mut locked = vec![];
        for name in FILES {
            let mut f = open(&self.path(name)?, false, true)?;
            require(read(&mut f)?.0 == state.members[name])?;
            locked.push(f);
        }
        // 不执行快捷方式或注册表内容，持有已校验文件句柄直到 CreateProcess 返回。
        let child = Command::new(self.path(EXE)?)
            .current_dir(&self.root)
            .env_remove("XQ_PORTABLE_LAUNCHER")
            .env_remove("XQ_LAB")
            .spawn()?;
        drop(child);
        Ok(())
    }
}

impl install::Retirement for Files {
    fn preserve(&self, name: &'static str, expected: &Stamp) -> io::Result<Vec<u8>> {
        // 预检 DELETE 权限及运行中占用。打开不跟随重解析点，不共享写入和删除。
        let mut guard = OpenOptions::new()
            .access_mode(FILE_READ_DATA | FILE_READ_ATTRIBUTES | READ_CONTROL | DELETE)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(SAFE_OPEN)
            .open(self.path(name)?)?;
        let (seen, data) = read(&mut guard)?;
        require(&seen == expected)?;
        Ok(data)
    }
    fn recreate(&mut self, name: &'static str, bytes: &[u8], root: &Stamp) -> io::Result<Stamp> {
        let _pin = self.pin_root(root)?;
        self.insert(name, bytes)
    }
    fn withdraw_login(&mut self) -> io::Result<bool> {
        registration::remove_login(&self.root)
    }
    fn rollback_login(&mut self) -> io::Result<()> {
        registration::reattach_login(&self.root)
    }
}
impl Host for Files {
    fn observe(&self) -> io::Result<State> {
        let mut out = State {
            registered: registration::read(&self.root)?,
            ..State::default()
        };
        if let Some(root) = missing(open(&self.root, true, true))? {
            let layout = identity(&root, true, true)?;
            for item in fs::read_dir(&self.root)? {
                let item = item?;
                let name = item.file_name().into_string().map_err(|_| denied())?;
                require(FILES.contains(&name.as_str()))?;
                let stamp = snapshot(&item.path())?;
                require(out.members.insert(name, stamp).is_none())?;
            }
            require(identity(&root, true, true)? == layout)?;
            out.root = Some(layout);
        }
        // 换名时同时检查新位置是否被占用，旧位置只有在清单明确登记时才读取。
        let legacy = out
            .registered
            .as_ref()
            .is_some_and(|p| p.link() == LEGACY_LINK);
        for name in [LINK].into_iter().chain(legacy.then_some(LEGACY_LINK)) {
            let path = self.path(name)?;
            let Some(mut f) = missing(open(&path, false, true))? else {
                continue;
            };
            let (stamp, _) = read(&mut f)?;
            if out.registered.as_ref().and_then(|p| p.members.get(name)) == Some(&stamp) {
                check_link(&path, &self.root.join(EXE))?;
            }
            out.members.insert(name.to_owned(), stamp);
        }
        Ok(out)
    }
    fn create_root(&mut self) -> io::Result<Stamp> {
        require(self.root_pin.is_none())?;
        fs::create_dir(&self.root)?;
        let pin = open(&self.root, true, true)?;
        let id = identity(&pin, true, true)?;
        self.root_pin = Some(pin);
        Ok(id)
    }
    fn create_member(&mut self, name: &'static str, root: &Stamp) -> io::Result<Stamp> {
        let _guard = self.pin_root(root)?;
        let bytes = self.supply(name)?;
        self.insert(name, &bytes)
    }
    fn publish(&mut self, before: Option<&Proof>, after: Option<&Proof>) -> io::Result<()> {
        registration::publish(&self.root, before, after)
    }
    fn recycle_member(
        &mut self,
        name: &'static str,
        root: &Stamp,
        stamp: &Stamp,
    ) -> io::Result<()> {
        let _guard = self.pin_root(root)?;
        let path = self.path(name)?;
        require(snapshot(&path)? == *stamp)?;
        recycle(&path)
    }
    fn recycle_empty(&mut self, root: &Stamp) -> io::Result<()> {
        let pin = self.pin_root(root)?;
        require(fs::read_dir(&self.root)?.next().is_none())?;
        drop(pin);
        self.root_pin.take();
        require(identity(&open(&self.root, true, true)?, true, true)? == *root)?;
        recycle(&self.root)
    }
}
pub(super) fn run() -> Result<(), i32> {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next().ok_or(1)?;
    let removing = mode == "--confirmed-uninstall";
    let silent = mode == "--silent-install";
    if args.next().is_some() || !(removing || silent || mode == "--install") {
        return Err(1);
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|_| 1)?;
    }
    let result = (|| {
        let mut device = Files::new(removing).map_err(|_| 1)?;
        let pins = Source {
            manager: device.pins.manager.clone(),
            pinned: device.pins.pinned.clone(),
        };
        if removing {
            return install::retire(&mut device, &pins).map_err(|_| 1);
        }
        let live = device.observe().map_err(|_| 1)?;
        if install::plan(&pins, &live, false).map_err(|_| 1)? == install::Plan::Upgrade {
            install::upgrade(&mut device, &pins).map_err(|_| 1)?;
        } else {
            install::install(&mut device, &pins).map_err(|_| 1)?;
        }
        if !silent {
            device.launch().map_err(|_| 2)?;
        }
        Ok(())
    })();
    unsafe { CoUninitialize() };
    result
}
