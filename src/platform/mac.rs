use super::{Display, Event, PanelSource, ScreenNotice, ScreenSource, post};
use crate::{
    geometry::{Area, Monitor, Point, Rect, Window, measure_dock},
    hit::{ArmResult, HitWindow, Input, Key},
};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    io,
    os::unix::ffi::OsStrExt,
    path::Path,
};
mod driver;

#[repr(u8)]
enum Request {
    Display,
    Explicit,
    Menu,
}

unsafe extern "C" {
    fn xq_scope(data: *mut c_void, invoke: extern "C" fn(*mut c_void));
    fn xq_start(lab: bool, scripted: bool, icon: *const u8, len: usize) -> bool;
    fn xq_stop();
    fn xq_passive();
    fn xq_track_probe() -> bool;
    fn xq_monitors() -> *mut c_char;
    fn xq_canvas(id: u64, out: *mut Rect) -> i32;
    fn xq_check_session();
    fn xq_notice_probe(web: u64, kind: u32) -> bool;
    fn xq_windows(ctx: *mut c_void, add: extern "C" fn(*mut c_void, u64, Rect));
    fn xq_dock_refresh() -> bool;
    fn xq_dock_at(p: Point) -> bool;
    fn xq_cursor(out: &mut Point) -> bool;
    fn xq_left_pressed() -> bool;
    fn xq_tomorrow() -> u64;
    fn xq_idle() -> f64;
    fn xq_display_awake() -> bool;
    fn xq_front_fullscreen() -> bool;
    fn xq_create(id: u64, screen: u64, bounds: Rect, html: *const c_char);
    fn xq_move_chat(id: u64);
    fn xq_chat_mini(id: u64, minimize: bool) -> bool;
    fn xq_close(id: u64);
    fn xq_show(id: u64, bounds: Rect, show: bool, focus: bool, request: Request);
    fn xq_panel_focus_boundary(generation: u64, allowed: bool);
    fn xq_bounds(id: u64, out: &mut Rect) -> bool;
    fn xq_tray_bounds(out: &mut Rect) -> bool;
    fn xq_window_flags(id: u64) -> u32;
    fn xq_menu(enabled: bool, snoozed: bool);
    fn xq_binding(origin: i32, command: *const c_char) -> i32;
    fn xq_send(id: u64, data: *const u8, length: usize);
    fn xq_arm(token: u64, screen: u64, bounds: Rect) -> i32;
    fn xq_disarm(retire: bool);
    fn xq_health(token: u64, bounds: Rect) -> i32;
    fn xq_underlay(bounds: Rect);
    fn xq_probe(kind: i32, p: Point) -> i32;
    fn xq_snapshot(id: u64, path: *const c_char);
    fn xq_login(enable: bool) -> bool;
    fn xq_choose(ticket: u64);
    fn xq_attach(ticket: u64, owner: u64, purpose: super::ChatPicker);
    fn xq_cancel_picker();
    fn xq_refresh_drop();
    fn xq_probe_drop(paths: *const u8, len: usize, point: Point) -> i32;
    fn xq_icon(folder: *const c_char, bytes: *const u8, len: usize) -> bool;
    fn xq_icon_copy(folder: *const c_char, len: &mut usize) -> *mut u8;
}

#[unsafe(no_mangle)]
extern "C" fn xq_bot_role(id: u64) -> u8 {
    match id {
        super::BOT_CHAT => 1,
        super::BOT_BUBBLE => 2,
        _ => 0,
    }
}
#[unsafe(no_mangle)]
extern "C" fn xq_drop_ticket(x: f64, y: f64) -> u64 {
    super::drop_ticket(Point::new(x, y)).unwrap_or_default()
}

/// Objective-C 的通知均在主队列进入，指针只在这次调用内有效。此处不重入应用控制器。
#[unsafe(no_mangle)]
extern "C" fn xq_native(kind: u32, id: u64, x: f64, y: f64, data: *const c_char) {
    let text = if data.is_null() {
        ""
    } else {
        unsafe { CStr::from_ptr(data) }.to_str().unwrap_or_default()
    };
    let p = Point::new(x, y);
    let paths = || serde_json::from_str(text).unwrap_or_default();
    post(match kind {
        1 => Event::Web(id, text.into()),
        2 => Event::Lost(id),
        3 => Event::command(
            text,
            match id {
                1 => PanelSource::TrayButton,
                2 => PanelSource::TrayMenu,
                3 => PanelSource::ApplicationMenu,
                4 => PanelSource::MenuShortcut,
                5 => PanelSource::SystemTermination,
                _ => PanelSource::NativeUnknown,
            },
        ),
        4 => Event::blur(PanelSource::FocusLoss),
        5 => Event::Screen(ScreenNotice::new(
            match text {
                "layout" => ScreenSource::Layout,
                "space" => ScreenSource::Space,
                "hardware" => ScreenSource::Hardware,
                _ => ScreenSource::Unknown,
            },
            id,
        )),
        6 | 7 => Event::Power(text.into(), kind == 6),
        8..=12 => Event::Mouse(
            id,
            [
                Input::Down,
                Input::Move,
                Input::Up,
                Input::Cancel,
                Input::Pulse,
            ][kind as usize - 8],
            p,
        ),
        13 => Event::Drop(id, paths(), p),
        14 => Event::Picked(id, paths()),
        15 => Event::Snapshot(text.into(), x != 0.),
        16 => Event::Hover(p),
        17 => Event::Hide(id),
        18 => Event::Attachments(id, paths()),
        _ => return,
    })
}
/// 每次迭代有单独的自动释放池，避免窗口枚举和跨桥字符串累积到退出。
pub fn scope<F: FnOnce() -> T, T>(run: F) -> T {
    struct Call<F, T> {
        run: Option<F>,
        result: Option<std::thread::Result<T>>,
    }
    extern "C" fn invoke<F: FnOnce() -> T, T>(data: *mut c_void) {
        let call = unsafe { &mut *data.cast::<Call<F, T>>() };
        call.result = Some(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            call.run.take().unwrap(),
        )));
    }
    let mut call: Call<F, T> = Call {
        run: Some(run),
        result: None,
    };
    unsafe { xq_scope((&mut call as *mut Call<F, T>).cast(), invoke::<F, T>) };
    call.result
        .unwrap()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}
fn cpath(p: &Path) -> io::Result<CString> {
    CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other)
}
fn arm_result(i: i32) -> ArmResult {
    match i {
        1 => ArmResult::Ready,
        2 => ArmResult::WrongSpace,
        _ => ArmResult::Rejected,
    }
}
pub struct Native {
    dock_ok: bool,
    isolated: bool,
    // 主线程对象不参与线程间移动。
    _main: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Native {
    pub fn start(mode: super::SessionMode, _root: &Path) -> io::Result<Self> {
        let isolated = mode.isolated();
        let icon = include_bytes!("../../assets/trayTemplate@2x.png");
        if !unsafe { xq_start(isolated, mode.scripted(), icon.as_ptr(), icon.len()) } {
            return Err(io::Error::other("无法创建菜单栏项目"));
        }
        Ok(Self {
            dock_ok: false,
            isolated,
            _main: std::marker::PhantomData,
        })
    }
    pub fn passive(&self) {
        if self.isolated {
            unsafe { xq_passive() }
        }
    }
    pub fn track_probe(&self) -> bool {
        self.isolated && unsafe { xq_track_probe() }
    }
    pub fn probe_notice(&self, web: u64, kind: u32) -> bool {
        self.isolated && unsafe { xq_notice_probe(web, kind) }
    }
    pub fn displays(&self) -> Vec<Display> {
        let raw = unsafe { xq_monitors() };
        if raw.is_null() {
            return vec![];
        }
        let result = serde_json::from_slice(unsafe { CStr::from_ptr(raw) }.to_bytes())
            .unwrap_or_else(|e| {
                eprintln!("读取显示信息失败 {e}");
                vec![]
            });
        unsafe { libc::free(raw.cast()) };
        result
    }
    pub fn windows(&self) -> Vec<Window> {
        extern "C" fn add(ctx: *mut c_void, id: u64, rect: Rect) {
            let out = unsafe { &mut *ctx.cast::<Vec<Window>>() };
            out.push(Window {
                id,
                rect,
                z: out.len() as i32,
            });
        }
        let mut out = Vec::with_capacity(24);
        unsafe { xq_windows((&mut out as *mut Vec<Window>).cast(), add) };
        out
    }
    pub fn refresh_edges(&mut self) {
        self.dock_ok = unsafe { xq_dock_refresh() }
    }
    pub fn area(&self, m: Monitor) -> Area {
        let dock = self
            .dock_ok
            .then(|| measure_dock(m.bounds, m.work, |p| unsafe { xq_dock_at(p) }))
            .ok_or(());
        m.area(dock, &[])
    }
    pub fn left_pressed(&self) -> bool {
        unsafe { xq_left_pressed() }
    }
    pub fn cursor(&self) -> Option<Point> {
        let mut p = Point::default();
        unsafe { xq_cursor(&mut p) }.then_some(p)
    }
    pub fn tomorrow(&self) -> u64 {
        unsafe { xq_tomorrow() }
    }
    pub fn frost_protection(&self, _displays: &[Display]) -> crate::frost::Protection {
        unsafe {
            crate::frost::Protection {
                display_awake: xq_display_awake(),
                fullscreen: xq_front_fullscreen(),
            }
        }
    }
    pub fn idle(&self) -> f64 {
        unsafe { xq_idle() }
    }
    pub fn create(&mut self, id: u64, screen: u64, bounds: Rect, html: &str) -> io::Result<()> {
        let html = CString::new(html).map_err(io::Error::other)?;
        unsafe { xq_create(id, screen, bounds, html.as_ptr()) };
        Ok(())
    }
    pub fn minimize_chat(&self) {
        unsafe {
            xq_chat_mini(super::BOT_CHAT, true);
        }
    }
    pub fn chat_minimized(&self) -> bool {
        unsafe { xq_chat_mini(super::BOT_CHAT, false) }
    }
    pub fn move_chat(&self) {
        unsafe { xq_move_chat(super::BOT_CHAT) }
    }
    pub fn close(&mut self, id: u64) {
        unsafe { xq_close(id) }
        super::discard_page(id);
    }
    pub fn show(&mut self, id: u64, bounds: Rect, show: bool, focus: bool) {
        unsafe { xq_show(id, bounds, show, focus, Request::Display) }
    }
    pub fn show_panel(
        &mut self,
        bounds: Rect,
        show: bool,
        focus: bool,
        opening: Option<PanelSource>,
    ) {
        // 屏幕未就绪时也要消费已经发出的打开命令，不把它带到下一次菜单。
        let request = match opening {
            Some(
                PanelSource::TrayMenu | PanelSource::ApplicationMenu | PanelSource::MenuShortcut,
            ) => Request::Menu,
            Some(
                PanelSource::TrayButton | PanelSource::SecondInstance | PanelSource::StartupFlag,
            ) => Request::Explicit,
            _ => Request::Display,
        };
        unsafe { xq_show(0, bounds, show, focus, request) }
    }
    pub fn panel_focus_boundary(&mut self, generation: u64, allowed: bool) {
        unsafe { xq_panel_focus_boundary(generation, allowed) }
    }
    pub fn bounds(&self, id: u64) -> Option<Rect> {
        let mut r = Rect::default();
        unsafe { xq_bounds(id, &mut r) }.then_some(r)
    }
    pub fn check_session(&self) {
        unsafe { xq_check_session() }
    }
    pub fn canvas_status(&self, id: u64) -> super::CanvasStatus {
        use super::CanvasStatus::*;
        let mut out = Rect::default();
        match unsafe { xq_canvas(id, &mut out) } {
            1 if out.valid() => Ready(out),
            2 => WrongSpace,
            3 => Hidden,
            4 => Unsafe,
            5 => Untrusted,
            _ => Missing,
        }
    }
    pub fn window_status(&self, id: u64) -> serde_json::Value {
        let flags = unsafe { xq_window_flags(id) };
        serde_json::json!({"visible":flags&1 != 0,"passThrough":flags&2 != 0,
            "focused":flags&12 != 0,"currentSpace":flags&16 != 0,"passiveAlpha":flags&32 != 0,
            "screenSaverLevel":flags&64 != 0,"fullScreenAuxiliary":flags&128 != 0})
    }
    pub fn tray_bounds(&self) -> Option<Rect> {
        let mut r = Rect::default();
        unsafe { xq_tray_bounds(&mut r) }.then_some(r)
    }
    pub fn menu(&mut self, enabled: bool, snoozed: bool) {
        unsafe { xq_menu(enabled, snoozed) }
    }
    pub fn binding(&self, origin: i32, name: &str) -> i32 {
        if !self.isolated {
            return 0;
        }
        let Ok(command) = CString::new(name) else {
            return 0;
        };
        unsafe { xq_binding(origin, command.as_ptr()) }
    }
    pub fn send(&mut self, id: u64, data: &str) {
        unsafe { xq_send(id, data.as_ptr(), data.len()) }
    }
    pub fn login(&self, enabled: bool) -> bool {
        !self.isolated && unsafe { xq_login(enabled) }
    }
    pub fn revoke_dialog(&mut self, _menu: bool) {
        unsafe { xq_cancel_picker() }
    }
    pub fn choose(&mut self, ticket: u64) {
        unsafe { xq_choose(ticket) }
    }
    pub(crate) fn choose_attachments(&mut self, ticket: u64, purpose: super::ChatPicker) {
        unsafe { xq_attach(ticket, super::BOT_CHAT, purpose) }
    }
    pub fn refresh_drop(&mut self) {
        unsafe { xq_refresh_drop() }
    }
    pub fn probe_drop(&mut self, paths: &[std::path::PathBuf], p: Point) -> i32 {
        if !self.isolated {
            return -1;
        }
        let Ok(json) = serde_json::to_vec(paths) else {
            return -1;
        };
        unsafe { xq_probe_drop(json.as_ptr(), json.len(), p) }
    }
    pub fn underlay(&mut self, bounds: Rect) {
        unsafe { xq_underlay(bounds) }
    }
    pub fn probe(&mut self, kind: i32, p: Point) -> i32 {
        unsafe { xq_probe(kind, p) }
    }
    pub fn snapshot(&mut self, id: u64, path: &Path) -> io::Result<()> {
        let p = cpath(path)?;
        unsafe { xq_snapshot(id, p.as_ptr()) };
        Ok(())
    }
    pub fn write_icon(&self, dir: &Path, png: &[u8]) -> io::Result<()> {
        let p = cpath(dir)?;
        if !self.isolated && unsafe { xq_icon(p.as_ptr(), png.as_ptr(), png.len()) } {
            Ok(())
        } else {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }
    pub fn copy_icon(&self, dir: &Path) -> io::Result<Vec<u8>> {
        let p = cpath(dir)?;
        let mut size = 0;
        let data = unsafe { xq_icon_copy(p.as_ptr(), &mut size) };
        if data.is_null() {
            return Err(io::Error::other("原图标读取失败"));
        }
        let bytes = unsafe { std::slice::from_raw_parts(data, size) }.to_vec();
        unsafe { libc::free(data.cast()) };
        Ok(bytes)
    }
}
impl HitWindow for Native {
    fn arm(&mut self, key: Key, rect: Rect) -> ArmResult {
        arm_result(unsafe { xq_arm(key.token, key.owner.screen, rect) })
    }
    fn health(&self, key: Key, rect: Rect) -> ArmResult {
        arm_result(unsafe { xq_health(key.token, rect) })
    }
    fn disarm(&mut self, retire: bool) {
        unsafe { xq_disarm(retire) }
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        unsafe { xq_stop() }
    }
}
