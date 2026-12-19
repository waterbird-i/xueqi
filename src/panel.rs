//! 设置与图鉴的显示节奏独立于桌面。面板隐藏时停止预览和装饰雪，不留待发送帧。
use crate::{
    preview::{self, Entry, Kind, Preview, Stage},
    random::Random,
    runtime::Store,
    settings::PLOW_INTERVALS,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

// 只保存界面位置，不保存文件夹路径、授权或网页内容。
#[derive(Deserialize, Serialize)]
struct PanelPosition {
    tab: u8,
    scroll: [f64; 4],
    action: String,
    tip: bool,
    snooze: bool,
}

struct Dot {
    x: f64,
    y: f64,
    r: f64,
    v: f64,
    p: f64,
    alpha: f64,
}
impl Dot {
    fn spawn(rng: &mut Random, w: f64, h: f64, big: f64, top: bool) -> Self {
        Self {
            x: rng.unit() * w,
            y: if top { -5. } else { rng.unit() * h },
            r: 0.6 + rng.unit() * big,
            v: 8. + rng.unit() * 22.,
            p: rng.unit() * std::f64::consts::TAU,
            alpha: 0.35 + rng.unit() * 0.6,
        }
    }
}
struct Sky {
    w: f64,
    h: f64,
    big: f64,
    dots: Vec<Dot>,
    rng: Random,
    burst: f64,
}
impl Sky {
    fn new(count: usize, w: f64, h: f64, big: f64, seed: u64) -> Self {
        let mut rng = Random::new(seed);
        let dots = (0..count)
            .map(|_| Dot::spawn(&mut rng, w, h, big, false))
            .collect();
        Self {
            w,
            h,
            big,
            dots,
            rng,
            burst: 0.,
        }
    }
    fn draw(&mut self, t: f64, dt: f64) -> Vec<[f64; 4]> {
        let speed = 1. + self.burst * 6.;
        self.burst = (self.burst - dt * 0.8).max(0.);
        let (w, h) = (self.w, self.h);
        self.dots
            .iter_mut()
            .map(|f| {
                f.y += f.v * dt * speed;
                f.x += (t / 0.9 + f.p).sin() * 6. * dt + self.burst * 40. * dt;
                if f.y > h + 4. {
                    *f = Dot::spawn(&mut self.rng, w, h, self.big, true)
                }
                if f.x > w + 4. {
                    f.x = -4.
                }
                [f.x / w, f.y / h, f.r, f.alpha]
            })
            .collect()
    }
}
pub struct Panel {
    pub resident: bool,
    pub announce_update: bool,
    position: Option<PanelPosition>,
    pub shown: bool,
    pub ready: bool,
    pub shown_since: u64,
    pub mounted: bool,
    pub revision: u64,
    pub preview: Option<Preview>,
    pub style: String,
    pub choosing: bool,
    pub folder_view: bool,
    picker_ticket: u64,
    pub last_draw: f64,
    pub waiting: Option<u64>,
    pub sent_at: f64,
    pub bytes: usize,
    pub serialize_ms: f64,
    pub seq: u64,
    pub replies: u64,
    pub retired: u64,
    pub rejected: u64,
    pub generation: u64,
    pub sent_generation: u64,
    pub skipped: u64,
    pub still: Option<Entry>,
    created: f64,
    restarts: u8,
    retry_at: Option<f64>,
    sky: [Sky; 2],
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            resident: false,
            announce_update: false,
            position: None,
            shown: false,
            ready: false,
            mounted: false,
            shown_since: 0,
            revision: 0,
            preview: None,
            style: "snowcap".into(),
            choosing: false,
            folder_view: false,
            picker_ticket: 0,
            last_draw: 0.,
            waiting: None,
            sent_at: 0.,
            bytes: 0,
            serialize_ms: 0.,
            seq: 0,
            replies: 0,
            retired: 0,
            rejected: 0,
            generation: 0,
            sent_generation: 0,
            skipped: 0,
            still: None,
            created: 0.,
            restarts: 0,
            retry_at: None,
            sky: [
                Sky::new(46, 384., 150., 1.6, 1021),
                Sky::new(26, 352., 73., 1.3, 39801),
            ],
        }
    }
}
impl Panel {
    /// 原生选择器的回传必须仍属于同一轮可见面板。
    pub fn pick(&mut self) -> Option<u64> {
        if !self.shown || !self.mounted || !self.folder_view || self.choosing {
            return None;
        }
        self.picker_ticket = self.picker_ticket.wrapping_add(1).max(1);
        self.choosing = true;
        Some(self.picker_ticket)
    }
    pub fn picked(&mut self, ticket: u64) -> bool {
        if !self.choosing || ticket != self.picker_ticket {
            return false;
        }
        self.choosing = false;
        self.shown && self.mounted && self.folder_view
    }
    pub fn leave_folders(&mut self) {
        self.choosing = false;
        self.folder_view = false;
        crate::platform::set_zone(None);
    }
    pub fn remember(&mut self, data: Value) {
        if self.mounted
            && let Ok(pos) = serde_json::from_value::<PanelPosition>(data)
            && pos.tab < 4
            && pos.action.len() <= 64
        {
            self.position = Some(pos);
        }
    }
    pub fn idle(&self, ms: u64) -> bool {
        self.resident
            && !self.shown
            && !self.choosing
            && ms.saturating_sub(self.shown_since) >= 5000
    }
    /// 仅在原生页面已销毁后退休在途帧，正常释放不计入故障退避。
    pub fn release(&mut self) {
        self.resident = false;
        self.announce_update = false;
        self.leave_folders();
        self.ready = false;
        self.mounted = false;
        self.preview = None;
        self.still = None;
        if self.waiting.take().is_some() {
            self.retired += 1;
        }
    }
    pub fn disconnected(&mut self, now: f64) {
        self.release();
        let earliest = if self.restarts == 0 {
            now
        } else {
            self.created + (1_u64 << self.restarts.saturating_sub(1).min(5)) as f64
        };
        self.retry_at.get_or_insert(earliest);
    }
    pub fn retrying(&self) -> bool {
        self.retry_at.is_some()
    }
    pub fn restart(&mut self, now: f64) {
        if self.resident || self.retrying() {
            self.restarts = self.restarts.saturating_add(1);
        } else {
            self.restarts = 0;
        }
        self.release();
        self.retry_at = None;
        self.resident = true;
        self.created = now;
        self.generation += 1;
        self.revision = 0;
        self.last_draw = 0.;
    }
    pub fn needs_rebuild(&self, now: f64) -> bool {
        if self.choosing {
            return false;
        }
        if let Some(when) = self.retry_at {
            return self.shown && now >= when;
        }
        if !self.resident {
            return false;
        }
        if !self.mounted {
            return now - self.created > 8. * (1_u64 << self.restarts.min(3)) as f64;
        }
        self.waiting.is_some() && now - self.sent_at > 1.8
    }
    pub fn outstanding(&self) -> u64 {
        self.seq.saturating_sub(self.replies + self.retired)
    }
    pub fn queued(&self) -> u64 {
        self.outstanding()
            .saturating_sub(u64::from(self.waiting.is_some()))
    }
    pub fn init(&mut self, store: &Store, now: u64) -> Value {
        self.ready = true;
        let mut value = store.panel_state(now);
        let obj = value.as_object_mut().unwrap();
        obj.insert("kind".into(), json!("init"));
        obj.insert("windows".into(), json!(cfg!(windows)));
        obj.insert("version".into(), json!(env!("CARGO_PKG_VERSION")));
        obj.insert("intervals".into(), json!(PLOW_INTERVALS));
        obj.insert("style".into(), json!(self.style));
        obj.insert("catalog".into(), preview::catalog());
        obj.insert("position".into(), json!(self.position));
        value
    }
    pub fn show(&mut self, value: bool, now: u64) {
        if self.shown != value {
            self.generation += 1;
        }
        self.shown = value;
        self.shown_since = now;
        self.last_draw = 0.;
        if !value {
            self.leave_folders();
            self.preview = None;
            self.still = None;
        }
    }
    pub fn burst(&mut self) {
        for sky in &mut self.sky {
            sky.burst = 1.2
        }
    }
    pub fn ack(&mut self, seq: u64) -> bool {
        if self.waiting != Some(seq) {
            self.rejected += 1;
            return false;
        }
        self.waiting = None;
        self.replies += 1;
        if !self.shown || self.sent_generation != self.generation {
            self.rejected += 1;
            return false;
        }
        self.restarts = 0;
        true
    }
    pub fn book(&mut self, msg: &Value, store: &Store) {
        let Some(revision) = msg["revision"].as_u64() else {
            return;
        };
        if revision <= self.revision {
            return;
        }
        self.revision = revision;
        self.preview = None;
        self.still = None;
        if !self.shown
            || msg["visible"] != true
            || msg["character"] != json!(store.settings.dodo_character)
        {
            return;
        }
        let Some(entry) = msg["id"]
            .as_str()
            .and_then(|id| preview::find(store.settings.dodo_character, id))
        else {
            return;
        };
        if matches!(entry.kind, Kind::Original(_)) {
            return;
        }
        if msg["animate"] == true {
            self.preview = Some(Preview::animate(entry));
        } else {
            // 减弱动态只保留当前选择，等下一次正式提交时再绘制，不绕过排队及序号检查。
            self.still = Some(entry);
        }
    }
    pub fn frame(&mut self, time: f64) -> Option<String> {
        let elapsed = time - self.last_draw;
        if !self.shown || !self.mounted || self.waiting.is_some() || elapsed < 1. / 60. - 0.0005 {
            return None;
        }
        let dt = if self.last_draw == 0. {
            1. / 60.
        } else {
            elapsed.min(0.05)
        };
        if self.last_draw > 0. {
            self.skipped += ((elapsed * 60.).floor() as u64).saturating_sub(1);
        }
        self.last_draw = time;
        let stage = self
            .still
            .take()
            .map(|entry| Preview::still(entry, true))
            .or_else(|| self.preview.as_mut().map(|p| p.tick(dt)));
        if self.preview.as_ref().is_some_and(Preview::done) {
            self.preview = None
        }
        let sky = self.sky.each_mut().map(|s| s.draw(time, dt));
        #[derive(serde::Serialize)]
        struct Display<'a> {
            kind: &'a str,
            seq: u64,
            revision: u64,
            stage: Option<Stage>,
            sky: [Vec<[f64; 4]>; 2],
        }
        let begin = std::time::Instant::now();
        let frame = serde_json::to_string(&Display {
            kind: "display",
            seq: self.seq + 1,
            revision: self.revision,
            stage,
            sky,
        })
        .ok()?;
        self.serialize_ms = begin.elapsed().as_secs_f64() * 1000.;
        self.bytes = frame.len();
        self.seq += 1;
        self.sent_at = time;
        self.sent_generation = self.generation;
        self.waiting = Some(self.seq);
        debug_assert_eq!(self.outstanding(), 1);
        Some(frame)
    }
}
