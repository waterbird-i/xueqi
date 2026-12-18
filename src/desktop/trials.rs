//! 首次命中与连续拖动验收。只在隔离、虚构窗口和本进程底窗同时存在时使用。
//! 每项最多发出一次按下。送达失败、目标未出现、窗口撤回也保留原始记录。
use super::*;
use crate::{
    hit::DODO,
    lab::{Attempt, roll_sample, time_ms},
};

impl Desktop {
    fn test_underlay(&mut self, p: Point) {
        let Some(m) = self
            .displays
            .iter()
            .find(|d| d.monitor.primary)
            .map(|d| d.monitor)
        else {
            return;
        };
        let r = Rect::new(p.x - 54., p.y - 68., 108., 136.).intersect(m.bounds);
        if r.valid() {
            self.native.underlay(r);
        }
    }
    pub(super) fn begin_attempt(&mut self, op: &Value) -> io::Result<()> {
        let id = op["id"].as_u64().ok_or(io::ErrorKind::InvalidData)?;
        let dodo = match op["name"].as_str() {
            Some("dodo") => true,
            Some("ball") => false,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        if self
            .lab
            .as_ref()
            .is_none_or(|l| !l.plan.fixed_desktop || l.attempt.is_some())
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let s = self
            .surfaces
            .values_mut()
            .find(|s| s.display.monitor.primary)
            .ok_or(io::ErrorKind::NotFound)?;
        let m = s.display.monitor;
        let scene = &mut s.scene;
        let foot = scene.dodo.position(&scene.ledges.ground);
        let crowded = op["crowded"] == true;
        let (local, evidence, intended) = if dodo {
            (Point::new(foot.x, foot.y - 26.), None, Some(DODO))
        } else {
            // 保留原始同带 184 DIP 重放，同时另测三条分离雪带的首次命中。两者独立计数。
            let margin = if crowded {
                184.
            } else {
                100. + 155. * ((id.saturating_sub(1) / 2) % 3) as f64
            };
            let (goal, snow) = roll_sample(scene, margin);
            let intended = snow["ball"]["id"].as_u64();
            (goal, Some(snow), intended)
        };
        let p = Point::new(
            m.bounds.x + local.x * m.ratio(),
            m.bounds.y + local.y * m.ratio(),
        );
        self.test_underlay(p);
        let stable_ms = op["stableMs"].as_f64().unwrap_or_default().clamp(0., 500.);
        self.probe_pointer = Some(p);
        let l = self.lab.as_mut().unwrap();
        l.pointer = Some(p);
        l.input_seq += 1;
        l.attempt = Some(Attempt {
            id,
            dodo,
            origin: p,
            stable_ms,
            armed: None,
            sent: None,
            retries: 0,
            intended,
            crowded,
            sampled: 0,
        });
        self.report(
            "attempt",
            json!({"id":id,"dodo":dodo,"stableMs":stable_ms,"local":local,"snow":evidence,
                "intended":intended,"crowded":crowded}),
        );
        Ok(())
    }
    pub(super) fn attempt_press(&mut self, screen: u64, began: f64, offered: Option<u64>) {
        let now = self.now();
        let Some(l) = self.lab.as_mut() else { return };
        let Some(a) = &mut l.attempt else { return };
        if a.sent.is_some() {
            return;
        }
        let Some(lease) = self
            .gate
            .lease
            .filter(|s| s.key.owner.screen == screen && (s.key.id == DODO) == a.dodo)
        else {
            if a.armed.take().is_some() {
                a.retries += 1;
            }
            if offered.is_some_and(|id| (id == DODO) == a.dodo) && a.stable_ms == 0. {
                a.sent = Some(0);
                let id = a.id;
                self.report(
                    "pressRejected",
                    json!({"id":id,"screen":screen,"offered":offered,"armMs":(now-began)*1000.}),
                );
            }
            return;
        };
        if a.intended != Some(lease.key.id) || !lease.rect.contains(a.origin) {
            a.sent = Some(0);
            let id = a.id;
            let intended = a.intended;
            self.report(
                "pressRejected",
                json!({"id":id,"screen":screen,"reason":"pointer-left-original-target",
                    "intended":intended,"offered":lease.key.id,"rect":lease.rect}),
            );
            return;
        }
        if a.armed.is_none_or(|(token, _)| token != lease.key.token) {
            if a.armed.is_some() {
                a.retries += 1;
            }
            a.armed = Some((lease.key.token, now));
        }
        let stable = (now - a.armed.unwrap().1) * 1000.;
        if stable < a.stable_ms {
            return;
        }
        // 不论是否成功，发送之前就消费本次机会。禁止在失败后重新点击。
        a.sent = Some(lease.key.token);
        let id = a.id;
        let revoked = a.retries;
        let p = a.origin;
        l.input_seq += 1;
        let input = l.input_seq;
        let wall = time_ms();
        let sent = self.origin.elapsed().as_secs_f64();
        let target = self.native.probe(1, p);
        self.lab.as_mut().unwrap().left_pressed = target == 1;
        let elapsed = (self.now() - sent) * 1000.;
        self.report(
            "press",
            json!({"id":id,"input":input,"token":lease.key.token,"target":target,"rect":lease.rect,
            "targetId":lease.key.id,"revoked":revoked,"sent":sent,"sentWall":wall,
            "armMs":(now-began)*1000.,"stableMs":stable,"callMs":elapsed}),
        );
    }
    pub(super) fn attempt_action(&mut self, op: &str, data: &Value) {
        let Some(l) = &mut self.lab else { return };
        let Some(a) = l.attempt.as_ref() else { return };
        let id = a.id;
        let token = a.sent;
        let origin = a.origin;
        let matches = self
            .gate
            .lease
            .is_some_and(|g| Some(g.key.token) == token && g.since.is_some());
        if matches!(op, "release" | "finish") {
            l.left_pressed = false;
        }
        if op == "finish" {
            let hits = self.native.probe(9, origin);
            let revoked = a.retries;
            let held = self.gate.down();
            self.native.probe(8, origin);
            l.attempt = None;
            l.pointer = None;
            self.probe_pointer = None;
            self.report(
                "attemptEnd",
                json!({"id":id,"token":token,"revoked":revoked,"held":held,"clicks":hits}),
            );
            self.clear_hit();
            return;
        }
        let p = if op == "move" {
            Point::new(
                origin.x + data["dx"].as_f64().unwrap_or_default(),
                origin.y + data["dy"].as_f64().unwrap_or_default(),
            )
        } else {
            self.probe_pointer.unwrap_or(origin)
        };
        self.probe_pointer = Some(p);
        l.pointer = Some(p);
        l.input_seq += 1;
        let input = l.input_seq;
        if data["bottom"] == true {
            self.test_underlay(p);
        }
        let wall = time_ms();
        let sent = self.now();
        let owner = matches.then(|| self.native.probe(if op == "release" { 3 } else { 2 }, p));
        let elapsed = (self.now() - sent) * 1000.;
        let next = if op == "release" && data["click"] != false {
            Some(self.native.probe(12, p))
        } else {
            None
        };
        let under = next.map(|_| self.native.probe(9, p));
        let active = next.map(|_| self.native.probe(11, p));
        if op == "release" {
            self.native.probe(8, p);
        }
        self.report(
            op,
            json!({"id":id,"token":token,"input":input,"sent":sent,"sentWall":wall,
            "owner":owner,"matched":matches,"callMs":elapsed,"next":next,"clicks":under,"hitActive":active}),
        );
    }
}
