//! TrackPopupMenu 和 IFileDialog::Show 自带模态泵。它们的 HWND、STA 与主画布完全分离。
//! 结果经进程内单次通道回到 UI 线程，外部窗口消息不能携带路径或构造操作凭据。
use super::*;
use crate::platform::dialog::Dialog;
use std::{
    cell::RefCell,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;

pub(super) const CANCEL: u32 = WM_APP + 89;
#[derive(Clone, Copy)]
enum Action {
    Menu(Point, (bool, bool)),
    Choose(u64),
    Attach(u64, crate::platform::ChatPicker),
}
impl Action {
    fn cookie(self, hwnd: HWND) -> Option<isize> {
        match self {
            Self::Menu(..) => Some(0),
            Self::Choose(_) => host::cookie(hwnd),
            Self::Attach(..) => host::page_cookie(hwnd, BOT_CHAT),
        }
    }
}
enum Answer {
    Menu(usize),
    Picked(Vec<PathBuf>),
}
struct Active {
    request: Action,
    panel: HWND,
    cookie: isize,
    dialog: Dialog,
    reply: Receiver<Option<Answer>>,
}
thread_local! {
    static ACTIVE:RefCell<Option<Active>>=const{RefCell::new(None)};
}
pub(super) fn busy() -> bool {
    ACTIVE.with_borrow(Option::is_some)
}
pub(super) fn interactive() -> bool {
    ACTIVE.with_borrow(|entry| entry.as_ref().is_some_and(|a| a.dialog.active()))
}
pub(super) fn revoke(include_menu: bool) {
    ACTIVE.with_borrow(|current| {
        if let Some(a) = current
            && (include_menu || matches!(a.request, Action::Choose(_) | Action::Attach(..)))
        {
            a.dialog.cancel(|address| unsafe {
                PostMessageW(address as HWND, CANCEL, 0, 0);
            });
        }
    });
}
fn run(request: Action, dialog: Dialog) -> Option<Answer> {
    if unsafe { OleInitialize(null()) } < 0 {
        return None;
    }
    let result = window(MODAL, Rect::new(0., 0., 1., 1.))
        .ok()
        .and_then(|owner| {
            let out = dialog.attach(owner as usize).then(|| match request {
                Action::Menu(p, state) => Answer::Menu(shell::popup(owner, p, state, &dialog)),
                Action::Choose(_) | Action::Attach(..) => {
                    let purpose = if let Action::Attach(_, p) = request {
                        Some(p)
                    } else {
                        None
                    };
                    Answer::Picked(shell::choose(owner, &dialog, purpose).unwrap_or_default())
                }
            });
            dialog.detach();
            host::destroy(owner, MODAL, 0);
            out
        });
    unsafe {
        OleUninitialize();
    }
    result
}
fn start(request: Action, panel: HWND) -> bool {
    if busy() {
        return false;
    }
    let Some(cookie) = request.cookie(panel) else {
        return false;
    };
    let dialog = Dialog::default();
    let worker = dialog.clone();
    let (tx, reply) = mpsc::sync_channel(1);
    if std::thread::Builder::new()
        .name("xueqi-shell".into())
        .spawn(move || {
            let _ = tx.send(run(request, worker));
        })
        .is_err()
    {
        return false;
    }
    ACTIVE.set(Some(Active {
        request,
        panel,
        cookie,
        dialog,
        reply,
    }));
    if !panel.is_null() {
        unsafe {
            EnableWindow(panel, 0);
        }
    }
    true
}
pub(super) fn menu_at(anchor: Option<Point>) {
    if let Some(p) = anchor.or_else(screen::cursor) {
        start(Action::Menu(p, shell::menu_state()), null_mut());
    }
}
pub(super) fn choose(panel: HWND, ticket: u64) -> bool {
    start(Action::Choose(ticket), panel)
}
pub(super) fn attach(panel: HWND, ticket: u64, purpose: crate::platform::ChatPicker) -> bool {
    start(Action::Attach(ticket, purpose), panel)
}
pub(super) fn poll() {
    let Some(active) = ACTIVE.take() else {
        return;
    };
    let answer = match active.reply.try_recv() {
        Ok(answer) => answer,
        Err(TryRecvError::Disconnected) => None,
        Err(TryRecvError::Empty) => {
            ACTIVE.set(Some(active));
            return;
        }
    };
    let current = if active.panel.is_null() {
        Some(0)
    } else {
        if active.request.cookie(active.panel) == Some(active.cookie) {
            unsafe {
                EnableWindow(active.panel, 1);
            }
        }
        active
            .request
            .cookie(active.panel)
            .filter(|_| screen::visible(active.panel))
    };
    match (
        active.request,
        active.dialog.accept(active.cookie, current, answer),
    ) {
        (Action::Menu(..), Some(Answer::Menu(index))) => shell::selected(index),
        (Action::Choose(ticket), Some(Answer::Picked(paths))) => post(Event::Picked(ticket, paths)),
        (Action::Choose(ticket), _) => post(Event::Picked(ticket, vec![])),
        (Action::Attach(ticket, _), Some(Answer::Picked(paths))) => {
            post(Event::Attachments(ticket, paths))
        }
        (Action::Attach(ticket, _), _) => post(Event::Attachments(ticket, vec![])),
        _ => {}
    }
}
