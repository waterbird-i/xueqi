//! One approved consultation per pipe. Nothing here reads or writes a resume pointer.
use super::*;

type Reply = Result<String, &'static str>;
const FAILED: &str = "Codex 协作连接失败";
const POLICY: &str = "Codex 未确认无工具、只读的临时会话，已取消协作";
const MISMATCH: &str = "Codex 协作会话或轮次不匹配";

pub(super) struct CodexWorker {
    pipe: Pipe,
    cwd: PathBuf,
    choice: Choice,
    text: String,
    expected: u64,
    thread: String,
    turn: String,
    early: VecDeque<Value>,
    answer: Option<String>,
}

fn readonly(sandbox: &Value) -> bool {
    sandbox["type"] == "readOnly" && sandbox["networkAccess"] == false
}

impl CodexWorker {
    pub(super) fn start(root: &Path, choice: &Choice, text: &str) -> Result<Self, &'static str> {
        let cwd = root.join("codex-consult");
        std::fs::create_dir_all(&cwd).map_err(|_| "无法创建 Codex 协作目录")?;
        let pipe = Pipe::spawn(&cwd).map_err(|_| FAILED)?;
        Self::connect(pipe, cwd, choice, text)
    }

    fn connect(
        pipe: Pipe,
        cwd: PathBuf,
        choice: &Choice,
        text: &str,
    ) -> Result<Self, &'static str> {
        let worker = Self {
            pipe,
            cwd,
            choice: choice.clone(),
            text: text.into(),
            expected: 1,
            thread: String::new(),
            turn: String::new(),
            early: VecDeque::new(),
            answer: None,
        };
        worker.send(json!({"id":1,"method":"initialize","params":{
            "clientInfo":{"name":"xueqi","title":"雪栖","version":env!("CARGO_PKG_VERSION")},
            "capabilities":{"experimentalApi":true}
        }}))?;
        Ok(worker)
    }

    fn send(&self, v: Value) -> Result<(), &'static str> {
        self.pipe.tx.send(v).map_err(|_| FAILED)
    }

    fn response(&mut self, v: &Value) -> Result<(), &'static str> {
        let r = &v["result"];
        if v["id"] != self.expected || r.is_null() || !v["error"].is_null() {
            return Err(FAILED);
        }
        match self.expected {
            1 => {
                self.send(json!({"method":"initialized"}))?;
                self.send(json!({"id":2,"method":"thread/start","params":{
                    "cwd":self.cwd,"model":self.choice.model,"allowProviderModelFallback":false,
                    "ephemeral":true,"isolatedDynamicTools":true,"dynamicTools":[],
                    "environments":[],"approvalPolicy":"never","sandbox":"read-only",
                    "baseInstructions":"You are a text-only assistant answering one independent request. Rely only on the supplied text.",
                    "developerInstructions":"Do not call tools or delegate. Return a concise final answer in the user's language."
                }}))?;
            }
            2 => {
                let t = &r["thread"];
                if r["isolatedDynamicTools"] != true
                    || t["ephemeral"] != true
                    || !readonly(&r["sandbox"])
                    || r["approvalPolicy"] != "never"
                    || r["model"] != self.choice.model
                    || t["status"]["type"] != "idle"
                    || t["canAcceptDirectInput"] == false
                    || [&r["cwd"], &t["cwd"]]
                        .iter()
                        .any(|d| d.as_str().is_none_or(|s| Path::new(s) != self.cwd))
                {
                    return Err(POLICY);
                }
                self.thread = nonempty(&t["id"]).ok_or(MISMATCH)?.into();
                let mut params = json!({"threadId":self.thread,"cwd":self.cwd,"environments":[],
                    "approvalPolicy":"never","sandboxPolicy":{"type":"readOnly","networkAccess":false},
                    "model":self.choice.model,"input":[{"type":"text","text":self.text}]});
                if !self.choice.effort.is_empty() {
                    params["effort"] = json!(self.choice.effort);
                }
                self.send(json!({"id":3,"method":"turn/start","params":params}))?;
            }
            3 => self.turn = nonempty(&r["turn"]["id"]).ok_or(MISMATCH)?.into(),
            _ => return Err(MISMATCH),
        }
        self.expected += 1;
        Ok(())
    }

    fn message(&mut self, item: &Value, completed: bool) -> Result<(), &'static str> {
        if item["type"] != "agentMessage" {
            return Ok(());
        }
        if Session::restricted(item) {
            return Err("Codex 限制了此回复的显示，未转发");
        }
        if completed && (item["phase"].is_null() || item["phase"] == "final_answer") {
            self.answer = nonempty(&item["text"]).map(str::to_owned);
        }
        Ok(())
    }

    fn handle(&mut self, v: Value) -> Result<Option<String>, &'static str> {
        let Some(method) = v["method"].as_str() else {
            self.response(&v)?;
            return Ok(None);
        };
        // A tool or permission request is unexpected in an isolated text-only session.
        if !v["id"].is_null() {
            return Err(POLICY);
        }
        let p = &v["params"];
        if method == "thread/settings/updated" {
            let s = &p["threadSettings"];
            if !readonly(&s["sandboxPolicy"])
                || s["approvalPolicy"] != "never"
                || s["model"] != self.choice.model
                || s["cwd"].as_str().is_none_or(|d| Path::new(d) != self.cwd)
            {
                return Err(POLICY);
            }
        }
        if !matches!(
            method,
            "item/started" | "item/completed" | "turn/completed" | "error"
        ) {
            return Ok(None);
        }
        if self.thread.is_empty() || p["threadId"] != self.thread {
            return Err(MISMATCH);
        }
        if self.turn.is_empty() {
            if self.early.len() >= 64 {
                return Err(MISMATCH);
            }
            self.early.push_back(v);
            return Ok(None);
        }
        let turn = &p["turn"];
        let id = if method == "turn/completed" {
            &turn["id"]
        } else {
            &p["turnId"]
        };
        if *id != self.turn {
            return Err(MISMATCH);
        }
        match method {
            "item/started" | "item/completed" => {
                self.message(&p["item"], method == "item/completed")?
            }
            "error" if p["willRetry"] != true => return Err(FAILED),
            "turn/completed" => {
                if turn["status"] != "completed" {
                    return Err("Codex 协作未完成");
                }
                let full = turn["itemsView"] == "full";
                if full {
                    self.answer = None;
                }
                for item in turn["items"].as_array().into_iter().flatten() {
                    self.message(item, full)?;
                }
                return self
                    .answer
                    .take()
                    .map(Some)
                    .ok_or("Codex 未返回有效的最终回复");
            }
            _ => {}
        }
        Ok(None)
    }

    pub(super) fn poll(&mut self) -> Option<Reply> {
        for _ in 0..100 {
            let event = if !self.turn.is_empty() && !self.early.is_empty() {
                self.early.pop_front().unwrap()
            } else {
                match self.pipe.rx.try_recv() {
                    Ok(v) => v,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(_) => return Some(Err(FAILED)),
                }
            };
            if let Some(result) = self.handle(event).transpose() {
                return Some(result);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (CodexWorker, Sender<Value>, Receiver<Value>, Value) {
        let (input, rx) = mpsc::channel();
        let (tx, output) = mpsc::channel();
        let pipe = Pipe {
            child: None,
            rx,
            tx,
        };
        let choice = Choice {
            provider: Provider::Codex,
            model: "sample".into(),
            effort: "low".into(),
        };
        let mut worker =
            CodexWorker::connect(pipe, "isolated".into(), &choice, "approved").unwrap();
        assert_eq!(output.try_recv().unwrap()["method"], "initialize");
        input.send(json!({"id":1,"result":{}})).unwrap();
        assert!(worker.poll().is_none());
        assert_eq!(output.try_recv().unwrap()["method"], "initialized");
        let req = output.try_recv().unwrap();
        assert_eq!(req["method"], "thread/start");
        let p = &req["params"];
        assert!(p["ephemeral"] == true && p["isolatedDynamicTools"] == true);
        assert_eq!(p["dynamicTools"], json!([]));
        // Codex rejects isolated sessions without both instruction channels.
        assert!(nonempty(&p["baseInstructions"]).is_some());
        assert!(nonempty(&p["developerInstructions"]).is_some());
        assert!(!req.to_string().contains("approved"));
        let ready = json!({"id":2,"result":{"cwd":"isolated","isolatedDynamicTools":true,
            "model":"sample","approvalPolicy":"never","sandbox":{"type":"readOnly","networkAccess":false},
            "thread":{"id":"T","ephemeral":true,"cwd":"isolated","status":{"type":"idle"}}}});
        (worker, input, output, ready)
    }

    #[test]
    fn require_isolation_before_sending_consultation() {
        for field in [
            "isolatedDynamicTools",
            "model",
            "cwd",
            "approvalPolicy",
            "sandbox",
        ] {
            let (mut w, input, output, mut r) = setup();
            r["result"][field] = Value::Null;
            input.send(r).unwrap();
            assert_eq!(w.poll(), Some(Err(POLICY)));
            assert!(output.try_recv().is_err());
        }
    }

    #[test]
    fn no_tool_requests_or_relaxed_permissions() {
        for event in [
            json!({"id":5,"method":"item/tool/call","params":{"threadId":"T","turnId":"U"}}),
            json!({"method":"thread/settings/updated","params":{"threadId":"T","threadSettings":{
                "model":"sample","cwd":"isolated","approvalPolicy":"never",
                "sandboxPolicy":{"type":"readOnly","networkAccess":true}}}}),
        ] {
            let (mut w, input, output, r) = setup();
            input.send(r).unwrap();
            input
                .send(json!({"id":3,"result":{"turn":{"id":"U"}}}))
                .unwrap();
            input.send(event).unwrap();
            assert_eq!(w.poll(), Some(Err(POLICY)));
            assert_eq!(output.try_recv().unwrap()["method"], "turn/start");
            assert!(output.try_recv().is_err());
        }
    }

    #[test]
    fn forward_final_only_after_matching_ack_and_success() {
        for (turn, hidden, expected) in [
            ("other", false, Err(MISMATCH)),
            ("U", true, Err("Codex 限制了此回复的显示，未转发")),
            ("U", false, Ok("final".into())),
        ] {
            let (mut w, input, output, r) = setup();
            input.send(r).unwrap();
            assert!(w.poll().is_none());
            let req = output.try_recv().unwrap();
            assert_eq!(req["method"], "turn/start");
            assert_eq!(req["params"]["input"][0]["text"], "approved");
            assert_eq!(req["params"]["effort"], "low");
            input
                .send(
                    json!({"method":"item/completed","params":{"threadId":"T","turnId":"U",
                "item":{"type":"agentMessage","phase":"commentary","text":"draft"}}}),
                )
                .unwrap();
            let mut item = json!({"type":"agentMessage","phase":"final_answer","text":"final"});
            if hidden {
                item["moderation"] = json!({"display":{"mode":"hide"}});
            }
            input
                .send(
                    json!({"method":"turn/completed","params":{"threadId":"T","turn":{
                "id":turn,"status":"completed","itemsView":"full","items":[item]}}}),
                )
                .unwrap();
            assert!(w.poll().is_none());
            input
                .send(json!({"id":3,"result":{"turn":{"id":"U"}}}))
                .unwrap();
            assert_eq!(w.poll(), Some(expected));
            drop(w);
            assert!(input.send(Value::Null).is_err());
        }
    }
}
