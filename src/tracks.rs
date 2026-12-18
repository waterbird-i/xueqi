//! 脚印使用雪面的局部坐标。只随积雪或新脚步变化，不单独请求动画帧。
use crate::{
    companion::{Companion, reaction::ReactionKind},
    snow::{GROUND, Ledges},
};
use std::collections::VecDeque;

const LIMIT: usize = 40;
#[derive(Clone, Debug)]
pub struct Print {
    pub roof: u64,
    pub x: f64,
    pub side: f64,
    pub alpha: f64,
    depth: f64,
    dock: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Tracks {
    pub prints: VecDeque<Print>,
    last: Option<(u64, f64)>,
    alternate: bool,
}
impl Tracks {
    pub fn update(&mut self, l: &Ledges, d: &Companion, swept: &[(u64, f64)]) {
        self.prints.retain_mut(|p| {
            let Some(r) = l.roof(p.roof) else {
                return false;
            };
            let h = r.height(p.x);
            let lane = r.span(p.x);
            if h < 0.5
                || lane.on_dock != p.dock
                || h < p.depth - 0.65
                || lane
                    .plow
                    .is_some_and(|w| w.active && (w.front - p.x) * (w.rear - p.x) <= 0.)
                || swept
                    .iter()
                    .any(|&(id, x)| id == p.roof && (p.x - x).abs() < 15.)
            {
                return false;
            }
            p.alpha -= (h - p.depth).max(0.) / 3.;
            p.depth = h;
            p.alpha > 0.
        });
        let walking = d.walking || d.reaction.as_ref().is_some_and(|r| {
            matches!(&r.kind, ReactionKind::Celebrate(a) if a.arrived < 0. && a.walk.elapsed > 0.)
        });
        if !d.visible
            || !walking
            || d.jump.is_some()
            || d.events.grab.is_some()
            || d.events.air.is_some()
            || d.walk.is_some_and(|w| w.kind == 2)
        {
            self.last = None;
            return;
        }
        let roof = d.events.perch.map_or(GROUND, |p| p.roof);
        let Some(r) = l.roof(roof) else { return };
        let x = d.x(&l.ground) - r.x;
        let h = r.height(x);
        if h < 0.5
            || self
                .last
                .is_some_and(|(id, prev)| id == roof && (x - prev).abs() < 10.)
        {
            return;
        }
        self.last = Some((roof, x));
        self.alternate = !self.alternate;
        if self.prints.len() == LIMIT {
            self.prints.pop_front();
        }
        self.prints.push_back(Print {
            roof,
            x,
            depth: h,
            dock: r.span(x).on_dock,
            side: if self.alternate { 1. } else { -1. },
            alpha: 1.,
        });
        for (i, p) in self.prints.iter_mut().rev().enumerate().skip(32) {
            p.alpha = p.alpha.min((LIMIT - i) as f64 / 9.);
        }
    }
}
