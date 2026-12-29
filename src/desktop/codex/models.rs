//! Both dodo windows share a picker. Only a catalog-validated choice may
//! reach a provider, and changes take effect at the next turn boundary.
use super::*;
use serde::{Deserialize, Serialize};
mod composer;
mod continuity;
mod delegate;
mod gravity;
mod pi;
mod recent;
pub(super) use continuity::{entry, visible_prompt};
mod worker;
use gravity::Gravity;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Style {
    Capsule,
    Slider,
    Spectrum,
    Wave,
    Classic,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Appearance {
    style: Style,
    glow: bool,
    chinese: bool,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Provider {
    #[default]
    Codex,
    Antigravity,
    Pi,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Choice {
    provider: Provider,
    pub(super) model: String,
    pub(super) effort: String,
}
#[derive(Debug, Serialize)]
struct Model {
    id: String,
    name: String,
    efforts: Vec<String>,
    default: String,
    preferred: bool,
    #[serde(skip)]
    variants: HashMap<String, String>,
}
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:/+".contains(&b))
}
fn caption(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 240 && !s.chars().any(char::is_control)
}
impl Model {
    fn codex(m: &Value) -> Option<Self> {
        if m["hidden"] == true
            || m["inputModalities"]
                .as_array()
                .is_some_and(|a| !a.iter().any(|s| s == "text"))
        {
            return None;
        }
        let id = nonempty(&m["model"])
            .or_else(|| nonempty(&m["id"]))
            .filter(|s| identifier(s))?;
        let name = nonempty(&m["displayName"])
            .filter(|s| caption(s))
            .unwrap_or(id);
        let mut efforts = Vec::new();
        for entry in m["supportedReasoningEfforts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(e) =
                nonempty(&entry["reasoningEffort"]).filter(|s| identifier(s) && s.len() < 32)
                && !efforts.iter().any(|v| v == e)
                && efforts.len() < 16
            {
                efforts.push(e.to_owned());
            }
        }
        let default = efforts
            .iter()
            .find(|v| m["defaultReasoningEffort"] == v.as_str())
            .or(efforts.first())
            .cloned()
            .unwrap_or_default();
        Some(Self {
            id: id.into(),
            name: name.into(),
            efforts,
            default,
            preferred: m["isDefault"] == true,
            variants: Default::default(),
        })
    }
    fn accepts(&self, choice: &Choice) -> bool {
        self.id == choice.model
            && (if self.efforts.is_empty() {
                choice.effort.is_empty()
            } else {
                self.efforts.contains(&choice.effort)
            })
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    items: Vec<Model>,
    request: Option<(u64, Instant)>,
    pages: u8,
    error: &'static str,
}
impl Catalog {
    pub(super) fn accepts(&self, c: &Choice) -> bool {
        self.find(c).is_some()
    }
    fn find(&self, c: &Choice) -> Option<&Model> {
        self.items.iter().find(|m| m.accepts(c))
    }
    fn fail(&mut self, message: &'static str) {
        *self = Self {
            error: message,
            ..Default::default()
        };
    }
}
impl Session {
    fn list_models(&mut self, cursor: Option<&str>) {
        if self.pipe.is_none() || self.catalog.request.is_some() {
            return;
        }
        if cursor.is_none() {
            self.catalog = Catalog::default();
        }
        self.serial += 1;
        self.catalog.request = Some((self.serial, Instant::now()));
        self.catalog.pages += 1;
        self.write(json!({"id":self.serial,"method":"model/list","params":{"cursor":cursor,"limit":100,"includeHidden":false}}));
    }
    pub(super) fn model_response(&mut self, id: u64, result: &Value) -> bool {
        if self
            .catalog
            .request
            .is_none_or(|(current, _)| current != id)
        {
            return false;
        }
        self.catalog.request = None;
        let Some(data) = result["data"].as_array() else {
            self.catalog.fail("无法读取 Codex 模型，请刷新重试");
            return true;
        };
        for model in data.iter().filter_map(Model::codex) {
            if self.catalog.items.len() >= 500 {
                break;
            }
            if !self.catalog.items.iter().any(|m| m.id == model.id) {
                self.catalog.items.push(model)
            }
        }
        if let Some(cursor) = nonempty(&result["nextCursor"])
            && self.catalog.pages < 5
            && self.catalog.items.len() < 500
        {
            self.list_models(Some(cursor));
        } else if self.catalog.items.is_empty() {
            self.catalog.fail("当前账号没有可用的 Codex 模型");
        }
        true
    }
    fn poll_catalog(&mut self) -> bool {
        if self
            .catalog
            .request
            .is_some_and(|(_, t)| t.elapsed().as_secs() >= 15)
        {
            self.catalog.fail("读取模型超时，请重试");
            return true;
        }
        if self.pipe.is_some()
            && (self.ready || self.recovery == Recovery::Blocked)
            && self.catalog.pages == 0
            && self.catalog.error.is_empty()
        {
            self.list_models(None);
            return true;
        }
        false
    }
}

pub(in crate::desktop) struct Router {
    chat_id: u64,
    recent: VecDeque<recent::Chat>,
    quick_draft: Option<Draft>,
    codex: Session,
    ag: Gravity,
    pi: pi::Pi,
    config: PathBuf,
    choice: Option<Choice>,
    revision: u64,
    pub notice: u64,
    warning: &'static str,
    appearance: Appearance,
    dispatch: Option<delegate::Dispatch>,
    dispatch_id: u64,
}
const PROJECT_ERROR: &str = "项目目录已变化，请重新选择项目";
const INVALID_PROJECT: &str = "无法核验该目录，请选择其他项目";

impl Router {
    pub fn new(root: &Path) -> Self {
        let config = root.join("dodo-model.json");
        let choice: Option<Choice> = std::fs::read(&config)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .filter(|c: &Choice| {
                identifier(&c.model) && (c.effort.is_empty() || identifier(&c.effort))
            });
        let mut codex = Session::new(root);
        codex.selection = choice.clone().filter(|c| c.provider == Provider::Codex);
        // 其他服务只查询 Codex 目录时，不恢复上次运行的对话。
        if choice
            .as_ref()
            .is_some_and(|c| c.provider != Provider::Codex)
        {
            codex.recovery = Recovery::Fresh;
        } else {
            codex.restore_directory();
        }
        Self {
            chat_id: 0,
            recent: VecDeque::new(),
            quick_draft: None,
            codex,
            ag: Gravity::new(root),
            pi: pi::Pi::new(root),
            appearance: std::fs::read(root.join("dodo-appearance.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or(Appearance {
                    style: Style::Wave,
                    glow: true,
                    chinese: false,
                }),
            dispatch: None,
            dispatch_id: 0,
            config,
            choice,
            revision: 0,
            notice: 0,
            warning: "",
        }
    }
    pub fn using_codex(&self) -> bool {
        self.choice
            .as_ref()
            .is_none_or(|c| c.provider == Provider::Codex)
    }
    fn using_pi(&self) -> bool {
        self.choice
            .as_ref()
            .is_some_and(|c| c.provider == Provider::Pi)
    }
    fn using_ag(&self) -> bool {
        self.choice
            .as_ref()
            .is_some_and(|c| c.provider == Provider::Antigravity)
    }
    pub fn busy(&self) -> bool {
        self.quick_draft.is_some()
            || self.dispatch.is_some()
            || self.ag.running()
            || self.pi.running()
            || (self.using_codex()
                && (self.codex.busy
                    || self.codex.waiting()
                    || self.codex.policy.changing()
                    || (!self.codex.ready && self.codex.policy.session.is_some())))
    }
    fn action(&self) -> u64 {
        if self.using_pi() {
            self.pi.action
        } else if self.using_ag() {
            self.ag.action
        } else {
            self.codex.action
        }
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn workspace(&self) -> &Path {
        &self.codex.cwd
    }
    pub fn current_action(&self, v: &Value) -> bool {
        v["route"] == self.revision && v["action"] == self.action()
    }
    pub fn can_grant(&self) -> bool {
        self.using_codex()
            && !self.busy()
            && self.codex.ready
            && !self.codex.policy_blocked
            && !self.codex.backlog
            && self.codex.awaiting.is_none()
    }
    pub fn set_workspace(&mut self, id: Option<crate::folders::Identity>, stop: bool) {
        self.codex.set_grant(id);
        if stop && self.using_codex() && self.codex.busy {
            if self.dispatch.is_some() {
                self.dispatch_command(&json!({"kind":"stop"}));
            } else {
                self.codex.stop();
            }
        }
    }
    pub fn access_snapshot(&self, full: bool) -> Value {
        let cx = &self.codex;
        let mut v = json!({
            "sessionCli":cx.policy.session_cli,"checkingCli":cx.policy.checking.is_some(),"changing":cx.policy.changing() || (!cx.ready && cx.policy.session.is_some()),
            "verified":cx.policy.verified, "next":cx.policy.desired().is_some(),
            "mode":if cx.policy.confirmed.is_some() && cx.ready && !cx.policy_blocked {
                cx.policy.mode.label()
            } else {"standard"},
            "current":self.using_codex() && cx.policy.confirmed.is_some() && cx.ready && !cx.policy_blocked,
            "canStop":self.using_codex() && cx.busy && cx.stopping.is_none(),
        });
        if full {
            v["events"] = json!(cx.approvals.events);
        }
        v
    }
    pub fn waiting(&self) -> bool {
        self.reviewing() || (self.using_codex() && self.codex.waiting())
    }
    pub fn start(&mut self) {
        if self.using_pi() {
            if !self.pi.loaded() {
                self.pi
                    .discover(self.choice.as_ref().map(|c| c.model.as_str()));
            }
        } else if self.using_ag() {
            if !self.ag.loaded() {
                self.ag.discover()
            }
        } else {
            self.codex.start()
        }
    }
    pub fn poll(&mut self) -> bool {
        let before = self.codex.notice;
        let mut changed = self.codex.poll();
        changed |= self.codex.files.poll();
        changed |= self.codex.references.poll();
        changed |= self.codex.poll_catalog();
        changed |= self.poll_quick_draft();
        let running = self.ag.running();
        changed |= self.ag.poll();
        let pi_running = self.pi.running();
        changed |= self.pi.poll();
        changed |= self.poll_dispatch();
        if (self.using_pi() && pi_running && !self.pi.running())
            || (self.using_ag() && running && !self.ag.running())
            || (self.using_codex() && before != self.codex.notice)
        {
            self.notice += 1;
        }
        changed
    }
    fn catalog(&self, provider: &Provider) -> &Catalog {
        match provider {
            Provider::Codex => &self.codex.catalog,
            Provider::Antigravity => &self.ag.catalog,
            Provider::Pi => &self.pi.catalog,
        }
    }
    fn verified(&self) -> bool {
        self.choice.as_ref().is_none_or(|c| {
            self.catalog(&c.provider).find(c).is_some()
                && (c.provider != Provider::Pi || self.pi.checked().contains(&c.model))
        })
    }
    pub fn snapshot(&self, compact: bool, picking: bool) -> Value {
        let ag = self.using_ag();
        let mut s = if self.using_pi() {
            self.pi.snapshot(compact)
        } else if ag {
            self.ag.snapshot(compact)
        } else {
            self.codex.snapshot(compact)
        };
        s["provider"] = json!(if self.using_pi() {
            "Pi"
        } else if ag {
            "Antigravity"
        } else {
            "Codex"
        });
        s["route"] = json!(self.revision);
        s["chatId"] = json!(self.chat_id);
        if compact && self.using_codex() {
            s["limitsRefreshing"] = json!(self.codex.refreshing.is_some());
        }
        if !compact {
            if self.codex.project.is_some() {
                s["project"] = json!(self.codex.cwd);
                s["cwd"] = json!(self.codex.cwd);
            }
            if self.using_codex() {
                s["legacyProject"] = json!(self.codex.legacy);
            }
        }
        s["appearance"] = self.appearance();
        s["canCollaborate"] = json!(!self.using_pi());
        self.show_conversation(&mut s, compact);
        self.dispatch_snapshot(&mut s, compact);
        if self.quick_draft.is_some() {
            s["busy"] = json!(true);
            s["canStop"] = json!(true);
            s["canNew"] = json!(false);
            s["status"] = json!("正在新建对话");
        }
        if !self.verified() && !self.busy() {
            s["ready"] = json!(false);
            if s["error"].as_str().is_none_or(str::is_empty) {
                let cat = self.catalog(&self.choice.as_ref().unwrap().provider);
                if cat.request.is_some()
                    || self.ag.loading() && ag
                    || self.using_pi() && self.pi.loading()
                {
                    s["status"] = json!("正在核对模型");
                } else if !cat.error.is_empty() {
                    s["error"] = json!(cat.error);
                } else if !cat.items.is_empty() {
                    s["error"] =
                        json!("上次选择的模型或思考档位已不可用，请点击输入框下方的模型名重新选择");
                }
            }
        }
        if self.warning == PROJECT_ERROR || self.warning == INVALID_PROJECT {
            s["error"] = json!(self.warning);
        }
        // Keep the toolbar current without copying catalogs on every streaming update.
        let name = self
            .choice
            .as_ref()
            .and_then(|choice| self.catalog(&choice.provider).find(choice).map(|m| &m.name));
        s["picking"] = json!(picking);
        s["picker"] = json!({"selected":self.choice, "name":name, "locked":self.busy()});
        if picking {
            let c = &self.codex.catalog;
            let a = &self.ag.catalog;
            let cx_error = if self.codex.pipe.is_none() && !self.codex.error.is_empty() {
                connection_hint(&self.codex.error).1
            } else {
                c.error
            };
            let picker = &mut s["picker"];
            picker["warning"] = json!(self.warning);
            picker["codex"] = json!({"models":c.items,"loading":c.request.is_some() || (self.codex.pipe.is_some() && !self.codex.ready && self.codex.error.is_empty()),"error":cx_error});
            picker["pi"] = self.pi.picker();
            picker["antigravity"] = json!({"login":self.ag.needs_login(),"models":a.items,"loading":self.ag.loading(),"error":a.error});
            picker["codex"]["handoff"] = json!(self.needs_handoff(&Provider::Codex));
            picker["antigravity"]["handoff"] = json!(self.needs_handoff(&Provider::Antigravity));
            picker["pi"]["handoff"] = json!(self.needs_handoff(&Provider::Pi));
        }
        s
    }
    fn discover(&mut self, provider: &str) {
        self.warning = "";
        match provider {
            "codex" => {
                if self.codex.pipe.is_none() {
                    self.codex.error.clear();
                    self.codex.start();
                } else if self.codex.ready || self.codex.recovery == Recovery::Blocked {
                    self.codex.list_models(None)
                }
            }
            "antigravity" => self.ag.discover(),
            "pi" => self.pi.discover(
                self.choice
                    .as_ref()
                    .filter(|c| c.provider == Provider::Pi)
                    .map(|c| c.model.as_str()),
            ),
            _ => {}
        }
    }
    fn select(&mut self, v: &Value, fresh: bool) {
        if self.busy() || !self.current_action(v) {
            return;
        }
        let Ok(c) = serde_json::from_value::<Choice>(v["choice"].clone()) else {
            return;
        };
        if !fresh && self.needs_handoff(&c.provider) && v["confirmed"] != true {
            self.warning = "近期问答已变化，请重新选择并确认续聊";
            return;
        }
        let cat = self.catalog(&c.provider);
        if cat.request.is_some()
            || cat.find(&c).is_none()
            || (c.provider == Provider::Antigravity && self.ag.loading())
            || (c.provider == Provider::Pi
                && (self.pi.loading() || !self.pi.checked().contains(&c.model)))
        {
            self.warning = "列表已变化，请重新选择";
            return;
        }
        if self.choice.as_ref() == Some(&c) {
            self.warning = "";
            return;
        }
        if atomic_write(&self.config, &serde_json::to_vec(&c).unwrap()).is_err() {
            self.warning = "保存失败，仍使用原来的模型";
            return;
        }
        self.warning = "";
        if fresh && self.needs_new_chat() {
            self.replace_chat(None, false);
        }
        self.codex.selection = Some(c.clone()).filter(|c| c.provider == Provider::Codex);
        if c.provider == Provider::Codex && !self.using_codex() && self.codex.waiting() {
            self.notice += 1;
        }
        if c.provider != Provider::Codex && self.codex.policy.mode != policy::Mode::Standard {
            self.codex.policy.mode = policy::Mode::Standard;
            self.codex.disconnect("");
        }
        self.choice = Some(c);
        self.revision += 1;
        self.codex.segment = self.revision;
        self.ag.segment = self.revision;
        self.pi.segment = self.revision;
        self.start();
    }
    pub fn appearance(&self) -> Value {
        json!(self.appearance)
    }
    pub fn save_appearance(&mut self, value: &Value) -> bool {
        let Ok(prefs) = serde_json::from_value::<Appearance>(value.clone()) else {
            return false;
        };
        if atomic_write(
            &self.config.with_file_name("dodo-appearance.json"),
            &serde_json::to_vec(&prefs).unwrap(),
        )
        .is_err()
        {
            return false;
        }
        self.appearance = prefs;
        true
    }
    pub fn picker_command(&mut self, v: &Value) {
        if self.busy() {
            return;
        }
        match v["kind"].as_str() {
            Some("piLevels") => self.pi.levels(&v["model"]),
            Some("models") => self.discover(v["provider"].as_str().unwrap_or("")),
            Some("loginAgy") => self.ag.login(),
            Some("selectModel") => self.select(v, false),
            _ => {}
        }
    }
    pub fn command(&mut self, v: &Value, tip: bool) {
        let kind = v["kind"].as_str().unwrap_or("");
        if v["route"] != self.revision {
            return;
        }
        if self.quick_draft.is_some() {
            if !tip {
                self.cancel_quick_draft(v);
            }
            return;
        }
        // 浮窗只读额度与当前轮次、协作请求相互独立，不能转发给其他服务。
        if tip && kind == "refresh" {
            if self.using_codex() && self.current_action(v) && self.codex.ready {
                self.codex.refresh();
            }
            return;
        }
        if kind == "decideApproval" && (!self.using_codex() || !self.current_action(v)) {
            return;
        }
        if self.dispatch.is_some() && !matches!(kind, "answer" | "decideApproval") {
            if !tip && v["action"] == self.action() {
                self.dispatch_command(v);
            }
            return;
        }
        if kind == "retry" && !tip && !self.verified() && !self.busy() {
            self.discover(if self.using_pi() {
                "pi"
            } else if self.using_ag() {
                "antigravity"
            } else {
                "codex"
            });
            return;
        }
        if kind == "send" && (!self.verified() || self.busy() || v["action"] != self.action()) {
            return;
        }
        let mut attached;
        let v = if kind == "send" && v.get("attachments").is_some() {
            if tip || !self.using_codex() || !self.codex.ready {
                return;
            }
            if !self.codex.files.validate(&v["attachments"]) {
                self.codex.error = "附件已变化，请核对后重新发送".into();
                return;
            }
            attached = v.clone();
            let message = self
                .codex
                .files
                .describe(v["text"].as_str().unwrap_or("").trim());
            if message.len() > 32000 {
                self.codex.error = "消息和附件名称过长，请缩短后再试".into();
                return;
            }
            attached["text"] = json!(message);
            &attached
        } else {
            v
        };
        if kind == "send" && self.codex.project.is_some() && self.codex.prepare_directory().is_err()
        {
            self.warning = PROJECT_ERROR;
            return;
        }
        if kind == "send" && self.warning == PROJECT_ERROR {
            self.warning = "";
        }
        if kind == "send" && !tip {
            self.prepare_continuation(v);
        }
        if kind == "new" && !tip {
            if self.busy() || v["action"] != self.action() {
                return;
            }
            self.replace_chat(None, false);
            return;
        }
        if self.using_pi() {
            if !tip {
                self.pi.command(
                    v,
                    self.choice.as_ref().unwrap(),
                    self.codex
                        .project
                        .as_ref()
                        .map(|_| self.codex.cwd.as_path()),
                );
            }
        } else if self.using_ag() {
            if !tip {
                self.ag.command(v, self.choice.as_ref().unwrap());
            }
        } else {
            let before = self.codex.notice;
            self.codex.command(v, tip);
            if before != self.codex.notice {
                self.notice += 1
            }
        }
    }
}

#[cfg(test)]
mod picker_tests {
    use super::*;
    fn setup() -> (Router, Receiver<Value>, Sender<Value>) {
        let root = std::env::current_dir()
            .unwrap()
            .join("target")
            .join("model-tests")
            .join(format!(
                "{}-{:?}",
                std::process::id(),
                thread::current().id()
            ));
        let mut r = Router::new(&root);
        let (tx, out) = mpsc::channel();
        let (input, rx) = mpsc::channel();
        r.codex.pipe = Some(Pipe {
            child: None,
            rx,
            tx,
        });
        r.codex.ready = true;
        r.codex.updated = Some(Instant::now());
        r.codex.thread = "T".into();
        (r, out, input)
    }
    fn response() -> Value {
        json!({"data":[
        {"model":"test-only","displayName":"Model One","defaultReasoningEffort":"medium","isDefault":true,
        "supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"medium"}]},
        {"model":"deprecated","hidden":true},{"model":"--argument"},{"model":"audio","inputModalities":["audio"]}]})
    }
    fn choose() -> Value {
        json!({"kind":"selectModel","route":0,"action":0,"choice":{"provider":"codex","model":"test-only","effort":"low"}})
    }
    #[test]
    fn hover_refresh_reads_current_codex_once_and_reports_completion() {
        let (mut r, out, input) = setup();
        r.poll();
        let catalog = out.try_recv().unwrap();
        assert_eq!(catalog["method"], "model/list");
        input
            .send(json!({"id":catalog["id"],"result":response()}))
            .unwrap();
        r.poll();
        let refresh = json!({"kind":"refresh","route":0,"action":0});
        r.command(&json!({"kind":"refresh","route":1,"action":0}), true);
        r.command(&json!({"kind":"refresh","route":0,"action":1}), true);
        r.codex.ready = false;
        r.command(&refresh, true);
        r.codex.ready = true;
        for provider in [Provider::Pi, Provider::Antigravity] {
            r.choice = Some(Choice {
                provider,
                model: "other".into(),
                effort: String::new(),
            });
            r.command(&refresh, true);
        }
        r.choice = None;
        assert!(out.try_recv().is_err());
        r.codex.busy = true;
        r.codex.limits =
            json!({"secondary":{"usedPercent":36,"windowDurationMins":10080,"resetsAt":100}});
        for success in [true, true, false] {
            r.command(&refresh, true);
            r.command(&refresh, true);
            let read = out.try_recv().unwrap();
            assert_eq!(read["method"], "account/rateLimits/read");
            assert!(out.try_recv().is_err());
            assert_eq!(r.snapshot(true, false)["limitsRefreshing"], true);
            let reply = if success {
                json!({"id":read["id"],"result":{"rateLimits":{"limitId":"codex",
                    "secondary":{"usedPercent":40,"windowDurationMins":10080,"resetsAt":200}}}})
            } else {
                json!({"id":read["id"],"error":{"message":"offline"}})
            };
            input.send(reply).unwrap();
            assert!(r.poll());
            let state = r.snapshot(true, false);
            assert_eq!(state["limitsRefreshing"], false);
            assert_eq!(state["limitsStale"], !success);
            assert_eq!(state["limits"]["secondary"]["usedPercent"], 40);
            assert_eq!(state["limits"]["secondary"]["resetsAt"], 200);
            assert!(r.codex.busy && r.codex.error.is_empty());
        }
    }
    #[test]
    fn appearance_is_shared_and_persistent_even_during_a_turn() {
        let (mut r, out, _input) = setup();
        let prefs = json!({"style":"slider","glow":false,"chinese":true});
        r.codex.busy = true;
        assert!(r.save_appearance(&prefs));
        assert!(!r.save_appearance(&json!({"style":"unknown","glow":true,"chinese":false})));
        for compact in [false, true] {
            let s = r.snapshot(compact, true);
            assert_eq!(s["appearance"], prefs);
            assert_eq!(s["picker"]["locked"], true);
        }
        assert_eq!(Router::new(r.config.parent().unwrap()).appearance(), prefs);
        assert!(r.choice.is_none() && !r.config.exists());
        assert_eq!((r.revision, r.action()), (0, 0));
        assert!(out.try_recv().is_err());
    }
    #[test]
    fn failed_writes_preserve_the_model_and_appearance() {
        let (mut r, out, _input) = setup();
        r.codex
            .catalog
            .items
            .push(Model::codex(&response()["data"][0]).unwrap());
        r.picker_command(&choose());
        let saved = r.config.clone();
        let before = r.appearance();
        // 以普通文件作为父目录，稳定模拟无法写入，不依赖测试用户的权限。
        r.config = saved.join("dodo-model.json");
        let mut change = choose();
        change["route"] = json!(1);
        change["choice"]["effort"] = json!("medium");
        r.picker_command(&change);
        assert!(r.warning.contains("保存失败"));
        assert_eq!(r.revision, 1);
        assert_eq!(
            r.snapshot(false, true)["picker"]["selected"],
            choose()["choice"]
        );
        assert!(!r.save_appearance(&json!({"style":"classic","glow":false,"chinese":true})));
        assert_eq!(r.appearance(), before);
        assert_eq!(Router::new(saved.parent().unwrap()).choice, r.choice);
        assert!(out.try_recv().is_err());
    }
    #[test]
    fn switching_requires_confirmation_only_for_missing_visible_dialogue() {
        let (mut r, out, _input) = setup();
        r.ag.catalog
            .items
            .push(Model::codex(&json!({"model":"fixed"})).unwrap());
        let mut switch = choose();
        switch["choice"] = json!({"provider":"antigravity","model":"fixed","effort":""});
        r.codex.messages.push(entry("hint", "private", 0));
        assert_eq!(
            r.snapshot(false, true)["picker"]["antigravity"]["handoff"],
            false
        );
        r.codex.messages.push(entry("user", "hello", 0));
        let picker = &r.snapshot(true, true)["picker"];
        assert_eq!(picker["codex"]["handoff"], false);
        assert_eq!(picker["antigravity"]["handoff"], true);
        assert_eq!(picker["pi"]["handoff"], true);
        r.picker_command(&switch);
        assert!(r.choice.is_none() && !r.config.exists());
        switch["confirmed"] = json!(true);
        r.picker_command(&switch);
        assert!(r.using_ag());
        switch["route"] = json!(1);
        r.picker_command(&switch);
        assert_eq!(r.revision, 1);
        assert!(!r.needs_handoff(&Provider::Codex));
        r.ag.messages.push(entry("user", "follow up", 1));
        assert!(r.needs_handoff(&Provider::Codex));
        assert!(out.try_recv().is_err());
    }
    #[test]
    fn attachment_ids_are_bound_to_the_chat_and_cleared_only_on_acceptance() {
        let (mut r, out, input) = setup();
        let root = r.config.parent().unwrap();
        std::fs::create_dir_all(root).unwrap();
        let paths = vec![
            PathBuf::from("BOT.md"),
            PathBuf::from("assets/dodo/idle.png"),
        ];
        r.attach(&json!({"action":1,"route":0}), paths.clone());
        assert_eq!(r.codex.files.snapshot()["loading"], false);
        r.attach(&json!({"action":0,"route":0}), paths);
        let start = Instant::now();
        while !r.codex.files.poll() {
            assert!(start.elapsed().as_secs() < 5);
            thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(r.codex.files.validate(&json!([1, 2])));
        let mut send = json!({"kind":"send","route":0,"action":0,"text":"","attachments":[1,2],"token":"files"});
        r.command(&send, true);
        assert!(out.try_recv().is_err());
        r.command(&send, false);
        let request = out.try_recv().unwrap();
        assert_eq!(request["params"]["input"][1]["type"], "text");
        assert_eq!(request["params"]["input"][2]["type"], "image");
        assert!(r.codex.files.validate(&send["attachments"]));
        input
            .send(json!({"id":request["id"],"error":{"message":"offline"}}))
            .unwrap();
        r.poll();
        assert!(r.codex.files.validate(&send["attachments"]));
        assert_eq!(out.try_recv().unwrap()["method"], "model/list");
        send["action"] = json!(r.action());
        r.command(&send, false);
        let request = out.try_recv().unwrap();
        input
            .send(json!({"id":request["id"],"result":{"turn":{"id":"ok","status":"completed"}}}))
            .unwrap();
        r.poll();
        assert_eq!(r.codex.accepted.as_deref(), Some("files"));
        assert_eq!(r.codex.files.snapshot()["items"], json!([]));
        assert_eq!(r.codex.messages[0]["text"], "附件：BOT.md、idle.png");
    }

    #[test]
    fn projects_are_bound_to_one_chat_and_old_pointers_require_confirmation() {
        let root = std::env::temp_dir().join(format!(
            "xq-project-{}-{}",
            std::process::id(),
            crate::profile::wall_ms()
        ));
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let project = root.join("project");
        std::fs::create_dir(&project).unwrap();
        let mut r = Router::new(&root);
        let cwd = r.codex.cwd.clone();
        assert!(r.snapshot(false, false)["project"].is_null());
        r.attach(
            &json!({"kind":"chooseProject","action":0,"route":0,"confirmed":true}),
            vec![project.clone()],
        );
        assert_eq!(r.snapshot(false, false)["project"], json!(project));
        assert_eq!(r.ag.project.as_ref(), Some(&project));
        let saved = r.codex.saved.clone();
        let save = |record: Value| std::fs::write(&saved, record.to_string()).unwrap();
        save(json!({"cwd":project,"id":"T","project":r.codex.project}));
        assert_eq!(Router::new(&root).codex.project, r.codex.project);
        save(json!({"cwd":project,"id":"T","project":{"volume":0,"file":0}}));
        assert!(Router::new(&root).codex.recovery == Recovery::Blocked);
        save(json!({"cwd":project,"id":"T"}));
        let mut legacy = Router::new(&root);
        assert_eq!(legacy.codex.legacy.as_ref(), Some(&project));
        assert!(legacy.codex.project.is_none());
        legacy.composer_command(
            &json!({"kind":"adoptProject","confirmed":true,"action":0,"route":0}),
        );
        assert_eq!(legacy.codex.saved_thread().as_deref(), Some("T"));
        let mut clear = json!({"kind":"clearProject","confirmed":true,"action":0,"route":0});
        r.composer_command(&clear);
        assert!(r.codex.project.is_some());
        clear["action"] = json!(r.action());
        clear["route"] = json!(r.revision);
        r.composer_command(&clear);
        assert!(r.codex.project.is_none() && r.ag.project.is_none() && r.codex.cwd != cwd);
        r.codex.prepare_directory().unwrap();
        save(json!({"cwd":r.codex.cwd,"id":"T2","project":null}));
        assert_eq!(Router::new(&root).codex.cwd, r.codex.cwd);
    }

    #[test]
    fn direct_delegation_is_limited_to_codex_and_pi_and_cancellable() {
        let (mut r, out, _input) = setup();
        r.codex
            .catalog
            .items
            .push(Model::codex(&json!({"model":"a"})).unwrap());
        r.pi.catalog
            .items
            .push(Model::codex(&json!({"model":"b"})).unwrap());
        for provider in ["antigravity", "unknown", "pi", "codex"] {
            r.composer_command(
                &json!({"kind":"startDelegate","action":0,"route":0,"provider":provider}),
            );
            if matches!(provider, "pi" | "codex") {
                let d = r.snapshot(false, false)["delegation"].clone();
                assert_eq!(d["target"], provider);
                assert_eq!(d["direct"], true);
                assert_eq!(d["task"], "");
                r.command(&json!({"kind":"delegate","route":0,"action":0,"id":d["id"],"decision":"decline"}),false);
            }
            assert!(!r.busy() && out.try_recv().is_err() && r.codex.messages.is_empty());
        }
    }
    #[test]
    fn managed_policy_denial_retains_previous_mode_and_does_not_update() {
        let (mut r, out, _input) = setup();
        r.codex.policy.session_cli = true;
        let id = serde_json::from_value(json!({"volume":1,"file":1})).unwrap();
        r.change_access(
            &json!({"mode":"full","action":0,"route":0,"confirmed":true}),
            id,
        );
        let check = out.try_recv().unwrap();
        r.codex.handle(json!({"id":check["id"],"result":{"requirements":{"allowedSandboxModes":["read-only"]}}}));
        assert!(r.codex.ready && !r.busy() && out.try_recv().is_err());
        assert!(r.codex.error.contains("管理策略"));
        assert_eq!(r.access_snapshot(false)["mode"], "standard");
    }
    #[test]
    fn removed_mode_controls_cannot_override_turn_settings() {
        let (mut r, out, _) = setup();
        r.composer_command(&json!({"kind":"sessionMode","route":0,"action":0,"plan":true}));
        r.command(
            &json!({"kind":"send","route":0,"action":0,"text":"hello"}),
            false,
        );
        let req = out.try_recv().unwrap();
        assert!(req["params"].get("collaborationMode").is_none());
    }
    #[test]
    fn session_permissions_require_a_matching_event_and_response_in_either_order() {
        for (mode, reviewer, approval, scope, early) in [
            (
                "auto",
                "auto_review",
                "on-request",
                json!({"type":"workspaceWrite","writableRoots":[],"networkAccess":false,"excludeTmpdirEnvVar":true,"excludeSlashTmp":true}),
                true,
            ),
            (
                "full",
                "user",
                "never",
                json!({"type":"dangerFullAccess"}),
                false,
            ),
        ] {
            let (mut r, out, _input) = setup();
            let profile = r.config.parent().unwrap();
            std::fs::create_dir_all(profile.join("project")).unwrap();
            let dir = profile.join("project").canonicalize().unwrap();
            let id = crate::folders::hold_workspace(&dir, profile).unwrap().0;
            r.codex.cwd = dir.clone();
            let mut change = json!({"action":0,"route":0,"mode":mode,"confirmed":true});
            r.change_access(&change, id.clone());
            assert!(out.try_recv().is_err());
            r.codex.policy.session_cli = true;
            change["confirmed"] = json!(false);
            r.change_access(&change, id.clone());
            assert!(out.try_recv().is_err());
            change["confirmed"] = json!(true);
            r.change_access(&change, id);
            let check = out.try_recv().unwrap();
            assert_eq!(check["method"], "configRequirements/read");
            r.codex
                .handle(json!({"id":check["id"],"result":{"requirements":null}}));
            let req = out.try_recv().unwrap();
            assert_eq!(req["method"], "thread/settings/update");
            let mut settings = req["params"].clone();
            assert_eq!(settings["sandboxPolicy"], scope);
            assert_eq!(settings["approvalPolicy"], approval);
            assert_eq!(settings["approvalsReviewer"], reviewer);
            settings["cwd"] = json!(dir);
            let event = json!({"method":"thread/settings/updated","params":{"threadId":"T","threadSettings":settings}});
            let ack = json!({"id":req["id"],"result":{}});
            r.codex
                .handle(if early { event.clone() } else { ack.clone() });
            assert!(!r.codex.ready && r.busy());
            assert_eq!(r.access_snapshot(false)["mode"], "standard");
            r.codex.handle(if early { ack } else { event });
            assert_eq!(r.access_snapshot(false)["mode"], mode);
            let action = r.action();
            r.command(
                &json!({"kind":"send","route":0,"action":action,"text":"hello"}),
                false,
            );
            let turn = out.try_recv().unwrap();
            assert_eq!(turn["params"]["sandboxPolicy"], scope);
            assert!(r.codex.valid_settings(&turn["params"]));
            let mut wrong = turn["params"].clone();
            wrong["approvalsReviewer"] = json!("other");
            assert!(!r.codex.valid_settings(&wrong));
            r.codex.disconnect("offline");
            assert_eq!(r.access_snapshot(false)["mode"], "standard");
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "仅在隔离的 CODEX_HOME 中创建空线程和切换权限，不发送对话"]
    fn mac_native_session_modes() {
        let root = std::env::temp_dir().join(format!(
            "xq-mode-{}-{}",
            std::process::id(),
            crate::profile::wall_ms()
        ));
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let mut r = Router::new(&root);
        let cx = &mut r.codex;
        cx.prepare_directory().unwrap();
        let id = crate::folders::hold_workspace(&cx.cwd, &root).unwrap().0;
        let exe = Pipe::executable(&cx.cwd).unwrap();
        assert!(policy::verified_session_for_test(&exe));
        let child = cli_command(&exe, &cx.cwd)
            .env("CODEX_HOME", &root)
            .args(["app-server", "--stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pipe = Pipe::from_child(child).unwrap();
        pipe.tx.send(json!({"id":"init","method":"initialize","params":{"clientInfo":{"name":"xueqi","version":"test"},"capabilities":{"experimentalApi":true}}})).unwrap();
        loop {
            let v = pipe
                .rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
            if v["id"] == "init" {
                assert!(v["result"].is_object());
                break;
            }
        }
        pipe.tx.send(json!({"method":"initialized"})).unwrap();
        cx.pipe = Some(pipe);
        cx.ready = true;
        cx.updated = Some(Instant::now());
        cx.policy.session_cli = true;
        for mode in ["auto", "full", "auto", "standard"] {
            r.change_access(
                &json!({"mode":mode,"confirmed":true,"action":r.action(),"route":0}),
                id.clone(),
            );
            let since = Instant::now();
            while !r.codex.ready && r.codex.error.is_empty() && since.elapsed().as_secs() < 20 {
                thread::sleep(std::time::Duration::from_millis(20));
                r.poll();
            }
            assert!(
                r.codex.ready && !r.busy() && r.codex.error.is_empty(),
                "{mode} {} {}",
                r.codex.status,
                r.codex.error
            );
            assert_eq!(r.access_snapshot(false)["mode"], mode);
            assert!(r.codex.messages.is_empty() && !r.codex.thread.is_empty());
        }
    }

    #[test]
    fn picker_distinguishes_login_and_cli_errors_without_echoing_remote_details() {
        for (reason, status, hint) in [
            (CLI_MISSING, "未找到 CLI", CLI_MISSING),
            (LOGIN_REQUIRED, "未登录", LOGIN_REQUIRED),
            ("private server detail", "连接失败", "Codex 连接失败，请重试"),
        ] {
            let (mut r, _, _) = setup();
            r.codex.disconnect(reason);
            for compact in [false, true] {
                let state = r.snapshot(compact, true);
                assert_eq!(state["ready"], false);
                assert_eq!(state["status"], status);
                assert_eq!(state["picker"]["codex"]["error"], hint);
                assert_eq!(state["picker"]["codex"]["loading"], false);
            }
        }
    }
    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "用本机已登录的 Codex 只读核验浮窗周额度和重置时间，不发送对话"]
    fn mac_local_hover_quota() {
        let root = std::env::temp_dir().join(format!(
            "xq-quota-{}-{}",
            std::process::id(),
            crate::profile::wall_ms()
        ));
        let mut r = Router::new(&root);
        r.start();
        for manual in [false, true] {
            if manual {
                let request = json!({"kind":"refresh","action":r.action(),"route":r.revision()});
                r.command(&request, true);
                assert_eq!(r.snapshot(true, false)["limitsRefreshing"], true);
            }
            let start = Instant::now();
            while !r.codex.ready || r.codex.refreshing.is_some() {
                assert!(r.codex.error.is_empty(), "Codex 连接失败");
                assert!(start.elapsed().as_secs() < 30, "等待额度查询超时");
                thread::sleep(std::time::Duration::from_millis(40));
                r.poll();
            }
            let state = r.snapshot(true, false);
            assert_eq!(state["limitsStale"], false);
            assert!(["primary", "secondary"].iter().any(|key| {
                let window = &state["limits"][*key];
                window["windowDurationMins"] == 10080
                    && window["usedPercent"].is_number()
                    && window["resetsAt"].as_u64().is_some_and(|t| t > 0)
            }));
            assert!(r.codex.thread.is_empty() && !r.busy());
        }
    }
    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "读取本机 Codex 登录状态和模型目录，不发送对话"]
    fn mac_local_codex_catalog() {
        let root = std::env::temp_dir().join(format!(
            "xq-codex-{}-{}",
            std::process::id(),
            crate::profile::wall_ms()
        ));
        std::fs::create_dir(&root).unwrap();
        let mut router = Router::new(&root);
        router.start();
        let start = Instant::now();
        loop {
            router.poll();
            let state = router.snapshot(false, true);
            let catalog = &state["picker"]["codex"];
            assert_eq!(catalog["error"], "");
            if state["ready"] == true && catalog["loading"] == false {
                let count = catalog["models"].as_array().unwrap().len();
                assert!(count > 0 && !router.busy());
                eprintln!("Codex 就绪，读取到 {count} 个模型");
                break;
            }
            assert!(start.elapsed().as_secs() < 30, "等待 Codex 就绪超时");
            thread::sleep(std::time::Duration::from_millis(40));
        }
    }
    #[test]
    fn picker_accepts_only_listed_tiers_and_preserves_policy() {
        let (mut r, out, input) = setup();
        r.poll();
        let req = out.try_recv().unwrap();
        assert_eq!(req["method"], "model/list");
        input
            .send(json!({"id":req["id"],"result":response()}))
            .unwrap();
        r.poll();
        for compact in [false, true] {
            let s = r.snapshot(compact, true);
            assert_eq!(s["picking"], true);
            assert_eq!(s["picker"]["codex"]["models"].as_array().unwrap().len(), 1);
        }
        r.command(&choose(), false);
        assert!(r.choice.is_none());
        let mut invalid = choose();
        invalid["choice"]["effort"] = json!("high");
        r.picker_command(&invalid);
        assert!(r.choice.is_none());
        r.codex.busy = true;
        r.picker_command(&choose());
        assert!(r.choice.is_none());
        r.codex.busy = false;
        r.picker_command(&choose());
        assert_eq!(r.revision, 1);
        for compact in [false, true] {
            let s = r.snapshot(compact, false);
            assert_eq!(s["picker"]["name"], "Model One");
            assert_eq!(s["picker"]["selected"], choose()["choice"]);
            assert!(s["picker"]["codex"].is_null());
        }
        let reload = Router::new(r.config.parent().unwrap());
        assert_eq!(r.choice, reload.choice);
        assert!(!reload.verified());
        let mut msg = json!({"kind":"send","text":"hello","route":0,"action":0});
        r.command(&msg, false);
        assert!(out.try_recv().is_err());
        msg["route"] = json!(1);
        r.command(&msg, false);
        let turn = out.try_recv().unwrap();
        assert_eq!(turn["method"], "turn/start");
        let p = &turn["params"];
        assert_eq!(p["model"], "test-only");
        assert_eq!(p["effort"], "low");
        assert_eq!(
            p["sandboxPolicy"],
            json!({"type":"readOnly","networkAccess":false})
        );
        assert_eq!(p["approvalPolicy"], "never");
    }
    #[test]
    fn model_pagination_and_retired_catalog_do_not_consume_control_replies() {
        let (mut r, out, input) = setup();
        r.poll();
        let req = out.try_recv().unwrap();
        let mut first = response();
        first["nextCursor"] = json!("page-two");
        input.send(json!({"id":req["id"],"result":first})).unwrap();
        r.poll();
        let p = out.try_recv().unwrap();
        assert_eq!(p["params"]["cursor"], "page-two");
        r.picker_command(&choose());
        assert_eq!(r.revision, 0);
        input
            .send(json!({"id":p["id"],"result":{"data":[{"model":"test-only"},{"model":"fixed"}]}}))
            .unwrap();
        r.poll();
        assert_eq!(r.codex.catalog.items.len(), 2);
        r.picker_command(&choose());
        r.codex
            .handle(json!({"method":"account/updated","params":{}}));
        assert!(!r.verified());
        assert!(
            !r.codex
                .model_response(p["id"].as_u64().unwrap(), &response())
        );
        assert_eq!(r.snapshot(false, false)["ready"], false);
        assert_eq!(out.try_recv().unwrap()["method"], "account/rateLimits/read");
    }
    #[test]
    fn fixed_model_never_receives_an_invented_effort() {
        let (mut r, out, _input) = setup();
        r.codex
            .catalog
            .items
            .push(Model::codex(&json!({"model":"fixed"})).unwrap());
        let mut c = choose();
        c["choice"]["model"] = json!("fixed");
        r.picker_command(&c);
        assert!(r.choice.is_none());
        c["choice"]["effort"] = json!("");
        r.picker_command(&c);
        r.codex.thread.clear();
        r.command(
            &json!({"kind":"send","text":"q","route":1,"action":0}),
            false,
        );
        let create = out.try_recv().unwrap();
        assert_eq!(create["method"], "thread/start");
        assert_eq!(create["params"]["model"], "fixed");
        r.codex.thread = "new".into();
        r.codex.awaiting = None;
        r.codex.start_turn();
        assert!(out.try_recv().unwrap()["params"].get("effort").is_none());
    }
}
