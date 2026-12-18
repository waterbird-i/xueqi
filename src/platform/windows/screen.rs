//! Windows 的输入、DWM 和窗口 API 均使用物理像素，唯一一次 DIP 换算发生在 Monitor 中。
use super::*;
use crate::geometry::Taskbar;
use windows_sys::Win32::{
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::*,
    },
    System::{
        SystemInformation::{GetLocalTime, GetTickCount64},
        Threading::GetCurrentProcessId,
        Time::{FileTimeToSystemTime, SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime},
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    },
};
pub(super) fn rect(r: RECT) -> Rect {
    Rect::edges(r.left as f64, r.top as f64, r.right as f64, r.bottom as f64)
}
pub(super) fn bounds(hwnd: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then(|| rect(r))
}
pub(super) fn cloaked(hwnd: HWND) -> Option<bool> {
    let mut hidden = 0u32;
    (unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut hidden as *mut u32).cast(),
            4,
        )
    } >= 0)
        .then_some(hidden != 0)
}
pub(super) fn visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 && cloaked(hwnd) != Some(true) }
}
pub(super) fn cursor() -> Option<Point> {
    let mut p = POINT::default();
    (unsafe { GetCursorPos(&mut p) } != 0).then(|| Point::new(p.x as f64, p.y as f64))
}
fn class(hwnd: HWND) -> String {
    let mut name = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..n.max(0) as usize])
}
pub(super) fn windows() -> Vec<Window> {
    let mut result = Vec::with_capacity(32);
    let own = unsafe { GetCurrentProcessId() };
    let mut hwnd = unsafe { GetTopWindow(null_mut()) };
    for _ in 0..4000 {
        if hwnd.is_null() {
            break;
        }
        let h = hwnd;
        hwnd = unsafe { GetWindow(h, GW_HWNDNEXT) };
        if !visible(h) {
            continue;
        }
        let style = unsafe { GetWindowLongW(h, GWL_STYLE) } as u32;
        let ex = unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32;
        if style & WS_CHILD != 0
            || ex & WS_EX_TRANSPARENT != 0
            || ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 && ex & WS_EX_APPWINDOW == 0
            || unsafe { GetWindowTextLengthW(h) } <= 0
        {
            continue;
        }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        if pid == own
            || matches!(
                class(h).as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "NotifyIconOverflowWindow"
                    | "Windows.UI.Core.CoreWindow"
                    | "XamlExplorerHostIslandWindow"
                    | "TopLevelWindowForOverflowXamlIsland"
                    | "Xaml_WindowedPopupClass"
                    | "ForegroundStaging"
                    | "MultitaskingViewFrame"
                    | "TaskListThumbnailWnd"
            )
        {
            continue;
        }
        let mut raw = RECT::default();
        if unsafe {
            DwmGetWindowAttribute(
                h,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut raw as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            )
        } != 0
            && unsafe { GetWindowRect(h, &mut raw) } == 0
        {
            continue;
        }
        let r = rect(raw);
        if r.w >= 120. && r.h >= 60. {
            result.push(Window {
                id: h as usize as u64,
                rect: r,
                z: result.len() as i32,
            });
        }
    }
    result
}
pub(super) fn taskbars() -> Vec<Taskbar> {
    let mut result = vec![];
    for name in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
        let class = wide(name);
        let mut h = null_mut();
        for _ in 0..16 {
            h = unsafe { FindWindowExW(null_mut(), h, class.as_ptr(), null()) };
            if h.is_null() {
                break;
            }
            if !visible(h) {
                continue;
            }
            if let Some(rect) = bounds(h).filter(|v| v.valid()) {
                let topmost =
                    (unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32) & WS_EX_TOPMOST != 0;
                result.push(Taskbar { rect, topmost });
            }
        }
    }
    result
}
pub(super) fn displays() -> Vec<Display> {
    unsafe extern "system" fn add(handle: HMONITOR, _: HDC, _: *mut RECT, ctx: LPARAM) -> i32 {
        let result = unsafe { &mut *(ctx as *mut Vec<Display>) };
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(handle, &mut i.monitorInfo) } == 0 {
            return 0;
        }
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let mut dpi = 96;
        let mut dpi_y = 96;
        if unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) } != 0
            || dpi == 0
            || dpi_y == 0
            || unsafe {
                EnumDisplaySettingsW(i.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode)
            } == 0
        {
            return 0;
        }
        let info = i.monitorInfo;
        let monitor = Monitor {
            id: handle as usize as u64,
            bounds: rect(info.rcMonitor),
            work: rect(info.rcWork),
            dpi: dpi as f64 / 96.,
            windows: true,
            primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
        };
        let hz = if mode.dmDisplayFrequency > 1 {
            mode.dmDisplayFrequency as f64
        } else {
            60.
        };
        result.push(Display { monitor, hz });
        1
    }
    let mut result = Vec::<Display>::new();
    let complete = unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(add),
            (&mut result as *mut Vec<Display>) as isize,
        )
    };
    if complete == 0 { vec![] } else { result }
}
pub(super) fn idle() -> f64 {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return 0.;
    }
    (unsafe { GetTickCount64() } as u32).wrapping_sub(info.dwTime) as f64 / 1000.
}
pub(super) fn front_fullscreen(displays: &[Display]) -> bool {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() || !visible(hwnd) || matches!(class(hwnd).as_str(), "Progman" | "WorkerW") {
        return false;
    }
    bounds(hwnd).is_some_and(|r| {
        displays.iter().any(|d| {
            let b = d.monitor.bounds;
            r.x <= b.x && r.y <= b.y && r.right() >= b.right() && r.bottom() >= b.bottom()
        })
    })
}
fn stamp(time: FILETIME) -> u64 {
    ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
}
pub(super) fn tomorrow() -> u64 {
    let mut local = SYSTEMTIME::default();
    let mut file = FILETIME::default();
    let mut utc = SYSTEMTIME::default();
    unsafe {
        GetLocalTime(&mut local);
        local.wHour = 8;
        local.wMinute = 0;
        local.wSecond = 0;
        local.wMilliseconds = 0;
        // 在民用时间轴上先向前一个日历日，再让时区规则决定该日的 UTC 偏移。
        if SystemTimeToFileTime(&local, &mut file) == 0 {
            return 0;
        }
        let next = stamp(file) + 864_000_000_000;
        let civil = FILETIME {
            dwHighDateTime: (next >> 32) as u32,
            dwLowDateTime: next as u32,
        };
        if FileTimeToSystemTime(&civil, &mut local) == 0
            || TzSpecificLocalTimeToSystemTime(null(), &local, &mut utc) == 0
            || SystemTimeToFileTime(&utc, &mut file) == 0
        {
            return 0;
        }
    }
    stamp(file) / 10_000 - 11_644_473_600_000
}
