//! 单屏独立的世界。平台传入真实 elapsed，只有物理时间步限幅；鼠标判速保留完整时间。
use crate::{
    companion::{Companion, Request, clips::Clip, motion::ramp},
    frost::Frost,
    geometry::{Area, Point, Rect, Window},
    hit::{DODO, DragEvent, Input, Target},
    particles::{Cursor, Particles, Weather},
    play::Play,
    plow::{Fleet, Reason},
    settings::Settings,
    snow::{CELL, Ledges, Spill},
    stroke::Stroke,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Command {
    Clear,
    Snooze,
    Wake,
    Resume,
    Bury,
    Plow,
    Timer,
    Dodo,
    Farewell,
}
#[derive(Debug, Clone, Copy, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub area: f64,
    pub max_depth: f64,
    pub flakes: usize,
    pub plows: usize,
    pub fps: f64,
    pub displays: usize,
}
impl Stats {
    pub fn sum(items: impl IntoIterator<Item = Stats>) -> Self {
        let mut out = Self::default();
        for s in items {
            out.area += s.area;
            out.max_depth = out.max_depth.max(s.max_depth);
            out.flakes += s.flakes;
            out.plows += s.plows;
            out.fps += s.fps;
            out.displays += 1;
        }
        if out.displays > 0 {
            out.fps /= out.displays as f64;
        }
        out
    }
}
#[derive(Debug, Clone)]
pub struct Scene {
    pub local_date: crate::festive::Local,
    pub tracks: crate::tracks::Tracks,
    pub settings: Settings,
    pub active: bool,
    pub suspended: bool,
    pub leaving: bool,
    pub departed: bool,
    pub idle_sec: f64,
    pub intensity: f64,
    pub intro: f64,
    pub bury: f64,
    pub bury_level: f64,
    pub clearing: f64,
    pub frost: Frost,
    pub frost_protection: crate::frost::Protection,
    pub plow_at: f64,
    pub spawn_acc: [f64; 3],
    pub time: f64,
    pub acc: f64,
    pub cursor: Option<Cursor>,
    pub token: Option<u64>,
    pub bot_enabled: bool,
    pub bot_hover: bool,
    pub(crate) floor: crate::taskbar::FloorMotion,
    pub bot_clicked: bool,
    pub ledges: Ledges,
    pub fleet: Fleet,
    pub particles: Particles,
    pub play: Play,
    pub stroke: Stroke,
    pub dodo: Companion,
    pub fps: f64,
    fps_frames: u32,
    fps_t: f64,
    spills: Vec<Spill>,
}
impl Scene {
    pub fn new(area: Area, settings: Settings, seed: u64, active: bool, welcome: bool) -> Self {
        let mut dodo = Companion::default();
        dodo.character = settings.dodo_character;
        if welcome && active && settings.dodo && !dodo.bird() {
            dodo.events.play(Clip::Appear);
        }
        Self {
            local_date: Default::default(),
            tracks: Default::default(),
            settings,
            active,
            suspended: false,
            leaving: false,
            departed: false,
            idle_sec: 0.,
            intensity: 0.,
            intro: if active { 7. } else { 0. },
            bury: 0.,
            bury_level: 0.,
            clearing: 0.,
            frost: Frost::default(),
            frost_protection: Default::default(),
            plow_at: 0.,
            spawn_acc: [0.; 3],
            time: 0.,
            acc: 0.,
            cursor: None,
            token: None,
            bot_enabled: false,
            bot_hover: false,
            floor: Default::default(),
            bot_clicked: false,
            ledges: Ledges::new(area),
            fleet: Fleet::default(),
            particles: Particles::new(14000, seed),
            play: Play::default(),
            stroke: Stroke::default(),
            dodo,
            fps: 0.,
            fps_frames: 0,
            fps_t: 0.,
            spills: vec![],
        }
    }
    pub fn stats(&self) -> Stats {
        let mut out = Stats {
            fps: self.fps,
            displays: 1,
            flakes: self.particles.counts[..3].iter().sum(),
            plows: self.fleet.cars.len(),
            ..Default::default()
        };
        for r in self.ledges.iter() {
            out.area += r.mass;
            out.max_depth = out.max_depth.max(r.peak);
        }
        out
    }
    pub fn frost_at_rest(&self) -> bool {
        self.frost.frozen()
            && self.settings.frost
            && self.idle_sec > self.settings.idle_threshold_min as f64 * 60.
            && !self.frost_protection.active()
    }
    pub fn idle_factor(&self) -> f64 {
        let th = self.settings.idle_threshold_min as f64 * 60.;
        ramp(self.idle_sec, th, th + 240.)
    }
    pub fn target_intensity(&self) -> f64 {
        if !self.active || self.clearing > 0. {
            return 0.;
        }
        let idle = self.idle_factor();
        let mut base = self.settings.snowfall;
        if self.settings.idle_only {
            base *= idle
        }
        if self.settings.idle_boost {
            base *= 1. + 1.4 * idle
        }
        if self.intro > 0. {
            base = base.max(1.1)
        }
        if self.bury > 0. {
            base = 3.4
        }
        base
    }
    pub fn wind(&self) -> f64 {
        let w = self.settings.wind;
        let t = self.time;
        let gust =
            (t * 0.21).sin() * 0.5 + (t * 0.067 + 1.3).sin() * 0.35 + (t * 0.53 + 0.4).sin() * 0.15;
        let mut v = w * 26. + w * 62. * gust;
        if self.bury > 0. {
            v += (95. + 80. * gust) * (self.bury / 2.).min(1.);
        }
        v
    }
    pub fn interactive(&self) -> bool {
        self.active
            && !self.suspended
            && self.settings.enabled
            && self.clearing <= 0.
            && (self.settings.cursor_interaction
                || (self.bot_enabled && self.settings.dodo && !self.dodo.bird()))
    }
    pub fn reset_input(&mut self) {
        self.play.cancel(&self.ledges);
        self.dodo.release(&mut self.ledges.ground, None);
        self.play.hover = None;
        self.stroke.reset();
        self.cursor = None;
        self.token = None;
    }
    pub fn apply(&mut self, settings: &Settings) {
        if self.settings.dodo != settings.dodo || self.dodo.character != settings.dodo_character {
            self.reset_input();
            self.dodo.events.reset();
            self.dodo.reset_reaction();
            self.dodo.events.ink = None;
        }
        if self.settings.quality != settings.quality
            || self.settings.cursor_interaction != settings.cursor_interaction
        {
            self.reset_input();
        }
        self.settings = settings.clone();
        self.dodo.character = settings.dodo_character;
        if !settings.dodo {
            self.dodo.stop(&mut self.ledges.ground);
        }
        if !self.interactive() {
            self.reset_input();
        }
    }
    pub fn suspend(&mut self, value: bool) {
        self.reset_input();
        self.suspended = value;
        self.acc = 0.;
        if value {
            self.dodo.stop(&mut self.ledges.ground);
        }
    }
    pub fn target(&mut self) -> Option<Target> {
        if !self.interactive() {
            return None;
        }
        if let Some(d) = &self.play.drag {
            return Some(Target {
                id: d.ball.id,
                rect: Rect::default(),
            });
        }
        if self.dodo.events.grab.is_some() {
            return Some(Target {
                id: DODO,
                rect: Rect::default(),
            });
        }
        let c = self.cursor.map(|v| Point::new(v.x, v.y));
        if let Some(t) = self.dodo.target(&self.ledges.ground, c) {
            return Some(t);
        }
        if self.leaving || !self.settings.cursor_interaction {
            None
        } else {
            self.play.target(&self.ledges, c)
        }
    }
    pub fn drag(&mut self, e: DragEvent) -> bool {
        self.bot_clicked = false;
        let dodo = e.key.id == DODO;
        if e.kind == Input::Down {
            let Some(p) = e.local else { return false };
            if self.interactive()
                && if dodo {
                    let g = &self.ledges.ground;
                    let body = self.bot_enabled
                        && self
                            .dodo
                            .bounds(g)
                            .is_some_and(|r| p.y >= r.y + 6. + (r.h - 12.) * 0.2);
                    let ok = self.dodo.begin(g, p, true);
                    if ok && let Some(grab) = &mut self.dodo.events.grab {
                        grab.body = body;
                    }
                    ok
                } else {
                    self.settings.cursor_interaction
                        && !self.leaving
                        && self.play.begin(&self.ledges, e.key.id, p)
                }
            {
                self.stroke.reset();
                self.token = Some(e.key.token);
                return true;
            }
            self.reset_input();
            return false;
        }
        if self.token != Some(e.key.token) {
            return false;
        }
        if e.kind == Input::Move {
            if dodo {
                self.dodo.move_to(&mut self.ledges.ground, e.local);
            } else {
                self.play.move_to(&self.ledges, e.local);
            }
            return true;
        }
        if e.kind == Input::Up
            && self.interactive()
            && let Some(p) = e.local
        {
            if dodo {
                self.bot_clicked = self
                    .dodo
                    .events
                    .grab
                    .is_some_and(|g| g.body && !g.canceled && g.start.distance(p) < 3.);
                self.dodo.drop_at(&mut self.ledges, p);
            } else if let Some(id) = self.play.release(&self.ledges, p, &mut self.particles)
                && self.settings.dodo
                && !self.dodo.bird()
            {
                self.dodo.invitation = Some(id);
            }
        }
        self.reset_input();
        true
    }
    pub fn trigger(&mut self, reason: Reason) {
        let local = (self.dodo.visible && !self.dodo.bird() && self.dodo.events.perch.is_none())
            .then(|| self.dodo.jump.map_or(self.dodo.lx, |j| j.route.to));
        self.fleet.trigger(
            &mut self.ledges,
            &self.play,
            local,
            reason,
            &mut self.particles,
        );
    }
    pub fn command(&mut self, cmd: Command) -> Option<Request> {
        match cmd {
            Command::Clear | Command::Snooze => {
                self.reset_input();
                self.play.clear();
                self.tracks = Default::default();
                self.dodo.stop(&mut self.ledges.ground);
                self.clearing = 1.8;
                self.bury = 0.;
                self.plow_at = 0.;
                if cmd == Command::Snooze {
                    self.active = false;
                    self.intro = 0.;
                }
                for c in &mut self.fleet.cars {
                    c.abort = true;
                }
            }
            Command::Farewell => {
                if !self.active
                    || self.suspended
                    || self.clearing > 0.
                    || !self.settings.dodo
                    || self.dodo.bird()
                {
                    self.departed = true;
                    return None;
                }
                self.leaving = true;
                self.reset_input();
                self.dodo.stop(&mut self.ledges.ground);
                self.dodo.events.play(Clip::Exit);
            }
            Command::Dodo => {
                return Some(
                    if self.active && !self.suspended && self.settings.dodo && self.clearing <= 0. {
                        self.dodo
                            .request(&self.ledges.ground, &mut self.particles.rng)
                    } else {
                        Request::Empty
                    },
                );
            }
            Command::Bury => {
                self.active = true;
                self.bury = 22.;
                self.plow_at = 0.;
                self.bury_level = 1.;
                self.clearing = 0.;
            }
            Command::Plow | Command::Timer => {
                self.active = true;
                if cmd == Command::Plow {
                    self.trigger(Reason::Manual)
                } else if self.bury <= 0. {
                    self.trigger(Reason::Timer)
                }
            }
            Command::Wake => {
                self.reset_input();
                self.active = true;
                self.intro = 4.;
            }
            Command::Resume => {
                self.reset_input();
                self.acc = 0.;
            }
        }
        None
    }
    fn spawn(&mut self, dt: f64, wind: f64) {
        let target = self.target_intensity();
        let k = 1. - (-dt / if target > self.intensity { 2.2 } else { 1.2 }).exp();
        self.intensity += (target - self.intensity) * k;
        let a = self.ledges.area;
        let q = self.settings.quality.rendering(1.);
        let af = a.w * a.h / (1512. * 982.);
        let i = self.intensity * q.mul;
        let targets = [
            if q.far && self.settings.background_snow {
                620. * i * af
            } else {
                0.
            },
            520. * i * af,
            if i > 1. {
                (10. * (i - 1.) * af).min(30.)
            } else {
                0.
            },
        ];
        for (layer, target) in targets.into_iter().enumerate() {
            if target <= 0.5 {
                continue;
            }
            let speed = [37., 75., 205.][layer];
            let life = (a.h + 60.) / speed;
            let drift =
                (wind * (a.h / speed) * [0.45, 1., 1.7][layer]).clamp(-a.w * 1.5, a.w * 1.5);
            let x0 = (-drift).min(0.) - 60.;
            let x1 = a.w.max(a.w - drift) + 60.;
            self.spawn_acc[layer] += target / life * dt * ((x1 - x0) / a.w);
            let have = self.particles.counts[layer] as f64;
            while self.spawn_acc[layer] >= 1. {
                self.spawn_acc[layer] -= 1.;
                if have > target * 1.6 {
                    continue;
                }
                self.particles.flake(layer as u8, x0, x1);
            }
        }
    }
    fn shake(&mut self, dt: f64) {
        let p = &mut self.particles;
        for r in &mut self.ledges.list {
            if r.peak <= 0.4 {
                continue;
            }
            let slip = (r.vx - r.svx).hypot((r.vy - r.svy).max(0.));
            if slip < 420. {
                continue;
            }
            let frac = ((slip - 420.) / 2000.).min(0.65) * (dt * 9.).min(1.);
            let mut x = 0.;
            while x < r.w {
                let m = r.scoop(x, x + 8., frac, f64::INFINITY, |_| true);
                if m > 0.35 {
                    let vx = r.svx * 0.95 + p.rng.between(-40., 40.);
                    let vy = r.svy * 0.95 + p.rng.between(-90., 10.);
                    p.clump(r.x + x + 4., r.surface(x + 4.) - 1., vx, vy, m, 0.);
                }
                x += 8.;
            }
        }
    }
    fn drift(&mut self, dt: f64) {
        let rng = &mut self.particles.rng;
        let g = &mut self.ledges.ground;
        let ramp = ((22. - self.bury) / 4.).min(1.) * (self.bury / 2.).min(1.);
        let total = dt * g.w * 11. * ramp;
        for _ in 0..24 {
            let x = rng.unit() * g.w;
            let dune = 1.
                + 0.55 * (x * 0.0042 + g.seed).sin()
                + 0.3 * (x * 0.011 + g.seed * 2.).sin()
                + 0.15 * (x * 0.029).sin();
            g.deposit(x, total / 24. * dune.max(0.15), 70.);
        }
        for i in 0..self.ledges.list.len() {
            let r = &self.ledges.list[i];
            if r.max_h < 2.5 {
                continue;
            }
            let (x, y, w, z) = (r.x, r.y, r.w, r.z);
            let mass = dt * w * 0.75 * ramp;
            for _ in 0..3 {
                let lx = rng.unit() * w;
                if !self.ledges.occluded(x + lx, y - 2., z) {
                    self.ledges.list[i].deposit(lx, mass / 3., 10.);
                }
            }
        }
    }
    fn melt(&mut self, dt: f64) {
        self.clearing -= dt;
        let f = 1. - (-dt * 3.4).exp();
        let p = &mut self.particles;
        let (rim, gx, gy) = (
            self.ledges.ground.rim,
            self.ledges.ground.x,
            self.ledges.ground.y,
        );
        let a = self.ledges.area;
        let windows = &self.ledges.windows;
        for r in self.ledges.list.iter_mut().chain([&mut self.ledges.ground]) {
            if r.peak <= 0.02 {
                continue;
            }
            let mut removed = 0.;
            for v in &mut r.h {
                let d = *v as f64 * f;
                *v = (*v as f64 - d) as f32;
                removed += d;
            }
            let count = (removed * CELL / 5.).min(26.) as usize;
            for _ in 0..count {
                let lx = p.rng.unit() * r.w;
                let x = r.x + lx;
                if x < 0.
                    || x > a.w
                    || !r.ground()
                        && crate::snow::occluded(a, windows, rim, gx, gy, x, r.y - 2., r.z)
                {
                    continue;
                }
                let vx = p.rng.between(-20., 20.);
                let vy = p.rng.between(-30., 20.);
                p.powder(x, r.surface(lx), vx, vy, 25., 1, r.depth, 1.2);
            }
            r.relax(0., &mut self.spills);
        }
        self.spills.clear();
        if self.clearing <= 0. {
            for r in self.ledges.iter_mut() {
                r.h.fill(0.);
                r.relax(0., &mut self.spills);
            }
            self.spills.clear();
            for r in self.ledges.parked.values_mut() {
                r.h.fill(0.);
            }
            self.bury_level = 0.;
            if !self.active {
                self.particles.clear();
                self.frost = Frost::default();
                self.intensity = 0.;
            }
        }
    }
    fn sample(&mut self, cursor: Option<Point>, elapsed: f64) {
        self.cursor = None;
        if !self.interactive() {
            return;
        }
        if self.dodo.events.grab.is_some() {
            self.dodo.move_to(&mut self.ledges.ground, cursor);
        } else if self.leaving || !self.settings.cursor_interaction {
            self.cursor = cursor.map(|v| Cursor {
                x: v.x,
                y: v.y,
                ..Default::default()
            });
        } else {
            if self.play.drag.is_some() {
                self.play.move_to(&self.ledges, cursor);
            }
            self.cursor = self.stroke.sample(
                cursor,
                elapsed,
                &mut self.ledges,
                &mut self.play,
                &mut self.particles,
            );
        }
    }
    pub fn step(&mut self, elapsed: f64, area: Area, windows: &[Window], cursor: Option<Point>) {
        if self.suspended || !elapsed.is_finite() || elapsed <= 0. || area.w <= 0. || area.h <= 0. {
            return;
        }
        let dt = elapsed.min(1. / 15.);
        self.time += dt;
        self.stroke.swept.clear();
        if self.intro > 0. {
            self.intro -= dt;
        }
        if self.bury > 0. {
            self.bury -= dt;
            if self.bury <= 0. {
                self.plow_at = self.time + 6.;
            }
        }
        if self.plow_at != 0. && self.time >= self.plow_at {
            self.plow_at = 0.;
            self.trigger(Reason::Storm);
        }
        // Use the stable canvas height for snow capacity. Repeated taskbar
        // reveals must not trim a deep pile or redistribute snow.
        let gh = area.ground.h;
        let mut area = area;
        let rise = self.floor.step(&mut area, dt);
        let base = (gh * 0.08).min(64.);
        self.ledges.sync(
            windows,
            dt,
            area,
            24. + 22. * self.bury_level,
            base + (gh * 0.36 - base) * self.bury_level,
            &mut self.spills,
        );
        self.particles.spills(&self.ledges, &mut self.spills);
        self.sample(cursor, elapsed);
        let wind = self.wind();
        self.spawn(dt, wind);
        if self.settings.shake_to_shed {
            self.shake(dt);
        }
        if self.bury > 0. {
            self.drift(dt);
        }
        let idle = self.idle_factor();
        let deposit = (0.6 + 3.4 * self.settings.accumulation)
            * (1. + 1.2 * idle)
            * (if self.bury > 0. { 3.2 } else { 1. })
            * if self.intro > 0. { 2.5 } else { 1. };
        let cursor = self
            .cursor
            .filter(|_| !self.leaving && self.settings.cursor_interaction);
        self.particles.step(
            dt,
            &mut self.ledges,
            Weather {
                time: self.time,
                wind,
                cursor,
                deposit,
            },
        );
        for r in self.ledges.iter_mut() {
            r.relax(dt, &mut self.spills);
        }
        self.particles.spills(&self.ledges, &mut self.spills);
        if self.clearing > 0. {
            self.melt(dt);
        }
        self.fleet
            .update(&mut self.ledges, dt, &mut self.particles, &mut self.play);
        self.play.step(&self.ledges, dt, &mut self.particles);
        if self.settings.dodo && self.active && self.clearing <= 0. {
            let auto =
                self.play.drag.is_none() && !self.fleet.busy(&self.ledges.ground, self.dodo.lx);
            let snowy = self.ledges.ground.peak > 0.25;
            // Keep the pet near the floating controls without interrupting falls or window tracking.
            if !self.bot_hover
                || self.leaving
                || !self.dodo.visible
                || self.dodo.busy()
                || self.dodo.jump.is_some()
                || self.dodo.events.grab.is_some()
                || self.dodo.events.air.is_some()
                || self.dodo.events.perch.is_some()
            {
                self.dodo.step(
                    &mut self.ledges,
                    &self.fleet,
                    &mut self.play,
                    &mut self.particles,
                    dt,
                    snowy,
                    auto,
                );
            }
            if self.leaving && self.dodo.events.finished {
                self.departed = true;
            }
        }
        self.dodo.follow_floor(
            dt,
            rise,
            self.floor.resting_at_bottom(),
            self.floor.windows && !self.floor.reduced && self.active && !self.leaving,
        );
        if self.active && self.settings.enabled && self.clearing <= 0. {
            self.tracks
                .update(&self.ledges, &self.dodo, &self.stroke.swept);
        }
        let companion = self
            .dodo
            .visible
            .then(|| self.dodo.position(&self.ledges.ground));
        self.play.blockers(
            &self.ledges,
            companion,
            self.fleet
                .cars
                .iter()
                .filter_map(|c| c.blocker(&self.ledges)),
        );
        self.fleet
            .retry(&mut self.ledges, &self.play, &mut self.particles);
        if self.bury_level > 0.
            && self.bury <= 0.
            && self.ledges.ground.peak < 60.
            && self.fleet.cars.is_empty()
        {
            self.bury_level = (self.bury_level - dt * 0.2).max(0.);
        }
        if self.settings.frost && self.active && self.clearing <= 0. {
            self.frost.step(
                elapsed,
                self.idle_sec - self.settings.idle_threshold_min as f64 * 60.,
                self.frost_protection,
                self.bury > 0.,
                self.bury_level,
            );
        } else {
            self.frost = Frost::default();
        }
    }
    pub fn visible(&self) -> bool {
        self.clearing > 0.
            || self.play.drag.is_some()
            || self
                .play
                .stacks
                .iter()
                .any(|s| self.ledges.roof(s.roof).is_some())
            || self.dodo.busy()
            || self.dodo.visible
            || !self.particles.items.is_empty()
            || !self.fleet.cars.is_empty()
            || self.frost.visible()
            || self.intensity > 0.002
            || self.ledges.ground.in_flight() > 0.
            || self.ledges.iter().any(|r| r.peak > 0.02)
    }
    pub(crate) fn idle_period(&self) -> f64 {
        let d = &self.dodo;
        // 脚印和帽子随场景绘制，无需额外唤醒。
        let quiet = !self.floor.active()
            && !d.cushioning()
            && self.clearing <= 0.
            && self.bury <= 0.
            && self.particles.items.is_empty()
            && self.fleet.cars.is_empty()
            && self.play.stacks.iter().all(|s| {
                s.fall.is_none() && s.roll_from.is_none() && s.age.is_none_or(|age| age > 1.)
            })
            && self.play.drag.is_none()
            && self.play.hover.is_none()
            && !self.frost.visible()
            && self.target_intensity() <= 0.
            && self.ledges.ground.in_flight() == 0.
            && !d.busy()
            && !d.walking
            && d.jump.is_none()
            && d.reaction.is_none()
            && d.events.grab.is_none()
            && d.events.air.is_none()
            && d.events.current.is_none_or(|a| a.name == Clip::Idle)
            && self.cursor.is_none_or(|c| c.vx.hypot(c.vy) < 1.)
            && d.walk.is_none();
        if !quiet {
            return 0.;
        }
        if self.ledges.iter().any(|r| r.peak > 0.02) {
            1. / 12.
        } else if d.visible {
            1. / 15.
        } else {
            0.
        }
    }
    pub fn frame_due(&mut self, seconds: f64) -> Option<f64> {
        if self.suspended || seconds <= 0. || !seconds.is_finite() {
            return None;
        }
        self.acc += seconds;
        if self.acc < self.idle_period() {
            return None;
        }
        let cap = self.settings.quality.rendering(1.).cap;
        if cap > 0. && self.acc < 1. / cap - 0.002 {
            return None;
        }
        Some(std::mem::take(&mut self.acc))
    }
    /// 仅在实际提交累计满一秒时发布快照，面板轮询不能提前看到尚未上报的仿真值。
    pub fn submitted(&mut self, dt: f64) -> Option<Stats> {
        self.fps_frames += 1;
        self.fps_t += dt;
        if self.fps_t >= 1. {
            self.fps = self.fps_frames as f64 / self.fps_t;
            self.fps_frames = 0;
            self.fps_t = 0.;
            return Some(self.stats());
        }
        None
    }
}
