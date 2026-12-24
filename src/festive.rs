//! 按本地日期决定是否显示圣诞帽。隔离试跑可以指定日期，不修改系统时钟。
use crate::settings::Festive;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Local {
    pub date: u32,
}
impl Local {
    pub fn now(isolated: bool) -> Self {
        if isolated
            && let Ok(s) = std::env::var("XQ_FESTIVE_LOCAL")
            && let Some(t) = Self::parse(&s)
        {
            return t;
        }
        #[cfg(target_os = "macos")]
        {
            let seconds = (crate::profile::wall_ms() / 1000) as libc::time_t;
            let mut out = std::mem::MaybeUninit::uninit();
            // localtime_r 成功时才读取调用方提供的独立缓冲。
            let t = unsafe {
                if libc::localtime_r(&seconds, out.as_mut_ptr()).is_null() {
                    return Self::default();
                }
                out.assume_init()
            };
            Self {
                date: ((t.tm_year + 1900) * 10000 + (t.tm_mon + 1) * 100 + t.tm_mday) as u32,
            }
        }
        #[cfg(windows)]
        {
            let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
            unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
            Self {
                date: t.wYear as u32 * 10000 + t.wMonth as u32 * 100 + t.wDay as u32,
            }
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        let (date, time) = s.split_once('T')?;
        let (h, m) = time.split_once(':')?;
        let mut fields = date.split('-');
        let year: u32 = fields.next()?.parse().ok()?;
        let month: u32 = fields.next()?.parse().ok()?;
        let day: u32 = fields.next()?.parse().ok()?;
        (fields.next().is_none()
            && (1..=9999).contains(&year)
            && (1..=12).contains(&month)
            && (1..=31).contains(&day)
            && h.parse::<u32>().ok()? < 24
            && m.parse::<u32>().ok()? < 60)
            .then(|| Self {
                date: year * 10000 + month * 100 + day,
            })
    }
    pub fn festive(self, setting: Festive) -> bool {
        setting == Festive::Auto && (1220..=1226).contains(&(self.date % 10000))
    }
}
