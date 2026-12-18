use super::*;
use crate::platform::Native;
use std::{
    ffi::{CStr, CString},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
};

const INFO: &CStr = c"com.apple.FinderInfo";
const RESOURCE: &CStr = c"com.apple.ResourceFork";
pub(super) fn identity(dir: &Path) -> io::Result<Identity> {
    check_dir(dir)?;
    let meta = fs::symlink_metadata(dir)?;
    Ok(Identity {
        volume: meta.dev(),
        file: meta.ino(),
    })
}
fn path(p: &Path) -> io::Result<CString> {
    CString::new(p.as_os_str().as_bytes()).map_err(|_| invalid())
}
fn attribute(p: &Path, key: &CStr) -> io::Result<Option<String>> {
    let p = path(p)?;
    let read = |buf: *mut libc::c_void, n| unsafe {
        libc::getxattr(p.as_ptr(), key.as_ptr(), buf, n, 0, libc::XATTR_NOFOLLOW)
    };
    let size = read(std::ptr::null_mut(), 0);
    if size < 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::ENOATTR) {
            return Ok(None);
        }
        return Err(err);
    }
    if size > 16 * 1024 * 1024 {
        return Err(invalid());
    }
    let mut bytes = vec![0u8; size as usize];
    if read(bytes.as_mut_ptr().cast(), bytes.len()) != size {
        return Err(io::Error::last_os_error());
    }
    Ok(Some(STANDARD.encode(bytes)))
}
fn put_attr(p: &Path, key: &CStr, value: &Option<String>) -> io::Result<()> {
    let p = path(p)?;
    let Some(text) = value else {
        // NSWorkspace 可能会补写原先并不存在的资源叉。仅还原这次已核验的 Icon 文件元数据。
        let result = unsafe { libc::removexattr(p.as_ptr(), key.as_ptr(), libc::XATTR_NOFOLLOW) };
        if result < 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::ENOATTR) {
                return Err(e);
            }
        }
        return Ok(());
    };
    let bytes = decode(text)?;
    let result = unsafe {
        libc::setxattr(
            p.as_ptr(),
            key.as_ptr(),
            bytes.as_ptr().cast(),
            bytes.len(),
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn icon_path(dir: &Path) -> PathBuf {
    dir.join("Icon\r")
}
fn finder_bytes(value: Option<&str>) -> io::Result<[u8; 32]> {
    match value {
        None => Ok([0; 32]),
        Some(s) => decode(s)?.try_into().map_err(|_| invalid()),
    }
}
fn icon_flag(dir: &Path) -> io::Result<bool> {
    Ok(finder_bytes(attribute(dir, INFO)?.as_deref())?[8] & 4 != 0)
}
fn restore_plan(info: Option<&str>, image: Option<&MacIcon>) -> io::Result<[u8; 32]> {
    let old = finder_bytes(info)?;
    if let Some(image) = image {
        finder_bytes(image.finder.as_deref())?;
        if let Some(encoded) = image.resource.as_deref()
            && decode(encoded)?.len() > 16 * 1024 * 1024
        {
            return Err(invalid());
        }
    } else if old[8] & 4 != 0 {
        // 标记表明先前有自定义图标，却缺少原件时，必须在调用 NSWorkspace 之前拒绝清空。
        return Err(invalid());
    }
    Ok(old)
}
fn merge_finder_flag(mut current: [u8; 32], previous: [u8; 32]) -> Option<String> {
    if (current[8] ^ previous[8]) & 4 == 0 {
        return None;
    }
    current[8] = (current[8] & !4) | (previous[8] & 4);
    Some(STANDARD.encode(current))
}
fn custom(dir: &Path) -> io::Result<bool> {
    let flag = icon_flag(dir)?;
    let exists = regular(&icon_path(dir))?;
    if flag && !exists {
        return Err(invalid());
    }
    Ok(exists)
}
impl IconOps for Native {
    fn identity(&self, dir: &Path) -> io::Result<Identity> {
        identity(dir)
    }
    fn snapshot(&self, dir: &Path) -> io::Result<Original> {
        let finder = attribute(dir, INFO)?;
        let icon = if custom(dir)? {
            let p = icon_path(dir);
            let png = self.copy_icon(dir)?;
            validate_png(&png, 512)?;
            Some(MacIcon {
                png: STANDARD.encode(png),
                data: STANDARD.encode(fs::read(&p)?),
                resource: attribute(&p, RESOURCE)?,
                finder: attribute(&p, INFO)?,
            })
        } else {
            None
        };
        Ok(Original::Mac { icon, finder })
    }
    fn fingerprint(&self, dir: &Path) -> io::Result<String> {
        let p = icon_path(dir);
        if !custom(dir)? {
            return Ok(digest(b"default"));
        }
        let bytes = fs::read(&p)?;
        let fork = attribute(&p, RESOURCE)?;
        let finder = attribute(&p, INFO)?;
        let flag = icon_flag(dir)?;
        Ok(digest(&serde_json::to_vec(&(
            digest(&bytes),
            fork,
            finder,
            flag,
        ))?))
    }
    fn install(&self, dir: &Path, images: &Images, _: &[Owned]) -> io::Result<()> {
        self.write_icon(dir, &images.png)?;
        if !custom(dir)? || !icon_flag(dir)? {
            return Err(invalid());
        }
        Ok(())
    }
    fn restore(&self, dir: &Path, original: &Original, _: &[Owned]) -> io::Result<()> {
        let Original::Mac { icon, finder } = original else {
            return Err(invalid());
        };
        let previous = restore_plan(finder.as_deref(), icon.as_ref())?;
        if let Some(icon) = icon {
            let png = decode(&icon.png)?;
            validate_png(&png, 512)?;
            let data = decode(&icon.data)?;
            self.write_icon(dir, &png)?;
            let p = icon_path(dir);
            if !regular(&p)? {
                return Err(invalid());
            }
            // NSWorkspace 会重新编码图标。恢复原始数据叉与资源叉，保留首次保存时的图像。
            if fs::read(&p)? != data {
                use std::os::unix::fs::OpenOptionsExt;
                let mut file = OpenOptions::new()
                    .write(true)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(&p)?;
                if file.metadata()?.nlink() != 1 {
                    return Err(invalid());
                }
                file.set_len(0)?;
                file.write_all(&data)?;
                file.sync_all()?;
            }
            put_attr(&p, RESOURCE, &icon.resource)?;
            put_attr(&p, INFO, &icon.finder)?;
        } else {
            self.write_icon(dir, &[])?;
        }
        // 只复位自定义图标位，避免覆盖用户后来更改的其他 Finder 标签。
        let live = finder_bytes(attribute(dir, INFO)?.as_deref())?;
        if let Some(merged) = merge_finder_flag(live, previous) {
            put_attr(dir, INFO, &Some(merged))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_never_clears_a_flagged_original_without_its_backup() {
        let mut marked = [0; 32];
        marked[8] = 4;
        let original = STANDARD.encode(marked);
        assert!(restore_plan(Some(&original), None).is_err());
        assert!(restore_plan(Some(&STANDARD.encode([0; 31])), None).is_err());
        let mut image = MacIcon {
            png: String::new(),
            data: String::new(),
            resource: Some("not base64".into()),
            finder: None,
        };
        assert!(restore_plan(Some(&original), Some(&image)).is_err());
        image.resource = Some(STANDARD.encode([1, 7, 0, 255]));
        image.finder = Some(STANDARD.encode([0; 33]));
        assert!(restore_plan(Some(&original), Some(&image)).is_err());
        image.finder = None;
        assert_eq!(restore_plan(Some(&original), Some(&image)).unwrap(), marked);
        assert_eq!(restore_plan(None, None).unwrap(), [0; 32]);
    }

    #[test]
    fn finder_restore_preserves_every_other_live_bit() {
        for now in 0..=u8::MAX {
            for previous in [0, 4] {
                let mut current = [0x5a; 32];
                current[8] = now;
                let mut old = [0x24; 32];
                old[8] = previous;
                let changed = merge_finder_flag(current, old);
                assert_eq!(changed.is_some(), now & 4 != previous);
                let merged = changed
                    .map(|s| finder_bytes(Some(&s)).unwrap())
                    .unwrap_or(current);
                current[8] = (now & !4) | previous;
                assert_eq!(merged, current);
            }
        }
    }
}
