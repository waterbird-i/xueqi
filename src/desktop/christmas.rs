use super::Desktop;
use crate::festive::Local;

impl Desktop {
    // 复用桌面的秒级巡检，避免每帧或每块屏幕分别读取系统日历。
    pub(super) fn sync_calendar(&mut self) {
        let local = Local::now(self.isolated.is_some());
        for surface in self.surfaces.values_mut() {
            surface.scene.local_date = local;
        }
    }
}
