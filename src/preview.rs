//! 图鉴使用独立的小雪面、随机流和动作对象。这里只编排展示，接触、投球和姿势与桌面共用。
use crate::{
    companion::{
        Character, Companion, clips::Clip, idle::Idle, motion::SCALE, reaction::ReactionKind,
    },
    draw::Actors,
    geometry::{Area, Point},
    particles::Particles,
    play::Stack,
    plow::{Fleet, Phase, Route},
    random::Random,
    snow::{GROUND, Ledges},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Original(Clip),
    Gesture(Idle),
    Walk(usize),
    Play(usize),
    Dodge,
    Ball,
    Celebrate,
    Rest,
    Stroll,
    Hold,
    Throw,
}
use Kind::*;

#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub id: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    pub kind: Kind,
    pub still: f64,
    pub end: f64,
}
const fn page(
    id: &'static str,
    title: &'static str,
    text: &'static str,
    kind: Kind,
    still: f64,
    end: f64,
) -> Entry {
    Entry {
        id,
        title,
        text,
        kind,
        still,
        end,
    }
}
const fn gesture(
    id: &'static str,
    title: &'static str,
    text: &'static str,
    idle: Idle,
    still: f64,
) -> Entry {
    page(id, title, text, Gesture(idle), still, idle.duration())
}
pub const DODO: [Entry; 23] = [
    page(
        "idle",
        "待机中~",
        "歇脚时，偶尔对你眨眨眼。",
        Original(Clip::Idle),
        0.6,
        Idle::Blink.duration(),
    ),
    page(
        "appear",
        "我来了！",
        "启动雪栖时，从洞里探出头。",
        Original(Clip::Appear),
        1.4,
        3.51,
    ),
    page(
        "drag_hold",
        "起飞！",
        "按住我的脸拖动，晃着脚起飞。",
        Original(Clip::Drag),
        0.65,
        1.49,
    ),
    page(
        "drag_release",
        "着陆~",
        "松手后落回雪面，摆个姿势。",
        Original(Clip::Fall),
        0.92,
        2.15,
    ),
    page(
        "exit",
        "拜拜啦~",
        "退出雪栖时，转动天线飞走。",
        Original(Clip::Exit),
        0.32,
        0.92,
    ),
    gesture(
        "peek",
        "左顾右盼",
        "先瞄一眼这边，再歪头看看那边。",
        Idle::Peek,
        0.84,
    ),
    gesture(
        "listen",
        "收信号",
        "天线转一转，咦，听到了！",
        Idle::Listen,
        2.05,
    ),
    gesture(
        "stretch",
        "伸懒腰",
        "蹲一蹲，眯着眼睛伸个懒腰。",
        Idle::Stretch,
        1.5,
    ),
    gesture(
        "doze",
        "打瞌睡",
        "脑袋点了两下，差点就睡着了。",
        Idle::Doze,
        2.5,
    ),
    gesture(
        "tap",
        "点点脚",
        "低头看看鞋尖，轻轻敲两下。",
        Idle::Tap,
        0.87,
    ),
    gesture(
        "idle_hum",
        "哼小调",
        "闭上眼睛，跟着小调左右摇摆。",
        Idle::Hum,
        1.88,
    ),
    gesture(
        "sneeze",
        "打喷嚏",
        "鼻子痒痒的，忍一下……阿嚏！",
        Idle::Sneeze,
        1.71,
    ),
    gesture(
        "spin",
        "原地转圈",
        "蹬蹬小脚转一圈，差点没刹住。",
        Idle::Spin,
        0.94,
    ),
    gesture(
        "snowflake",
        "玩雪花",
        "接住一片雪花，用天线把它弹起来。",
        Idle::Snow,
        0.6,
    ),
    page("step", "小步走", "脚尖轻抬，稳稳落脚。", Walk(0), 0.17, 2.),
    page("hum", "哼歌走", "迈大步，跟着拍子点头。", Walk(1), 0.29, 2.),
    page("hop", "并脚跳", "双脚蹬雪，落地一顿。", Walk(2), 0.34, 2.),
    page(
        "kick",
        "脚背挑球",
        "铲起雪球，脚尖送出。",
        Play(0),
        1.45,
        2.15,
    ),
    page(
        "header",
        "脑门顶球",
        "先挑高，再探头一顶。",
        Play(1),
        1.39,
        2.15,
    ),
    page(
        "spring",
        "天线弹球",
        "吸起雪球，蓄力弹出。",
        Play(2),
        1.45,
        2.15,
    ),
    page(
        "dodge",
        "铲车来了",
        "蹲一蹲，跳过铲车，再回头瞧瞧。",
        Dodge,
        1.6,
        4.15,
    ),
    page(
        "ball",
        "雪球靠近",
        "低头看它滚过，偶尔踢回去。",
        Ball,
        3.1,
        5.1,
    ),
    page(
        "celebrate",
        "雪人诞生",
        "堆好雪人，走到身旁翘起脚。",
        Celebrate,
        2.9,
        5.,
    ),
];
pub const BIRD: [Entry; 4] = [
    page("idle", "等雪来", "裹好绿围巾，等一场大雪。", Rest, 0.6, 4.),
    page(
        "walk",
        "雪地散步",
        "踩着松软的雪，走上几步。",
        Stroll,
        0.16,
        2.,
    ),
    page("hold", "捧雪", "弯下身，捧起一小团雪。", Hold, 0.96, 1.),
    page(
        "throw",
        "扔雪球",
        "往后一仰，向远处抛出雪球！",
        Throw,
        1.55,
        2.24,
    ),
];
pub fn entries(c: Character) -> &'static [Entry] {
    match c {
        Character::Dodo => &DODO,
        Character::Bird => &BIRD,
    }
}
pub fn find(c: Character, id: &str) -> Option<Entry> {
    entries(c).iter().find(|x| x.id == id).copied()
}
impl Entry {
    pub fn encounter(self) -> bool {
        matches!(self.kind, Dodge | Ball | Celebrate)
    }
    pub fn character(self) -> Character {
        if matches!(self.kind, Rest | Stroll | Hold | Throw) {
            Character::Bird
        } else {
            Character::Dodo
        }
    }
    pub fn info(self) -> Value {
        let (origin, group) = match self.kind {
            Original(_) => ("dodo 原作", "original"),
            Gesture(_) => ("待机动作", "idle"),
            Walk(i) => (["走路 · A", "走路 · B", "走路 · C"][i], "walk"),
            Play(i) => (["玩雪 · A", "玩雪 · B", "玩雪 · C"][i], "play"),
            Dodge | Ball | Celebrate => ("雪地奇遇", "encounter"),
            _ => ("雪栖动作", "bird"),
        };
        let file = if let Original(clip) = self.kind {
            Some(clip)
        } else {
            None
        };
        let thumb = if file.is_none() {
            Some(Preview::still(self, false))
        } else {
            None
        };
        json!({"id":self.id,"title":self.title,"text":self.text,"origin":origin,"group":group,"file":file,"thumb":thumb})
    }
}
pub fn catalog() -> Value {
    let mut portrait = DODO[0];
    portrait.kind = Kind::Walk(0);
    let mut scene = Preview::new(portrait);
    scene.dodo.goal = scene.dodo.lx;
    scene.advance(0.6);
    scene.entry = DODO[0];
    json!({"dodo":DODO.map(Entry::info),"bird":BIRD.map(Entry::info),"portrait":scene.paint(false)})
}
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Stage {
    pub id: &'static str,
    pub character: Character,
    pub elapsed: f64,
    pub actors: Actors,
    pub size: f64,
    pub baseline: f64,
    pub origin: Point,
    pub foot: Point,
    pub ink_scale: f64,
    pub dir: f64,
    pub encounter: bool,
    pub car: Option<[Point; 3]>,
    pub wheel: f64,
}
pub struct Preview {
    pub entry: Entry,
    pub dodo: Companion,
    pub play: crate::play::Play,
    pub fleet: Fleet,
    pub ledges: Ledges,
    particles: Particles,
}
fn stack(id: u64, lx: f64, radii: &[f64]) -> Stack {
    Stack {
        id,
        roof: GROUND,
        lx,
        age: Some(0.),
        balls: radii
            .iter()
            .enumerate()
            .map(|(i, &r)| crate::play::Ball {
                id: id * 10 + i as u64,
                r,
                mass: PI * r * r,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}
impl Preview {
    pub fn new(entry: Entry) -> Self {
        let mut ledges = Ledges::new(if entry.encounter() {
            Area::full(560., 220.)
        } else {
            Area::full(360., 220.)
        });
        let g = &mut ledges.ground;
        let mut d = Companion::default();
        let mut particles = Particles::new(256, 38298);
        let mut fleet = Fleet::default();
        let mut play = crate::play::Play::default();
        d.originals = false;
        d.character = entry.character();
        d.walk_at = f64::INFINITY;
        d.visible = true;
        if entry.encounter() {
            g.y = 200.;
            d.lx = 240.;
            d.goal = d.lx;
            match entry.kind {
                Dodge => {
                    fleet.dispatch(
                        g,
                        Route {
                            dir: 1.,
                            scale: 1.,
                            delay: 0.,
                            speed: 114.,
                            full_pass: false,
                            lead_in: 0.,
                            span: 0,
                        },
                        &mut particles,
                    );
                    let c = &mut fleet.cars[0];
                    c.active = true;
                    c.pop = 1.;
                    c.speed = 114.;
                    c.front = 88.;
                    c.phase = Phase::Drive;
                }
                Celebrate => {
                    play.stacks.push(stack(1, 332., &[14., 10.92, 8.68]));
                    d.invitation = Some(1);
                }
                _ => {}
            }
        } else {
            // 冻结版普通画页的坐标原点在地面，只有三段奇遇采用 y=200。
            g.y = 0.;
            g.h.fill(14.);
            g.lumps.fill(0.);
            d.lx = 64.;
            d.goal = d.lx;
            match entry.kind {
                Gesture(idle) => {
                    d.originals = true;
                    d.events.play_idle(idle);
                }
                Walk(kind) => {
                    d.fixed_walk = Some(kind);
                    d.goal += crate::companion::motion::Walk::distance(
                        kind,
                        if kind == 2 { 4. / 3. } else { 2. },
                    );
                }
                Stroll => d.goal = 280.,
                Play(_) | Hold | Throw => {
                    if let Play(kind) = entry.kind {
                        d.fixed_play = Some(kind)
                    }
                    d.request(g, &mut particles.rng);
                }
                _ => {}
            }
        }
        Self {
            entry,
            dodo: d,
            play,
            fleet,
            ledges,
            particles,
        }
    }
    pub fn still(entry: Entry, full: bool) -> Stage {
        let mut scene = Self::new(entry);
        scene.advance(entry.still);
        scene.paint(full)
    }
    pub fn animate(entry: Entry) -> Self {
        let mut scene = Self::new(entry);
        if entry.kind == Throw {
            scene.advance(0.75)
        }
        scene
    }
    pub fn tick(&mut self, elapsed: f64) -> Stage {
        let dt = elapsed.clamp(0., 0.05);
        let slow = self.entry.kind == Throw && self.dodo.time > 1.3 && self.dodo.time < 1.73;
        self.advance(if slow { dt * 0.5 } else { dt });
        self.paint(true)
    }
    pub fn done(&self) -> bool {
        self.dodo.time >= self.entry.end
    }
    pub fn advance(&mut self, seconds: f64) {
        if !self.entry.encounter() {
            self.step(seconds);
        } else {
            let mut t = 0.;
            while t < seconds {
                self.step((seconds - t).min(1. / 60.));
                t += 1. / 60.;
            }
        }
    }
    fn step(&mut self, dt: f64) {
        let d = &mut self.dodo;
        if let Some(c) = self.fleet.cars.first_mut() {
            c.front += c.speed * dt;
            c.wheel_rot += c.speed * dt / 6.;
        } else if self.entry.kind == Ball {
            // 图鉴固定先目送、再回踢，分别让本次判定落在 0.25 两侧，不动桌面的随机流。
            self.particles.rng = Random::new(if d.time < 2.2 { 115000 } else { 1 });
            if self.play.stacks.is_empty() || (d.time >= 2.32 && self.play.stacks[0].lx < 130.) {
                self.play.stacks = vec![if d.time < 2.2 {
                    stack(1, 338., &[7.])
                } else {
                    stack(2, 338., &[9.])
                }];
            }
            let s = &mut self.play.stacks[0];
            if s.fall.is_none()
                && !d
                    .reaction
                    .as_ref()
                    .is_some_and(|r| matches!(&r.kind,ReactionKind::Ball(b) if b.hit))
            {
                let dx = -(if d.time < 2.32 { 108. } else { 82. }) * dt;
                s.roll_from = Some(s.lx);
                s.lx += dx;
                s.balls[0].angle += dx / s.balls[0].r;
            }
        }
        self.play.step(&self.ledges, dt, &mut self.particles);
        d.step(
            &mut self.ledges,
            &self.fleet,
            &mut self.play,
            &mut self.particles,
            dt,
            true,
            false,
        );
    }
    pub fn paint(&self, full: bool) -> Stage {
        let d = &self.dodo;
        let g = &self.ledges.ground;
        let mut actors = Actors::default();
        let k = self.entry.kind;
        let encounter = self.entry.encounter();
        let (size, center, baseline) = if encounter {
            actors.winter(&self.ledges, &self.play, d, d.time);
            actors
                .sprites
                .retain(|s| s.name != "shadow" && s.name != "inkHead");
            let (size, cx) = match k {
                Dodge => (149., 240.),
                Ball => (119., 251.),
                _ => (158., 286.),
            };
            (size, Point::new(cx, g.y), 0.86)
        } else {
            actors.companion(g, d);
            let size = if d.bird() {
                84.
            } else {
                match k {
                    Gesture(Idle::Snow) => 84.,
                    Gesture(_) => 76.,
                    Play(_) => 91.,
                    Walk(_) => 96.,
                    _ => 72.,
                }
            };
            let offset = match k {
                Play(_) => -8.,
                Walk(_) if full => d.lx - (64. + d.goal) / 2.,
                Throw => -6.,
                Stroll => 5. * (d.time - 1.),
                _ => 0.,
            };
            (
                size * if full { 1.2 } else { 1. },
                Point::new(d.x(g) - offset, d.y(g)),
                if full { 0.84 } else { 0.91 },
            )
        };
        let car = self.fleet.cars.first();
        Stage {
            id: self.entry.id,
            character: self.entry.character(),
            elapsed: d.time,
            actors,
            size,
            baseline,
            origin: center,
            foot: d.position(g),
            ink_scale: SCALE,
            dir: d.dir,
            encounter,
            car: car.map(|c| {
                [
                    c.world(g, 0., 0.),
                    c.world(g, 13.5, 28.),
                    c.world(g, 45., 28.),
                ]
            }),
            wheel: car.map_or(0., |c| c.wheel_rot),
        }
    }
}
