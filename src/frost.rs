//! 每屏独立保存霜的覆盖范围。生长跟随系统空闲时间，融化跟随实际帧间隔。
use serde::Serialize;

pub const FROST_FULL_MIN: f64 = 10.;
pub const FROST_CORNER_MIN: f64 = 2.;
pub const THAW_SEC: f64 = 3.5;
pub const FROZEN_FPS: f64 = 8.;
pub const FROST_POLL_MS: u64 = 200;
pub const IDLE_POLL_MS: u64 = 1500;
const PREVIEW_WAIT_SEC: f64 = 4.;
const PREVIEW_FULL_SEC: f64 = 16.;
const CORNER_SEC: f64 = FROST_CORNER_MIN * 60.;
const SPREAD_SEC: f64 = FROST_FULL_MIN * 60. - CORNER_SEC;
const CORNER_AMOUNT: f64 = 0.85;
const STORM_AMOUNT: f64 = 0.55;
const BURIED_AMOUNT: f64 = 0.3;

/// 只在手动隔离试用中缩放空闲时间，真实输入照常归零，解冻时钟不加速。
pub fn preview_idle(seconds: f64, threshold: f64) -> f64 {
    if seconds <= PREVIEW_WAIT_SEC {
        seconds
    } else {
        threshold + (seconds - PREVIEW_WAIT_SEC) * FROST_FULL_MIN * 60. / PREVIEW_FULL_SEC
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Protection {
    pub display_awake: bool,
    pub fullscreen: bool,
}

impl Protection {
    pub fn active(self) -> bool {
        self.display_awake || self.fullscreen
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Frost {
    pub amount: f64,
    pub spread: f64,
    pub thaw: f64,
    pub weather: f64,
    #[serde(skip)]
    protected_until: f64,
}

impl Frost {
    pub fn visible(self) -> bool {
        self.amount.max(self.weather) > 0.004
    }
    pub fn frozen(self) -> bool {
        self.spread >= 1. && self.thaw == 0.
    }

    pub fn step(
        &mut self,
        elapsed: f64,
        away: f64,
        protection: Protection,
        storm: bool,
        buried: f64,
    ) {
        let target = if storm {
            STORM_AMOUNT
        } else {
            buried * BURIED_AMOUNT
        };
        let tau = if target > self.weather {
            if storm { 5. } else { 28. }
        } else {
            1.4
        };
        self.weather += (target - self.weather) * (1. - (-elapsed / tau).exp());

        if away <= 0. {
            self.protected_until = 0.;
            if self.amount > 0. {
                self.thaw += elapsed / THAW_SEC;
                if self.thaw >= 1. - 1e-9 {
                    *self = Self {
                        weather: self.weather,
                        ..Self::default()
                    };
                }
            }
            return;
        }

        self.amount = self.amount.max(CORNER_AMOUNT * (away / CORNER_SEC).min(1.));
        if protection.active() {
            // 看视频的时间不能在保护解除的瞬间补成整屏。已存在的冰面平滑退回四角。
            self.protected_until = away;
            self.spread = (self.spread - elapsed / THAW_SEC).max(0.);
        } else {
            let start = CORNER_SEC.max(self.protected_until);
            self.spread = self.spread.max(((away - start) / SPREAD_SEC).clamp(0., 1.));
        }
        // 再次离开时沿同一条融化边界反向生长，保留尚未消散的霜。
        self.thaw = (self.thaw - elapsed / SPREAD_SEC).max(0.);
    }
}
