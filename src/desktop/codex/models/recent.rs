//! 最近对话只保留在本次运行中。切换时释放旧连接，不保存权限或待答请求。
use super::*;
use crate::folders::{Identity, hold_workspace};

const LIMIT: usize = 3;

pub(super) struct Chat {
    id: u64,
    preview: Value,
    choice: Option<Choice>,
    cwd: PathBuf,
    project: Option<Identity>,
    thread: Option<(String, bool)>,
    segments: HashMap<String, u64>,
    hidden: HashMap<String, HashSet<String>>,
    codex: Vec<Value>,
    conversation: Option<String>,
    ag: Vec<Value>,
    pi: Vec<Value>,
}

impl Router {
    pub(super) fn needs_new_chat(&self) -> bool {
        let cx = &self.codex;
        cx.project.is_some()
            || cx.legacy.is_some()
            || !cx.thread.is_empty()
            || cx.resume_target.is_some()
            || cx.recovery == Recovery::Blocked
            || cx.policy.mode != policy::Mode::Standard
            || self.ag.conversation.is_some()
            || !cx.messages.is_empty()
            || !self.ag.messages.is_empty()
            || !self.pi.messages.is_empty()
    }

    fn can_switch_chat(&self) -> bool {
        !self.busy()
            && !self.codex.busy
            && !self.codex.backlog
            && self.codex.checking_activity.is_none()
    }

    pub(in crate::desktop) fn leave_blocked_chat(&mut self) -> bool {
        if self.using_codex() && self.can_switch_chat() && self.codex.recovery == Recovery::Blocked {
            self.replace_chat(None, false);
            return true;
        }
        false
    }

    pub(in crate::desktop) fn quick_select(&mut self, v: &Value) {
        if self.can_switch_chat() {
            self.select(v, true);
        }
    }

    pub(in crate::desktop) fn quick_send(&mut self, v: &Value) -> bool {
        let Some(text) = nonempty(&v["text"])
            .map(str::trim)
            .filter(|s| s.len() <= 32000)
        else {
            return false;
        };
        if v["kind"] != "send"
            || !self.current_action(v)
            || !self.can_switch_chat()
            || !self.verified()
            || v.get("attachments").is_some()
            || v.get("collaborate").is_some()
            || (self.using_codex() && !self.codex.ready)
        {
            return false;
        }
        let token = nonempty(&v["token"]);
        if token.is_some() && self.snapshot(true, false)["accepted"].as_str() == token {
            return false;
        }
        if self.needs_new_chat() {
            self.replace_chat(None, false);
            if self.using_codex() {
                // 新目录使用独立的 app-server。等连接和选中的模型都核验完再提交一次。
                self.quick_draft = Some(Draft {
                    text: text.into(),
                    token: token.map(str::to_owned),
                });
                return true;
            }
        }
        self.codex.files.clear();
        self.command(
            &json!({"kind":"send","text":text,"token":token,
                "action":self.action(),"route":self.revision}),
            false,
        );
        true
    }

    pub(super) fn poll_quick_draft(&mut self) -> bool {
        if self.quick_draft.is_none() {
            return false;
        }
        let cx = &self.codex;
        if cx.pipe.is_none() || !cx.error.is_empty() {
            self.quick_draft = None;
            return true;
        }
        if !cx.ready || (self.choice.is_some() && cx.catalog.request.is_some()) {
            return false;
        }
        let draft = self.quick_draft.take().unwrap();
        if self.using_codex() && self.verified() && !self.needs_new_chat() && !self.busy() {
            self.codex.send_turn(draft.text, draft.token);
        } else {
            self.codex.error = "新对话或选中的模型不可用，消息未发送".into();
        }
        true
    }

    pub(in crate::desktop) fn cancel_quick_draft(&mut self, v: &Value) -> bool {
        if self.quick_draft.is_none() || v["kind"] != "stop" || !self.current_action(v) {
            return false;
        }
        self.quick_draft = None;
        self.codex.status = "已停止".into();
        self.codex.action += 1;
        true
    }

    fn preview(&self) -> Option<Value> {
        let user: String = self.latest_question()?.trim().chars().take(96).collect();
        let workspace = self
            .codex
            .project
            .as_ref()
            .and_then(|_| self.codex.cwd.file_name()?.to_str());
        Some(json!({"id":self.chat_id,"user":user,"workspace":workspace}))
    }

    pub(in crate::desktop) fn recent_turns(&self) -> Vec<Value> {
        self.preview()
            .into_iter()
            .chain(self.recent.iter().map(|chat| chat.preview.clone()))
            .take(LIMIT)
            .collect()
    }

    pub(super) fn exclude_recent_threads(&self, next: &mut Session) {
        next.previous_threads.extend(self.recent.iter().filter_map(|chat| {
            chat.thread.as_ref().map(|(id, _)| id.clone())
        }));
    }

    pub(super) fn remember_chat(&mut self) {
        let Some(preview) = self.preview() else { return };
        let cx = &mut self.codex;
        let thread = if !cx.thread.is_empty() && !cx.pending_new {
            Some((cx.thread.clone(), cx.has_delegate_tool))
        } else {
            cx.resume_target.clone()
        };
        self.recent.push_front(Chat {
            id: self.chat_id,
            preview,
            choice: self.choice.clone(),
            cwd: cx.cwd.clone(),
            project: cx.project.clone(),
            thread,
            segments: std::mem::take(&mut cx.turn_segments),
            hidden: std::mem::take(&mut cx.hidden),
            codex: std::mem::take(&mut cx.messages),
            conversation: self.ag.conversation.take(),
            ag: std::mem::take(&mut self.ag.messages),
            pi: std::mem::take(&mut self.pi.messages),
        });
        self.recent.truncate(LIMIT);
    }

    pub(in crate::desktop) fn open_recent(&mut self, v: &Value) -> bool {
        let Some(id) = v["id"].as_u64() else { return false };
        if !self.current_action(v) || !self.recent_turns().iter().any(|row| row["id"] == id) {
            return false;
        }
        if id == self.chat_id {
            return true;
        }
        if !self.can_switch_chat() {
            return false;
        }
        let Some(index) = self.recent.iter().position(|chat| chat.id == id) else {
            return false;
        };
        let chat = &self.recent[index];
        if let Some(expected) = &chat.project
            && !hold_workspace(&chat.cwd, self.config.parent().unwrap())
                .is_ok_and(|(actual, _)| actual == *expected)
        {
            self.warning = PROJECT_ERROR;
            return false;
        }
        let chat = self.recent.remove(index).unwrap();
        self.replace_chat(None, false);
        self.chat_id = chat.id;
        self.choice = chat.choice;
        let cx = &mut self.codex;
        cx.selection = self.choice.clone().filter(|c| c.provider == Provider::Codex);
        cx.cwd = chat.cwd;
        cx.project = chat.project;
        cx.resume_target = chat.thread;
        if cx.resume_target.is_some() {
            cx.recovery = Recovery::Normal;
            cx.pending_new = false;
        }
        cx.turn_segments = chat.segments;
        cx.hidden = chat.hidden;
        cx.messages = chat.codex;
        self.ag.project = cx.project.as_ref().map(|_| cx.cwd.clone());
        self.ag.conversation = chat.conversation;
        self.ag.messages = chat.ag;
        self.pi.messages = chat.pi;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn router() -> Router {
        Router::new(&std::env::temp_dir().join(format!(
            "xq-recent-{}-{:?}", std::process::id(), thread::current().id()
        )))
    }

    fn open(r: &Router, id: u64) -> Value {
        json!({"kind":"openRecent", "route":r.revision,"action":r.action(),"id":id})
    }

    fn pipe(r: &mut Router) -> (Receiver<Value>, Sender<Value>) {
        let (tx, out) = mpsc::channel();
        let (input, rx) = mpsc::channel();
        r.codex.pipe = Some(Pipe { child: None, tx, rx });
        (out, input)
    }

    #[test]
    fn quick_send_starts_a_clean_thread_every_time_and_never_forwards_old_history() {
        let mut r = router();
        r.codex.ready = true;
        r.codex.project = Some(serde_json::from_value(json!({"volume":1,"file":2})).unwrap());
        r.codex.thread = "existing".into();
        r.codex.messages.push(entry("user", "旧问题", 0));
        r.codex.policy.mode = policy::Mode::Full;
        r.ag.messages.push(entry("bot", "其他服务的回复", 1));
        r.ag.conversation = Some("old-ag".into());
        r.pi.messages.push(entry("user", "旧提问", 2));
        let (old, _in) = pipe(&mut r);
        let message = json!({"kind":"send","route":0,"action":0,"text":"新问题","token":"first"});
        for field in ["attachments", "collaborate", "action", "route"] {
            let mut rejected = message.clone();
            rejected[field] = json!(1);
            assert!(!r.quick_send(&rejected));
        }
        r.codex.busy = true;
        assert!(!r.quick_send(&message));
        r.codex.busy = false;
        assert!(r.quick_send(&message));
        assert!(old.try_recv().is_err());
        assert!(r.busy() && !r.quick_send(&message));
        assert!(r.codex.project.is_none() && r.ag.conversation.is_none());
        assert!(r.codex.messages.is_empty() && r.pi.messages.is_empty() && r.ag.messages.is_empty());
        assert_eq!(r.snapshot(true, false)["canStop"], true);
        assert_eq!(r.recent_turns()[0]["user"], "旧提问");
        let (out, _input) = pipe(&mut r);
        assert!(!r.poll_quick_draft());
        r.codex.connected();
        assert!(r.poll_quick_draft());
        assert!(!r.poll_quick_draft());
        assert_eq!(out.try_recv().unwrap()["method"], "account/rateLimits/read");
        let create = out.try_recv().unwrap();
        assert_eq!(create["method"], "thread/start");
        assert_eq!(create["params"]["sandbox"], "read-only");
        r.codex.handle(json!({"id":create["id"],"result":{"cwd":r.codex.cwd,
            "sandbox":{"type":"readOnly"},"approvalPolicy":"never",
            "thread":{"id":"fresh","status":{"type":"idle"}}}}));
        let turn = out.try_recv().unwrap();
        assert_eq!(turn["method"], "turn/start");
        assert_eq!(turn["params"]["threadId"], "fresh");
        assert_eq!(turn["params"]["input"], json!([{"type":"text","text":"新问题"}]));
        r.codex.handle(json!({"id":turn["id"],"result":{"turn":{"id":"t","status":"completed"}}}));
        assert_eq!(r.codex.accepted.as_deref(), Some("first"));
        assert_eq!(r.recent_turns()[0]["user"], "新问题");
        let mut next = json!({"kind":"send","route":r.revision,"action":r.action(),"text":"再问","token":"first"});
        assert!(!r.quick_send(&next));
        next["token"] = json!("second");
        assert!(r.quick_send(&next));
        assert!(r.codex.thread.is_empty() && r.quick_draft.is_some());
        assert!(out.try_recv().is_err());
    }

    #[test]
    fn cancelled_or_unverified_quick_drafts_cannot_send_after_reconnect() {
        for cancel in [true, false] {
            let mut r = router();
            let model = Model::codex(&json!({"model":"demo"})).unwrap();
            r.codex.catalog.items.push(model);
            r.choice = Some(Choice {
                provider: Provider::Codex,
                model: "demo".into(),
                effort: String::new(),
            });
            r.codex.selection = r.choice.clone();
            r.codex.ready = true;
            r.codex.thread = "old".into();
            assert!(r.quick_send(&json!({"kind":"send","route":0,"action":0,"text":"不要误发"})));
            let (out, _input) = pipe(&mut r);
            if cancel {
                r.command(&json!({"kind":"stop","route":r.revision,"action":r.action()}), false);
                assert!(!r.busy());
            }
            r.codex.ready = true;
            r.codex.list_models(None);
            let request = out.try_recv().unwrap();
            assert!(!r.poll_quick_draft());
            r.codex.handle(json!({"id":request["id"],"result":{"data":[{"model":"other"}]}}));
            r.poll_quick_draft();
            assert!(!r.busy() && r.quick_draft.is_none() && out.try_recv().is_err());
            assert_eq!(r.codex.error.is_empty(), cancel);
        }
    }

    #[test]
    fn failed_resume_stays_bound_to_the_selection_but_cannot_block_a_new_prompt() {
        let mut r = router();
        r.codex.thread = "chosen".into();
        r.codex.messages.push(entry("user", "保留的问题", 0));
        r.replace_chat(None, false);
        assert!(r.open_recent(&open(&r, 0)));
        let (out, _input) = pipe(&mut r);
        r.codex.connected();
        out.try_recv().unwrap();
        let request = out.try_recv().unwrap();
        r.codex.handle(json!({"id":request["id"],"error":{"message":"offline"}}));
        assert!(!r.codex.ready);
        assert_eq!(r.recent_turns()[0]["user"], "保留的问题");
        assert!(r.leave_blocked_chat());
        assert!(r.codex.resume_target.is_none() && r.codex.messages.is_empty());
        assert!(r.open_recent(&open(&r, 0)));
        assert_eq!(r.codex.resume_target.unwrap().0, "chosen");
    }

    #[test]
    fn recent_rechecks_the_project_before_switching() {
        let mut r = router();
        r.codex.project = Some(serde_json::from_value(json!({"volume":1,"file":2})).unwrap());
        r.codex.messages.push(entry("user", "旧项目", 0));
        r.replace_chat(None, false);
        r.codex.messages.push(entry("user", "当前对话", 1));
        assert!(!r.open_recent(&open(&r, 0)));
        assert_eq!(r.codex.messages[0]["text"], "当前对话");
        assert_eq!(r.snapshot(false, false)["error"], PROJECT_ERROR);
        assert_eq!(r.recent_turns().len(), 2);
    }

    #[test]
    fn recent_uses_stable_ids_and_rejects_stale_or_busy_switches() {
        let mut r = router();
        for i in 0..4 {
            r.pi.messages.push(entry("user", "同名", i));
            r.pi.messages.push(entry("bot", &format!("回答 {i}"), i));
            if i < 3 {
                r.replace_chat(None, false);
            }
        }
        let ids = |r: &Router| {
            r.recent_turns()
                .into_iter()
                .map(|v| v["id"].as_u64().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&r), [3, 2, 1]);
        assert!(!r.open_recent(&open(&r, 0)));
        let packet = open(&r, 1);
        r.codex.busy = true;
        assert!(!r.open_recent(&packet));
        assert!(r.open_recent(&open(&r, 3)));
        r.codex.busy = false;
        assert!(r.open_recent(&packet));
        assert_eq!(ids(&r), [1, 3, 2]);
        assert!(!r.open_recent(&packet));
        assert_eq!(r.pi.messages[1]["text"], "回答 1");
        assert!(r.open_recent(&open(&r, 2)));
        assert_eq!(r.pi.messages[1]["text"], "回答 2");
        assert_eq!(ids(&r), [2, 1, 3]);
    }

    #[test]
    fn recent_resumes_the_selected_thread_and_continues_without_resending_the_preview() {
        let mut r = router();
        let cwd = r.codex.cwd.clone();
        r.codex.thread = "chosen".into();
        r.codex.has_delegate_tool = true;
        r.codex.messages.push(entry("user", "问题", 0));
        r.codex.policy.mode = policy::Mode::Full;
        r.replace_chat(None, false);
        r.codex.messages.push(entry("user", "另一个对话", 1));
        assert!(r.open_recent(&open(&r, 0)));
        assert_eq!(r.codex.cwd, cwd);
        assert!(r.codex.policy.mode == policy::Mode::Standard);
        let (out, _input) = pipe(&mut r);
        r.codex.connected();
        assert_eq!(out.try_recv().unwrap()["method"], "account/rateLimits/read");
        let resume = out.try_recv().unwrap();
        assert_eq!(resume["method"], "thread/resume");
        assert_eq!(resume["params"]["threadId"], "chosen");
        assert_eq!(resume["params"]["sandbox"], "read-only");
        assert!(out.try_recv().is_err());
        r.codex.handle(json!({"id":resume["id"],"result":{
            "cwd":cwd,"sandbox":{"type":"readOnly"},"approvalPolicy":"never",
            "thread":{"id":"chosen","status":{"type":"idle"},"turns":[{"id":"t","status":"completed",
                "items":[{"type":"userMessage","content":[{"text":"问题"}]}]}]}
        }}));
        assert!(r.codex.ready && r.codex.has_delegate_tool);
        assert_eq!(r.codex.messages.len(), 1);
        r.command(&json!({"kind":"send","route":r.revision,"action":r.action(),"text":"追问"}), false);
        let turn = out.try_recv().unwrap();
        assert_eq!(turn["method"], "turn/start");
        assert_eq!(turn["params"]["threadId"], "chosen");
        assert_eq!(turn["params"]["input"][0]["text"], "追问");
    }

    #[test]
    fn recent_restores_provider_and_only_its_own_history() {
        let mut r = router();
        r.choice = Some(Choice {
            provider: Provider::Antigravity,
            model: "demo".into(),
            effort: String::new(),
        });
        r.ag.conversation = Some("agy-1".into());
        r.ag.messages.push(entry("user", "旧问题", 0));
        r.replace_chat(None, false);
        r.choice = None;
        r.pi.messages.push(entry("user", "另一个问题", 1));
        assert!(r.open_recent(&open(&r, 0)));
        assert!(r.using_ag());
        assert_eq!(r.ag.conversation.as_deref(), Some("agy-1"));
        assert!(r.pi.messages.is_empty() && r.ag.handoff.is_none());
        assert_eq!(r.ag.messages[0]["text"], "旧问题");
    }
}
