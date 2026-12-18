//! AppKit 偶尔会在屏幕几何不变时连续发出布局提示。系统重配、空间和低可信通知始终强制撤销。
use crate::geometry::Rect;
use serde::Serialize;

/// 只有 Ready 携带的实际客户区可以授权。Space 切换期间不主动把窗口拉回前台。
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CanvasStatus {
    Ready(Rect),
    Hidden,
    WrongSpace,
    Unsafe,
    Missing,
    Untrusted,
}

impl CanvasStatus {
    pub fn bounds(self) -> Option<Rect> {
        match self {
            Self::Ready(rect) if rect.valid() => Some(rect),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ScreenSource {
    Layout,
    Space,
    Hardware,
    Windows,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenNotice {
    pub source: ScreenSource,
    pub same_geometry: bool,
    pub injected: bool,
    pub inside_show: bool,
    pub inside_scan: bool,
    pub watching_hardware: bool,
    pub count: u32,
}

impl ScreenNotice {
    pub fn new(source: ScreenSource, flags: u64) -> Self {
        Self {
            source,
            same_geometry: flags & 1 != 0,
            injected: flags & 2 != 0,
            inside_show: flags & 4 != 0,
            inside_scan: flags & 8 != 0,
            watching_hardware: flags & 16 != 0,
            count: 1,
        }
    }

    pub fn unchanged_hint(self) -> bool {
        self.source == ScreenSource::Layout
            && self.watching_hardware
            && self.same_geometry
            && !self.inside_scan
            && !self.inside_show
    }

    // 只合并队尾连续的同类提示。唤醒、切空间、捕获、回执、硬件事件都是不可跨越的边界。
    pub(super) fn merge(&mut self, next: Self) -> bool {
        if self.unchanged_hint()
            && (Self {
                count: self.count,
                ..next
            }) == *self
        {
            self.count = self.count.saturating_add(next.count);
            true
        } else {
            false
        }
    }
}
