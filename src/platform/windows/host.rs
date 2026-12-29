//! 一个 HWND 可能被系统复用。校验进程、线程、角色和页面代次后，才可显示、撤权或销毁。
use super::*;
use crate::platform::CanvasStatus;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};

pub(super) const LAYER: u32 = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
const SKY_STYLE: u32 = LAYER | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP;

pub(super) fn owned(h: HWND, role: isize, id: u64) -> bool {
    let mut pid = 0;
    unsafe {
        !h.is_null()
            && IsWindow(h) != 0
            && GetWindowThreadProcessId(h, &mut pid) == GetCurrentThreadId()
            && pid == GetCurrentProcessId()
            && GetWindowLongPtrW(h, GWLP_USERDATA) == role
            && GetWindowLongPtrW(h, 0) == stamp(id)
    }
}

const COOKIE: i32 = size_of::<isize>() as i32;
/// 仅用于托盘工作线程。HWND 可能很快被复用，不凭裸地址发送修改或清理。
#[derive(Clone, Copy)]
pub(super) struct Control {
    handle: usize,
    thread: u32,
    cookie: isize,
}
impl Control {
    pub(super) fn capture(hwnd: HWND) -> Option<Self> {
        if !owned(hwnd, CONTROL, 0) {
            return None;
        }
        let token = Self {
            handle: hwnd as usize,
            thread: unsafe { GetCurrentThreadId() },
            cookie: unsafe { GetWindowLongPtrW(hwnd, COOKIE) },
        };
        token.valid().then_some(token)
    }
    pub(super) fn hwnd(self) -> HWND {
        self.handle as HWND
    }
    pub(super) fn valid(self) -> bool {
        let h = self.hwnd();
        let mut pid = 0;
        unsafe {
            self.cookie != 0
                && IsWindow(h) != 0
                && GetWindowThreadProcessId(h, &mut pid) == self.thread
                && pid == GetCurrentProcessId()
                && GetWindowLongPtrW(h, GWLP_USERDATA) == CONTROL
                && GetWindowLongPtrW(h, 0) == stamp(0)
                && GetWindowLongPtrW(h, COOKIE) == self.cookie
        }
    }
}
pub(super) fn cookie(h: HWND) -> Option<isize> {
    page_cookie(h, 0)
}
pub(super) fn page_cookie(h: HWND, id: u64) -> Option<isize> {
    if !owned(h, page_role(id), id) {
        return None;
    }
    let v = unsafe { GetWindowLongPtrW(h, COOKIE) };
    (v != 0).then_some(v)
}
fn stamp(id: u64) -> isize {
    // 窗口类额外保留的指针槽。0 表示未初始化，Web 页编号只由主线程单调分配。
    (id + 1) as isize
}

fn set_word(h: HWND, index: i32, value: isize) -> bool {
    unsafe {
        SetLastError(0);
        (SetWindowLongPtrW(h, index, value) != 0 || GetLastError() == 0)
            && GetWindowLongPtrW(h, index) == value
    }
}

pub(super) fn styles(h: HWND) -> Option<u32> {
    unsafe {
        SetLastError(0);
        let bits = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        (bits != 0 || GetLastError() == 0).then_some(bits)
    }
}

pub(super) fn alpha(h: HWND) -> Option<u8> {
    let (mut value, mut flags) = (0, 0);
    (unsafe { GetLayeredWindowAttributes(h, null_mut(), &mut value, &mut flags) } != 0
        && flags == LWA_ALPHA)
        .then_some(value)
}

pub(super) fn pixels(r: Rect) -> Rect {
    Rect::new(r.x.round(), r.y.round(), r.w.round(), r.h.round())
}

pub(super) fn create(role: isize, id: u64, r: Rect) -> io::Result<HWND> {
    // DirectComposition 绘制透明像素，跨进程鼠标穿透依赖 LAYERED + TRANSPARENT。
    // 始终保留两者。任何步骤失败均留在不可见状态，由对应画布有界重试。
    let flags = match role {
        SKY => SKY_STYLE | WS_EX_TOPMOST,
        HOT => LAYER | WS_EX_TOPMOST | WS_EX_TRANSPARENT,
        UNDER => LAYER | WS_EX_TOPMOST,
        PANEL => WS_EX_TOPMOST,
        CHAT => WS_EX_APPWINDOW,
        BUBBLE => WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        _ => 0,
    } | if role == CHAT { 0 } else { WS_EX_TOOLWINDOW };
    let r = pixels(r);
    if !r.valid() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let h = unsafe {
        CreateWindowExW(
            flags,
            wide(CLASS).as_ptr(),
            wide(APP_NAME).as_ptr(),
            WS_POPUP,
            r.x as i32,
            r.y as i32,
            r.w as i32,
            r.h as i32,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    };
    if h.is_null() {
        return Err(io::Error::last_os_error());
    }
    static SERIAL: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(1);
    let cookie = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let configured = (|| {
        if !set_word(h, COOKIE, cookie)
            || !set_word(h, GWLP_USERDATA, role)
            || !set_word(h, 0, stamp(id))
            || !owned(h, role, id)
            || styles(h).is_none_or(|v| v & flags != flags)
        {
            return Err(io::Error::other("窗口身份或扩展样式读回不符"));
        }
        if flags & WS_EX_LAYERED != 0 {
            let opacity = match role {
                HOT => 3,
                UNDER => 7,
                _ => 255,
            };
            if unsafe { SetLayeredWindowAttributes(h, 0, opacity, LWA_ALPHA) } == 0 {
                return Err(io::Error::last_os_error());
            }
            if alpha(h) != Some(opacity) {
                return Err(io::Error::other("无法核实分层窗口透明度"));
            }
        }
        Ok(h)
    })();
    if configured.is_err() {
        unsafe {
            DestroyWindow(h);
        }
    }
    configured
}

pub(super) fn acrylic(h: HWND) -> bool {
    let round: u32 = 2;
    let acrylic: u32 = 3;
    let mut actual = 0u32;
    unsafe {
        DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&round as *const u32).cast(),
            4,
        );
        DwmSetWindowAttribute(
            h,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            (&acrylic as *const u32).cast(),
            4,
        ) >= 0
            && DwmGetWindowAttribute(
                h,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&mut actual as *mut u32).cast(),
                4,
            ) >= 0
            && actual == acrylic
    }
}

pub(super) fn hide(h: HWND, role: isize, id: u64) -> bool {
    if !owned(h, role, id) {
        return false;
    }
    unsafe {
        ShowWindow(h, SW_HIDE);
        if IsWindowVisible(h) == 0 {
            return true;
        }
        // ShowWindow 的返回值指先前可见性，必须检查实际结果。不可让失败的窗口留在桌面。
        if owned(h, role, id) {
            SetWindowPos(
                h,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_HIDEWINDOW | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE,
            );
            if IsWindowVisible(h) != 0 && owned(h, role, id) {
                DestroyWindow(h);
            }
        }
        false
    }
}

pub(super) fn destroy(h: HWND, role: isize, id: u64) {
    if owned(h, role, id) {
        unsafe {
            DestroyWindow(h);
        }
    }
}

pub(super) fn safe_layer(h: HWND) -> bool {
    styles(h).is_some_and(|v| v & SKY_STYLE == SKY_STYLE) && alpha(h) == Some(255)
}

pub(super) fn clear_point(h: HWND, x: f64, y: f64) -> bool {
    let at = unsafe {
        WindowFromPoint(POINT {
            x: x.floor() as i32,
            y: y.floor() as i32,
        })
    };
    !at.is_null() && at != h && unsafe { IsChild(h, at) } == 0
}

pub(super) fn canvas(h: HWND, id: u64) -> CanvasStatus {
    if !owned(h, SKY, id) {
        return CanvasStatus::Missing;
    }
    if !safe_layer(h) || unsafe { GetForegroundWindow() } == h {
        return CanvasStatus::Unsafe;
    }
    if unsafe { IsWindowVisible(h) } == 0 || unsafe { IsIconic(h) } != 0 {
        return CanvasStatus::Hidden;
    }
    match screen::cloaked(h) {
        Some(true) => return CanvasStatus::WrongSpace,
        None => return CanvasStatus::Unsafe,
        Some(false) => {}
    }
    if styles(h).is_none_or(|v| v & WS_EX_TOPMOST == 0) {
        return CanvasStatus::Unsafe;
    }
    let Some(r) = screen::bounds(h).filter(|r| r.valid()) else {
        return CanvasStatus::Unsafe;
    };
    if !clear_point(h, r.x + r.w * 0.5, r.y + r.h * 0.5) {
        return CanvasStatus::Unsafe;
    }
    CanvasStatus::Ready(r)
}
