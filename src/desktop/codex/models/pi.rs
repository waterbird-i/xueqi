//! Pi 的每次请求使用独立的内存会话。只在用户发送时带入有限的可见问答。
use super::*;
type Result<T> = std::result::Result<T, &'static str>;
const MISSING: &str = "未找到 Pi CLI，请检查安装位置和启动环境";
const FAILED: &str = "Pi 未完成请求，请检查 CLI 版本、登录和模型权限";
const FLAGS: &[&str] = &[
    "--mode",
    "rpc",
    "--no-session",
    "--no-approve",
    "--no-tools",
    "--no-extensions",
    "--no-skills",
    "--no-prompt-templates",
    "--no-context-files",
    "--no-mcp",
];

#[cfg(target_os = "macos")]
fn command(dir: &Path) -> Option<Command> {
    let mut exe = mac_cli::executable("pi", dir);
    // Finder 不加载 nvm 初始化脚本，只在已安装的 Node 目录内找配套入口。
    if exe.is_none() {
        let node = PathBuf::from(std::env::var_os("HOME")?).join(".nvm/versions/node");
        let mut versions = std::fs::read_dir(node)
            .ok()?
            .flatten()
            .map(|v| v.path())
            .collect::<Vec<_>>();
        versions.sort_by_cached_key(|v| {
            v.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .trim_start_matches('v')
                .split('.')
                .filter_map(|n| n.parse::<u32>().ok())
                .collect::<Vec<_>>()
        });
        exe = versions
            .iter()
            .rev()
            .find_map(|v| mac_cli::from_dir(&v.join("bin"), "pi", dir));
    }
    let exe = exe?;
    if exe.extension().is_some_and(|ext| ext == "js")
        && let Some(prefix) = exe
            .ancestors()
            .find(|p| p.ends_with("lib/node_modules"))
            .and_then(|p| p.parent()?.parent())
        && let Some(node) = mac_cli::from_dir(&prefix.join("bin"), "node", dir)
    {
        let mut cmd = cli_command(&node, dir);
        cmd.arg(exe);
        return Some(cmd);
    }
    Some(cli_command(&exe, dir))
}
#[cfg(windows)]
fn command(dir: &Path) -> Option<Command> {
    let dirs: Vec<_> = std::env::split_paths(&std::env::var_os("PATH")?)
        .chain(std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("npm")))
        .filter(|p| p.is_absolute() && !p.starts_with(dir))
        .collect();
    for bin in &dirs {
        let exe = bin.join("pi.exe");
        if exe.is_file() {
            return Some(cli_command(&exe, dir));
        }
        let script = bin
            .join("node_modules")
            .join("@earendil-works/pi-coding-agent/dist/bundle/cli.js");
        if script.is_file() {
            let node = dirs
                .iter()
                .map(|p| p.join("node.exe"))
                .find(|p| p.is_file())?;
            let mut cmd = cli_command(&node, dir);
            cmd.arg(script);
            return Some(cmd);
        }
    }
    None
}

fn launch(dir: &Path, model: Option<&str>, effort: &str) -> Result<Pipe> {
    if !dir.is_dir() {
        return Err("Pi 工作目录不可用");
    }
    let mut cmd = command(dir).ok_or(MISSING)?;
    cmd.args(FLAGS);
    if let Some(key) = model {
        let (provider, id) = key
            .split_once('/')
            .filter(|(p, m)| identifier(p) && identifier(m))
            .ok_or("Pi 模型标识无效")?;
        cmd.args(["--provider", provider, "--model", id]);
        if !effort.is_empty() {
            cmd.args(["--thinking", effort]);
        }
    }
    let child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| MISSING)?;
    Pipe::from_child(child).map_err(|_| FAILED)
}

fn key(model: &Value) -> Option<String> {
    let provider = nonempty(&model["provider"]).filter(|v| identifier(v) && !v.contains('/'))?;
    let id = nonempty(&model["id"]).filter(|v| identifier(v))?;
    let key = format!("{provider}/{id}");
    identifier(&key).then_some(key)
}
fn models(data: &Value, active: &str) -> Vec<Model> {
    let mut seen = HashSet::new();
    data["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = key(m)?;
            if !seen.insert(id.clone()) {
                return None;
            }
            let name = nonempty(&m["name"])
                .filter(|s| caption(s))
                .unwrap_or(m["id"].as_str()?);
            Some(Model {
                name: format!("{} · {name}", m["provider"].as_str()?),
                preferred: id == active,
                id,
                efforts: vec![],
                default: String::new(),
                variants: HashMap::new(),
            })
        })
        .take(500)
        .collect()
}
fn request(pipe: &Pipe, command: &str) -> Result<()> {
    pipe.tx
        .send(json!({"type":command,"id":command}))
        .map_err(|_| FAILED)
}

struct Probe {
    pipe: Pipe,
    since: Instant,
    only: Option<String>,
    state: Option<Value>,
    list: Option<Value>,
    levels: Option<Value>,
}
impl Probe {
    fn poll(&mut self) -> Result<bool> {
        if self.since.elapsed().as_secs() >= 20 {
            return Err("Pi 模型读取超时，请刷新重试");
        }
        for _ in 0..32 {
            let v = match self.pipe.rx.try_recv() {
                Ok(v) if !v.is_null() => v,
                Err(mpsc::TryRecvError::Empty) => break,
                _ => return Err(FAILED),
            };
            if v["type"] != "response" || v["id"] != v["command"] {
                continue;
            }
            if v["success"] != true {
                return Err(FAILED);
            }
            match v["command"].as_str() {
                Some("get_state") => self.state = Some(v["data"].clone()),
                Some("get_available_models") => self.list = Some(v["data"].clone()),
                Some("get_available_thinking_levels") => {
                    self.levels = Some(v["data"]["levels"].clone())
                }
                _ => {}
            }
        }
        Ok(self.state.is_some()
            && self.levels.is_some()
            && (self.only.is_some() || self.list.is_some()))
    }
}

pub(super) struct Run {
    pipe: Pipe,
    choice: Choice,
    prompt: Option<String>,
    started: Instant,
    answer: Option<String>,
    accepted: bool,
    settled: bool,
    tokens: Option<u64>,
}
impl Run {
    pub(super) fn start(dir: &Path, c: &Choice, text: &str) -> Result<Self> {
        let pipe = launch(dir, Some(&c.model), &c.effort)?;
        Self::connect(pipe, c, text)
    }
    fn connect(pipe: Pipe, c: &Choice, text: &str) -> Result<Self> {
        request(&pipe, "get_state")?;
        Ok(Self {
            pipe,
            choice: c.clone(),
            prompt: Some(text.to_owned()),
            started: Instant::now(),
            answer: None,
            accepted: false,
            settled: false,
            tokens: None,
        })
    }
    fn event(&mut self, v: Value) -> Result<()> {
        match v["type"].as_str() {
            Some("response") if v["command"] == "get_state" && v["id"] == "get_state" => {
                let state = &v["data"];
                if v["success"] != true
                    || key(&state["model"]).as_ref() != Some(&self.choice.model)
                    || (!self.choice.effort.is_empty()
                        && state["thinkingLevel"] != self.choice.effort)
                    || state["isStreaming"] != false
                    || state["messageCount"] != 0
                {
                    return Err("Pi 未确认所选模型或独立会话，请刷新后重试");
                }
                let prompt = self.prompt.take().ok_or(FAILED)?;
                self.pipe
                    .tx
                    .send(json!({"id":"turn","type":"prompt","message":prompt}))
                    .map_err(|_| FAILED)?;
            }
            Some("response") if v["id"] == "turn" && v["command"] == "prompt" => {
                if self.prompt.is_some()
                    || v["success"] != true
                    || v["data"]["disposition"] != "started"
                {
                    return Err(FAILED);
                }
                self.accepted = true;
            }
            Some("message_end") if v["message"]["role"] == "assistant" && self.prompt.is_none() => {
                let m = &v["message"];
                self.tokens = m["usage"]["totalTokens"].as_u64();
                self.answer = None;
                if m["stopReason"] == "stop" || m["stopReason"] == "length" {
                    let text = m["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|b| b["type"] == "text")
                        .filter_map(|b| nonempty(&b["text"]))
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !text.is_empty() && text.len() <= 1024 * 1024 {
                        self.answer = Some(text)
                    }
                }
            }
            Some("agent_settled") if self.prompt.is_none() => {
                if v["aborted"] != false {
                    return Err(FAILED);
                }
                self.settled = true;
            }
            Some("tool_execution_start") => return Err("Pi 工具隔离未生效，已停止"),
            _ => {}
        }
        Ok(())
    }
    pub(super) fn poll(&mut self) -> Option<Result<String>> {
        if self.started.elapsed().as_secs() >= 600 {
            return Some(Err("Pi 响应超时"));
        }
        for _ in 0..128 {
            let event = match self.pipe.rx.try_recv() {
                Ok(v) if !v.is_null() => v,
                Err(mpsc::TryRecvError::Empty) => break,
                _ => return Some(Err(FAILED)),
            };
            if let Err(e) = self.event(event) {
                return Some(Err(e));
            }
            if self.accepted && self.settled {
                return Some(self.answer.take().ok_or(FAILED));
            }
        }
        None
    }
}

// 只核对产生本轮用量的提供商。认证结果不进入页面、模型目录或持久化配置。
struct AuthCheck {
    pipe: Pipe,
    provider: String,
    segment: u64,
    since: Instant,
}
impl AuthCheck {
    fn start(dir: &Path, model: &str, segment: u64) -> Option<Self> {
        let (provider, _) = model.split_once('/')?;
        if !identifier(provider) {
            return None;
        }
        let child = command(dir)?
            .args([
                "auth", "check", "--provider", provider, "--json", "--no-refresh",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        Some(Self {
            pipe: Pipe::from_child(child).ok()?,
            provider: provider.into(),
            segment,
            since: Instant::now(),
        })
    }
    fn poll(&mut self, segment: u64) -> Option<bool> {
        if segment != self.segment || self.since.elapsed().as_secs() >= 5 {
            return Some(false);
        }
        if let Some(child) = &mut self.pipe.child {
            match child.try_wait() {
                Ok(None) => return None,
                Ok(Some(status)) if status.success() => {}
                _ => return Some(false),
            }
        }
        match self.pipe.rx.try_recv() {
            Ok(v) => Some(
                v["status"] == "ready"
                    && v["provider"] == self.provider
                    && v["authType"] == "oauth",
            ),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(false),
        }
    }
}

impl Router {
    pub(in crate::desktop) fn pi_hover_tokens(&self) -> Option<u64> {
        self.pi
            .tokens
            .filter(|_| self.using_pi() && self.pi.oauth_segment == Some(self.pi.segment))
    }
}

pub(super) struct Pi {
    dir: PathBuf,
    pub(super) catalog: Catalog,
    probe: Option<Probe>,
    run: Option<Run>,
    probed: HashSet<String>,
    pub(super) action: u64,
    pub(super) segment: u64,
    pub(super) messages: Vec<Value>,
    pub(super) handoff: Option<String>,
    draft: Option<Draft>,
    accepted: Option<String>,
    status: &'static str,
    error: &'static str,
    tokens: Option<u64>,
    auth_check: Option<AuthCheck>,
    oauth_segment: Option<u64>,
}
impl Pi {
    pub(super) fn new(root: &Path) -> Self {
        Self {
            dir: root.join("pi"),
            catalog: Catalog::default(),
            probe: None,
            run: None,
            probed: HashSet::new(),
            action: 0,
            segment: 0,
            messages: vec![],
            handoff: None,
            draft: None,
            accepted: None,
            status: "就绪",
            error: "",
            tokens: None,
            auth_check: None,
            oauth_segment: None,
        }
    }
    pub(super) fn running(&self) -> bool {
        self.run.is_some()
    }
    pub(super) fn loading(&self) -> bool {
        self.probe.is_some()
    }
    pub(super) fn loaded(&self) -> bool {
        self.loading() || !self.catalog.items.is_empty() || !self.catalog.error.is_empty()
    }
    pub(super) fn checked(&self) -> &HashSet<String> {
        &self.probed
    }
    pub(super) fn picker(&self) -> Value {
        json!({"models":self.catalog.items,"loading":self.loading() && self.catalog.items.is_empty(),
            "checking":self.probe.as_ref().and_then(|p|p.only.as_ref()),"checked":self.probed,"error":self.catalog.error})
    }
    pub(super) fn discover(&mut self, prefer: Option<&str>) {
        if self.running() || self.loading() {
            return;
        }
        // 刷新目录时只能复核当前选择的用量，不能用新提供商的认证确认旧请求。
        if self.oauth_segment.take() == Some(self.segment)
            || self.auth_check.take().is_some_and(|c| c.segment == self.segment)
        {
            self.auth_check = prefer.and_then(|id| AuthCheck::start(&self.dir, id, self.segment));
        }
        self.error = "";
        self.probed.clear();
        self.catalog = Catalog::default();
        self.probe(prefer, false);
    }
    pub(super) fn levels(&mut self, value: &Value) {
        let Some(id) = nonempty(value) else { return };
        if self.running()
            || self.loading()
            || self.probed.contains(id)
            || !self.catalog.items.iter().any(|m| m.id == id)
        {
            return;
        }
        self.probe(Some(id), true)
    }
    fn probe(&mut self, model: Option<&str>, only: bool) {
        let start = || -> Result<Pipe> {
            std::fs::create_dir_all(&self.dir).map_err(|_| "无法创建 Pi 工作目录")?;
            let pipe = launch(&self.dir, model, "")?;
            if !only {
                request(&pipe, "get_available_models")?;
            }
            request(&pipe, "get_state")?;
            request(&pipe, "get_available_thinking_levels")?;
            Ok(pipe)
        };
        match start() {
            Ok(pipe) => {
                self.probe = Some(Probe {
                    pipe,
                    since: Instant::now(),
                    only: model.filter(|_| only).map(str::to_owned),
                    state: None,
                    list: None,
                    levels: None,
                })
            }
            Err(e) => self.catalog.fail(e),
        }
    }
    fn finish_probe(&mut self, p: Probe) -> Result<()> {
        let state = p.state.ok_or(FAILED)?;
        let id = key(&state["model"]).unwrap_or_default();
        if p.only.as_ref().is_some_and(|requested| *requested != id) {
            return Err("Pi 模型不可用，请刷新目录");
        }
        if let Some(list) = p.list {
            self.catalog.items = models(&list, &id)
        }
        if self.catalog.items.is_empty() {
            return Err("Pi 未返回模型，请检查本机模型配置与登录状态");
        }
        if let Some(model) = self.catalog.items.iter_mut().find(|m| m.id == id) {
            let levels = p.levels.ok_or(FAILED)?;
            model.efforts = levels
                .as_array()
                .ok_or(FAILED)?
                .iter()
                .filter_map(Value::as_str)
                .filter(|e| {
                    matches!(
                        *e,
                        "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
                    )
                })
                .map(str::to_owned)
                .collect();
            model.default = model
                .efforts
                .iter()
                .find(|e| state["thinkingLevel"] == e.as_str())
                .or(model.efforts.first())
                .cloned()
                .unwrap_or_default();
            self.probed.insert(id);
        }
        self.catalog.error = "";
        Ok(())
    }
    pub(super) fn worker(&self, c: &Choice, text: &str) -> Result<Run> {
        let dir = self.dir.join("worker");
        std::fs::create_dir_all(&dir).map_err(|_| "无法创建 Pi 协作目录")?;
        Run::start(&dir, c, text)
    }
    pub(super) fn push(&mut self, role: &str, text: &str) {
        self.messages.push(entry(role, text, self.segment));
        if self.messages.len() > 100 {
            self.messages.remove(0);
        }
    }
    pub(super) fn poll(&mut self) -> bool {
        if let Some(check) = &mut self.auth_check
            && let Some(oauth) = check.poll(self.segment)
        {
            self.oauth_segment = oauth.then_some(self.segment);
            self.auth_check = None;
            return true;
        }
        if let Some(p) = &mut self.probe {
            let ready = p.poll();
            if !matches!(ready, Ok(false)) {
                let probe = self.probe.take().unwrap();
                if let Err(e) = ready.and_then(|_| self.finish_probe(probe)) {
                    self.catalog.fail(e)
                }
                return true;
            }
        }
        let Some(run) = &mut self.run else {
            return false;
        };
        let Some(result) = run.poll() else {
            return false;
        };
        self.tokens = run.tokens;
        self.auth_check = self
            .tokens
            .and_then(|_| AuthCheck::start(&self.dir, &run.choice.model, self.segment));
        self.run = None;
        let Some(draft) = self.draft.take() else {
            return true;
        };
        match result {
            Ok(reply) => {
                self.accepted = draft.token;
                self.push("user", &draft.text);
                self.push("bot", &reply);
                self.status = "已完成";
            }
            Err(e) => {
                self.status = "请求失败";
                self.error = e;
            }
        }
        true
    }
    pub(super) fn reset(&mut self) {
        self.messages.clear();
        self.run = None;
        self.draft = None;
        self.handoff = None;
        self.tokens = None;
        self.auth_check = None;
        self.oauth_segment = None;
        self.status = "就绪";
        self.error = "";
        self.accepted = None;
        self.action += 1;
    }
    pub(super) fn command(&mut self, v: &Value, c: &Choice, project: Option<&Path>) {
        if v["action"] != self.action {
            return;
        }
        if v["kind"] == "stop" && self.running() {
            self.run = None;
            self.draft = None;
            self.action += 1;
            self.status = "已停止";
            return;
        }
        if v["kind"] != "send" || self.running() || self.loading() || !self.catalog.accepts(c) {
            return;
        }
        let Some(text) = nonempty(&v["text"])
            .map(str::trim)
            .filter(|t| t.len() <= 32000)
        else {
            return;
        };
        let token = nonempty(&v["token"]).map(str::to_owned);
        if token.is_some() && token == self.accepted {
            return;
        }
        self.action += 1;
        self.tokens = None;
        self.auth_check = None;
        self.oauth_segment = None;
        self.error = "";
        let prompt = format!("{}{text}", self.handoff.take().unwrap_or_default());
        match Run::start(project.unwrap_or(&self.dir), c, &prompt) {
            Ok(run) => {
                self.run = Some(run);
                self.status = "执行中";
                self.draft = Some(Draft {
                    text: text.to_owned(),
                    token,
                })
            }
            Err(e) => {
                self.error = e;
                self.status = "未发送"
            }
        }
    }
    pub(super) fn snapshot(&self, compact: bool) -> Value {
        let title = self
            .messages
            .iter()
            .find(|m| m["role"] == "user")
            .and_then(|m| nonempty(&m["text"]))
            .unwrap_or("雪栖 · dodo")
            .chars()
            .take(36)
            .collect::<String>();
        json!({"title":title,"cwd":self.dir,"ready":!self.catalog.items.is_empty()&&!self.loading(),
            "busy":self.running(),"canStop":self.running(),"canNew":!self.running(),"action":self.action,
            "accepted":self.accepted,"messages":if compact{&[][..]}else{&self.messages[..]},"tokens":self.tokens,
            "status":self.status,"error":self.error,"activity":if self.running(){"正在等待 Pi 回复"}else{""}})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pi_hover_only_shows_confirmed_oauth_usage_for_the_current_route() {
        let mut router = Router::new(&std::env::temp_dir().join("xueqi-pi-hover-test"));
        router.choice = Some(Choice {
            provider: Provider::Pi,
            model: "local/a".into(),
            effort: "high".into(),
        });
        router.pi.tokens = Some(42);
        assert_eq!(router.pi_hover_tokens(), None);
        for (status, provider, auth, expected) in [
            ("ready", "local", "api_key", None),
            ("ready", "local", "unknown", None),
            ("ready", "other", "oauth", None),
            ("not_ready", "local", "oauth", None),
            ("ready", "local", "oauth", Some(42)),
        ] {
            let (tx, _out) = mpsc::channel();
            let (input, rx) = mpsc::channel();
            router.pi.auth_check = Some(AuthCheck {
                pipe: Pipe { child: None, rx, tx },
                provider: "local".into(),
                segment: router.pi.segment,
                since: Instant::now(),
            });
            assert!(!router.pi.poll());
            input
                .send(json!({"status":status,"provider":provider,"authType":auth}))
                .unwrap();
            assert!(router.pi.poll());
            assert_eq!(router.pi_hover_tokens(), expected);
            assert_eq!(router.pi.snapshot(false)["tokens"], 42);
            assert!(router.pi.auth_check.is_none());
        }
        router.pi.segment += 1;
        assert_eq!(router.pi_hover_tokens(), None);
        router.pi.reset();
        assert!(router.pi.oauth_segment.is_none() && router.pi.tokens.is_none());
    }

    #[test]
    fn pi_hover_rejects_late_or_expired_auth_checks() {
        let (tx, _out) = mpsc::channel();
        let (input, rx) = mpsc::channel();
        let mut check = AuthCheck {
            pipe: Pipe { child: None, rx, tx },
            provider: "local".into(),
            segment: 1,
            since: Instant::now(),
        };
        input
            .send(json!({"status":"ready","provider":"local","authType":"oauth"}))
            .unwrap();
        assert_eq!(check.poll(2), Some(false));
        check.since -= std::time::Duration::from_secs(6);
        assert_eq!(check.poll(1), Some(false));
    }

    fn setup() -> (Run, Receiver<Value>, Sender<Value>, Value) {
        let (tx, out) = mpsc::channel();
        let (input, rx) = mpsc::channel();
        let c = Choice {
            provider: Provider::Pi,
            model: "local/a".into(),
            effort: "high".into(),
        };
        let run = Run::connect(
            Pipe {
                child: None,
                rx,
                tx,
            },
            &c,
            "独立任务",
        )
        .unwrap();
        assert_eq!(out.recv().unwrap()["type"], "get_state");
        let state = json!({"type":"response","command":"get_state","id":"get_state","success":true,
            "data":{"isStreaming":false,"messageCount":0,"model":{"provider":"local","id":"a"},"thinkingLevel":"high"}});
        (run, out, input, state)
    }
    #[test]
    fn refuses_fallback_or_nonempty_sessions_before_prompt() {
        for (field, value) in [
            ("model", json!({"provider":"other","id":"a"})),
            ("thinkingLevel", json!("low")),
            ("messageCount", json!(2)),
            ("isStreaming", json!(true)),
        ] {
            let (mut run, out, _tx, mut state) = setup();
            state["data"][field] = value;
            assert!(run.event(state).is_err());
            assert!(out.try_recv().is_err());
        }
    }
    #[test]
    fn sends_only_the_task_and_waits_for_settlement() {
        let (mut run, out, tx, state) = setup();
        tx.send(state).unwrap();
        assert!(run.poll().is_none());
        assert_eq!(
            out.recv().unwrap(),
            json!({"type":"prompt","id":"turn","message":"独立任务"})
        );
        tx.send(json!({"type":"response","command":"prompt","id":"turn","success":true,"data":{"disposition":"started"}})).unwrap();
        tx.send(json!({"type":"message_end","message":{"role":"assistant","stopReason":"stop","content":[
            {"type":"thinking","thinking":"hidden"},{"type":"text","text":"结果"}],"usage":{"totalTokens":17}}})).unwrap();
        tx.send(json!({"type":"agent_end"})).unwrap();
        assert!(run.poll().is_none());
        tx.send(json!({"type":"agent_settled","aborted":false}))
            .unwrap();
        assert_eq!(run.poll().unwrap().unwrap(), "结果");
        assert_eq!(run.tokens, Some(17));
        assert!(out.try_recv().is_err());
    }
}
