//! 默认模式和菜单模式共用同一个控制器。AppKit 可以嵌套派发，Rust 每次只允许一轮工作。
use super::{Native, scope};
use std::{
    cell::{Cell, OnceCell, RefCell},
    ffi::c_void,
    io, panic,
};

type Tick = extern "C" fn(*const c_void) -> f64;
unsafe extern "C" {
    fn xq_menu_generation() -> u64;
    fn xq_pump(seconds: f64, context: *const c_void, tick: Tick);
}
type Step<T> = fn(&mut T, Option<u64>) -> io::Result<Option<f64>>;
struct Driver<T> {
    app: RefCell<T>,
    step: Step<T>,
    generation: Cell<u64>,
    pending: Cell<bool>,
    result: OnceCell<std::thread::Result<io::Result<()>>>,
}
impl<T> Driver<T> {
    fn turn(&self) -> f64 {
        if self.result.get().is_some() {
            return -1.;
        }
        let Ok(mut app) = self.app.try_borrow_mut() else {
            self.pending.set(true);
            return 0.;
        };
        let generation = unsafe { xq_menu_generation() };
        let boundary = (self.generation.replace(generation) != generation).then_some(generation);
        let result =
            panic::catch_unwind(panic::AssertUnwindSafe(|| (self.step)(&mut app, boundary)));
        let end = match result {
            Ok(Ok(Some(wait))) => return if self.pending.take() { 0. } else { wait },
            Ok(Ok(None)) => Ok(Ok(())),
            Ok(Err(e)) => Ok(Err(e)),
            Err(e) => Err(e),
        };
        let _ = self.result.set(end);
        -1.
    }

    extern "C" fn tracked(context: *const c_void) -> f64 {
        // 只在 xq_pump 的同步调用中使用。原生端退出时清空回调，计时器不捕获指针。
        let driver = unsafe { &*context.cast::<Self>() };
        driver.turn()
    }
}
impl Native {
    pub fn drive<T>(app: T, step: Step<T>) -> (T, io::Result<()>) {
        let driver = Driver {
            app: RefCell::new(app),
            step,
            generation: Cell::new(0),
            pending: Cell::new(false),
            result: OnceCell::new(),
        };
        while driver.result.get().is_none() {
            scope(|| {
                let delay = driver.turn();
                if delay >= 0. {
                    // turn 已经释放借用。菜单时钟只调用 turn，不会再调用 pump。
                    unsafe {
                        xq_pump(
                            delay,
                            std::ptr::from_ref(&driver).cast(),
                            Driver::<T>::tracked,
                        )
                    }
                }
            });
        }
        let status = driver
            .result
            .into_inner()
            .unwrap()
            .unwrap_or_else(|p| panic::resume_unwind(p));
        (driver.app.into_inner(), status)
    }
}
