//! 本地日历只负责决定资格。动画使用单调时间，隔离试跑不修改系统时钟。
use crate::{
    geometry::Point,
    hit::{GIFT, Target},
    random::Random,
    settings::Festive,
    snow::{CELL, Roof},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const NOTES: [&str; 7] = [
    "你敲键盘的时候，我在一旁接雪。",
    "这一页写到哪儿，我都陪着你。",
    "窗边有雪，桌边有我。",
    "刚才那点小进展，我也看见啦。",
    "今晚的平安，分你一半。",
    "给忙了一天的你，留一颗小星星。",
    "等你合上电脑，雪还会慢慢下。",
];
pub const HUG: usize = NOTES.len();

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Local {
    pub date: u32,
    pub hour: u32,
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
                hour: t.tm_hour as u32,
            }
        }
        #[cfg(windows)]
        {
            let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
            unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
            Self {
                date: t.wYear as u32 * 10000 + t.wMonth as u32 * 100 + t.wDay as u32,
                hour: t.wHour as u32,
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
        let hour = h.parse().ok()?;
        (fields.next().is_none()
            && (1..=9999).contains(&year)
            && (1..=12).contains(&month)
            && (1..=31).contains(&day)
            && hour < 24
            && m.parse::<u32>().ok()? < 60)
            .then(|| Self {
                date: year * 10000 + month * 100 + day,
                hour,
            })
    }
    pub fn festive(self, setting: Festive) -> bool {
        setting == Festive::Auto && (1220..=1226).contains(&(self.date % 10000))
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Buried,
    Found,
    Opened,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Gift {
    pub ratio: f64,
    pub stage: Stage,
}
impl Gift {
    pub fn x(self, g: &Roof) -> f64 {
        self.ratio.clamp(0., 1.) * g.w
    }
    pub fn center(self, g: &Roof) -> Point {
        let x = self.x(g);
        Point::new((g.x + x).round(), (g.crust(x) - 13.).round())
    }
    pub fn target(self, g: &Roof) -> Option<Target> {
        let p = self.center(g);
        (self.stage == Stage::Found).then(|| Target::ball(GIFT, p.x, p.y, 12.))
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Album {
    pub sleighs: BTreeSet<u32>,
    pub gifts: BTreeMap<u32, Gift>,
    pub collected: BTreeSet<usize>,
}
impl Album {
    pub fn empty(&self) -> bool {
        self.gifts.is_empty() && self.sleighs.is_empty() && self.collected.is_empty()
    }
    pub fn depart(&mut self, now: Local, ready: bool) -> bool {
        ready && now.date % 10000 == 1224 && now.hour >= 18 && self.sleighs.insert(now.date)
    }
    pub fn bury(&mut self, date: u32, g: &Roof, rng: &mut Random) -> bool {
        if self.gifts.contains_key(&date) || g.peak < 1. {
            return false;
        }
        // 蓄水池采样只在有雪、可向两侧滚动的地面列间等概率选择，不消耗天气随机流。
        let mut count = 0;
        let mut pick = None;
        for i in 0..g.n() {
            let x = g.col(i);
            let span = g.span(x);
            if !span.on_dock && x - span.start >= 48. && span.end - x >= 48. && g.h[i] >= 1. {
                count += 1;
                if rng.next_int().is_multiple_of(count) {
                    pick = Some(x);
                }
            }
        }
        let Some(x) = pick else { return false };
        self.gifts.insert(
            date,
            Gift {
                ratio: x / g.w,
                stage: Stage::Buried,
            },
        );
        true
    }
    pub fn record(&mut self, date: u32, gift: Gift) -> bool {
        let Some(old) = self.gifts.get_mut(&date) else {
            return false;
        };
        if old.stage == gift.stage || old.stage == Stage::Opened || old.ratio != gift.ratio {
            return false;
        }
        *old = gift;
        if gift.stage == Stage::Opened {
            self.collected.insert(note(date));
            if date % 10000 == 1224 {
                self.collected.insert(HUG);
            }
        }
        true
    }
}
fn note(date: u32) -> usize {
    (date % 100).saturating_sub(20) as usize % NOTES.len()
}

#[derive(Clone, Copy, Debug)]
pub struct Reward {
    pub at: Point,
    pub age: f64,
    pub note: Option<usize>,
    pub hug: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Holiday {
    pub date: Option<u32>,
    pub gift: Option<Gift>,
    pub rise: f64,
    pub sleigh: Option<f64>,
    pub reward: Option<Reward>,
    pub clock: f64,
}
impl Holiday {
    pub fn sync(&mut self, date: Option<u32>, gift: Option<Gift>, depart: bool) {
        if self.date != date {
            *self = Self {
                date,
                ..Default::default()
            };
        }
        self.gift = gift;
        if depart {
            self.sleigh = Some(0.);
        }
    }
    pub fn step(&mut self, elapsed: f64) {
        self.clock += elapsed;
        self.rise = (self.rise - elapsed).max(0.);
        self.sleigh = self.sleigh.map(|t| t + elapsed).filter(|t| *t < 3.);
        if let Some(r) = &mut self.reward {
            r.age += elapsed;
            if r.age >= 5. {
                self.reward = None;
            }
        }
    }
    pub fn animated(&self) -> bool {
        self.rise > 0. || self.reward.is_some() || self.sleigh.is_some()
    }
    pub fn reveal(&mut self, g: &Roof, x: f64) {
        if let Some(gift) = &mut self.gift
            && gift.stage == Stage::Buried
            && (gift.x(g) - x).abs() <= CELL
        {
            gift.stage = Stage::Found;
            self.rise = 0.38;
        }
    }
    pub fn target(&self, g: &Roof) -> Option<Target> {
        if self.rise > 0. {
            return None;
        }
        self.gift?.target(g)
    }
    pub fn open(&mut self, g: &Roof, p: Point) {
        if let Some(date) = self.date
            && self.target(g).is_some_and(|t| t.rect.contains(p))
            && let Some(gift) = &mut self.gift
        {
            gift.stage = Stage::Opened;
            self.reward = Some(Reward {
                at: gift.center(g),
                age: 0.,
                note: Some(note(date)),
                hug: date % 10000 == 1224,
            });
        }
    }
}
