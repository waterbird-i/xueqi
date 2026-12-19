//! 隔离验收通道。只有通过环境、目录和启动参数三重核对的试跑进程才会进入此处。
//! 不执行脚本代码，不记录真实窗口的位置和指针轨迹，不接受外部输出路径。
use crate::{
    geometry::{Area, Monitor, Point, Rect, Window},
    profile::{Options, wall_ms},
    runtime::Store,
    scene::{Command, Scene},
    settings::Quality,
    snow::{CELL, GROUND},
    surface::Submission,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};
#[derive(Debug, Deserialize)]
pub struct TimedInput {
    pub frame: u32,
    pub command: Option<Command>,
    pub deposit: Option<f64>,
    pub point: Option<Point>,
}
#[derive(Debug, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Plan {
    pub fixed_desktop: bool,
    pub primary_only: bool,
    pub duet: bool,
    pub passive: bool,
    pub sample: bool,
    pub record_frames: bool,
    pub memory_only: bool,
    pub initial_idle: f64,
    pub freeze_first: bool,
    pub pose_frames: VecDeque<String>,
    pub ground_only: bool,
    pub stack_sample: bool,
    pub skip_first_run: bool,
    pub seed: u64,
    pub prelude: f64,
    pub duration: f64,
    pub settings: Value,
    pub actions: VecDeque<Value>,
    pub timeline: Vec<TimedInput>,
}
fn output(path: &Path) -> io::Result<BufWriter<File>> {
    Ok(BufWriter::with_capacity(
        128 * 1024,
        OpenOptions::new().write(true).create_new(true).open(path)?,
    ))
}
/// 只注入雪深和取雪采样点。落位、遮挡、取雪、复用旧球和球间阻挡都由生产模型决定。
/// 同带与分带试验共用此入口，避免给拥挤场景预先安排能够被抓取的球。
pub fn roll_sample(scene: &mut Scene, margin: f64) -> (Point, Value) {
    let g = &mut scene.ledges.ground;
    let foot = scene.dodo.position(g);
    let x = if foot.x < g.w * 0.5 {
        g.w - margin
    } else {
        margin
    };
    let x = (x / CELL).round() * CELL;
    let y = g.snow_y(x, 0.);
    let col = (x / CELL).max(0.) as usize;
    let before_fill = g.actual_mass();
    let count = scene.play.count();
    let mass = |scene: &Scene| {
        scene
            .play
            .stacks
            .iter()
            .flat_map(|s| &s.balls)
            .map(|b| b.mass)
            .sum::<f64>()
    };
    for k in col.saturating_sub(44)..(col + 7).min(g.h.len()) {
        g.h[k] = g.h[k].max(30.);
    }
    let before = g.actual_mass();
    let before_balls = mass(scene);
    let mut stack = None;
    for i in (0..32).rev() {
        stack = scene.play.roll(
            &mut scene.ledges,
            GROUND,
            x - i as f64 * CELL,
            1.,
            stack,
            y - 6.,
        );
    }
    let ball = scene
        .play
        .stacks
        .iter()
        .rev()
        .find(|s| s.loose() && (s.lx - x).abs() < 130.)
        .map(|s| s.balls[0]);
    let goal = ball
        .map(|b| Point::new(b.x, b.y))
        .unwrap_or(Point::new(x, y - 22.));
    (
        goal,
        json!({"margin":margin, "x":x, "base":y, "beforeFill":before_fill,
        "before":before,"after":scene.ledges.ground.actual_mass(),"ball":ball,
        "countBefore":count,"countAfter":scene.play.count(),"massBefore":before_balls,
        "massAfter":mass(scene),"rolledId":stack.and_then(|id| scene.play.stack(id)).map(|s| s.balls[0].id)}),
    )
}

pub struct Attempt {
    pub id: u64,
    pub dodo: bool,
    pub origin: Point,
    pub stable_ms: f64,
    pub armed: Option<(u64, f64)>,
    pub sent: Option<u64>,
    pub retries: u32,
    pub intended: Option<u64>,
    pub sampled: usize,
    pub crowded: bool,
}
pub fn time_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * 1000.
}
pub struct Lab {
    pub root: PathBuf,
    pub plan: Plan,
    pub active: Option<f64>,
    pub pointer: Option<Point>,
    pub capture: Option<String>,
    pub delay: Option<u32>,
    pub draw_delay: Option<u32>,
    pub input_seq: u64,
    pub left_pressed: bool,
    pub attempt: Option<Attempt>,
    pub backdrop: Vec<Window>,
    pub idle: f64,
    journal: BufWriter<File>,
    frames: Option<BufWriter<File>>,
    panel_frames: Option<BufWriter<File>>,
}
pub fn safe_leaf(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 96
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
pub fn save_png(path: &Path, data: &str) -> io::Result<()> {
    let body = data
        .strip_prefix("data:image/png;base64,")
        .ok_or(io::ErrorKind::InvalidData)?;
    let bytes = STANDARD.decode(body).map_err(io::Error::other)?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut out = output(path)?;
    out.write_all(&bytes)?;
    out.flush()
}
impl Lab {
    pub fn start(options: &Options, store: &mut Store) -> io::Result<Option<Self>> {
        let (Some(root), Some(path)) = (&options.lab, &options.script) else {
            return Ok(None);
        };
        let mut plan: Plan = serde_json::from_slice(&fs::read(path)?)?;
        if plan.sample {
            plan.fixed_desktop = true;
            plan.skip_first_run = true;
            plan.record_frames = !plan.memory_only;
            plan.seed = 38298;
            plan.prelude = 32.;
            store.settings.quality = Quality::High;
            store.settings.snowfall = 1.;
            store.settings.accumulation = 0.32;
            store.settings.wind = 0.3;
            store.settings.enabled = true;
            store.settings.background_snow = true;
            store.settings.idle_boost = true;
            store.settings.idle_only = false;
            store.settings.frost = true;
            store.settings.dodo = true;
            store.settings.dodo_character = crate::companion::Character::Dodo;
            store.state.snoozed_until = 0;
        } else if let Some(map) = plan.settings.as_object() {
            for (key, value) in map {
                store.settings.apply(key, value);
            }
        }
        if plan.duet && (!plan.sample || plan.primary_only || !plan.passive) {
            return Err(io::Error::other(
                "双屏对照需要同时启用独立固定输入和被动展示",
            ));
        }
        if plan.passive
            && (!plan.fixed_desktop
                || plan.actions.iter().any(|v| {
                    matches!(
                        v["op"].as_str(),
                        Some("attempt" | "pointer" | "mouse" | "move" | "release")
                    )
                }))
        {
            return Err(io::Error::other("被动展示不接受鼠标试验"));
        }
        if plan.skip_first_run {
            store.state.first_run = false;
        }
        let backdrop = [
            (126., 234., 828., 491.),
            (783., 473., 864., 491.),
            (432., 123., 720., 444.),
        ]
        .into_iter()
        .filter(|_| !plan.ground_only)
        .enumerate()
        .map(|(i, (x, y, w, h))| Window {
            id: i as u64 + 1,
            rect: Rect::new(x, y, w, h),
            z: i as i32,
        })
        .collect();
        let stamp = format!("{}-{}", wall_ms(), std::process::id());
        let journal = output(&root.join(format!("events-{stamp}.jsonl")))?;
        let frames = plan
            .record_frames
            .then(|| output(&root.join(format!("frames-{stamp}.jsonl"))))
            .transpose()?;
        let panel_frames = plan
            .record_frames
            .then(|| output(&root.join(format!("panel-{stamp}.jsonl"))))
            .transpose()?;
        let idle = plan.initial_idle.clamp(0., 86_400.);
        let capture = (plan.fixed_desktop && plan.freeze_first).then(|| "reference".to_string());
        let mut lab = Self {
            root: root.clone(),
            plan,
            active: None,
            pointer: None,
            capture,
            delay: None,
            draw_delay: None,
            input_seq: 0,
            left_pressed: false,
            attempt: None,
            backdrop,
            idle,
            journal,
            frames,
            panel_frames,
        };
        lab.event(0.,"launch",json!({"pid":std::process::id(),"version":env!("CARGO_PKG_VERSION"),
            "fixedDesktop":lab.plan.fixed_desktop,"seed":lab.plan.seed,"sample":lab.plan.sample,"prelude":lab.plan.prelude,
            "duet":lab.plan.duet,"passive":lab.plan.passive,"idle":lab.idle,"windows":lab.backdrop,
            "settings":store.settings,"firstRun":store.state.first_run}))?;
        Ok(Some(lab))
    }
    pub fn event(&mut self, now: f64, what: &str, detail: Value) -> io::Result<()> {
        let wall = time_ms();
        let entry = json!({"t":now,"elapsed":self.active.map(|t|now-t),"wall":wall,"event":what,"data":detail});
        serde_json::to_writer(&mut self.journal, &entry)?;
        writeln!(self.journal)?;
        self.journal.flush()
    }
    pub fn record_panel(&mut self, value: &Value) -> io::Result<()> {
        if let Some(file) = &mut self.panel_frames {
            serde_json::to_writer(&mut *file, value)?;
            writeln!(file)?;
        }
        Ok(())
    }
    pub fn record(&mut self, s: &Submission) -> io::Result<()> {
        if let Some(file) = &mut self.frames {
            serde_json::to_writer(&mut *file, s)?;
            writeln!(file)?;
        }
        Ok(())
    }
    pub fn begin(&mut self, now: f64) -> io::Result<()> {
        if self.active.is_none() {
            self.active = Some(now);
            self.event(
                now,
                "ready",
                json!({"scene":"Rust","present":"renderer submission, physical scanout unknown"}),
            )?;
        }
        Ok(())
    }
    pub fn next_action(&mut self, now: f64) -> Option<Value> {
        let elapsed = now - self.active?;
        if self
            .plan
            .actions
            .front()
            .is_some_and(|v| v["at"].as_f64().unwrap_or_default() <= elapsed)
        {
            return self.plan.actions.pop_front();
        }
        if self.plan.duration > 0. && elapsed >= self.plan.duration {
            self.plan.duration = 0.;
            return Some(json!({"op":"quit"}));
        }
        None
    }
    pub fn area(&self, m: Monitor) -> Area {
        let all = m.local(m.bounds);
        let mut a = Area::full(all.w, all.h);
        let menu = m.local(m.work).y;
        a.top_limit = if menu > 4. { menu - 9. } else { menu };
        if self.plan.duet && !m.primary {
            return a;
        }
        let w = all.w * 0.42;
        a.with_dock((all.w - w) * 0.5, w, 72.)
    }
    pub fn windows(&self, m: Monitor) -> Vec<Window> {
        if !self.plan.duet {
            return self.backdrop.clone();
        }
        // 仍经生产中的屏幕原点和缩放换算。只有上游系统窗口枚举换成每屏相同的受控三窗。
        let global = self
            .backdrop
            .iter()
            .map(|w| Window {
                id: w.id,
                rect: m.global(w.rect),
                z: w.z,
            })
            .collect::<Vec<_>>();
        m.local_windows(&global)
    }
    pub fn prelude(&self, s: &mut Scene, a: Area, m: Monitor) {
        if !self.plan.fixed_desktop {
            return;
        }
        s.idle_sec = self.idle;
        let n = (self.plan.prelude.clamp(0., 120.) * 120.).round() as usize;
        // 实景画布对照只注入环境、鼠标和生产命令。所有粒子、球与车辆都由 Scene 演化。
        let windows = self.windows(m);
        let mut stream = self.plan.timeline.iter().peekable();
        let mut pointer = self.pointer;
        for frame in 0..n {
            while let Some(input) = stream.next_if(|v| v.frame as usize == frame) {
                if let Some(depth) = input.deposit {
                    for h in &mut s.ledges.ground.h {
                        *h = (*h as f64 + depth.clamp(0., 40.)) as f32;
                    }
                }
                if let Some(c) = input.command {
                    s.command(c);
                }
                pointer = input.point;
            }
            s.step(1. / 120., a, &windows, pointer);
        }
        if self.plan.stack_sample && self.plan.freeze_first {
            stack_sample(s);
        }
    }
    pub fn path(&self, name: &str) -> Option<PathBuf> {
        safe_leaf(name).then(|| self.root.join("captures").join(format!("{name}.png")))
    }
    pub fn proof(&mut self, name: &str, value: &impl Serialize) -> io::Result<()> {
        if !safe_leaf(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut file = output(&self.root.join("captures").join(format!("{name}.json")))?;
        serde_json::to_writer_pretty(&mut file, value)?;
        file.flush()
    }
    pub fn finish(&mut self, now: f64) -> io::Result<()> {
        if let Some(file) = &mut self.frames {
            file.flush()?
        }
        if let Some(file) = &mut self.panel_frames {
            file.flush()?
        }
        self.event(now, "exit", json!({}))
    }
}

// 对照图使用正式的取雪、吸附和松手路径，留下一个三球雪人和一个可独立拖动的雪球。
fn stack_sample(scene: &mut Scene) {
    for margin in [118., 315., 530., 728.] {
        roll_sample(scene, margin);
    }
    for _ in 0..2 {
        let [base, source, ..] = scene.play.stacks.as_slice() else {
            break;
        };
        let Some(top) = base.balls.last() else { break };
        let ball = source.balls[0];
        let point = Point::new(top.x, top.y - top.r * 0.82 - ball.r * 0.93);
        if !scene
            .play
            .begin(&scene.ledges, ball.id, Point::new(ball.x, ball.y))
        {
            break;
        }
        scene
            .play
            .release(&scene.ledges, point, &mut scene.particles);
    }
}

/// 隔离对照只替换显示列表，沿用生产角色姿势、精灵和像素回执。
pub(crate) fn pose_frame(frame: &mut crate::draw::Frame<'_>, name: &str) -> bool {
    use crate::{
        companion::{Character, clips::Action},
        preview::{self, Kind, Preview},
    };
    let Some(mut parts) = name.strip_prefix("pose-").map(|n| n.split('-')) else {
        return false;
    };
    let character = match parts.next() {
        Some("bird") => Character::Bird,
        Some("dodo") => Character::Dodo,
        _ => return false,
    };
    let Some(entry) = parts.next().and_then(|id| preview::find(character, id)) else {
        return false;
    };
    let Some(ms) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    let elapsed = (ms as f64 / 1000.).min(entry.end);
    let mut demo = Preview::new(entry);
    if let Kind::Original(clip) = entry.kind {
        demo.dodo.events.current = Some(Action {
            name: clip,
            elapsed,
        });
    } else {
        demo.advance(elapsed)
    }
    let mut actors = crate::draw::Actors::default();
    actors.winter(&demo.ledges, &demo.play, &demo.dodo, elapsed);
    for car in &demo.fleet.cars {
        actors.plow(&demo.ledges.ground, car)
    }
    if !entry.encounter() {
        for s in &mut actors.sprites {
            s.y += 200.;
            s.x += 120.;
        }
    }
    frame.actors = actors;
    frame.w = 560.;
    frame.h = 240.;
    frame.time = elapsed;
    frame.clip = Rect::new(0., 0., frame.w, frame.h).into();
    frame.windows = &[];
    frame.dock = None;
    frame.ranges.clear();
    frame.frost = Default::default();
    true
}
