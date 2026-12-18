//! 隔离替身。只在试验根目录写一份图标字节映射，绝不修改被选择的目录本身。
use super::*;
pub struct Sandbox {
    pub root: PathBuf,
}
impl Sandbox {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
    // 一次只新建一层。若中间目录被换成别名、符号链接或连接点，先拒绝，再考虑子目录。
    fn directory(parent: &Path, leaf: &str) -> io::Result<PathBuf> {
        if leaf.is_empty()
            || leaf.starts_with('.')
            || leaf.contains(['/', '\\', ':', '\0'])
            || leaf.ends_with([' ', '.'])
            || parent.canonicalize()? != parent
            || !parent.is_dir()
        {
            return Err(invalid());
        }
        let path = parent.join(leaf);
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        if !crate::profile::inside(parent, &path)?.is_dir() {
            return Err(invalid());
        }
        Ok(path)
    }
    pub fn fixture_folder(&self, leaf: &str) -> io::Result<PathBuf> {
        let base = Self::directory(&self.root, "folders")?;
        Self::directory(&base, leaf)
    }
    pub fn system_file(&self, dir: &Path) -> io::Result<PathBuf> {
        let id = self.identity(dir)?;
        let base = Self::directory(&self.root, "simulated-icons")?;
        Ok(base.join(format!("{}-{}.json", id.volume, id.file)))
    }
    pub fn read(&self, dir: &Path) -> io::Result<Option<String>> {
        let p = self.system_file(dir)?;
        if !regular(&p)? {
            return Ok(None);
        }
        Ok(serde_json::from_slice(&fs::read(p)?)?)
    }
    pub fn set(&self, dir: &Path, image: Option<String>) -> io::Result<()> {
        atomic_write(&self.system_file(dir)?, &serde_json::to_vec(&image)?)
    }
}
impl IconOps for Sandbox {
    fn identity(&self, dir: &Path) -> io::Result<Identity> {
        let base = self.root.join("folders");
        if !dir.starts_with(&base)
            || dir == base
            || crate::profile::inside(&self.root, &base).is_err()
            || dir
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            || !dir.canonicalize()?.starts_with(base.canonicalize()?)
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        #[cfg(target_os = "macos")]
        {
            super::mac::identity(dir)
        }
        #[cfg(windows)]
        {
            super::win::identity(dir)
        }
    }
    fn snapshot(&self, dir: &Path) -> io::Result<Original> {
        Ok(Original::Sandbox {
            image: self.read(dir)?,
        })
    }
    fn fingerprint(&self, dir: &Path) -> io::Result<String> {
        Ok(digest(&serde_json::to_vec(&self.read(dir)?)?))
    }
    fn planned(&self, _: &Path, images: &Images, _: &[Owned]) -> io::Result<Option<String>> {
        Ok(Some(digest(&serde_json::to_vec(&Some(
            STANDARD.encode(&images.png),
        ))?)))
    }
    fn install(&self, dir: &Path, images: &Images, _: &[Owned]) -> io::Result<()> {
        self.set(dir, Some(STANDARD.encode(&images.png)))
    }
    fn restore(&self, dir: &Path, backup: &Original, _: &[Owned]) -> io::Result<()> {
        let Original::Sandbox { image } = backup else {
            return Err(invalid());
        };
        self.set(dir, image.clone())
    }
}
