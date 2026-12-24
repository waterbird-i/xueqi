//! 安装器没有任意目标参数。清单名称是固定能力集合，注册信息从不充当待执行命令或待写路径。
//! 以当前包内嵌摘要为根，额外核对本次安装留下的用户、卷、目录、文件身份和属性。
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};
use windows_sys::Win32::Storage::FileSystem::*;
pub const EXE: &str = "XueqiRust.exe";
pub const REMOVE: &str = "Uninstall.exe";
pub const LINK: &str = "雪栖.lnk";
pub const LEGACY_LINK: &str = "雪栖 Rust.lnk";
pub const FILES: [&str; 7] = [
    EXE,
    "WebView2Loader.dll",
    "LICENSE",
    "NOTICE.md",
    "WebView2-LICENSE.txt",
    "ThirdParty.txt",
    REMOVE,
];
pub const ALL: [&str; 8] = members(LINK);
const fn members(link: &'static str) -> [&'static str; 8] {
    [
        FILES[0], FILES[1], FILES[2], FILES[3], FILES[4], FILES[5], FILES[6], link,
    ]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stamp {
    pub volume: u64,
    pub id: [u8; 16],
    pub attrs: u32,
    pub sha256: String,
}
impl Stamp {
    fn valid(&self, dir: bool) -> bool {
        self.id != [0; 16]
            && local(self.attrs, 1, dir)
            && if dir {
                self.sha256.is_empty()
            } else {
                valid_sha(&self.sha256)
            }
    }
}
// 安装目录的策略比手动选中的图标目录更窄。任何重解析点都不是有效的管理目标。
pub fn local(attrs: u32, links: u32, dir: bool) -> bool {
    (attrs & FILE_ATTRIBUTE_DIRECTORY != 0) == dir
        && (dir || links == 1)
        && attrs
            & (FILE_ATTRIBUTE_REPARSE_POINT
                | FILE_ATTRIBUTE_OFFLINE
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
                | FILE_ATTRIBUTE_DEVICE)
            == 0
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    pub schema: u32,
    // 旧安装只在注册表中保存版本号，回滚时要原样写回，不能改动序列化清单。
    #[serde(skip)]
    pub legacy_version: Option<&'static str>,
    pub manager: String,
    pub root: Stamp,
    pub members: BTreeMap<String, Stamp>,
}
impl Proof {
    // 旧快捷方式只按已有清单识别，不能凭磁盘上碰巧同名的文件接管安装。
    pub fn link(&self) -> &'static str {
        if self.members.contains_key(LEGACY_LINK) {
            LEGACY_LINK
        } else {
            LINK
        }
    }
}
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct State {
    pub root: Option<Stamp>,
    pub members: BTreeMap<String, Stamp>,
    pub registered: Option<Proof>,
}
pub struct Source {
    pub manager: String,
    // 同一安装包编译时内嵌 6 个载荷和独立生成的卸载器摘要。卸载者不能凭路径自行授权。
    pub pinned: BTreeMap<String, String>,
}
pub fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}
pub fn require(value: bool) -> io::Result<()> {
    value.then_some(()).ok_or_else(denied)
}
pub fn valid_sha(v: &str) -> bool {
    v.len() == 64
        && v.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    First,
    Reuse,
    Repair(Vec<&'static str>),
    Retire,
    Upgrade,
}
pub fn plan(source: &Source, live: &State, retiring: bool) -> io::Result<Plan> {
    let expected = if retiring { &FILES[..6] } else { &FILES[..] };
    require(
        valid_sha(&source.manager)
            && source.pinned.len() == expected.len()
            && expected
                .iter()
                .all(|n| source.pinned.get(*n).is_some_and(|v| valid_sha(v))),
    )?;
    let Some(previous) = &live.registered else {
        require(!retiring && live.root.is_none() && live.members.is_empty())?;
        return Ok(Plan::First);
    };
    // 另一版本留下的完整安装只能整体换装，不能借修复或卸载接管。
    let names = members(previous.link());
    let upgrade = previous.link() != LINK
        || previous.manager != source.manager
        || FILES.iter().any(|n| {
            source
                .pinned
                .get(*n)
                .is_some_and(|s| previous.members.get(*n).is_none_or(|old| old.sha256 != *s))
        });
    require(
        previous.schema == 1
            && valid_sha(&previous.manager)
            && !(upgrade && retiring)
            && previous.root.valid(true)
            && live.root.as_ref() == Some(&previous.root)
            && previous.members.len() == ALL.len()
            && live.members.keys().all(|n| names.contains(&n.as_str())),
    )?;
    let mut missing = vec![];
    for name in names {
        let old = previous.members.get(name).ok_or_else(denied)?;
        require(old.valid(false))?;
        if let Some(current) = live.members.get(name) {
            // 文件名和 SHA 相同依然不能证明一份替换的文件属于本安装。
            require(current == old)?;
        } else {
            require(name != EXE && name != REMOVE)?;
            missing.push(name);
        }
    }
    if upgrade {
        Ok(Plan::Upgrade)
    } else if retiring {
        Ok(Plan::Retire)
    } else if missing.is_empty() {
        Ok(Plan::Reuse)
    } else {
        Ok(Plan::Repair(missing))
    }
}

/// 每个实现还须在实际写入点做独占创建、父链校验与同一身份回读。已有文件没有覆盖接口。
pub trait Host {
    fn observe(&self) -> io::Result<State>;
    fn create_root(&mut self) -> io::Result<Stamp>;
    fn create_member(&mut self, name: &'static str, root: &Stamp) -> io::Result<Stamp>;
    /// 只允许空注册位置的首次发布，或在精确匹配旧清单时更新登记。失败时应恢复旧值。
    fn publish(&mut self, before: Option<&Proof>, after: Option<&Proof>) -> io::Result<()>;
    fn recycle_member(&mut self, name: &'static str, root: &Stamp, stamp: &Stamp)
    -> io::Result<()>;
    fn recycle_empty(&mut self, root: &Stamp) -> io::Result<()>;
}
pub fn install(host: &mut impl Host, source: &Source) -> io::Result<Plan> {
    let initial = host.observe()?;
    let task = plan(source, &initial, false)?;
    let names = match &task {
        Plan::Reuse => return Ok(task),
        Plan::First => &ALL[..],
        Plan::Repair(missing) => missing.as_slice(),
        Plan::Retire | Plan::Upgrade => return Err(denied()),
    };
    let mut expected = initial.clone();
    let root = match &expected.root {
        Some(existing) => existing.clone(),
        None => host.create_root()?,
    };
    expected.root = Some(root.clone());
    let mut created = vec![];
    let mut published = false;
    let result = (|| {
        for &name in names {
            require(host.observe()? == expected)?;
            let inserted = host.create_member(name, &root)?;
            created.push((name, inserted.clone()));
            require(
                inserted.valid(false)
                    && source
                        .pinned
                        .get(name)
                        .is_none_or(|s| *s == inserted.sha256),
            )?;
            expected.members.insert(name.to_owned(), inserted);
        }
        require(host.observe()? == expected)?;
        let proof = Proof {
            schema: 1,
            legacy_version: None,
            manager: source.manager.clone(),
            root: root.clone(),
            members: expected.members.clone(),
        };
        host.publish(initial.registered.as_ref(), Some(&proof))?;
        published = true;
        expected.registered = Some(proof);
        let final_state = host.observe()?;
        require(expected == final_state && plan(source, &final_state, false)? == Plan::Reuse)
    })();
    if let Err(error) = result {
        if published {
            host.publish(expected.registered.as_ref(), initial.registered.as_ref())?;
        }
        // 只回收此次新建且身份与字节仍匹配的条目。外来内容出现时保留现场，绝不递归清目录。
        let mut complete = true;
        for (name, stamp) in created.into_iter().rev() {
            complete &= host.recycle_member(name, &root, &stamp).is_ok();
        }
        if initial.root.is_none() && complete {
            host.recycle_empty(&root)?;
        }
        require(complete)?;
        return Err(error);
    }
    Ok(task)
}

/// 先验证并暂存本版所有在场成员，再撤本路径自己的登录值和精确确认过的成员。
/// 回滚仅可独占补回本轮刚回收的内容；身份变化时停在当前现场，不触碰替换文件。
pub trait Retirement: Host {
    fn preserve(&self, name: &'static str, expected: &Stamp) -> io::Result<Vec<u8>>;
    fn recreate(&mut self, name: &'static str, bytes: &[u8], root: &Stamp) -> io::Result<Stamp>;
    fn withdraw_login(&mut self) -> io::Result<bool>;
    fn rollback_login(&mut self) -> io::Result<()>;
}
pub fn retire(host: &mut impl Retirement, source: &Source) -> io::Result<()> {
    let old = host.observe()?;
    require(plan(source, &old, true)? == Plan::Retire)?;
    let root = old.root.as_ref().ok_or_else(denied)?;
    let proof = old.registered.as_ref().ok_or_else(denied)?;
    let mut originals = BTreeMap::new();
    for name in ALL.into_iter().filter(|n| old.members.contains_key(*n)) {
        originals.insert(name, host.preserve(name, &old.members[name])?);
    }
    require(host.observe()? == old)?;
    let login = host.withdraw_login()?;
    let mut pending = old.clone();
    let result = (|| {
        for name in ALL
            .into_iter()
            .rev()
            .filter(|n| old.members.contains_key(*n))
        {
            require(host.observe()? == pending)?;
            host.recycle_member(name, root, &old.members[name])?;
            pending.members.remove(name);
        }
        require(host.observe()? == pending)?;
        host.publish(Some(proof), None)?;
        pending.registered = None;
        require(host.observe()? == pending)?;
        host.recycle_empty(root)
    })();
    if let Err(error) = result {
        let observed = host.observe()?;
        // Shell 可能成功完成最终回收后丢失回执。所有自有项确已消失时无需重建。
        if pending.registered.is_none()
            && pending.members.is_empty()
            && observed == State::default()
        {
            return Ok(());
        }
        require(observed == pending)?;
        let mut restored = proof.clone();
        for (name, bytes) in originals {
            if !pending.members.contains_key(name) {
                require(host.observe()? == pending)?;
                let saved = host.recreate(name, &bytes, root)?;
                require(
                    saved.valid(false)
                        && saved.sha256 == proof.members[name].sha256
                        && saved.attrs == proof.members[name].attrs,
                )?;
                pending.members.insert(name.into(), saved.clone());
                restored.members.insert(name.into(), saved);
            }
        }
        require(host.observe()? == pending)?;
        if pending.registered.as_ref() != Some(&restored) {
            host.publish(pending.registered.as_ref(), Some(&restored))?;
        }
        pending.registered = Some(restored);
        require(host.observe()? == pending && plan(source, &pending, true)? == Plan::Retire)?;
        if login {
            host.rollback_login()?;
        }
        return Err(error);
    }
    Ok(())
}

/// 换装另一版本。先暂存全部旧成员，再逆序回收、独占创建新成员，最后替换注册清单。
/// 失败时只回收本轮新建的成员，按暂存内容补回旧版并恢复其清单。
pub fn upgrade(host: &mut impl Retirement, source: &Source) -> io::Result<()> {
    let old = host.observe()?;
    require(plan(source, &old, false)? == Plan::Upgrade)?;
    let root = old.root.clone().ok_or_else(denied)?;
    let proof = old.registered.clone().ok_or_else(denied)?;
    let previous = members(proof.link());
    let mut originals = BTreeMap::new();
    for name in previous
        .into_iter()
        .filter(|n| old.members.contains_key(*n))
    {
        originals.insert(name, host.preserve(name, &old.members[name])?);
    }
    require(host.observe()? == old)?;
    let mut pending = old.clone();
    let mut created = vec![];
    let result = (|| {
        for name in previous
            .into_iter()
            .rev()
            .filter(|n| old.members.contains_key(*n))
        {
            require(host.observe()? == pending)?;
            host.recycle_member(name, &root, &old.members[name])?;
            pending.members.remove(name);
        }
        for name in ALL {
            require(host.observe()? == pending)?;
            let inserted = host.create_member(name, &root)?;
            created.push((name, inserted.clone()));
            pending.members.insert(name.to_owned(), inserted.clone());
            require(
                inserted.valid(false)
                    && source
                        .pinned
                        .get(name)
                        .is_none_or(|s| *s == inserted.sha256),
            )?;
        }
        require(host.observe()? == pending)?;
        let next = Proof {
            schema: 1,
            legacy_version: None,
            manager: source.manager.clone(),
            root: root.clone(),
            members: pending.members.clone(),
        };
        host.publish(Some(&proof), Some(&next))?;
        pending.registered = Some(next);
        let final_state = host.observe()?;
        require(final_state == pending && plan(source, &final_state, false)? == Plan::Reuse)
    })();
    let Err(error) = result else {
        return Ok(());
    };
    if pending.registered.as_ref() != Some(&proof) {
        host.publish(pending.registered.as_ref(), Some(&proof))?;
        pending.registered = Some(proof.clone());
    }
    for (name, stamp) in created.into_iter().rev() {
        require(host.observe()? == pending)?;
        host.recycle_member(name, &root, &stamp)?;
        pending.members.remove(name);
    }
    let mut restored = proof.clone();
    for (name, bytes) in originals {
        if !pending.members.contains_key(name) {
            require(host.observe()? == pending)?;
            let saved = host.recreate(name, &bytes, &root)?;
            require(
                saved.valid(false)
                    && saved.sha256 == proof.members[name].sha256
                    && saved.attrs == proof.members[name].attrs,
            )?;
            pending.members.insert(name.into(), saved.clone());
            restored.members.insert(name.into(), saved);
        }
    }
    require(host.observe()? == pending)?;
    if restored != proof {
        host.publish(Some(&proof), Some(&restored))?;
    }
    Err(error)
}
