//! WebView2 的窗口型内部控件可能自行注册 OLE 目标。只接管当前面板及已核实的浏览器子窗口。
//! 保留 WebView2 的点击、滚轮与可访问性。拖放路径仅保存在宿主进程，页面只收到一次性授权编号。
use super::{Event, Point, host, modal, post, screen, shell};
use crate::platform::drop_ticket;
use ::windows::{
    Win32::{
        Foundation::{DRAGDROP_E_ALREADYREGISTERED, HWND, POINTL},
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
            Ole::{
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget,
                IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
    },
    core::{Interface, Ref, Result as WinResult, implement, w},
};
use std::{cell::Cell, collections::BTreeMap, path::PathBuf, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND as Raw, POINT},
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
    System::Threading::GetCurrentProcessId,
    UI::{HiDpi::GetDpiForWindow, Shell::DragAcceptFiles, WindowsAndMessaging::*},
};
thread_local! {
    static SERIAL: Cell<usize>=const{Cell::new(0)};
    static FALLBACK:Cell<Option<(Raw,isize)>>=const{Cell::new(None)};
    static FIXTURE:Cell<*mut std::ffi::c_void>=const{Cell::new(null_mut())};
}

pub(super) fn fallback(root: Raw) -> bool {
    FALLBACK
        .get()
        .is_some_and(|(hwnd, cookie)| hwnd == root && host::cookie(root) == Some(cookie))
}

fn file_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}
#[derive(Clone, Copy)]
struct Parent {
    root: Raw,
    browser: Option<u32>,
    cookie: Option<isize>,
    scripted: bool,
}
impl Parent {
    fn owns(self, raw: Raw) -> bool {
        if self.cookie.is_none() || host::cookie(self.root) != self.cookie {
            return false;
        }
        if raw == self.root {
            return true;
        }
        let mut pid = 0;
        unsafe {
            IsChild(self.root, raw) != 0
                && GetAncestor(raw, GA_ROOT) == self.root
                && GetWindowThreadProcessId(raw, &mut pid) != 0
                && (pid == GetCurrentProcessId() || self.browser == Some(pid))
        }
    }
    fn marked(self, raw: Raw, key: usize) -> bool {
        self.owns(raw)
            && unsafe { GetPropW(raw, w!("XueqiRust.DirectoryDrop").as_ptr()) } as usize == key
    }
}

#[implement(IDropTarget)]
struct DirectoryDrop {
    parent: Parent,
    hwnd: Raw,
    key: usize,
    compatible: Cell<bool>,
}
impl DirectoryDrop {
    fn allowed(&self, data: &IDataObject) -> bool {
        !self.parent.scripted || data.as_raw() == FIXTURE.get()
    }
    fn position(&self, pt: &POINTL) -> Option<Point> {
        let root = self.parent.root;
        if !self.parent.marked(self.hwnd, self.key) || !screen::visible(root) || modal::busy() {
            return None;
        }
        let mut p = POINT { x: pt.x, y: pt.y };
        let top = unsafe { WindowFromPoint(p) };
        if !self.parent.owns(top) || top != self.hwnd && unsafe { IsChild(self.hwnd, top) } == 0 {
            return None;
        }
        let scale = unsafe { GetDpiForWindow(root) } as f64 / 96.;
        if scale <= 0. || unsafe { ScreenToClient(root, &mut p) } == 0 {
            return None;
        }
        Some(Point::new(p.x as f64 / scale, p.y as f64 / scale))
    }
    fn hover(&self, point: &POINTL, effect: *mut DROPEFFECT) -> Option<(u64, Point)> {
        let effect = unsafe { effect.as_mut() }?;
        let allowed = effect.0 & DROPEFFECT_COPY.0 != 0;
        *effect = DROPEFFECT_NONE;
        if !allowed || !self.compatible.get() {
            return None;
        }
        let p = self.position(point).unwrap_or(Point::new(-1., -1.));
        post(Event::Hover(p));
        let ticket = drop_ticket(p)?;
        *effect = DROPEFFECT_COPY;
        Some((ticket, p))
    }
}

impl IDropTarget_Impl for DirectoryDrop_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        self.compatible.set(
            data.as_ref().is_some_and(|d| {
                self.allowed(d) && unsafe { d.QueryGetData(&file_format()) }.is_ok()
            }),
        );
        self.hover(pt, effect);
        Ok(())
    }
    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        self.hover(pt, effect);
        Ok(())
    }
    fn DragLeave(&self) -> WinResult<()> {
        self.compatible.set(false);
        post(Event::Hover(Point::new(-1., -1.)));
        Ok(())
    }
    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let destination = self.hover(pt, effect);
        self.DragLeave()?;
        let Some((ticket, p)) = destination else {
            return Ok(());
        };
        unsafe {
            *effect = DROPEFFECT_NONE;
            let data = data.ok()?;
            if !self.allowed(data) {
                return Ok(());
            }
            let mut medium = data.GetData(&file_format())?;
            // OLE 介质由源应用拥有，不能调用只适用于 WM_DROPFILES 的 DragFinish。
            let paths = if medium.tymed == TYMED_HGLOBAL.0 as u32 && !medium.u.hGlobal.0.is_null() {
                shell::paths_from_drop(medium.u.hGlobal.0)
            } else {
                vec![]
            };
            ReleaseStgMedium(&mut medium);
            // GetData 可运行异步的外部数据提供者。返回后再次核对目标和布局代次。
            if !paths.is_empty() && self.position(pt) == Some(p) && drop_ticket(p) == Some(ticket) {
                post(Event::Drop(ticket, paths, p));
                *effect = DROPEFFECT_COPY;
            }
        }
        Ok(())
    }
}

struct Bound {
    parent: Parent,
    hwnd: Raw,
    key: usize,
    target: IDropTarget,
}
impl Bound {
    fn attach(parent: Parent, hwnd: Raw) -> Option<Self> {
        if !parent.owns(hwnd) {
            return None;
        }
        let key = SERIAL.get().wrapping_add(1).max(1);
        SERIAL.set(key);
        let target: IDropTarget = DirectoryDrop {
            parent,
            hwnd,
            key,
            compatible: Cell::new(false),
        }
        .into();
        unsafe {
            let handle = HWND(hwnd);
            match RegisterDragDrop(handle, &target) {
                Err(e)
                    if e.code() == DRAGDROP_E_ALREADYREGISTERED
                        && hwnd != parent.root
                        && parent.owns(hwnd) =>
                {
                    RevokeDragDrop(handle).ok()?;
                    if !parent.owns(hwnd) {
                        return None;
                    }
                    RegisterDragDrop(handle, &target).ok()?;
                }
                other => other.ok()?,
            }
            if !parent.owns(hwnd) {
                return None;
            }
            if SetPropW(hwnd, w!("XueqiRust.DirectoryDrop").as_ptr(), key as _) == 0 {
                let _ = RevokeDragDrop(handle);
                return None;
            }
        }
        Some(Self {
            parent,
            hwnd,
            key,
            target,
        })
    }
    fn valid(&self) -> bool {
        self.parent.marked(self.hwnd, self.key)
    }
}
impl Drop for Bound {
    fn drop(&mut self) {
        if self.valid() {
            unsafe {
                RemovePropW(self.hwnd, w!("XueqiRust.DirectoryDrop").as_ptr());
                let _ = RevokeDragDrop(HWND(self.hwnd));
            }
        }
    }
}

unsafe extern "system" fn collect(child: Raw, context: isize) -> i32 {
    unsafe {
        (&mut *(context as *mut Vec<Raw>)).push(child);
    }
    1
}
pub(super) struct Registration {
    parent: Parent,
    bound: BTreeMap<Raw, Bound>,
    skipped: usize,
    failed: usize,
}
impl Registration {
    pub(super) fn attach(root: Raw, browser: Option<u32>, scripted: bool) -> Self {
        let mut reg = Self {
            parent: Parent {
                root,
                browser,
                cookie: host::cookie(root),
                scripted,
            },
            bound: BTreeMap::new(),
            skipped: 0,
            failed: 0,
        };
        reg.refresh();
        reg
    }
    pub(super) fn refresh(&mut self) {
        let parent = self.parent;
        self.bound.retain(|_, b| b.valid());
        if !parent.owns(parent.root) {
            return;
        }
        let mut children = vec![parent.root];
        unsafe {
            EnumChildWindows(
                parent.root,
                Some(collect),
                (&mut children as *mut Vec<Raw>) as isize,
            );
        }
        self.skipped = 0;
        self.failed = 0;
        for raw in children {
            if self.bound.contains_key(&raw) {
                continue;
            }
            if !parent.owns(raw) {
                self.skipped += 1;
                continue;
            }
            if let Some(bound) = Bound::attach(parent, raw) {
                self.bound.insert(raw, bound);
            } else {
                self.failed += 1;
            }
        }
        // 仅普通模式下父层 OLE 注册失败才接收系统文件消息。子窗口的 OLE 仍独立生效。
        let need = !parent.scripted && !self.bound.contains_key(&parent.root);
        if fallback(parent.root) != need {
            FALLBACK.set(parent.cookie.filter(|_| need).map(|c| (parent.root, c)));
            unsafe {
                DragAcceptFiles(parent.root, need.into());
            }
        }
    }
    pub(super) fn status(&self) -> serde_json::Value {
        serde_json::json!({"root":self.bound.contains_key(&self.parent.root),
            "valid":self.bound.values().filter(|b|b.valid()).count(),"unowned":self.skipped,
            "failed":self.failed,"fallback":fallback(self.parent.root),"scripted":self.parent.scripted})
    }
    pub(super) fn probe(&self, paths: &[PathBuf], point: Point) -> i32 {
        if !self.parent.scripted || !self.parent.owns(self.parent.root) || !FIXTURE.get().is_null()
        {
            return -1;
        }
        let scale = unsafe { GetDpiForWindow(self.parent.root) } as f64 / 96.;
        let mut pt = POINT {
            x: (point.x * scale).round() as i32,
            y: (point.y * scale).round() as i32,
        };
        if scale <= 0. || unsafe { ClientToScreen(self.parent.root, &mut pt) } == 0 {
            return -2;
        }
        let mut at = unsafe { WindowFromPoint(pt) };
        if !self.parent.owns(at) {
            return if drop_ticket(point).is_some() { -3 } else { 0 };
        }
        let target = loop {
            if let Some(bound) = self.bound.get(&at).filter(|b| b.valid()) {
                break &bound.target;
            }
            if at == self.parent.root {
                return -4;
            }
            at = unsafe { GetParent(at) };
            if !self.parent.owns(at) {
                return -4;
            }
        };
        let Some(source) = fixture(paths) else {
            return -5;
        };
        let pos = POINTL { x: pt.x, y: pt.y };
        let mut effect = DROPEFFECT_COPY;
        FIXTURE.set(source.as_raw());
        let result = unsafe {
            target
                .DragEnter(&source, MODIFIERKEYS_FLAGS(0), pos, &mut effect)
                .and_then(|_| {
                    if effect == DROPEFFECT_COPY {
                        target.Drop(&source, MODIFIERKEYS_FLAGS(0), pos, &mut effect)
                    } else {
                        target.DragLeave()
                    }
                })
        };
        FIXTURE.set(null_mut());
        if result.is_err() {
            -6
        } else {
            i32::from(effect == DROPEFFECT_COPY)
        }
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        if self.parent.owns(self.parent.root) && fallback(self.parent.root) {
            FALLBACK.set(None);
            unsafe {
                DragAcceptFiles(self.parent.root, 0);
            }
        }
    }
}

// 程序内构造真正的 CF_HDROP / IDataObject。没有全局剪贴板、DoDragDrop 或鼠标注入。
fn fixture(paths: &[PathBuf]) -> Option<IDataObject> {
    use ::windows::Win32::{
        Foundation::HGLOBAL,
        System::Com::{STGMEDIUM, STGMEDIUM_0},
        UI::Shell::{DROPFILES, SHCreateDataObject},
    };
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{Foundation::GlobalFree, System::Memory::*};
    let names = paths
        .iter()
        .flat_map(|p| p.as_os_str().encode_wide().chain(Some(0)))
        .chain(Some(0))
        .collect::<Vec<_>>();
    unsafe {
        let obj: IDataObject = SHCreateDataObject(None, None, None).ok()?;
        let block = GlobalAlloc(
            GMEM_MOVEABLE | GMEM_ZEROINIT,
            size_of::<DROPFILES>() + 2 * names.len(),
        );
        if block.is_null() {
            return None;
        }
        let ptr = GlobalLock(block);
        if ptr.is_null() {
            GlobalFree(block);
            return None;
        }
        ptr.cast::<DROPFILES>().write_unaligned(DROPFILES {
            pFiles: size_of::<DROPFILES>() as u32,
            fWide: true.into(),
            ..Default::default()
        });
        std::ptr::copy_nonoverlapping(
            names.as_ptr(),
            ptr.byte_add(size_of::<DROPFILES>()).cast(),
            names.len(),
        );
        GlobalUnlock(block);
        let mut data = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 {
                hGlobal: HGLOBAL(block),
            },
            ..Default::default()
        };
        if obj.SetData(&file_format(), &data, true).is_err() {
            ReleaseStgMedium(&mut data);
            return None;
        }
        Some(obj)
    }
}
