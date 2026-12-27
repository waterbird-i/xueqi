//! 每个显示器最多一帧等待画笔回执。失联时先撤掉热区，迟到的帧不能复活旧授权。
use crate::{
    companion::events::Ink,
    draw::Painter,
    geometry::{Area, Point, Rect, Window},
    hit::{Owner, TIMEOUT_MS, View},
    platform::Display,
    scene::{Scene, Stats},
};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    #[serde(skip)]
    pub reply_bytes: usize,
    #[serde(skip)]
    pub reply_parse_ms: f64,
    pub reply_serialize_ms: f64,
    pub epoch: u64,
    pub seq: u64,
    pub ink: Option<Ink>,
    pub submitted: f64,
    pub parse_ms: f64,
    pub draw_ms: f64,
    pub submitted_wall_ms: f64,
    pub draws: usize,
    pub decode_ms: f64,
    pub width: u32,
    pub height: u32,
    pub capture: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Flight {
    pub screen: u64,
    pub epoch: u64,
    pub seq: u64,
    pub dt: f64,
    /// 采样时记录真实场景时钟，以区分物理限步、展示回执与屏幕重配造成的时间差。
    pub scene_elapsed: f64,
    pub callback: u64,
    pub callback_at: f64,
    pub simulation: u64,
    pub sample: f64,
    pub step_ms: f64,
    pub paint_ms: f64,
    pub serialize_ms: f64,
    pub sent: f64,
    pub bytes: usize,
    pub expected_width: u32,
    pub expected_height: u32,
    pub missed: u64,
    pub token: Option<u64>,
    pub input_seq: u64,
    pub capture: Option<String>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Submission {
    #[serde(flatten)]
    pub frame: Flight,
    pub reply_seq: u64,
    pub reply_bytes: usize,
    pub reply_parse_ms: f64,
    pub reply_serialize_ms: f64,
    pub parse_ms: f64,
    pub draw_ms: f64,
    pub submitted: f64,
    pub ack: f64,
    pub accepted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejected: Option<&'static str>,
    pub submitted_wall_ms: f64,
    pub decode_ms: f64,
    pub draws: usize,
    pub width: u32,
    pub height: u32,
    pub in_flight: u64,
    pub queue: u64,
    pub native_events: usize,
    pub retired: u64,
}
#[derive(Default, Debug)]
pub struct Recovery {
    pub blocked: bool,
    pub wrong_space: bool,
    pub attempts: u8,
    pub retry_at: f64,
    pub reload_at: Option<f64>,
}

pub struct Surface {
    pub web: u64,
    pub owner: Owner,
    pub display: Display,
    pub area: Area,
    pub scene: Scene,
    pub published_stats: Option<Stats>,
    painter: Painter,
    pub ready: bool,
    pub visible: bool,
    pub running: bool,
    pub born: f64,
    pub waiting: Option<Flight>,
    pub stalled: bool,
    pub seq: u64,
    pub callbacks: u64,
    pub simulations: u64,
    pub receipts: u64,
    pub retired: u64,
    pub input_seq: u64,
    pub late: u64,
    pub dropped: u64,
    pub invalidated: u64,
    pub last_tick: f64,
    pub next_tick: f64,
    pub restart_count: u8,
    pub recovery: Recovery,
}
impl Surface {
    pub fn new(web: u64, display: Display, area: Area, mut scene: Scene, now: f64) -> Self {
        scene.floor.windows = display.monitor.windows;
        Self {
            web,
            owner: Owner {
                screen: display.monitor.id,
                epoch: 1,
            },
            display,
            area,
            scene,
            published_stats: None,
            ready: false,
            visible: false,
            running: true,
            born: now,
            waiting: None,
            stalled: false,
            seq: 0,
            callbacks: 0,
            simulations: 0,
            receipts: 0,
            retired: 0,
            input_seq: 0,
            late: 0,
            dropped: 0,
            invalidated: 0,
            last_tick: now,
            next_tick: now,
            restart_count: 0,
            recovery: Recovery::default(),
            painter: Painter::default(),
        }
    }
    pub(crate) fn move_floor(&mut self, area: Area, now: f64) {
        // Position samples are not display topology changes. Preserve the
        // epoch, outstanding receipts, ink bounds and current pointer capture.
        self.area = area;
        self.scene.floor.pending = true;
        self.next_tick = self.next_tick.min(now);
        self.activate(now);
    }
    pub fn invalidate(&mut self, now: f64) {
        self.owner.epoch += 1;
        self.invalidated += 1;
        self.scene.reset_input();
        self.scene.dodo.events.ink = None;
        self.last_tick = now;
        self.next_tick = now;
        self.running = self.visible && (self.running || self.scene.visible());
    }
    pub fn quarantine(&mut self, now: f64) {
        if !self.recovery.blocked {
            self.invalidate(now);
            self.recovery.blocked = true;
        }
    }
    pub fn repaired(&mut self, now: f64) {
        if !self.recovery.blocked || self.recovery.reload_at.is_some() || !self.ready {
            return;
        }
        self.recovery = Recovery::default();
        self.next_tick = now;
        self.last_tick = now;
        self.running = self.visible && (self.scene.active || self.scene.visible());
    }
    pub fn retry_repair(&mut self, now: f64) {
        let failures = self
            .recovery
            .attempts
            .saturating_add(self.restart_count.saturating_sub(1));
        self.recovery.retry_at = now + (1_u64 << failures.min(5)) as f64;
        self.recovery.attempts = self.recovery.attempts.saturating_add(1);
    }
    pub fn retry_delay(&self) -> f64 {
        (1_u64 << self.restart_count.saturating_sub(1).min(5)) as f64
    }
    pub fn defer_rebuild(&mut self, now: f64) {
        self.quarantine(now);
        self.ready = false;
        let delay = self.retry_delay();
        self.recovery.reload_at.get_or_insert(now + delay);
    }
    /// 隐藏层不接受输入。可见层须在同一块屏上且原生窗口实际位置、大小及状态有效。
    pub fn aligned(&self, expected: Display, actual: Option<Rect>) -> bool {
        self.display == expected
            && self.owner.screen == expected.monitor.id
            && (!self.visible || actual == Some(expected.monitor.bounds))
    }
    pub fn view(&self, actual: Option<Rect>, cursor: Option<Point>, panel: Option<Rect>) -> View {
        let mut m = self.display.monitor;
        if m.windows {
            // While the auto-hide taskbar is expanded, its visible part is
            // excluded from the snow clip. Exclude it from hit targets too.
            m.work = m.work.intersect(m.global(self.area.clip));
        }
        View {
            owner: self.owner,
            monitor: m,
            actual: actual.unwrap_or_default(),
            cursor,
            dock: self.area.dock.map(|d| m.global(d.rect)),
            panel,
            enabled: self.ready
                && self.visible
                && !self.recovery.blocked
                && !self.stalled
                && self.scene.interactive()
                // 模型与画布均以整块显示器为原点。偏移、裁短或切屏中的窗口不得继承热点。
                && actual.is_some_and(|a| a.valid() && a == m.bounds),
            farewell: self.scene.leaving,
        }
    }
    pub fn restart(&mut self, web: u64, now: f64) {
        self.invalidate(now);
        self.web = web;
        self.published_stats = None;
        self.ready = false;
        if self.waiting.take().is_some() {
            self.retired += 1;
        }
        self.stalled = false;
        self.recovery = Recovery {
            blocked: true,
            ..Recovery::default()
        };
        self.born = now;
        self.restart_count = self.restart_count.saturating_add(1);
    }
    pub fn outstanding(&self) -> u64 {
        self.seq.saturating_sub(self.receipts + self.retired)
    }
    pub fn lost(&self, now: f64) -> bool {
        self.waiting
            .as_ref()
            .is_some_and(|f| (now - f.sent) * 1000. > TIMEOUT_MS as f64)
    }
    pub fn should_rebuild(&self, now: f64) -> bool {
        if self.recovery.wrong_space || (!self.running && !self.scene.visible()) {
            return false;
        }
        if let Some(deadline) = self.recovery.reload_at {
            return now >= deadline;
        }
        if !self.ready {
            return now - self.born > 8. * (1_u64 << self.restart_count.min(3)) as f64;
        }
        self.waiting.as_ref().is_some_and(|f| now - f.sent > 1.8)
    }
    pub fn sample_idle(&mut self, now: f64, idle: f64) {
        if self.scene.idle_sec == idle {
            return;
        }
        self.scene.idle_sec = idle;
        if self.scene.frost.frozen() && !self.scene.frost_at_rest() {
            self.next_tick = now;
        }
        if self.scene.active
            && (self.scene.target_intensity() > 0.
                || self.scene.settings.frost && self.scene.idle_factor() > 0.)
        {
            self.activate(now);
        }
    }
    pub fn due(&mut self, now: f64) -> Option<(f64, u64)> {
        if !self.ready
            || self.recovery.blocked
            || !self.visible
            || !self.running
            || self.scene.suspended
            || self.waiting.is_some()
            || now + 0.00005 < self.next_tick
        {
            return None;
        }
        self.callbacks += 1;
        let period = if self.scene.frost_at_rest() && !self.scene.floor.active() {
            1. / crate::frost::FROZEN_FPS
        } else {
            1. / self.display.hz.clamp(15., 300.)
        };
        let missed = ((now - self.next_tick).max(0.) / period).floor() as u64;
        self.dropped += missed;
        self.next_tick += period * (1 + missed) as f64;
        let delta = now - self.last_tick;
        self.last_tick = now;
        let due = self.scene.frame_due(delta);
        // 静态雪面不需要在两帧之间按显示器刷新率反复唤醒主线程。
        if due.is_none() {
            let remaining = self.scene.idle_period() - self.scene.acc;
            self.next_tick = self.next_tick.max(now + remaining + 0.0001);
        }
        due.map(|delta| (delta, missed))
    }
    pub fn activate(&mut self, now: f64) {
        if self.visible && !self.running {
            self.next_tick = now;
            self.last_tick = now;
            self.running = true;
        }
    }
    pub fn submit(&mut self, batch: Batch<'_>) -> Result<String, serde_json::Error> {
        let Batch {
            start,
            dt,
            missed,
            windows,
            cursor,
            capture,
            delay_ack,
            draw_delay,
        } = batch;
        debug_assert!(self.waiting.is_none());
        let sample = start.elapsed().as_secs_f64();
        // 满霜时减少提交次数，但仍按物理步上限推进积雪、车辆和角色。
        if self.scene.frost_at_rest() && dt > 1. / 15. {
            let half = dt.min(2. / 15.) / 2.;
            self.scene.step(half, self.area, windows, cursor);
            self.scene.step(half, self.area, windows, cursor);
        } else {
            self.scene.step(dt, self.area, windows, cursor);
        }
        if dt > 0. && !self.scene.suspended {
            self.simulations += 1;
        }
        let stepped = start.elapsed().as_secs_f64();
        self.seq += 1;
        let mut frame = self.painter.display_list(
            &self.scene,
            self.display.monitor.dpi,
            self.owner.epoch,
            self.seq,
            capture.is_some(),
        );
        if let Some(name) = capture
            .as_deref()
            .and_then(|name| name.strip_prefix("clip-"))
        {
            use crate::companion::clips::Clip;
            let clip = match name {
                "idle" => Some(Clip::Idle),
                "appear" => Some(Clip::Appear),
                "drag" => Some(Clip::Drag),
                "fall" => Some(Clip::Fall),
                "exit" => Some(Clip::Exit),
                _ => None,
            };
            frame.contact = clip.map(|v| (v, v.times().len()));
        }
        let proof = capture
            .as_deref()
            .is_some_and(|name| crate::lab::pose_frame(&mut frame, name));
        frame.delay_ack = delay_ack;
        frame.draw_delay = draw_delay;
        let drawn = start.elapsed().as_secs_f64();
        #[cfg(target_os = "macos")]
        let native = crate::platform::metal::draw(
            self.web,
            &frame,
            if proof {
                (&[], &[])
            } else {
                self.painter.vertices()
            },
        );
        #[cfg(not(target_os = "macos"))]
        let native = false;
        let text = if native {
            String::new()
        } else {
            if !proof {
                self.painter.encode(&mut frame);
            }
            serde_json::to_string(&frame)?
        };
        let sent = if native {
            drawn
        } else {
            start.elapsed().as_secs_f64()
        };
        self.waiting = Some(Flight {
            screen: self.owner.screen,
            epoch: self.owner.epoch,
            seq: self.seq,
            callback: self.callbacks,
            callback_at: self.last_tick,
            simulation: self.simulations,
            scene_elapsed: self.scene.time,
            sample,
            dt,
            missed,
            bytes: text.len(),
            expected_width: (frame.w * frame.dpr).round().max(1.) as u32,
            expected_height: (frame.h * frame.dpr).round().max(1.) as u32,
            input_seq: self.input_seq,
            token: self.scene.token,
            step_ms: (stepped - sample) * 1000.,
            paint_ms: (drawn - stepped) * 1000.,
            serialize_ms: if native { 0. } else { (sent - drawn) * 1000. },
            sent,
            capture,
        });
        Ok(text)
    }
    pub fn receive(&mut self, r: &Receipt, now: f64) -> Option<Submission> {
        if self
            .waiting
            .as_ref()
            .is_none_or(|f| r.seq != f.seq || r.epoch != f.epoch)
        {
            self.late += 1;
            return None;
        }
        let outstanding = self.outstanding();
        let in_flight = self.waiting.iter().count() as u64;
        let frame = self.waiting.take()?;
        self.receipts += 1;
        let rejected = if self.stalled || (now - frame.sent) * 1000. > TIMEOUT_MS as f64 {
            Some("timeout")
        } else if r.width != frame.expected_width || r.height != frame.expected_height {
            Some("canvas")
        } else if self.scene.suspended {
            Some("suspended")
        } else if r.epoch != self.owner.epoch || self.recovery.blocked {
            Some("epoch")
        } else {
            None
        };
        let accepted = rejected.is_none();
        self.stalled = false;
        if accepted {
            self.restart_count = 0;
            self.scene.dodo.events.ink = r.ink.filter(|i| {
                i.left < i.right
                    && i.top < i.bottom
                    && i.left >= -128.
                    && i.right <= 128.
                    && i.top >= -218.
                    && i.bottom <= 38.
            });
            if let Some(stats) = self.scene.submitted(frame.dt) {
                self.published_stats = Some(stats);
            }
            if !self.scene.visible() && self.scene.target_intensity() <= 0. {
                self.running = false
            }
        } else {
            self.late += 1;
            // 失效回执不应留下上一帧的图像轮廓。下次命中必须重新取得本屏当前代的画笔确认。
            self.scene.dodo.events.ink = None;
        }
        Some(Submission {
            frame,
            reply_seq: r.seq,
            reply_bytes: r.reply_bytes,
            reply_parse_ms: r.reply_parse_ms,
            reply_serialize_ms: r.reply_serialize_ms,
            parse_ms: r.parse_ms,
            draw_ms: r.draw_ms,
            submitted: r.submitted,
            ack: now,
            accepted,
            rejected,
            submitted_wall_ms: r.submitted_wall_ms,
            decode_ms: r.decode_ms,
            draws: r.draws,
            width: r.width,
            height: r.height,
            in_flight,
            queue: outstanding.saturating_sub(in_flight),
            native_events: crate::platform::queue_depth(),
            retired: self.retired,
        })
    }
}
pub struct Batch<'a> {
    pub start: Instant,
    pub dt: f64,
    pub missed: u64,
    pub windows: &'a [Window],
    pub cursor: Option<Point>,
    pub capture: Option<String>,
    pub delay_ack: Option<u32>,
    pub draw_delay: Option<u32>,
}
