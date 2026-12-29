use super::*;
use crate::platform::dialog::Dialog;
use ::windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::{
            FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_NODEREFERENCELINKS,
            FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
        },
    },
    core::{Result as WinResult, w},
};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use webview2_com::CoTaskMemPWSTR;
use windows_sys::Win32::{
    System::Registry as registry_api,
    UI::{HiDpi::GetDpiForWindow, Shell::*},
};
thread_local! {
    static PICKER:std::cell::RefCell<Option<IFileOpenDialog>>=const{std::cell::RefCell::new(None)};
    static MENU:Cell<(bool,bool)>=const{Cell::new((true,false))};
}
pub(super) fn configure(enabled: bool, snoozed: bool) {
    MENU.set((enabled, snoozed))
}
fn item(menu: HMENU, flags: u32, id: usize, text: &str) {
    unsafe { AppendMenuW(menu, flags, id, wide(text).as_ptr()) };
}
const COMMANDS: [&str; 12] = [
    "",
    "show",
    "bury",
    "plow",
    "clear",
    "wake",
    "15",
    "60",
    "tomorrow",
    "enabled",
    "quit",
    "update-check",
];
pub(super) fn menu_state() -> (bool, bool) {
    MENU.get()
}
fn make_menu((enabled, snoozed): (bool, bool)) -> Option<HMENU> {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return None;
    }
    item(menu, MF_STRING, 1, "打开雪栖…");
    item(menu, MF_SEPARATOR, 0, "");
    item(menu, MF_STRING, 2, "来场暴风雪");
    item(menu, MF_STRING, 3, "派出铲雪车");
    item(menu, MF_STRING, 4, "清空积雪");
    item(menu, MF_SEPARATOR, 0, "");
    if snoozed {
        item(menu, MF_STRING, 5, "立即恢复降雪")
    } else {
        let sub = unsafe { CreatePopupMenu() };
        for (n, text) in [(6, "15 分钟"), (7, "1 小时"), (8, "到明早 8 点")] {
            item(sub, MF_STRING, n, text);
        }
        item(menu, MF_POPUP, sub as usize, "暂停降雪");
    }
    item(
        menu,
        MF_STRING | if enabled { MF_CHECKED } else { 0 },
        9,
        "开启降雪",
    );
    item(menu, MF_SEPARATOR, 0, "");
    item(menu, MF_STRING, 11, "检查更新…");
    item(menu, MF_STRING, 10, "退出雪栖");
    Some(menu)
}
pub(super) fn popup(hwnd: HWND, p: Point, state: (bool, bool), dialog: &Dialog) -> usize {
    let Some(menu) = make_menu(state) else {
        return 0;
    };
    let n = unsafe {
        if !dialog.active() {
            DestroyMenu(menu);
            return 0;
        }
        SetForegroundWindow(hwnd);
        if !dialog.active() {
            DestroyMenu(menu);
            return 0;
        }
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x as i32,
            p.y as i32,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        id
    };
    n as usize
}
pub(super) fn selected(index: usize) {
    if let Some(name) = COMMANDS.get(index)
        && !name.is_empty()
    {
        if !matches!(*name, "show" | "quit" | "update-check") {
            tray::selected_action();
        }
        post(Event::command(name, PanelSource::TrayMenu));
    }
}
pub(super) fn binding(hwnd: HWND, origin: i32, name: &str) -> i32 {
    if origin == 1 && name == "toggle" {
        return tray::toggle(hwnd);
    }
    if origin != 2 || name.is_empty() {
        return 0;
    }
    let Some(id) = COMMANDS.iter().position(|&s| s == name) else {
        return 0;
    };
    let Some(menu) = make_menu(MENU.get()) else {
        return 0;
    };
    let flags = unsafe {
        let state = GetMenuState(menu, id as u32, MF_BYCOMMAND);
        DestroyMenu(menu);
        state
    };
    if flags == u32::MAX || flags & (MF_DISABLED | MF_GRAYED) != 0 {
        return 0;
    }
    cancel();
    selected(id);
    1 + i32::from(flags & MF_CHECKED != 0)
}
pub(super) fn close_modal() {
    // 仅在该模态窗口自己的 STA 上触发 Close/EndMenu。克隆后放开借用，以容许 COM 重入。
    let picker = PICKER.with_borrow(Clone::clone);
    unsafe {
        if let Some(picker) = picker {
            let _ = picker.Close(::windows::core::HRESULT::from_win32(ERROR_CANCELLED));
        } else {
            EndMenu();
        }
    }
}
pub(super) fn choose(
    hwnd: HWND,
    dialog: &Dialog,
    purpose: Option<crate::platform::ChatPicker>,
) -> WinResult<Vec<PathBuf>> {
    use crate::platform::ChatPicker;
    let files = purpose == Some(ChatPicker::Files);
    unsafe {
        let picker: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = picker.GetOptions()?;
        if !files {
            options |= FOS_PICKFOLDERS;
        }
        if files || purpose.is_none() {
            options |= FOS_ALLOWMULTISELECT;
        }
        picker.SetOptions(
            options
                | FOS_NODEREFERENCELINKS
                | FOS_FORCEFILESYSTEM
                | FOS_DONTADDTORECENT,
        )?;
        if files {
            picker.SetTitle(w!("添加文本或图片到当前对话"))?;
            picker.SetOkButtonLabel(w!("添加附件"))?;
        } else if purpose == Some(ChatPicker::Folder) {
            picker.SetTitle(w!("引用文件夹"))?;
            picker.SetOkButtonLabel(w!("添加引用"))?;
        } else if purpose == Some(ChatPicker::Project) {
            picker.SetTitle(w!("选择项目文件夹"))?;
            picker.SetOkButtonLabel(w!("选择项目"))?;
        } else {
            picker.SetTitle(w!("选择要更换图标的文件夹"))?;
            picker.SetOkButtonLabel(w!("更换图标"))?;
        }
        if !dialog.active() {
            return Ok(vec![]);
        }
        PICKER.set(Some(picker.clone()));
        let result = picker.Show(Some(::windows::Win32::Foundation::HWND(hwnd)));
        PICKER.take();
        result?;
        if !dialog.active() {
            return Ok(vec![]);
        }
        let results = picker.GetResults()?;
        let mut paths = vec![];
        for i in 0..results.GetCount()? {
            let item = results.GetItemAt(i)?;
            let text = CoTaskMemPWSTR::from(item.GetDisplayName(SIGDN_FILESYSPATH)?);
            paths.push(PathBuf::from(text.to_string()));
        }
        Ok(paths)
    }
}
pub(super) fn paths_from_drop(drop: HDROP) -> Vec<PathBuf> {
    let mut paths = vec![];
    unsafe {
        let n = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
        for i in 0..n {
            let len = DragQueryFileW(drop, i, null_mut(), 0);
            let mut buf = vec![0; len as usize + 1];
            let count = DragQueryFileW(drop, i, buf.as_mut_ptr(), len + 1);
            if count > 0 {
                paths.push(PathBuf::from(OsString::from_wide(&buf[..count as usize])));
            }
        }
    }
    paths
}
pub(super) fn drop_files(hwnd: HWND, drop: HDROP) {
    let mut pt = POINT::default();
    let client = unsafe { DragQueryPoint(drop, &mut pt) } != 0;
    let dpi = unsafe { GetDpiForWindow(hwnd) } as f64 / 96.;
    if client && dpi > 0. && screen::visible(hwnd) && !modal::busy() {
        let p = Point::new(pt.x as f64 / dpi, pt.y as f64 / dpi);
        if let Some(ticket) = crate::platform::drop_ticket(p) {
            let paths = paths_from_drop(drop);
            if !paths.is_empty() {
                post(Event::Drop(ticket, paths, p));
            }
        }
    }
    unsafe {
        DragFinish(drop);
    }
}
/// 便携 NSIS 的进程会一直等待应用退出。核对实际父进程后才允许把外层文件作为启动目标。
/// 单凭传入路径不能改写登录项，普通安装版直接用当前可执行文件。
fn launch_target() -> Option<PathBuf> {
    use windows_sys::Win32::System::{Diagnostics::ToolHelp::*, Threading::*};
    let Some(origin) = std::env::var_os("XQ_PORTABLE_LAUNCHER") else {
        return std::env::current_exe().ok();
    };
    let claimed = PathBuf::from(origin);
    if !claimed.is_absolute() || !claimed.is_file() || claimed.is_symlink() {
        return None;
    }
    let mut buf = [0_u16; 32768];
    let mut len = buf.len() as u32;
    unsafe {
        let processes = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if processes == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(processes, &mut entry);
        while more != 0 && entry.th32ProcessID != std::process::id() {
            more = Process32NextW(processes, &mut entry);
        }
        CloseHandle(processes);
        if more == 0 {
            return None;
        }
        let parent = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            entry.th32ParentProcessID,
        );
        if parent.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(parent, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(parent);
        if ok == 0 {
            return None;
        }
    }
    let actual = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
    (actual.canonicalize().ok()? == claimed.canonicalize().ok()?).then_some(actual)
}
#[path = "user_key.rs"]
mod user_key;
pub(super) fn login(enabled: bool) -> bool {
    launch_target()
        .as_deref()
        .and_then(|p| p.to_str())
        .is_some_and(|p| user_key::login(p, enabled).ok().flatten().is_some())
}
