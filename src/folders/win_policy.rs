//! Windows 的属性快照包括卷与同步提供程序控制的位。写入计划只描述我们能设置的位。
//! 完整原件仍保存全部 32 位，最终还原另核对原始字节及压缩、加密等元数据。
use super::*;
use windows_sys::Win32::{
    Storage::FileSystem::*,
    System::SystemServices::{IO_REPARSE_TAG_CLOUD, IO_REPARSE_TAG_CLOUD_MASK},
};

const EDITABLE: u32 = FILE_ATTRIBUTE_ARCHIVE
    | FILE_ATTRIBUTE_HIDDEN
    | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED
    | FILE_ATTRIBUTE_READONLY
    | FILE_ATTRIBUTE_SYSTEM
    | FILE_ATTRIBUTE_TEMPORARY;
const RECALL: u32 =
    FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
pub(super) const STORAGE: u32 = FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_ENCRYPTED;
pub(super) const ICON_ATTRS: u32 = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;

pub(super) fn writable(attributes: u32) -> u32 {
    match attributes & EDITABLE {
        0 => FILE_ATTRIBUTE_NORMAL,
        bits => bits,
    }
}
pub(super) fn local(attributes: u32, tag: Option<u32>) -> bool {
    if attributes & RECALL != 0 {
        return false;
    }
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        return tag.is_none();
    }
    // 仅接受明确定义的本地云目录。未知 tag、目录联接、符号链接及云文件均拒绝。
    attributes & FILE_ATTRIBUTE_DIRECTORY != 0
        && tag.is_some_and(|t| t & !IO_REPARSE_TAG_CLOUD_MASK == IO_REPARSE_TAG_CLOUD)
}
pub(super) fn destination(dir_attrs: u32, owned: &[Owned]) -> io::Result<Original> {
    let latest = owned.last().ok_or_else(invalid)?;
    Ok(Original::Windows {
        ini: Some(STANDARD.encode(desktop_ini(&latest.name)?)),
        ini_attrs: Some(ICON_ATTRS),
        dir_attrs: dir_attrs | FILE_ATTRIBUTE_READONLY,
    })
}
pub(super) fn intent(value: &Original) -> io::Result<String> {
    let Original::Windows {
        ini,
        ini_attrs,
        dir_attrs,
    } = value
    else {
        return Err(invalid());
    };
    if ini.is_some() != ini_attrs.is_some() {
        return Err(invalid());
    }
    Ok(digest(&serde_json::to_vec(&Original::Windows {
        ini: ini.clone(),
        ini_attrs: ini_attrs.map(writable),
        dir_attrs: writable(*dir_attrs),
    })?))
}
pub(super) fn restored(live: &Original, old: &Original) -> io::Result<bool> {
    let storage = |v: &Original| {
        if let Original::Windows {
            ini_attrs,
            dir_attrs,
            ..
        } = v
        {
            Some((ini_attrs.map(|a| a & STORAGE), dir_attrs & STORAGE))
        } else {
            None
        }
    };
    Ok(intent(live)? == intent(old)? && storage(live) == storage(old))
}
/// 只允许写盘前可精确列举的中间状态。失败回读的任意内容不能转成下一次的写授权。
pub(super) fn checkpoints(from: &Original, to: &Original) -> io::Result<Vec<String>> {
    let Original::Windows {
        ini,
        ini_attrs,
        dir_attrs,
    } = from
    else {
        return Err(invalid());
    };
    let Original::Windows {
        ini: next,
        ini_attrs: next_flags,
        ..
    } = to
    else {
        return Err(invalid());
    };
    let mut steps = Vec::new();
    if let Some(old) = *ini_attrs
        && old & FILE_ATTRIBUTE_READONLY != 0
    {
        steps.push(intent(&Original::Windows {
            ini: ini.clone(),
            ini_attrs: Some(old & !FILE_ATTRIBUTE_READONLY),
            dir_attrs: *dir_attrs,
        })?);
    }
    for flags in [
        *next_flags,
        next_flags.map(|f| f & !FILE_ATTRIBUTE_READONLY),
    ] {
        let step = intent(&Original::Windows {
            ini: next.clone(),
            ini_attrs: flags,
            dir_attrs: *dir_attrs,
        })?;
        if !steps.contains(&step) {
            steps.push(step);
        }
    }
    steps.push(intent(to)?);
    Ok(steps)
}
#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::SystemServices::*;
    #[test]
    fn policy_excludes_recall_links_and_redirects_but_supports_local_cloud_folders() {
        let folder = FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT;
        assert!(local(FILE_ATTRIBUTE_DIRECTORY, None));
        assert!(local(
            FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_COMPRESSED,
            None
        ));
        for mask in 0..=15 {
            let cloud = IO_REPARSE_TAG_CLOUD | mask << 12;
            assert!(local(folder, Some(cloud)));
            assert!(local(folder | FILE_ATTRIBUTE_PINNED, Some(cloud)));
            assert!(!local(FILE_ATTRIBUTE_REPARSE_POINT, Some(cloud)));
            for unavailable in [
                FILE_ATTRIBUTE_OFFLINE,
                FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
                FILE_ATTRIBUTE_RECALL_ON_OPEN,
            ] {
                assert!(!local(folder | unavailable, Some(cloud)));
                assert!(!local(FILE_ATTRIBUTE_DIRECTORY | unavailable, None));
            }
        }
        for tag in [
            None,
            Some(IO_REPARSE_TAG_SYMLINK),
            Some(IO_REPARSE_TAG_MOUNT_POINT),
            Some(0),
            Some(0xffff_ffff),
        ] {
            assert!(!local(folder, tag));
        }
    }
    #[test]
    fn installed_bytes_match_with_inherited_compression_or_encryption() {
        let icon = Owned {
            name: ".xueqi-rust-1-2-3.ico".into(),
            sha256: digest(&[1]),
        };
        let planned = destination(FILE_ATTRIBUTE_DIRECTORY, std::slice::from_ref(&icon)).unwrap();
        for inherited in [
            0,
            FILE_ATTRIBUTE_COMPRESSED,
            FILE_ATTRIBUTE_ENCRYPTED,
            STORAGE,
            FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_PINNED,
        ] {
            assert_eq!(
                writable(inherited | FILE_ATTRIBUTE_DIRECTORY),
                FILE_ATTRIBUTE_NORMAL
            );
            assert_eq!(writable(inherited | ICON_ATTRS), ICON_ATTRS);
            let mut observed = planned.clone();
            if let Original::Windows {
                ini_attrs,
                dir_attrs,
                ..
            } = &mut observed
            {
                *ini_attrs = Some(ICON_ATTRS | inherited);
                *dir_attrs |= inherited;
            }
            assert_eq!(intent(&observed).unwrap(), intent(&planned).unwrap());
            if let Original::Windows { ini, .. } = &mut observed {
                *ini = Some(STANDARD.encode([1, 2, 3]));
            }
            assert_ne!(intent(&observed).unwrap(), intent(&planned).unwrap());
        }
    }
    #[test]
    fn recovery_limits_each_check_to_the_intended_bytes_and_mutable_flags() {
        let old = Original::Windows {
            ini: Some(STANDARD.encode([0, 255, 0, 4])),
            ini_attrs: Some(0x27 | FILE_ATTRIBUTE_ENCRYPTED),
            dir_attrs: 0x10,
        };
        let target = Original::Windows {
            ini: Some(STANDARD.encode([2, 5, 8])),
            ini_attrs: Some(6),
            dir_attrs: 0x11,
        };
        let steps = checkpoints(&old, &target).unwrap();
        for (bytes, attrs, dir, allowed) in [
            (vec![0, 255, 0, 4], 0x26, 0x10, true),
            (vec![2, 5, 8], 0x806, 0x10, true),
            (vec![2, 5, 8], 0x6, 0x11, true),
            (vec![0, 255, 0, 5], 0x26, 0x10, false),
            (vec![2, 5, 8], 0x7, 0x11, false),
            (vec![9, 9, 9], 0x6, 0x11, false),
        ] {
            let value = Original::Windows {
                ini: Some(STANDARD.encode(bytes)),
                ini_attrs: Some(attrs),
                dir_attrs: dir,
            };
            assert_eq!(steps.contains(&intent(&value).unwrap()), allowed);
        }
        let none = Original::Windows {
            ini: None,
            ini_attrs: None,
            dir_attrs: 0x10,
        };
        assert!(
            checkpoints(&target, &none)
                .unwrap()
                .contains(&intent(&none).unwrap())
        );
        assert!(
            intent(&Original::Windows {
                ini: None,
                ini_attrs: Some(7),
                dir_attrs: 0x10
            })
            .is_err()
        );
    }
    #[test]
    fn restoring_checks_inherited_storage_without_claiming_provider_bits() {
        let original = Original::Windows {
            ini: Some(STANDARD.encode([0xff, 0x00, 0x04])),
            ini_attrs: Some(0x827),
            dir_attrs: 0x810,
        };
        for (attrs, extra, valid) in [
            (0x827, 0, true),
            (0x827, FILE_ATTRIBUTE_PINNED, true),
            (0x27, 0, false),
            (0x825, 0, false),
            (0x827, FILE_ATTRIBUTE_ENCRYPTED, false),
        ] {
            let now = Original::Windows {
                ini: Some(STANDARD.encode([0xff, 0x00, 0x04])),
                ini_attrs: Some(attrs),
                dir_attrs: 0x810 | extra,
            };
            assert_eq!(restored(&now, &original).unwrap(), valid);
        }
        let edited = Original::Windows {
            ini: Some(STANDARD.encode([0xff, 0x00, 0x05])),
            ini_attrs: Some(0x827),
            dir_attrs: 0x810,
        };
        assert!(!restored(&edited, &original).unwrap());
    }
}
