//! 系统模态循环仅持有自己的取消口。主线程不等待线程退出，也不会接收已撤销或属于旧宿主的结果。
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default, Clone)]
pub(super) struct Dialog {
    closed: Arc<AtomicBool>,
    address: Arc<Mutex<Option<usize>>>,
}
impl Dialog {
    pub(super) fn attach(&self, address: usize) -> bool {
        let mut slot = self.address.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() || !self.active() {
            return false;
        }
        *slot = Some(address);
        true
    }
    pub(super) fn active(&self) -> bool {
        !self.closed.load(Ordering::Acquire)
    }
    pub(super) fn cancel(&self, post: impl FnOnce(usize)) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        // 仅发送异步消息，不在锁内执行窗口回调。工作线程销毁 HWND 之前先 detach。
        if let Some(address) = *self.address.lock().unwrap_or_else(|e| e.into_inner()) {
            post(address);
        }
    }
    pub(super) fn detach(&self) {
        self.address
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }
    pub(super) fn accept<T>(
        &self,
        expected: isize,
        actual: Option<isize>,
        answer: Option<T>,
    ) -> Option<T> {
        answer.filter(|_| self.active() && Some(expected) == actual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_results_before_open_during_modal_and_after_detach_are_unusable() {
        for phase in 0..3 {
            let dialog = Dialog::default();
            let worker = dialog.clone();
            let mut posted = vec![];
            if phase == 0 {
                dialog.cancel(|address| posted.push(address));
            }
            assert_eq!(worker.attach(47), phase != 0);
            if phase == 2 {
                worker.detach();
            }
            dialog.cancel(|address| posted.push(address));
            dialog.cancel(|_| panic!("不能对同一宿主重复取消"));
            assert_eq!(posted, if phase == 1 { vec![47] } else { vec![] });
            assert!(dialog.accept(1, Some(1), Some("late")).is_none());
            assert!(!worker.active());
            assert!(!worker.attach(48));
        }
    }
    #[test]
    fn asynchronous_answers_require_the_original_enabled_host() {
        let dialog = Dialog::default();
        assert!(dialog.attach(11));
        assert!(!dialog.attach(12));
        dialog.detach();
        assert_eq!(dialog.accept(7, Some(7), Some("valid")), Some("valid"));
        for stale in [None, Some(8), Some(0)] {
            assert_eq!(dialog.accept(7, stale, Some("old")), None);
        }
        assert_eq!(dialog.accept::<i32>(7, Some(7), None), None);
    }
    #[test]
    fn cancellation_has_no_wait_for_the_blocked_worker() {
        let state = Dialog::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let (notice, waiting) = std::sync::mpsc::channel();
        let worker = state.clone();
        let task = std::thread::spawn(move || {
            assert!(worker.attach(369));
            tx.send(()).unwrap();
            assert_eq!(
                waiting
                    .recv_timeout(std::time::Duration::from_secs(2))
                    .unwrap(),
                369
            );
            worker.detach();
            assert!(!worker.active());
        });
        rx.recv().unwrap();
        state.cancel(|address| notice.send(address).unwrap());
        task.join().unwrap();
    }
}
