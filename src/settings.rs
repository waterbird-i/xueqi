use crate::companion::Character;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Festive {
    #[default]
    Auto,
    Off,
}
impl<'de> Deserialize<'de> for Festive {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(&Value::deserialize(d)?))
    }
}
impl Festive {
    fn from_value(v: &Value) -> Self {
        if v == "off" { Self::Off } else { Self::Auto }
    }
}

pub const APP_ID: &str = "io.github.waterbird-i.xueqi.rust";
pub const APP_NAME: &str = "雪栖 Rust";
pub const PLOW_INTERVALS: [u64; 7] = [15, 30, 45, 60, 90, 120, 180];
pub const IDLE_THRESHOLDS: [u64; 4] = [1, 2, 5, 10];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    High,
    Balanced,
    Battery,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rendering {
    pub dpr: f64,
    pub cap: f64,
    pub mul: f64,
    pub far: bool,
}
impl Quality {
    pub fn rendering(self, dpr: f64) -> Rendering {
        match self {
            Self::High => Rendering {
                dpr,
                cap: 0.,
                mul: 1.,
                far: true,
            },
            Self::Balanced => Rendering {
                dpr: dpr.min(2.),
                cap: 60.,
                mul: 0.8,
                far: true,
            },
            Self::Battery => Rendering {
                dpr: dpr.min(1.25),
                cap: 30.,
                mul: 0.5,
                far: false,
            },
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub festive: Festive,
    pub enabled: bool,
    pub snowfall: f64,
    pub accumulation: f64,
    pub wind: f64,
    pub plow_interval_min: u64,
    pub idle_boost: bool,
    pub idle_only: bool,
    pub idle_threshold_min: u64,
    pub background_snow: bool,
    pub frost: bool,
    pub cursor_interaction: bool,
    pub dodo: bool,
    pub dodo_character: Character,
    pub shake_to_shed: bool,
    pub quality: Quality,
    pub launch_at_login: bool,
    pub auto_update: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self::platform(cfg!(windows))
    }
}
impl Settings {
    pub fn platform(windows: bool) -> Self {
        Self {
            festive: Festive::Auto,
            enabled: true,
            snowfall: 0.42,
            accumulation: 0.5,
            wind: 0.3,
            plow_interval_min: 60,
            idle_boost: true,
            idle_only: false,
            idle_threshold_min: 2,
            background_snow: true,
            frost: true,
            cursor_interaction: true,
            dodo: true,
            dodo_character: Character::Dodo,
            shake_to_shed: true,
            quality: if windows {
                Quality::Balanced
            } else {
                Quality::High
            },
            launch_at_login: false,
            auto_update: true,
        }
    }
    /// 单键容错。损坏的选项不会连带抹掉其余偏好，外部配置副本不能激活系统登录项。
    pub fn from_value(value: &Value, external_copy: bool) -> Self {
        let mut settings = Self::default();
        if let Some(map) = value.as_object() {
            for (k, v) in map {
                if !external_copy || k != "launchAtLogin" {
                    settings.apply(k, v);
                }
            }
        }
        settings
    }
    pub fn apply(&mut self, key: &str, value: &Value) -> bool {
        let mut next = self.clone();
        match key {
            "dodoCharacter" => {
                next.dodo_character = if value == "bird" {
                    Character::Bird
                } else {
                    Character::Dodo
                }
            }
            "festive" => next.festive = Festive::from_value(value),
            "quality" => {
                let Ok(q) = serde_json::from_value(value.clone()) else {
                    return false;
                };
                next.quality = q;
            }
            "plowIntervalMin" => {
                let Some(v) = value.as_u64().filter(|v| PLOW_INTERVALS.contains(v)) else {
                    return false;
                };
                next.plow_interval_min = v;
            }
            "idleThresholdMin" => {
                let Some(v) = value.as_u64().filter(|v| IDLE_THRESHOLDS.contains(v)) else {
                    return false;
                };
                next.idle_threshold_min = v;
            }
            "snowfall" | "accumulation" | "wind" => {
                let Some(v) = value.as_f64().filter(|x| (0.0..=1.).contains(x)) else {
                    return false;
                };
                match key {
                    "snowfall" => next.snowfall = v,
                    "accumulation" => next.accumulation = v,
                    _ => next.wind = v,
                }
            }
            _ => {
                let Some(v) = value.as_bool() else {
                    return false;
                };
                match key {
                    "enabled" => next.enabled = v,
                    "idleBoost" => next.idle_boost = v,
                    "idleOnly" => next.idle_only = v,
                    "backgroundSnow" => next.background_snow = v,
                    "frost" => next.frost = v,
                    "cursorInteraction" => next.cursor_interaction = v,
                    "dodo" => next.dodo = v,
                    "shakeToShed" => next.shake_to_shed = v,
                    "launchAtLogin" => next.launch_at_login = v,
                    "autoUpdate" => next.auto_update = v,
                    _ => return false,
                }
            }
        }
        *self = next;
        true
    }
}
