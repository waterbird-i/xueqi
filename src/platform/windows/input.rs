//! 原生小窗才可以接收鼠标。按住后捕获可越出窗口，所有异常路径在当前线程立即释放。
use super::*;
use crate::hit::{ArmResult, HitWindow, Input, Key};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, ReleaseCapture, SetCapture, VK_LBUTTON,
};

#[derive(Clone, Copy, Default)]
struct Hit {
    window: HWND,
    web: u64,
    canvas: HWND,
    canvas_bounds: Rect,
    token: u64,
    rect: Rect,
    pressed: bool,
    proof: u64,
    scripted: bool,
}
thread_local! {
    static HIT:Cell<Hit>=Cell::new(Hit::default());
    static OPEN:Cell<HCURSOR>=const{Cell::new(null_mut())};
    static CLOSED:Cell<HCURSOR>=const{Cell::new(null_mut())};
    static CLICKS:Cell<i32>=const{Cell::new(0)};
    static HIDING:Cell<HWND>=const{Cell::new(null_mut())};
}
// 位置、焦点或样式异常不能等到下一次桌面轮询才释放。ShowWindow 可能同步重入。
// 此处只隔离当前代次的画布，重新显示仍要经过 Desktop 的状态、空间和退避判断。
pub(super) fn canvas_notice(hwnd: HWND, msg: u32) {
    if HIDING.get() == hwnd {
        return;
    }
    let active = HIT.get();
    let stamp = unsafe { GetWindowLongPtrW(hwnd, 0) };
    if stamp <= 1
        || !host::owned(hwnd, SKY, (stamp - 1) as u64)
        || (active.canvas == hwnd && active.web != (stamp - 1) as u64)
    {
        if active.canvas == hwnd {
            cancel();
        }
        return;
    }
    let id = (stamp - 1) as u64;
    if msg == WM_DESTROY || unsafe { IsWindowVisible(hwnd) } == 0 {
        cancel_web(id);
        return;
    }
    if msg == WM_SETFOCUS
        || !host::safe_layer(hwnd)
        || host::styles(hwnd).is_none_or(|v| v & WS_EX_TOPMOST == 0)
        || unsafe { GetForegroundWindow() } == hwnd
    {
        isolate(hwnd, id);
    } else if active.canvas == hwnd
        && (screen::bounds(hwnd) != Some(active.canvas_bounds) || !screen::visible(hwnd))
    {
        cancel_web(id);
    }
}
fn isolate(hwnd: HWND, id: u64) {
    if HIDING.get() != hwnd {
        let old = HIDING.replace(hwnd);
        cancel_web(id);
        host::hide(hwnd, SKY, id);
        HIDING.set(old);
    }
}
fn cursor(pressed: bool) -> HCURSOR {
    let cache = if pressed { &CLOSED } else { &OPEN };
    if !cache.get().is_null() {
        return cache.get();
    }
    let mut mask = [0xffu8; 128];
    let mut fill = [0u8; 128];
    // 单色光标的掩码遵循 Win32 AND/XOR 平面。掌心为热点，手指弯曲标识已捕获。
    let contains = |x: i32, y: i32| -> bool {
        let finger = |x0: i32, y0: i32| {
            let top = if pressed { 11 + (x0 / 4) % 2 } else { y0 };
            x >= x0 && x < x0 + 4 && y >= top && y <= 18 && (y > top || x > x0 && x < x0 + 3)
        };
        ((10..=25).contains(&x) && (15..=23).contains(&y))
            || ((12..=23).contains(&x) && (23..=27).contains(&y))
            || finger(10, 6)
            || finger(14, 3)
            || finger(18, 5)
            || finger(22, 8)
            || ((5..=13).contains(&x)
                && (y - x).abs_diff(if pressed { 8 } else { 7 }) <= 2
                && y <= 22)
    };
    for y in 0..32 {
        for x in 0..32 {
            if !contains(x, y) {
                continue;
            }
            let index = (y * 4 + x / 8) as usize;
            let bit = 1 << (7 - x % 8);
            mask[index] &= !bit;
            if [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .into_iter()
                .all(|(a, b)| contains(x + a, y + b))
            {
                fill[index] |= bit;
            }
        }
    }
    let c = unsafe {
        CreateCursor(
            null_mut(),
            16,
            16,
            32,
            32,
            mask.as_ptr().cast(),
            fill.as_ptr().cast(),
        )
    };
    if c.is_null() {
        return unsafe { LoadCursorW(null_mut(), IDC_HAND) };
    }
    cache.set(c);
    c
}
pub(super) fn cleanup() {
    for cache in [&OPEN, &CLOSED] {
        let c = cache.replace(null_mut());
        if !c.is_null() {
            unsafe { DestroyCursor(c) };
        }
    }
}
fn transparent(hwnd: HWND, value: bool) -> bool {
    if !host::owned(hwnd, HOT, 0) {
        return false;
    }
    let Some(flags) = host::styles(hwnd) else {
        return false;
    };
    let next = if value {
        flags | WS_EX_TRANSPARENT
    } else {
        flags & !WS_EX_TRANSPARENT
    };
    if !value && (next & host::LAYER != host::LAYER || host::alpha(hwnd) != Some(3)) {
        return false;
    }
    if next != flags {
        unsafe {
            SetLastError(0);
            if SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32) == 0 && GetLastError() != 0 {
                return false;
            }
            // 写回样式后同步刷新缓存。窗口仍不激活、不移动、不改层级。
            if SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED
                    | SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOZORDER
                    | SWP_NOACTIVATE
                    | SWP_NOOWNERZORDER,
            ) == 0
            {
                return false;
            }
        }
    }
    host::owned(hwnd, HOT, 0) && host::styles(hwnd) == Some(next)
}
fn verified(h: Hit, rect: Rect) -> bool {
    if h.token == 0 || !host::owned(h.window, HOT, 0) {
        return false;
    }
    let status = host::canvas(h.canvas, h.web);
    if status == CanvasStatus::Unsafe {
        isolate(h.canvas, h.web);
        return false;
    }
    status.bounds() == Some(h.canvas_bounds)
        && h.canvas_bounds.covers(rect)
        && screen::visible(h.window)
        && screen::cloaked(h.window) == Some(false)
        && screen::bounds(h.window) == Some(rect)
        && unsafe { GetForegroundWindow() } != h.window
        && host::styles(h.window).is_some_and(|v| {
            v & (host::LAYER | WS_EX_TRANSPARENT | WS_EX_TOPMOST) == host::LAYER | WS_EX_TOPMOST
        })
        && host::alpha(h.window) == Some(3)
        && (!h.pressed || unsafe { GetCapture() } == h.window)
        && unsafe {
            WindowFromPoint(POINT {
                x: (rect.x + rect.w * 0.5).floor() as i32,
                y: (rect.y + rect.h * 0.5).floor() as i32,
            })
        } == h.window
}
fn release(proof: u64) -> bool {
    // 先撤令牌，避免同步 WM_CAPTURECHANGED 从旧凭据重入。确认隐藏后才发 Up。
    let h = HIT.replace(Hit::default());
    if !host::owned(h.window, HOT, 0) {
        return false;
    }
    let style_ok = transparent(h.window, true);
    unsafe {
        if GetCapture() == h.window {
            ReleaseCapture();
        }
        KillTimer(h.window, 1);
    }
    let hidden = host::hide(h.window, HOT, 0);
    let returned = hidden
        && unsafe { GetCapture() } != h.window
        && host::clear_point(
            h.window,
            h.rect.x + h.rect.w * 0.5,
            h.rect.y + h.rect.h * 0.5,
        );
    if !style_ok || !returned {
        host::destroy(h.window, HOT, 0);
        return false;
    }
    if proof != 0 && proof == h.token {
        HIT.set(Hit {
            proof,
            ..Default::default()
        });
    }
    true
}
pub(super) fn cancel_web(id: u64) {
    if id != 0 && HIT.get().web == id {
        cancel();
    }
}
pub(super) fn cancel() {
    let h = HIT.get();
    release(0);
    if h.token != 0 {
        post(Event::Mouse(h.token, Input::Cancel, Point::default()))
    }
}
fn position(hwnd: HWND, l: LPARAM) -> Option<Point> {
    let mut p = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    (unsafe { windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut p) } != 0)
        .then(|| Point::new(p.x as f64, p.y as f64))
}
pub(super) fn message(hwnd: HWND, msg: u32, _w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let mut h = HIT.get();
    if h.window != hwnd || h.token == 0 {
        return (msg == WM_NCHITTEST).then_some(HTTRANSPARENT as isize);
    }
    let token = h.token;
    match msg {
        WM_NCHITTEST => return Some(HTCLIENT as isize),
        WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            if !h.scripted {
                unsafe { SetCursor(cursor(h.pressed)) };
            }
            return Some(1);
        }
        WM_LBUTTONDOWN if !h.pressed => {
            let Some(p) = position(hwnd, l) else {
                cancel();
                return Some(0);
            };
            if !h.rect.contains(p)
                || !verified(h, h.rect)
                || unsafe {
                    WindowFromPoint(POINT {
                        x: p.x as i32,
                        y: p.y as i32,
                    })
                } != hwnd
            {
                cancel();
                return Some(0);
            }
            unsafe {
                SetCapture(hwnd);
                if !h.scripted {
                    SetCursor(cursor(true));
                }
            }
            if HIT.get().token != token {
                return Some(0);
            }
            h.pressed = true;
            HIT.set(h);
            if !verified(h, h.rect) {
                cancel();
                return Some(0);
            }
            post(Event::Mouse(token, Input::Down, p));
        }
        WM_MOUSEMOVE if h.pressed => {
            if let Some(p) = position(hwnd, l)
                && verified(h, h.rect)
            {
                post(Event::Mouse(token, Input::Move, p))
            } else {
                cancel();
            }
        }
        WM_LBUTTONUP if h.pressed => {
            let Some(p) = position(hwnd, l) else {
                cancel();
                return Some(0);
            };
            if verified(h, h.rect) {
                if release(token) {
                    post(Event::Mouse(token, Input::Up, p));
                } else {
                    post(Event::Mouse(token, Input::Cancel, Point::default()));
                }
            } else {
                cancel()
            }
        }
        WM_TIMER if _w == 1 => {
            if !verified(h, h.rect)
                || h.pressed && !h.scripted && unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } >= 0
            {
                cancel();
            } else {
                post(Event::Mouse(token, Input::Pulse, Point::default()))
            }
        }
        WM_CANCELMODE | WM_CAPTURECHANGED | WM_KILLFOCUS | WM_RBUTTONDOWN | WM_DESTROY => cancel(),
        _ => return None,
    }
    Some(0)
}
impl HitWindow for Native {
    fn arm(&mut self, key: Key, r: Rect) -> ArmResult {
        if HIT.get().pressed || modal::busy() {
            return ArmResult::Rejected;
        }
        let Some(page) = self
            .pages
            .values()
            .find(|p| p.id != 0 && p.screen == key.owner.screen)
        else {
            return ArmResult::Rejected;
        };
        let Some(canvas_bounds) = self.canvas_status(page.id).bounds().filter(|b| b.covers(r))
        else {
            return ArmResult::Rejected;
        };
        // During the reveal animation the cached clip can lag behind Explorer.
        // Never raise a new capture window over the actual tray rectangle.
        if screen::taskbars().iter().any(|bar| bar.rect.overlaps(r)) {
            return ArmResult::Rejected;
        }
        if !host::owned(self.hit, HOT, 0) {
            let Ok(window) = window(HOT, r) else {
                return ArmResult::Rejected;
            };
            self.hit = window;
        }
        let hwnd = self.hit;
        let opening = HIT.get().token != key.token;
        if !transparent(hwnd, true)
            || !place(hwnd, r, true, false)
            || screen::bounds(hwnd) != Some(r)
            || unsafe { GetForegroundWindow() } == hwnd
        {
            release(0);
            host::hide(hwnd, HOT, 0);
            return ArmResult::Rejected;
        }
        let h = Hit {
            window: hwnd,
            web: page.id,
            canvas: page.hwnd,
            canvas_bounds,
            token: key.token,
            rect: r,
            scripted: self.scripted,
            ..Default::default()
        };
        HIT.set(h);
        if !transparent(hwnd, false) || HIT.get().token != key.token {
            release(0);
            return ArmResult::Rejected;
        }
        // 同一目标逐帧跟随时不能反复 SetTimer，否则 50ms 的巡检会一直被推迟。
        let timer_failed =
            opening && unsafe { SetTimer(hwnd, 1, crate::hit::WATCH_MS as u32, None) } == 0;
        if timer_failed || !verified(h, r) {
            release(0);
            return ArmResult::Rejected;
        }
        ArmResult::Ready
    }
    fn health(&self, key: Key, r: Rect) -> ArmResult {
        let h = HIT.get();
        if h.proof == key.token || h.token == key.token && verified(h, r) {
            ArmResult::Ready
        } else {
            ArmResult::Rejected
        }
    }
    fn disarm(&mut self, retire: bool) {
        release(0);
        if retire && !self.hit.is_null() {
            host::destroy(self.hit, HOT, 0);
            self.hit = null_mut();
        }
    }
}
pub(super) fn count_click() {
    CLICKS.set(CLICKS.get() + 1)
}
impl Native {
    pub fn underlay(&mut self, r: Rect) {
        if !self.scripted {
            return;
        }
        if !host::owned(self.test, UNDER, 0)
            && let Ok(h) = window(UNDER, r)
        {
            self.test = h;
        }
        CLICKS.set(0);
        if host::owned(self.test, UNDER, 0) {
            place(self.test, r, true, false);
            if host::owned(self.hit, HOT, 0) && screen::visible(self.hit) {
                unsafe {
                    SetWindowPos(
                        self.test,
                        self.hit,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
            }
        }
    }
    pub fn probe(&mut self, kind: i32, p: Point) -> i32 {
        if !self.scripted || !host::owned(self.test, UNDER, 0) {
            return -1;
        }
        if kind == 9 {
            return CLICKS.get();
        }
        if kind == 10 {
            let top = unsafe { GetForegroundWindow() };
            return i32::from(
                top != self.test && top != self.hit && !self.pages.values().any(|p| p.hwnd == top),
            );
        }
        if kind == 11 {
            let hit = HIT.get();
            return i32::from(verified(hit, hit.rect));
        }
        if kind == 8 {
            unsafe { ShowWindow(self.test, SW_HIDE) };
            return 0;
        }
        let mut pt = POINT {
            x: p.x as i32,
            y: p.y as i32,
        };
        let at = if matches!(kind, 2 | 3) {
            self.hit
        } else {
            unsafe { WindowFromPoint(pt) }
        };
        let target = if at.is_null() {
            0
        } else if at == self.hit && host::owned(at, HOT, 0) {
            1
        } else if at == self.test {
            2
        } else {
            0
        };
        if kind == 0 || target == 0 || (kind == 12 && target != 2) {
            return target;
        }
        let msg = match kind {
            1 | 12 => WM_LBUTTONDOWN,
            2 => WM_MOUSEMOVE,
            3 => WM_LBUTTONUP,
            _ => return -1,
        };
        unsafe {
            if windows_sys::Win32::Graphics::Gdi::ScreenToClient(at, &mut pt) == 0 {
                return -1;
            }
            let l = (pt.x as u16 as u32) | ((pt.y as u16 as u32) << 16);
            SendMessageW(at, msg, 0, l as isize);
        }
        target
    }
}
