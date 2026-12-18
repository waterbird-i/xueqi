//! 只有主线程的无父 CONTROL 接收 TaskbarCreated。窗口回调只记一次刷新请求。
//! Shell 登记、版本协商和清理在同一个串行线程执行，不能卡住鼠标释放或主消息泵。
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender, TryRecvError},
};
use std::time::Duration;
use std::time::Instant;
use windows_sys::Win32::UI::Shell::*;

const ICON_ID: u32 = 1;
const CALLBACK: u32 = WM_APP + 87;
const KEY_SELECT: u32 = NIN_SELECT | NINF_KEY;
const BOOT_LIMIT: u64 = 12_000;
const RECOVERY_LIMIT: u64 = 30_000;
const MIN_INTERVAL: u64 = 250;
const MAX_INTERVAL: u64 = 8_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Version {
    Classic,
    Four,
}

#[derive(Clone, Copy)]
struct Previous {
    event: u32,
    at: u32,
}
#[derive(Clone, Default)]
struct ReceiverWindow {
    stopping: Option<Arc<AtomicBool>>,
    hwnd: usize,
    broadcast: u32,
    dirty: bool,
    action: bool,
    closing: bool,
    version: Option<Version>,
    anchor: Option<Point>,
    previous: Option<Previous>,
}
thread_local! {
    static RECEIVER: std::cell::RefCell<ReceiverWindow> = std::cell::RefCell::default();
}
fn update<T>(change: impl FnOnce(&mut ReceiverWindow) -> T) -> T {
    RECEIVER.with_borrow_mut(change)
}

fn decode(version: Version, w: WPARAM, l: LPARAM) -> Option<(u32, Option<Point>)> {
    let event = u32::try_from(l).ok()?;
    match version {
        Version::Classic if w == ICON_ID as usize && event <= u16::MAX as u32 => {
            Some((event, None))
        }
        Version::Four if event >> 16 == ICON_ID => {
            let event = event & 0xffff;
            // WM_CONTEXTMENU 的 wParam 未定义。鼠标消息则给出带符号的虚拟桌面坐标。
            let anchor = (WM_MOUSEFIRST..=WM_MOUSELAST)
                .contains(&event)
                .then(|| Point::new(w as i16 as f64, (w >> 16) as i16 as f64));
            Some((event, anchor))
        }
        _ => None,
    }
}

// 同一点击可能产生抬起和激活两个通知，不能因此把刚打开的面板又收起。
// 按下明确开启下一笔。连续同类消息和独立的键盘激活不靠时间节流。
fn paired(last: Option<Previous>, event: u32, at: u32) -> bool {
    last.is_some_and(|p| {
        at.wrapping_sub(p.at) <= 250
            && matches!(
                (p.event, event),
                (WM_LBUTTONUP, NIN_SELECT)
                    | (NIN_SELECT, WM_LBUTTONUP)
                    | (WM_RBUTTONUP, WM_CONTEXTMENU)
                    | (WM_CONTEXTMENU, WM_RBUTTONUP)
            )
    })
}

pub(super) fn selected_action() {
    // 有效的清雪、暂停等选择延长可用时间，不改变登记速率。取消和无效编号不续时。
    update(|r| r.action = true);
}

pub(super) fn closing(hwnd: HWND) -> bool {
    update(|r| {
        if r.hwnd == 0 || r.hwnd != hwnd as usize || r.closing {
            return false;
        }
        // 模态分发可能重入。先同步封住新任务，不等下一次 poll 才通知后台线程。
        r.closing = true;
        if let Some(signal) = &r.stopping {
            signal.store(true, Ordering::Release);
        }
        true
    })
}

pub(super) fn message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> bool {
    let r = RECEIVER.with_borrow(Clone::clone);
    if r.hwnd == 0 || r.hwnd != hwnd as usize || r.closing {
        return false;
    }
    if msg != 0 && msg == r.broadcast {
        update(|v| v.dirty = true);
        return true;
    }
    if msg != CALLBACK {
        return false;
    }
    let Some((event, anchor)) = r.version.and_then(|v| decode(v, w, l)) else {
        return true;
    };
    match event {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => update(|v| v.previous = None),
        WM_LBUTTONUP | NIN_SELECT | KEY_SELECT | WM_RBUTTONUP | WM_CONTEXTMENU => {
            let at = unsafe { GetMessageTime() } as u32;
            let duplicate = paired(r.previous, event, at);
            update(|v| v.previous = (!duplicate).then_some(Previous { event, at }));
            if !duplicate {
                cancel();
                if matches!(event, WM_RBUTTONUP | WM_CONTEXTMENU) {
                    modal::menu_at(
                        anchor.or_else(|| (event == WM_CONTEXTMENU).then_some(r.anchor).flatten()),
                    );
                } else {
                    post(Event::command("toggle", PanelSource::TrayButton));
                }
            }
        }
        _ => {}
    }
    true
}

pub(super) fn toggle(hwnd: HWND) -> i32 {
    let r = RECEIVER.with_borrow(Clone::clone);
    if hwnd as usize != r.hwnd || r.version.is_none() {
        return 0;
    }
    let (w, l) = if r.version == Some(Version::Four) {
        (0, (ICON_ID << 16) | WM_LBUTTONUP)
    } else {
        (ICON_ID as usize, WM_LBUTTONUP)
    };
    unsafe {
        SendMessageW(hwnd, CALLBACK, w, l as isize);
    }
    1
}

pub(super) fn bounds(hwnd: HWND) -> Option<Rect> {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    };
    let mut rect = RECT::default();
    (unsafe { Shell_NotifyIconGetRect(&id, &mut rect) } == 0)
        .then(|| screen::rect(rect))
        .filter(|r| r.valid())
}

struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.0);
        }
    }
}
impl Icon {
    fn create() -> Option<Self> {
        let bytes = include_bytes!("../../../assets/tray-win@2x.png");
        let h = unsafe {
            CreateIconFromResourceEx(
                bytes.as_ptr(),
                bytes.len() as u32,
                1,
                0x30000,
                32,
                32,
                LR_DEFAULTCOLOR,
            )
        };
        if h.is_null() { None } else { Some(Self(h)) }
    }
    fn data(&self, hwnd: HWND) -> NOTIFYICONDATAW {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: CALLBACK,
            hIcon: self.0,
            ..Default::default()
        };
        let text = wide("雪栖 Rust");
        d.szTip[..text.len()].copy_from_slice(&text);
        d
    }
}

enum Answer {
    Ready(Version, Option<Point>),
    Retry,
    Invalid,
}

fn serve(
    target: host::Control,
    stopping: Arc<AtomicBool>,
    jobs: Receiver<()>,
    reply: SyncSender<Answer>,
) {
    let Some(icon) = Icon::create() else {
        let _ = reply.send(Answer::Invalid);
        return;
    };
    let mut info = icon.data(target.hwnd());
    let mut known = None;
    let active = || !stopping.load(Ordering::Acquire) && target.valid();
    let notify =
        |op, data: &NOTIFYICONDATAW| active() && unsafe { Shell_NotifyIconW(op, data) != 0 };
    while jobs.recv().is_ok() && active() {
        // 重复广播不代表既有图标消失。只用本控制窗和固定 ID 更新，绝不预删。
        let added = notify(NIM_ADD, &info);
        if !added && !notify(NIM_MODIFY, &info) {
            if !active() || reply.send(Answer::Retry).is_err() {
                break;
            }
            continue;
        }
        // 新图标从默认契约开始。若原图标仍在且协商全部失败，保留上次成功的解码。
        let mut version = if added {
            Version::Classic
        } else {
            known.unwrap_or(Version::Classic)
        };
        info.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        if notify(NIM_SETVERSION, &info) {
            version = Version::Four;
        } else {
            info.Anonymous.uVersion = NOTIFYICON_VERSION;
            if notify(NIM_SETVERSION, &info) {
                version = Version::Classic;
            }
        }
        known = Some(version);
        if !active() {
            break;
        }
        let anchor = bounds(target.hwnd()).map(|r| Point::new(r.x + r.w / 2., r.y + r.h / 2.));
        if !active() || reply.send(Answer::Ready(version, anchor)).is_err() {
            break;
        }
    }
    if known.is_some() && target.valid() {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &info);
        }
    }
}

#[derive(PartialEq, Eq)]
pub(super) enum Status {
    Waiting,
    Available,
    Unreachable,
    Stopped,
}
pub(super) struct Tray {
    origin: Instant,
    target: host::Control,
    sender: Option<SyncSender<()>>,
    reply: Receiver<Answer>,
    done: Receiver<()>,
    stopping: Arc<AtomicBool>,
    pending: bool,
    since: Option<u64>,
    loading: Option<(u64, u64)>,
    next: u64,
    interval: u64,
    started: bool,
    fatal: bool,
}

impl Tray {
    pub(super) fn start(hwnd: HWND) -> io::Result<Self> {
        let target =
            host::Control::capture(hwnd).ok_or_else(|| io::Error::other("托盘控制窗身份无效"))?;
        let (sender, jobs) = mpsc::sync_channel(1);
        let (reply_tx, reply) = mpsc::sync_channel(1);
        let (finished, done) = mpsc::sync_channel(1);
        let stopping = Arc::new(AtomicBool::new(false));
        let worker = stopping.clone();
        std::thread::Builder::new()
            .name("xueqi-notification".into())
            .spawn(move || {
                serve(target, worker, jobs, reply_tx);
                let _ = finished.send(());
            })?;
        RECEIVER.set(ReceiverWindow {
            hwnd: hwnd as usize,
            stopping: Some(stopping.clone()),
            ..Default::default()
        });
        Ok(Self {
            origin: Instant::now(),
            target,
            sender: Some(sender),
            reply,
            done,
            stopping,
            pending: false,
            since: Some(0),
            loading: None,
            next: 0,
            interval: MIN_INTERVAL,
            started: false,
            fatal: false,
        })
    }
    fn backoff(&mut self, now: u64) {
        self.next = now.saturating_add(self.interval);
        self.interval = (self.interval * 2).min(MAX_INTERVAL);
    }
    pub(super) fn poll(&mut self) -> Status {
        if RECEIVER.with_borrow(|r| r.closing) {
            self.stop();
        }
        if self.sender.is_none() {
            return Status::Stopped;
        }
        let action = update(|r| std::mem::take(&mut r.action));
        if self.since.is_none() && !RECEIVER.with_borrow(|r| r.dirty) {
            return Status::Available;
        }
        let now = self.origin.elapsed().as_millis() as u64;
        if self.pending {
            match self.reply.try_recv() {
                Ok(Answer::Ready(version, anchor)) => {
                    self.pending = false;
                    self.started = true;
                    self.interval = MIN_INTERVAL;
                    self.since = None;
                    update(|r| {
                        r.version = Some(version);
                        r.anchor = anchor;
                    });
                }
                Ok(Answer::Retry) => {
                    self.pending = false;
                    self.backoff(now);
                }
                Ok(Answer::Invalid) | Err(TryRecvError::Disconnected) => {
                    self.pending = false;
                    self.fatal = true;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if RECEIVER.with_borrow(|r| r.dirty) {
            self.since.get_or_insert(now);
        }
        if action && self.started && self.since.is_some() {
            self.since = Some(now);
        }
        let Some(since) = self.since else {
            return Status::Available;
        };
        let age = now.saturating_sub(since);
        if !self.target.valid() {
            self.fatal = true;
        }
        if self.fatal || (!self.started && age >= BOOT_LIMIT) {
            return Status::Unreachable;
        }
        if !self.pending && now >= self.next {
            if RECEIVER.with_borrow(|r| r.broadcast == 0) {
                let id = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
                if id == 0 {
                    self.backoff(now);
                    return Status::Waiting;
                }
                update(|r| r.broadcast = id);
            }
            update(|r| r.dirty = false);
            self.next = now.saturating_add(MIN_INTERVAL);
            if self.sender.as_ref().unwrap().try_send(()).is_err() {
                self.fatal = true;
                return Status::Unreachable;
            }
            self.pending = true;
        }
        if self.started && age >= RECOVERY_LIMIT {
            Status::Unreachable
        } else if self.started {
            Status::Available
        } else {
            Status::Waiting
        }
    }
    pub(super) fn exit_due(
        &mut self,
        panel: &crate::panel::Panel,
        visible: impl FnOnce() -> bool,
    ) -> bool {
        if self.poll() != Status::Unreachable || modal::interactive() {
            self.loading = None;
            return false;
        }
        // 本轮尚未交给控制器的消息先行，不能在同一批 show/quit 后面追加第二次退出。
        if crate::platform::pending() {
            return false;
        }
        if !panel.shown {
            return true;
        }
        if panel.ready && panel.mounted && !panel.retrying() && visible() {
            self.loading = None;
            return false;
        }
        // 可见的空宿主不等于可操作的面板。首次加载和重建另留一段有限宽限期。
        // 重建本身不刷新起点，持续失败不会永久保留无入口覆盖。
        let now = self.origin.elapsed().as_millis() as u64;
        let (shown, since) = self.loading.get_or_insert((panel.shown_since, now));
        if *shown != panel.shown_since {
            // 用户明确再次打开时重新计时。页面重建不改变 shown_since。
            *shown = panel.shown_since;
            *since = now;
        }
        now.saturating_sub(*since) >= RECOVERY_LIMIT
    }
    pub(super) fn target(&self) -> host::Control {
        self.target
    }
    pub(super) fn bounds(&self) -> Option<Rect> {
        if self.since.is_some() || self.sender.is_none() || RECEIVER.with_borrow(|r| r.dirty) {
            return None;
        }
        bounds(self.target.hwnd())
    }
    pub(super) fn stop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.sender.take();
        self.pending = false;
        update(|r| {
            if r.stopping
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, &self.stopping))
            {
                *r = ReceiverWindow::default();
            }
        });
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        self.stop();
        // 不 join 一个可能正阻塞在 Explorer 的调用。超时后，失效的 HWND 不能再被使用。
        let _ = self.done.recv_timeout(Duration::from_millis(80));
    }
}
