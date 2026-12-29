//! Win32 主线程窗口、托盘和消息泵。物理像素矩形读回失败时拒绝命中。
use super::{BOT_BUBBLE, BOT_CHAT, Display, Event, PanelSource, ScreenNotice, ScreenSource, post};
use crate::{
    geometry::{Area, Monitor, Point, Rect, Taskbar, Window},
    hit::HitWindow,
    settings::{APP_ID, APP_NAME},
};
use std::{
    cell::Cell,
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    System::{
        LibraryLoader::GetModuleHandleW,
        Ole::{OleInitialize, OleUninitialize},
        RemoteDesktop::*,
    },
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DPI_AWARENESS_PER_MONITOR_AWARE,
            GetAwarenessFromDpiAwarenessContext, GetDpiForWindow, GetThreadDpiAwarenessContext,
            SetProcessDpiAwarenessContext,
        },
        Shell::SetCurrentProcessExplicitAppUserModelID,
        WindowsAndMessaging::*,
    },
};
mod drop_target;
mod host;
mod input;
mod modal;
mod screen;
mod shell;
mod tray;
mod web;
use crate::platform::CanvasStatus;
use input::cancel;
const CONTROL: isize = 1;
const SKY: isize = 2;
const PANEL: isize = 3;
const HOT: isize = 4;
const UNDER: isize = 5;
const MODAL: isize = 6;
const CHAT: isize = 7;
const BUBBLE: isize = 8;
fn page_role(id: u64) -> isize {
    match id {
        0 => PANEL,
        BOT_CHAT => CHAT,
        BOT_BUBBLE => BUBBLE,
        _ => SKY,
    }
}
const CLASS: &str = "XueqiRustDesktopWindow";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub(crate) fn taskbar_animations() -> bool {
    let mut enabled = 1i32;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    };
    ok == 0 || enabled != 0
}
pub fn scope<T>(run: impl FnOnce() -> T) -> T {
    run()
}
unsafe extern "system" fn dispatch(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let role = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if role == HOT
        && let Some(result) = input::message(hwnd, msg, w, l)
    {
        return result;
    }
    if role == SKY
        && matches!(
            msg,
            WM_SETFOCUS | WM_STYLECHANGED | WM_WINDOWPOSCHANGED | WM_DESTROY
        )
    {
        input::canvas_notice(hwnd, msg);
    }
    if role == CONTROL && tray::message(hwnd, msg, w, l) {
        return 0;
    }
    match (role, msg) {
        (MODAL, modal::CANCEL | WM_CLOSE) => {
            shell::close_modal();
            return 0;
        }
        (SKY, WM_NCHITTEST) => return HTTRANSPARENT as isize,
        (CHAT | BUBBLE, WM_CLOSE) => {
            post(Event::Hide(if role == CHAT {
                BOT_CHAT
            } else {
                BOT_BUBBLE
            }));
            return 0;
        }
        (SKY | HOT | UNDER | BUBBLE, WM_MOUSEACTIVATE) => return MA_NOACTIVATE as isize,
        (SKY, WM_ERASEBKGND) => return 1,
        (UNDER, WM_LBUTTONDOWN) => {
            input::count_click();
            return 0;
        }
        (PANEL, WM_ACTIVATE) if w & 0xffff == WA_INACTIVE as usize => {
            cancel();
            post(Event::blur(PanelSource::FocusLoss));
        }
        (PANEL, WM_DROPFILES) => {
            if drop_target::fallback(hwnd) {
                shell::drop_files(hwnd, w as _);
            }
            return 0;
        }
        (CONTROL, WM_DISPLAYCHANGE | WM_SETTINGCHANGE) | (PANEL | SKY, WM_DPICHANGED) => {
            cancel();
            modal::revoke(true);
            post(Event::Screen(ScreenNotice::new(ScreenSource::Windows, 0)));
            return 0;
        }
        (CONTROL, WM_POWERBROADCAST) => {
            match w as u32 {
                PBT_APMSUSPEND | PBT_APMSTANDBY => {
                    cancel();
                    modal::revoke(true);
                    post(Event::Power("suspend".into(), true));
                }
                PBT_APMRESUMEAUTOMATIC
                | PBT_APMRESUMESUSPEND
                | PBT_APMRESUMECRITICAL
                | PBT_APMRESUMESTANDBY => post(Event::Power("suspend".into(), false)),
                _ => {}
            }
            return 1;
        }
        (CONTROL, WM_WTSSESSION_CHANGE) => {
            let pair = match w as u32 {
                WTS_SESSION_LOCK => Some(("lock", true)),
                WTS_SESSION_UNLOCK => Some(("lock", false)),
                WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT => Some(("session", true)),
                WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT => Some(("session", false)),
                _ => None,
            };
            if let Some((reason, paused)) = pair {
                cancel();
                modal::revoke(true);
                post(Event::Power(reason.into(), paused));
            }
            return 0;
        }
        (PANEL, WM_CLOSE) => {
            cancel();
            post(Event::command("hide", PanelSource::WindowClose));
            return 0;
        }
        // 系统取消注销时 wParam 为 FALSE，入口和恢复任务都应继续有效。
        (CONTROL, WM_ENDSESSION) if w == 0 => return 0,
        (CONTROL, WM_CLOSE | WM_ENDSESSION | WM_DESTROY) => {
            if tray::closing(hwnd) {
                cancel();
                post(Event::command("quit", PanelSource::SystemTermination));
            }
            return 0;
        }
        (SKY | UNDER | HOT, WM_CLOSE) => {
            cancel();
            return 0;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}
fn register() -> io::Result<()> {
    let name = wide(CLASS);
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(dispatch),
        cbWndExtra: (2 * size_of::<isize>()) as i32,
        lpszClassName: name.as_ptr(),
        hInstance: unsafe { GetModuleHandleW(null()) },
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&class) } == 0
        && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn window(role: isize, r: Rect) -> io::Result<HWND> {
    host::create(role, 0, r)
}
fn place(h: HWND, r: Rect, visible: bool, focus: bool) -> bool {
    if !visible {
        unsafe { ShowWindow(h, SW_HIDE) };
        return unsafe { IsWindowVisible(h) } == 0;
    }
    let flags = SWP_SHOWWINDOW | SWP_NOOWNERZORDER | if focus { 0 } else { SWP_NOACTIVATE };
    let ok = unsafe {
        SetWindowPos(
            h,
            if host::owned(h, CHAT, BOT_CHAT) {
                HWND_TOP
            } else {
                HWND_TOPMOST
            },
            r.x.round() as i32,
            r.y.round() as i32,
            r.w.round() as i32,
            r.h.round() as i32,
            flags,
        )
    };
    if ok != 0 && focus {
        unsafe { SetForegroundWindow(h) };
    }
    ok != 0
}
struct Page {
    hwnd: HWND,
    screen: u64,
    id: u64,
    acrylic: bool,
    drop_target: Option<drop_target::Registration>,
    web: web::Web,
}
impl Page {
    fn role(&self) -> isize {
        page_role(self.id)
    }
    fn valid(&self) -> bool {
        host::owned(self.hwnd, self.role(), self.id)
    }
    fn hide(&self) -> bool {
        host::hide(self.hwnd, self.role(), self.id)
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        self.hide();
    }
}
pub struct Native {
    control: HWND,
    tray: Option<tray::Tray>,
    watching_session: bool,
    hit: HWND,
    test: HWND,
    isolated: bool,
    scripted: bool,
    env: Option<ICoreWebView2Environment>,
    bars: Vec<Taskbar>,
    pages: BTreeMap<u64, Page>,
}
impl Native {
    pub fn start(mode: super::SessionMode, root: &Path) -> io::Result<Self> {
        let isolated = mode.isolated();
        unsafe {
            // 应用清单通常已经初始化 DPI 感知，此时再次设置可能报拒绝访问。以实际线程状态为准。
            if GetAwarenessFromDpiAwarenessContext(GetThreadDpiAwarenessContext())
                != DPI_AWARENESS_PER_MONITOR_AWARE
            {
                SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                if GetAwarenessFromDpiAwarenessContext(GetThreadDpiAwarenessContext())
                    != DPI_AWARENESS_PER_MONITOR_AWARE
                {
                    return Err(io::Error::other(
                        "未能确认逐屏 DPI 感知，无法安全使用物理坐标",
                    ));
                }
            }
            if OleInitialize(null()) < 0 {
                return Err(io::Error::other("无法初始化 OLE 主线程"));
            }
            SetCurrentProcessExplicitAppUserModelID(wide(APP_ID).as_ptr());
        }
        register()?;
        let control = window(CONTROL, Rect::new(0., 0., 1., 1.))?;
        let mut native = Self {
            control,
            tray: None,
            watching_session: false,
            hit: null_mut(),
            test: null_mut(),
            isolated,
            scripted: mode.scripted(),
            env: None,
            bars: vec![],
            pages: BTreeMap::new(),
        };
        native.tray = Some(tray::Tray::start(control)?);
        // 登记确认前不创建雪景。等待时照常泵送控制窗消息，不在回调中等待 Explorer。
        loop {
            match native.tray.as_mut().unwrap().poll() {
                tray::Status::Available => break,
                tray::Status::Waiting => native.messages(25),
                tray::Status::Unreachable | tray::Status::Stopped => {
                    return Err(io::Error::other("未能建立托盘入口，已停止启动"));
                }
            }
        }
        if unsafe { WTSRegisterSessionNotification(control, NOTIFY_FOR_THIS_SESSION) } == 0 {
            return Err(io::Error::last_os_error());
        }
        native.watching_session = true;
        native.env = Some(web::environment(root).inspect_err(|_| {
            if !isolated {
                unsafe {
                    MessageBoxW(null_mut(),
                        wide("无法初始化 Microsoft Edge WebView2。请确认系统已安装该运行时，且应用配置目录可用。").as_ptr(),
                        wide(APP_NAME).as_ptr(), MB_ICONERROR | MB_OK);
                }
            }
        })?);
        Ok(native)
    }
    pub fn isolated(&self) -> bool {
        self.isolated
    }
    pub fn displays(&self) -> Vec<Display> {
        screen::displays()
    }
    pub fn windows(&self) -> Vec<Window> {
        screen::windows()
    }
    pub fn refresh_edges(&mut self) {
        self.bars = screen::taskbars();
    }
    pub fn area(&self, m: Monitor) -> Area {
        let mut a = m.area(Ok(None), &self.bars);
        // Even the first thin sliver of an animating bottom tray matters.
        for bar in self.bars.iter().filter(|b| b.topmost) {
            let r = m.local(bar.rect);
            if r.w >= a.w * 0.5
                && r.x < a.w
                && r.right() > 0.
                && r.bottom() >= a.h - 0.5
                && r.y > a.h * 0.5
                && r.y < a.clip.bottom()
            {
                a.clip.h = r.y - a.clip.y;
            }
        }
        a
    }
    pub fn bottom_tray_height(&self, m: Monitor) -> f64 {
        // A hidden taskbar still reports its full height below the monitor.
        self.bars
            .iter()
            .map(|b| b.rect)
            .filter(|r| {
                r.w >= m.bounds.w * 0.5
                    && r.x < m.bounds.right()
                    && r.right() > m.bounds.x
                    && r.y > m.bounds.y + m.bounds.h * 0.5
                    && r.y < m.bounds.bottom() + 6.
                    && r.bottom() >= m.bounds.bottom()
                    && r.h < m.bounds.h * 0.5
            })
            .map(|r| r.h)
            .fold(0., f64::max)
    }
    pub fn left_pressed(&self) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        unsafe { GetAsyncKeyState(VK_LBUTTON as i32) < 0 }
    }
    pub fn cursor(&self) -> Option<Point> {
        screen::cursor()
    }
    pub fn frost_protection(&self, displays: &[Display]) -> crate::frost::Protection {
        crate::frost::Protection {
            display_awake: false,
            fullscreen: screen::front_fullscreen(displays),
        }
    }
    pub fn idle(&self) -> f64 {
        screen::idle()
    }
    pub fn tomorrow(&self) -> u64 {
        screen::tomorrow()
    }
    pub fn menu(&mut self, enabled: bool, snoozed: bool) {
        shell::configure(enabled, snoozed);
    }
    pub fn window_status(&self, id: u64) -> serde_json::Value {
        let Some(page) = self.pages.get(&id) else {
            return serde_json::Value::Null;
        };
        if !page.valid() {
            return serde_json::json!({"owned":false});
        }
        let flags = host::styles(page.hwnd).unwrap_or_default();
        serde_json::json!({"owned":true, "exStyle":flags,"alpha":host::alpha(page.hwnd),
            "dpi":unsafe{GetDpiForWindow(page.hwnd)},
            "perMonitor":unsafe{GetAwarenessFromDpiAwarenessContext(GetThreadDpiAwarenessContext())} == DPI_AWARENESS_PER_MONITOR_AWARE,
            "noRedirection":flags & WS_EX_NOREDIRECTIONBITMAP !=0,"acrylic":page.acrylic,
            "webAlpha":page.web.background_alpha(),"screen":page.screen,
            "dropTarget":page.drop_target.as_ref().map(|r|r.status()),
            "layered":flags & WS_EX_LAYERED !=0,"canvas":(id!=0).then(||host::canvas(page.hwnd,id)),
            "visible":screen::visible(page.hwnd),"passThrough":flags & WS_EX_TRANSPARENT !=0 && flags & WS_EX_LAYERED!=0,
            "focused":unsafe{GetForegroundWindow()}==page.hwnd,"topmost":flags & WS_EX_TOPMOST != 0,
            "nonactivating":flags & WS_EX_NOACTIVATE != 0})
    }
    pub fn tray_bounds(&self) -> Option<Rect> {
        self.tray.as_ref().and_then(tray::Tray::bounds)
    }
    pub fn binding(&self, origin: i32, name: &str) -> i32 {
        if self.scripted {
            shell::binding(self.control, origin, name)
        } else {
            0
        }
    }
    pub fn login(&self, enabled: bool) -> bool {
        !self.isolated && shell::login(enabled)
    }
    pub fn revoke_dialog(&mut self, menu: bool) {
        modal::revoke(menu);
    }
    pub fn choose(&mut self, ticket: u64) {
        cancel();
        if self.isolated
            || !self.pages.get(&0).is_some_and(|p| {
                p.valid() && screen::visible(p.hwnd) && modal::choose(p.hwnd, ticket)
            })
        {
            post(Event::Picked(ticket, vec![]));
        }
    }
    pub(crate) fn choose_attachments(&mut self, ticket: u64, purpose: super::ChatPicker) {
        cancel();
        if self.isolated
            || !self.pages.get(&BOT_CHAT).is_some_and(|p| {
                p.valid() && screen::visible(p.hwnd) && modal::attach(p.hwnd, ticket, purpose)
            })
        {
            post(Event::Attachments(ticket, vec![]));
        }
    }
    pub fn stop_tray(&mut self) {
        if let Some(t) = self.tray.as_mut() {
            t.stop();
        }
    }
    pub fn pump(&mut self, seconds: f64) {
        modal::poll();
        self.messages((seconds * 1000.).ceil().clamp(0., 100.) as u32);
    }
    pub fn tray_exit_due(&mut self, panel: &crate::panel::Panel) -> bool {
        self.tray.as_mut().is_some_and(|t| {
            t.exit_due(panel, || {
                self.pages
                    .get(&0)
                    .is_some_and(|p| p.valid() && screen::visible(p.hwnd))
            })
        })
    }
    fn messages(&self, ms: u32) {
        unsafe {
            if ms > 0 {
                MsgWaitForMultipleObjectsEx(0, null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            let mut msg = MSG::default();
            for _ in 0..64 {
                if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                if msg.message == WM_QUIT {
                    tray::closing(self.control);
                    post(Event::command("quit", PanelSource::SystemTermination));
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                if super::pending() {
                    break;
                }
            }
        }
    }
    pub fn create(&mut self, id: u64, screen: u64, bounds: Rect, html: &str) -> io::Result<()> {
        self.close(id);
        let bounds = host::pixels(bounds);
        let role = page_role(id);
        let hwnd = host::create(role, id, bounds)?;
        if role == BUBBLE {
            // DWM clips the actual HWND, including the WebView child, on Windows 11.
            let round = 2u32;
            unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&round as *const u32).cast(),
                    4,
                );
            }
        }
        let acrylic = id == 0 && host::acrylic(hwnd);
        let web = match web::Web::new(self.env.as_ref().unwrap(), id, hwnd, html, acrylic) {
            Ok(web) => web,
            Err(e) => {
                host::destroy(hwnd, role, id);
                return Err(e);
            }
        };
        if let Err(error) = web.resize(bounds.w as i32, bounds.h as i32, false, false) {
            drop(web);
            host::destroy(hwnd, role, id);
            return Err(io::Error::other(error));
        }
        let registration = (id == 0 && (!self.isolated || self.scripted))
            .then(|| drop_target::Registration::attach(hwnd, web.browser_pid(), self.scripted));
        self.pages.insert(
            id,
            Page {
                hwnd,
                screen,
                id,
                acrylic,
                web,
                drop_target: registration,
            },
        );
        Ok(())
    }
    pub fn minimize_chat(&self) {
        if let Some(p) = self.pages.get(&BOT_CHAT).filter(|p| p.valid()) {
            unsafe {
                ShowWindow(p.hwnd, SW_MINIMIZE);
            }
        }
    }
    pub fn chat_minimized(&self) -> bool {
        self.pages
            .get(&BOT_CHAT)
            .is_some_and(|p| p.valid() && unsafe { IsIconic(p.hwnd) } != 0)
    }
    pub fn move_chat(&self) {
        if let Some(p) = self.pages.get(&BOT_CHAT).filter(|p| p.valid()) {
            unsafe {
                PostMessageW(p.hwnd, WM_SYSCOMMAND, (SC_MOVE | 2) as usize, 0);
            }
        }
    }
    pub fn refresh_drop(&mut self) {
        if let Some(reg) = self.pages.get_mut(&0).and_then(|p| p.drop_target.as_mut()) {
            reg.refresh();
        }
    }
    pub fn probe_drop(&mut self, paths: &[PathBuf], point: Point) -> i32 {
        if !self.scripted || !self.isolated {
            return -1;
        }
        self.pages
            .get(&0)
            .and_then(|p| p.drop_target.as_ref())
            .map_or(-1, |r| r.probe(paths, point))
    }
    pub fn close(&mut self, id: u64) {
        if id == 0 {
            modal::revoke(false);
        }
        if let Some(page) = self.pages.remove(&id) {
            let h = page.hwnd;
            let role = page.role();
            input::cancel_web(id);
            drop(page);
            host::destroy(h, role, id);
        }
        super::discard_page(id);
    }
    pub fn show(&mut self, id: u64, r: Rect, shown: bool, focus: bool) {
        let Some(page) = self.pages.get(&id) else {
            return;
        };
        // Hover passes false. A click on the inline composer can explicitly request focus.
        let focus = matches!(id, 0 | BOT_CHAT | BOT_BUBBLE) && focus;
        let r = host::pixels(r);
        if !shown {
            input::cancel_web(id);
        }
        if shown && id == BOT_CHAT && focus && self.chat_minimized() {
            unsafe {
                ShowWindow(page.hwnd, SW_RESTORE);
            }
        }
        let success = page.valid()
            && if shown {
                (page.role() != SKY || host::safe_layer(page.hwnd))
                    && place(page.hwnd, r, true, focus)
                    && screen::bounds(page.hwnd) == Some(r)
            } else {
                page.hide()
            };
        if !success
            || page
                .web
                .resize(r.w as i32, r.h as i32, shown, focus)
                .is_err()
        {
            input::cancel_web(id);
            page.hide();
            if shown {
                post(Event::Lost(id));
            }
            return;
        }
        if shown && page.role() == SKY {
            let status = self.canvas_status(id);
            if matches!(status, CanvasStatus::Ready(_))
                && ![(0.1, 0.1), (0.9, 0.9), (0.9, 0.1), (0.1, 0.9)]
                    .into_iter()
                    .all(|(x, y)| host::clear_point(page.hwnd, r.x + x * r.w, r.y + y * r.h))
            {
                input::cancel_web(id);
                page.hide();
                post(Event::Lost(id));
            }
        }
    }
    pub fn canvas_status(&self, id: u64) -> CanvasStatus {
        let Some(page) = self.pages.get(&id).filter(|_| id != 0) else {
            return CanvasStatus::Missing;
        };
        let status = host::canvas(page.hwnd, id);
        if !matches!(status, CanvasStatus::Ready(_)) {
            input::cancel_web(id);
            if status == CanvasStatus::Unsafe {
                page.hide();
            }
        }
        status
    }
    pub fn bounds(&self, id: u64) -> Option<Rect> {
        if page_role(id) == SKY {
            return self.canvas_status(id).bounds();
        }
        let page = self.pages.get(&id)?;
        (page.valid() && screen::visible(page.hwnd))
            .then(|| screen::bounds(page.hwnd))
            .flatten()
    }
    pub fn send(&mut self, id: u64, data: &str) {
        if let Some(page) = self.pages.get(&id)
            && page.web.send(data).is_err()
        {
            post(Event::Lost(id));
        }
    }
    pub fn snapshot(&mut self, id: u64, path: &Path) -> io::Result<()> {
        if !self.scripted {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.pages
            .get(&id)
            .ok_or(io::ErrorKind::NotFound)?
            .web
            .capture(path)
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        self.stop_tray();
        modal::revoke(true);
        self.disarm(true);
        for id in self.pages.keys().copied().collect::<Vec<_>>() {
            self.close(id);
        }
        self.env = None;
        input::cleanup();
        let owner = self.tray.as_ref().map(|t| t.target());
        drop(self.tray.take());
        host::destroy(self.test, UNDER, 0);
        if owner.map_or_else(|| host::owned(self.control, CONTROL, 0), |o| o.valid()) {
            if self.watching_session {
                unsafe {
                    WTSUnRegisterSessionNotification(self.control);
                }
            }
            host::destroy(self.control, CONTROL, 0);
        }
        unsafe {
            OleUninitialize();
        }
    }
}
