//! 平台桥只上报本地窗口事件及系统几何。所有窗口都由主线程串行调度。
use crate::geometry::{Monitor, Point, Rect};
use crate::hit::Input;
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, collections::VecDeque, path::PathBuf};

#[cfg(any(windows, test))]
mod dialog;
mod drop_zone;
pub(crate) use drop_zone::{drop_center, drop_ticket, set_zone};
mod notice;
pub use notice::{CanvasStatus, ScreenNotice, ScreenSource};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Display {
    #[serde(flatten)]
    pub monitor: Monitor,
    pub hz: f64,
}
impl Display {
    /// 不在不完整的屏幕快照上做差集，否则瞬态故障会删掉仍在工作的其他屏。
    pub fn complete(displays: &[Self]) -> bool {
        displays.iter().filter(|d| d.monitor.primary).count() == 1
            && displays.iter().enumerate().all(|(i, d)| {
                let m = d.monitor;
                m.id != 0
                    && m.bounds.valid()
                    && m.work.valid()
                    && m.bounds.overlaps(m.work)
                    && m.dpi.is_finite()
                    && m.dpi > 0.
                    && d.hz.is_finite()
                    && d.hz > 0.
                    && !displays[..i].iter().any(|prior| prior.monitor.id == m.id)
            })
    }
}

/// 手动隔离试用继续接收真实手势。只有带场景的进程才允许使用程序内鼠标事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionMode {
    Normal,
    Preview,
    Scripted,
}
impl SessionMode {
    pub fn from_options(isolated: bool, scripted: bool) -> Self {
        match (isolated, scripted) {
            (false, _) => Self::Normal,
            (true, false) => Self::Preview,
            (true, true) => Self::Scripted,
        }
    }

    pub fn isolated(self) -> bool {
        self != Self::Normal
    }

    pub fn scripted(self) -> bool {
        self == Self::Scripted
    }
}

/// 仅标识本应用的入口。既不记录当前前台应用，也不推测发出事件的人。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PanelSource {
    StartupFlag,
    FirstRun,
    SecondInstance,
    TrayButton,
    TrayMenu,
    ApplicationMenu,
    MenuShortcut,
    PanelEscape,
    PanelButton,
    FocusLoss,
    WindowClose,
    SystemTermination,
    DisplaySync,
    WebRecovery,
    FilePicker,
    Scenario,
    ScenarioDeadline,
    NativeUnknown,
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChatPicker {
    Files = 1,
    Folder,
    Project,
}

#[derive(Debug)]
pub enum Event {
    #[cfg(target_os = "macos")]
    Metal(u64, Box<crate::surface::Receipt>),
    Web(u64, String),
    Lost(u64),
    Command {
        name: String,
        source: PanelSource,
        received: u64,
    },
    Blur {
        source: PanelSource,
        received: u64,
    },
    Screen(ScreenNotice),
    Power(String, bool),
    Mouse(u64, Input, Point),
    Drop(u64, Vec<PathBuf>, Point),
    Picked(u64, Vec<PathBuf>),
    Attachments(u64, Vec<PathBuf>),
    Snapshot(String, bool),
    Hover(Point),
    Hide(u64),
}
impl Event {
    pub fn command(name: &str, source: PanelSource) -> Self {
        Self::Command {
            name: name.to_owned(),
            source,
            received: crate::profile::wall_ms(),
        }
    }
    pub fn blur(source: PanelSource) -> Self {
        Self::Blur {
            source,
            received: crate::profile::wall_ms(),
        }
    }
}
thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}
pub(crate) fn post(event: Event) {
    EVENTS.with_borrow_mut(|q| {
        if let Event::Screen(next) = &event
            && let Some(Event::Screen(last)) = q.back_mut()
            && last.merge(*next)
        {
            return;
        }
        q.push_back(event);
    });
}
/// 页面被销毁后同一编号可能立即复用（特别是设置面板 0）。先撤销原生来源，再清掉在途旧消息。
pub(crate) fn discard_page(id: u64) {
    if id == 0 {
        set_zone(None);
    }
    EVENTS.with_borrow_mut(|events| {
        events.retain(|event| match event {
            #[cfg(target_os = "macos")]
            Event::Metal(web, _) => *web != id,
            Event::Web(web, _) | Event::Lost(web) | Event::Hide(web) => *web != id,
            Event::Attachments(..) => id != BOT_CHAT,
            Event::Drop(..) | Event::Picked(..) | Event::Hover(..) => id != 0,
            _ => true,
        });
    });
}
pub fn next() -> Option<Event> {
    EVENTS.with_borrow_mut(VecDeque::pop_front)
}
pub fn queue_depth() -> usize {
    EVENTS.with_borrow(VecDeque::len)
}
pub fn pending() -> bool {
    EVENTS.with_borrow(|q| !q.is_empty())
}

pub fn nearest(displays: &[Display], p: Option<Point>) -> Option<Monitor> {
    displays
        .iter()
        .min_by_key(|d| {
            let m = d.monitor;
            let Some(p) = p else {
                return if m.primary { 0 } else { u64::MAX };
            };
            let b = m.bounds;
            let distance = p.distance(Point::new(
                p.x.clamp(b.x, b.right()),
                p.y.clamp(b.y, b.bottom()),
            ));
            if b.contains(p) {
                0
            } else {
                1 + distance as u64
            }
        })
        .map(|d| d.monitor)
}
pub fn panel_position(
    displays: &[Display],
    tray: Option<Rect>,
    cursor: Option<Point>,
) -> Option<Rect> {
    let anchor = tray
        .map(|r| Point::new(r.x + r.w * 0.5, r.y + r.h * 0.5))
        .or(cursor);
    let m = nearest(displays, anchor)?;
    let s = m.ratio();
    let a = m.work;
    let w = (384. * s).min((a.w - 16. * s).max(1.)).round();
    let h = (716. * s).min((a.h - 16. * s).max(1.)).round();
    let x = tray.map_or(a.right() - w - 12. * s, |t| t.x + (t.w - w) * 0.5);
    let x = x.min(a.right() - w - 8. * s).max(a.x + 8. * s);
    let y = if !m.windows || tray.is_some_and(|t| t.y < a.y + a.h * 0.5) {
        a.y + 8. * s
    } else {
        a.bottom() - h - 10. * s
    };
    Some(Rect::new(x.round(), y.round(), w, h))
}

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub(crate) mod metal;
#[cfg(target_os = "macos")]
pub use mac::{Native, scope};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::taskbar_animations;
pub(crate) const BOT_CHAT: u64 = 0x7fff_fff0;
pub(crate) const BOT_BUBBLE: u64 = BOT_CHAT + 1;
#[cfg(windows)]
pub use windows::{Native, scope};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_layout_hints_merge_only_before_a_real_boundary() {
        let hint = ScreenNotice::new(ScreenSource::Layout, 17);
        for boundary in [
            Event::Mouse(9, Input::Down, Point::default()),
            Event::Web(3, "frame".into()),
            Event::command("show", PanelSource::TrayMenu),
            Event::Power("lock".into(), true),
            Event::Screen(ScreenNotice::new(ScreenSource::Space, 17)),
            Event::Screen(ScreenNotice::new(ScreenSource::Hardware, 17)),
            Event::Screen(ScreenNotice::new(ScreenSource::Windows, 17)),
            Event::Screen(ScreenNotice::new(ScreenSource::Unknown, 17)),
            Event::Screen(ScreenNotice::new(ScreenSource::Layout, 16)),
            Event::Screen(ScreenNotice::new(ScreenSource::Layout, 1)),
            Event::Screen(ScreenNotice::new(ScreenSource::Layout, 21)),
            Event::Screen(ScreenNotice::new(ScreenSource::Layout, 25)),
            Event::Screen(ScreenNotice::new(ScreenSource::Layout, 29)),
        ] {
            post(Event::Screen(hint));
            post(Event::Screen(hint));
            post(boundary);
            post(Event::Screen(hint));
            assert_eq!(queue_depth(), 3);
            assert!(matches!(next(), Some(Event::Screen(n)) if n.count == 2 && n.unchanged_hint()));
            if let Some(Event::Screen(n)) = next() {
                assert!(!n.unchanged_hint());
            }
            assert!(matches!(next(), Some(Event::Screen(n)) if n == hint));
            assert!(!pending());
        }
        for flags in [17, 19, 21, 25] {
            post(Event::Screen(ScreenNotice::new(
                ScreenSource::Layout,
                flags,
            )));
        }
        assert_eq!(queue_depth(), 4);
        while next().is_some() {}
        for _ in 0..938 {
            post(Event::Screen(hint));
        }
        assert_eq!(queue_depth(), 1);
        assert!(matches!(next(),Some(Event::Screen(n)) if n.count==938 && n.unchanged_hint()));
    }
    #[test]
    fn disposed_panel_cannot_deliver_to_a_replacement_or_clear_other_screens() {
        post(Event::Web(0, "discard me".into()));
        post(Event::Web(14, "other screen".into()));
        post(Event::Lost(0));
        post(Event::Hide(0));
        post(Event::Mouse(7, Input::Cancel, Point::default()));
        discard_page(0);
        post(Event::Web(0, "new panel".into()));
        assert!(matches!(next(), Some(Event::Web(14, _))));
        assert!(matches!(next(), Some(Event::Mouse(7, Input::Cancel, _))));
        assert!(matches!(next(), Some(Event::Web(0,text)) if text=="new panel"));
        assert!(!pending());
    }
}
