//! Both dodo windows share a picker. Only a catalog-validated choice may
//! reach a provider, and changes take effect at the next turn boundary.
use super::*;
use serde::{Deserialize, Serialize};
mod continuity;
mod delegate;
mod gravity;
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
    codex: Session,
    recent: VecDeque<recent::Chat>,
    chat_id: u64,
    quick_draft: Option<Draft>,
    ag: Gravity,
    config: PathBuf,
    choice: Option<Choice>,
    revision: u64,
    pub notice: u64,
    warning: &'static str,
    appearance: Appearance,
    dispatch: Option<delegate::Dispatch>,
    dispatch_id: u64,
}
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
        // Looking up Codex models from a fresh Antigravity chat must not import
        // a saved Codex thread from another app session.
        if choice
            .as_ref()
            .is_some_and(|c| c.provider == Provider::Antigravity)
        {
            codex.recovery = Recovery::Fresh;
        }
        Self {
            codex,
            recent: VecDeque::new(),
            chat_id: 0,
            quick_draft: None,
            ag: Gravity::new(root),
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
    fn using_ag(&self) -> bool {
        self.choice
            .as_ref()
            .is_some_and(|c| c.provider == Provider::Antigravity)
    }
    pub fn busy(&self) -> bool {
        self.quick_draft.is_some()
            || self.dispatch.is_some()
            || self.ag.running()
            || (!self.using_ag() && (self.codex.busy || self.codex.waiting()))
    }
    fn action(&self) -> u64 {
        if self.using_ag() {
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
        !self.using_ag()
            && !self.busy()
            && self.codex.ready
            && !self.codex.policy_blocked
            && !self.codex.backlog
            && self.codex.awaiting.is_none()
    }
    pub fn set_workspace(&mut self, id: Option<crate::folders::Identity>, stop: bool) {
        self.codex.set_grant(id);
        if stop && !self.using_ag() && self.codex.busy {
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
            "verified":cx.policy.verified, "next":cx.policy.desired().is_some(),
            "current":!self.using_ag() && cx.policy.confirmed.is_some() && cx.ready && !cx.policy_blocked,
            "canStop":!self.using_ag() && cx.busy && cx.stopping.is_none(),
        });
        if full {
            v["events"] = json!(cx.approvals.events);
        }
        v
    }
    pub fn waiting(&self) -> bool {
        self.reviewing() || (!self.using_ag() && self.codex.waiting())
    }
    pub fn start(&mut self) {
        if self.using_ag() {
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
        changed |= self.codex.poll_catalog();
        changed |= self.poll_quick_draft();
        let running = self.ag.running();
        changed |= self.ag.poll();
        changed |= self.poll_dispatch();
        if (self.using_ag() && running && !self.ag.running())
            || (!self.using_ag() && before != self.codex.notice)
        {
            self.notice += 1;
        }
        changed
    }
    fn catalog(&self, provider: &Provider) -> &Catalog {
        match provider {
            Provider::Codex => &self.codex.catalog,
            Provider::Antigravity => &self.ag.catalog,
        }
    }
    fn verified(&self) -> bool {
        self.choice
            .as_ref()
            .is_none_or(|c| self.catalog(&c.provider).find(c).is_some())
    }
    pub fn snapshot(&self, compact: bool, picking: bool) -> Value {
        let ag = self.using_ag();
        let mut s = if ag {
            self.ag.snapshot(compact)
        } else {
            self.codex.snapshot(compact)
        };
        s["provider"] = json!(if ag { "Antigravity" } else { "Codex" });
        s["route"] = json!(self.revision);
        s["chatId"] = json!(self.chat_id);
        s["appearance"] = json!(self.appearance);
        s["canCollaborate"] = json!(true);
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
                if cat.request.is_some() || self.ag.loading() && ag {
                    s["status"] = json!("正在核对模型");
                } else if !cat.error.is_empty() {
                    s["error"] = json!(cat.error);
                } else if !cat.items.is_empty() {
                    s["error"] =
                        json!("上次选择的模型或思考档位已不可用，请点击输入框下方的模型名重新选择");
                }
            }
        }
        // Keep the toolbar current without copying two catalogs on every streaming update.
        let name = self
            .choice
            .as_ref()
            .and_then(|choice| self.catalog(&choice.provider).find(choice).map(|m| &m.name));
        s["picking"] = json!(picking);
        s["picker"] = json!({"selected":self.choice, "name":name, "locked":self.busy()});
        if picking {
            let c = &self.codex.catalog;
            let a = &self.ag.catalog;
            let mut cx_error = c.error;
            if self.codex.pipe.is_none() && !self.codex.error.is_empty() {
                cx_error = "Codex 未连接，请检查 CLI 并重试"
            }
            let picker = &mut s["picker"];
            picker["warning"] = json!(self.warning);
            picker["codex"] = json!({"models":c.items,"loading":c.request.is_some() || (self.codex.pipe.is_some() && !self.codex.ready && self.codex.error.is_empty()),"error":cx_error});
            picker["antigravity"] = json!({"login":self.ag.needs_login(),"models":a.items,"loading":self.ag.loading(),"error":a.error});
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
            _ => {}
        }
    }
    fn select(&mut self, v: &Value) {
        if self.busy() || v["route"] != self.revision || v["action"] != self.action() {
            return;
        }
        let Ok(c) = serde_json::from_value::<Choice>(v["choice"].clone()) else {
            return;
        };
        let cat = self.catalog(&c.provider);
        if cat.request.is_some()
            || cat.find(&c).is_none()
            || (c.provider == Provider::Antigravity && self.ag.loading())
        {
            self.warning = "列表已变化，请重新选择";
            return;
        }
        if atomic_write(&self.config, &serde_json::to_vec(&c).unwrap()).is_err() {
            self.warning = "保存失败，仍使用原来的模型";
            return;
        }
        self.warning = "";
        self.codex.selection = Some(c.clone()).filter(|c| c.provider == Provider::Codex);
        if c.provider == Provider::Codex && self.using_ag() && self.codex.waiting() {
            self.notice += 1;
        }
        self.choice = Some(c);
        self.revision += 1;
        self.codex.segment = self.revision;
        self.ag.segment = self.revision;
        self.start();
    }
    pub fn picker_command(&mut self, v: &Value) {
        if self.busy() {
            return;
        }
        match v["kind"].as_str() {
            Some("appearance") => {
                if let Ok(prefs) = serde_json::from_value::<Appearance>(v["value"].clone()) {
                    self.warning = if atomic_write(
                        &self.config.with_file_name("dodo-appearance.json"),
                        &serde_json::to_vec(&prefs).unwrap(),
                    )
                    .is_ok()
                    {
                        self.appearance = prefs;
                        ""
                    } else {
                        "样式保存失败"
                    };
                }
            }
            Some("models") => self.discover(v["provider"].as_str().unwrap_or("")),
            Some("loginAgy") => self.ag.login(),
            Some("selectModel") => self.select(v),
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
        if kind == "decideApproval" && (self.using_ag() || !self.current_action(v)) {
            return;
        }
        if self.dispatch.is_some() && !matches!(kind, "answer" | "decideApproval") {
            if !tip && v["action"] == self.action() {
                self.dispatch_command(v);
            }
            return;
        }
        if kind == "retry" && !tip && !self.verified() && !self.busy() {
            self.discover(if self.using_ag() {
                "antigravity"
            } else {
                "codex"
            });
            return;
        }
        if kind == "send" && (!self.verified() || self.busy() || v["action"] != self.action()) {
            return;
        }
        if kind == "send" && !tip {
            self.prepare_continuation(v);
        }
        if kind == "new" && !tip {
            if self.current_action(v) && !self.busy() && (self.using_ag() || self.codex.can_new()) {
                self.replace_chat();
            }
            return;
        }
        if self.using_ag() {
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
