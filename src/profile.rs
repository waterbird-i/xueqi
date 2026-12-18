//! 独立标识、单实例与隔离运行边界。解析参数在创建任何平台对象之前完成。
use crate::{
    runtime::{Store, atomic_write, read_json},
    settings::APP_ID,
};
use std::{
    env,
    fs::{self, File, OpenOptions, TryLockError},
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "隔离环境或命令行参数不符合要求，请使用配套试跑入口",
    )
}
pub fn inside(base: &Path, path: &Path) -> io::Result<PathBuf> {
    let base = base.canonicalize()?;
    let actual = path.canonicalize()?;
    if actual == base
        || !actual.starts_with(base)
        || !path.is_absolute()
        || actual != path
        || path.is_symlink()
    {
        return Err(invalid());
    }
    Ok(actual)
}
#[derive(Debug, Clone)]
pub struct Options {
    pub profile: PathBuf,
    pub lab: Option<PathBuf>,
    pub script: Option<PathBuf>,
    pub import_copy: bool,
    pub show: bool,
}
impl Options {
    pub fn parse() -> io::Result<Self> {
        let mut args = env::args_os().skip(1);
        let mut lab = None;
        let mut script = None;
        let mut import_copy = false;
        let mut show = false;
        while let Some(arg) = args.next() {
            match arg.to_str().ok_or_else(invalid)? {
                "--lab" => lab = Some(PathBuf::from(args.next().ok_or_else(invalid)?)),
                "--scenario" => script = Some(PathBuf::from(args.next().ok_or_else(invalid)?)),
                "--import-copy" => import_copy = true,
                "--show" => show = true,
                s if s.starts_with("-psn_") => {}
                _ => return Err(invalid()),
            }
        }
        if let Some(root) = lab {
            let root = root.canonicalize()?;
            let marker = PathBuf::from(env::var_os("XQ_LAB").ok_or_else(invalid)?);
            let home = PathBuf::from(env::var_os("HOME").ok_or_else(invalid)?);
            if root != marker.canonicalize()?
                || root == home
                || root.parent().is_none()
                || !root.join("home").is_dir()
                || root.join("home").is_symlink()
                || home.canonicalize()? != root.join("home")
            {
                return Err(invalid());
            }
            for component in ["profile", "captures", "tmp", "work"] {
                if !inside(&root, &root.join(component))?.is_dir() {
                    return Err(invalid());
                }
            }
            #[cfg(target_os = "macos")]
            for (var, leaf) in [("CFFIXED_USER_HOME", "home"), ("TMPDIR", "tmp")] {
                let configured = PathBuf::from(env::var_os(var).ok_or_else(invalid)?);
                if configured.canonicalize()? != root.join(leaf) {
                    return Err(invalid());
                }
            }
            #[cfg(windows)]
            for (var, leaf) in [
                ("USERPROFILE", "home"),
                ("APPDATA", "home"),
                ("LOCALAPPDATA", "home"),
                ("TEMP", "tmp"),
                ("TMP", "tmp"),
            ] {
                let configured = PathBuf::from(env::var_os(var).ok_or_else(invalid)?);
                if configured.canonicalize()? != root.join(leaf) {
                    return Err(invalid());
                }
            }
            // Launch Services 从 / 启动。仅在隔离路径全部验证通过后切到已核实的工作目录。
            #[cfg(target_os = "macos")]
            if env::current_dir()? == Path::new("/") {
                env::set_current_dir(root.join("work"))?;
            }
            if env::current_dir()?.canonicalize()? != root.join("work") {
                return Err(invalid());
            }
            let script = script
                .map(|file| {
                    if file.components().count() != 1 {
                        return Err(invalid());
                    }
                    inside(&root.join("work"), &root.join("work").join(file))
                })
                .transpose()?;
            return Ok(Self {
                profile: root.join("profile"),
                lab: Some(root),
                script,
                import_copy,
                show,
            });
        }
        if script.is_some() || import_copy || env::var_os("XQ_LAB").is_some() {
            return Err(invalid());
        }
        #[cfg(target_os = "macos")]
        let base = PathBuf::from(env::var_os("HOME").ok_or_else(invalid)?)
            .join("Library/Application Support");
        #[cfg(windows)]
        let base = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or_else(invalid)?);
        Ok(Self {
            profile: base.join(APP_ID),
            lab: None,
            script: None,
            import_copy: false,
            show,
        })
    }
    pub fn load(&self) -> io::Result<Store> {
        let mut store = Store::open(self.profile.clone());
        if let Some(root) = &self.lab {
            // 即使试验目录里放了其他版本的状态文件，也不触碰、显示或恢复外部路径。
            let base = root.join("folders");
            store
                .state
                .folders
                .retain(|path, _| path.parent() == Some(base.as_path()) && !base.is_symlink());
        }
        if self.import_copy {
            let root = self.lab.as_ref().ok_or_else(invalid)?.join("work");
            let settings = inside(&root, &root.join("settings-copy.json"))?;
            let state = inside(&root, &root.join("state-copy.json"))?;
            store.import_copy(&read_json(&settings), &read_json(&state), wall_ms());
        }
        Ok(store)
    }
}
pub struct Instance {
    _lock: File,
    request: PathBuf,
    seen: Vec<u8>,
}
impl Instance {
    pub fn claim(profile: &Path) -> io::Result<Option<Self>> {
        if profile.is_symlink() {
            return Err(invalid());
        }
        fs::create_dir_all(profile)?;
        let path = profile.join("xueqi-rust.instance");
        // 即便复用隔离目录，锁文件和唤起通知也不能是指向其他文件的硬链接或特殊设备。
        crate::folders::regular(&path)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        let request = profile.join("show-panel");
        let has_request = crate::folders::regular(&request)?;
        match lock.try_lock() {
            Ok(()) => {
                let seen = if has_request {
                    fs::read(&request)?
                } else {
                    Vec::new()
                };
                Ok(Some(Self {
                    _lock: lock,
                    request,
                    seen,
                }))
            }
            Err(TryLockError::WouldBlock) => {
                atomic_write(
                    &request,
                    format!("{}-{}", wall_ms(), std::process::id()).as_bytes(),
                )?;
                Ok(None)
            }
            Err(TryLockError::Error(e)) => Err(e),
        }
    }
    pub fn requested(&mut self) -> bool {
        if !crate::folders::regular(&self.request).unwrap_or(false) {
            return false;
        }
        let Ok(bytes) = fs::read(&self.request) else {
            return false;
        };
        if self.seen == bytes {
            return false;
        }
        self.seen = bytes;
        true
    }
}
