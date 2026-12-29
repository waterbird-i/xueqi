//! 只有正在执行的主会话能生成审批。RPC 编号、原始参数和文件补丁不进入页面。
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_KEY: AtomicU64 = AtomicU64::new(1);
fn key() -> u64 {
    NEXT_KEY.fetch_add(1, Ordering::Relaxed)
}

#[derive(Default)]
pub(super) struct Approvals {
    items: HashMap<String, Option<Target>>,
    ended: HashSet<String>,
    // 无 turnId 的 resolved 也必须唯一。连接内不复用已处理的审批编号。
    ids: HashSet<Value>,
    requests: HashMap<Value, String>,
    targets: HashMap<String, String>,
    pub(super) events: VecDeque<Value>,
}

#[derive(Clone, PartialEq)]
struct Target {
    summary: String,
    detail: String,
    compact: bool,
    file: bool,
}

pub(super) struct Approval {
    item: String,
    file: bool,
    target: Option<Target>,
    blocked: &'static str,
    decline: bool,
    callback: bool,
}

fn display(v: &Value) -> Option<&str> {
    let text = nonempty(v)?;
    if text.len() > 8192 || text.chars().any(|c| c.is_control() ||
        matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        return None
    }
    let lower = text.to_ascii_lowercase();
    if [
        "password",
        "passwd",
        "token",
        "secret",
        "api_key",
        "apikey",
        "api-key",
        "bearer ",
        "authorization",
        "cookie",
        "private key",
        "sk-",
        "?",
        "@",
    ]
    .iter()
    .any(|s| lower.contains(s))
    {
        return None;
    }
    Some(text)
}

fn command(p: &Value, cwd: &Path) -> Option<Target> {
    let cmd = display(&p["command"])?;
    let path = display(&p["cwd"])?;
    if !Path::new(path).is_absolute() {
        return None;
    }
    Some(Target {
        summary: format!("执行 {cmd}"),
        detail: format!("命令\n{cmd}\n工作目录\n{path}"),
        compact: Path::new(path) == cwd
            && cmd.chars().count() <= 16
            && !cmd.contains(['&', '|', ';', '>', '<']),
        file: false,
    })
}

fn files(p: &Value) -> Option<Target> {
    let changes = p["changes"].as_array()?;
    if changes.is_empty() || changes.len() > 64 {
        return None;
    }
    let mut lines = vec![];
    let mut bytes = 0;
    for change in changes {
        let kind = &change["kind"];
        let path = display(&change["path"])?;
        let verb = match kind["type"].as_str()? {
            "add" => "新增",
            "delete" => "删除",
            "update" => "修改",
            _ => return None,
        };
        let mut line = format!("{verb} {path}");
        if kind
            .as_object()?
            .keys()
            .any(|k| k != "type" && k != "move_path")
        {
            return None;
        }
        if !kind["move_path"].is_null() {
            if verb != "修改" {
                return None;
            }
            line = format!("移动 {path} → {}", display(&kind["move_path"])?);
        }
        bytes += line.len();
        if bytes > 16384 {
            return None;
        }
        lines.push(line);
    }
    let summary = if lines.len() == 1 {
        lines[0].clone()
    } else {
        format!("变更 {} 个文件", lines.len())
    };
    Some(Target {
        compact: lines.len() == 1 && summary.chars().count() <= 17 && !summary.contains('→'),
        detail: lines.join("\n"),
        summary,
        file: true,
    })
}

impl Approval {
    fn merge(&mut self, data: &Option<Target>) {
        if self.callback {
            return;
        }
        match data {
            Some(t)
                if t.file == self.file && self.target.as_ref().is_none_or(|known| known == t) =>
            {
                self.target = Some(t.clone());
            }
            _ => self.blocked = "操作详情缺失、敏感或存在冲突，无法允许",
        }
    }
    fn can_accept(&self, tip: bool) -> bool {
        self.blocked.is_empty() && self.target.as_ref().is_some_and(|t| !tip || t.compact)
    }
}

impl Approvals {
    pub(super) fn end_turn(&mut self) {
        self.items.clear();
        self.requests.clear();
        self.ended.clear();
        self.targets.clear();
    }
    pub(super) fn disconnect(&mut self) {
        self.ids.clear();
        self.end_turn();
    }
}

impl Session {
    pub(super) fn log_action(&mut self, item: &str, event: &str) {
        let digest = |s: &str| crate::folders::digest(s.as_bytes())[..8].to_owned();
        let events = &mut self.approvals.events;
        if events.len() == 200 {
            events.pop_front();
        }
        events.push_back(
            json!({"at":crate::profile::wall_ms(),"session":digest(&self.thread),
            "turn":digest(&self.turn),"operation":digest(item),
            "source":if self.policy.active {
                match self.policy.mode {
                    policy::Mode::Auto => "自动审查",
                    policy::Mode::Full => "完全访问",
                    policy::Mode::Standard => "目录授权",
                }
            } else {"只读策略"},
            "target":self.approvals.targets.get(item).cloned().unwrap_or_else(||digest(item)),
            "event":event}),
        );
    }
    fn remember_target(&mut self, item: &str, target: &Option<Target>) {
        if let Some(target) = target {
            let tag = crate::folders::digest(target.detail.as_bytes());
            self.approvals
                .targets
                .insert(item.into(), tag[..12].to_owned());
        }
    }
    pub(super) fn request_approval(&mut self, method: &str, id: &Value, p: &Value) -> bool {
        if method == "item/permissions/requestApproval" {
            self.write(json!({"id":id,"result":{"permissions":{},"scope":"turn"}}));
            return true;
        }
        let file = match method {
            "item/commandExecution/requestApproval" => false,
            "item/fileChange/requestApproval" => true,
            _ => return false,
        };
        let Some(item) = nonempty(&p["itemId"]).filter(|s| s.len() <= 512) else {
            self.disconnect("审批缺少操作编号，已断开");
            return true;
        };
        if !(id.is_i64() || id.is_u64() || nonempty(id).is_some_and(|s| s.len() <= 512))
            || self.approvals.ids.len() >= 4096
            || !self.approvals.ids.insert(id.clone())
            || self.approvals.ended.contains(item)
        {
            self.disconnect("审批编号重复或已失效，请重连");
            return true;
        }
        let offered = |choice: &str| {
            p["availableDecisions"].is_null()
                || p["availableDecisions"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v == choice))
        };
        let mut a = Approval {
            item: item.into(),
            file,
            target: None,
            blocked: "",
            decline: offered("decline"),
            callback: !p["approvalId"].is_null(),
        };
        let unknown = p.as_object().unwrap().iter().any(|(name, v)| {
            !v.is_null()
                && !matches!(
                    name.as_str(),
                    "threadId"
                        | "turnId"
                        | "itemId"
                        | "startedAtMs"
                        | "reason"
                        | "availableDecisions"
                )
                && (file
                    || !matches!(
                        name.as_str(),
                        "command"
                            | "cwd"
                            | "kind"
                            | "approvalId"
                            | "commandActions"
                            | "proposedExecpolicyAmendment"
                            | "proposedNetworkPolicyAmendments"
                    ))
        });
        if !file {
            a.target = command(p, &self.cwd);
            if a.target.is_none() && (!p["command"].is_null() || !p["cwd"].is_null() || a.callback)
            {
                a.blocked = "命令或目录不完整，或内容敏感，无法允许";
            }
        }
        if !a.callback
            && let Some(data) = self.approvals.items.get(item)
        {
            a.merge(data);
        }
        if unknown
            || (!p["kind"].is_null() && p["kind"] != "command")
            || !offered("accept")
            || (a.callback && nonempty(&p["approvalId"]).is_none())
        {
            a.blocked = "无法确认只作用于本次，禁止允许";
        }
        let network = &p["networkApprovalContext"];
        if !network.is_null() {
            a.blocked = "受管网络可能合并请求，无法仅允许本次";
            a.target = display(&network["protocol"])
                .zip(display(&network["host"]))
                .map(|(proto, host)| {
                    let addr = format!("网络目标 {proto}://{host}");
                    Target {
                        summary: addr.clone(),
                        detail: addr,
                        compact: false,
                        file: false,
                    }
                });
            a.callback = true;
        }
        self.remember_target(item, &a.target);
        self.log_action(
            item,
            if file {
                "文件变更待审批"
            } else {
                "命令待审批"
            },
        );
        self.approvals.requests.insert(id.clone(), item.into());
        self.queue.push_back(Pending {
            approval: Some(a),
            rpc: id.clone(),
            key: key(),
            dynamic: false,
            questions: Default::default(),
            answers: Value::Null,
            receipts: vec![],
        });
        self.notice += 1;
        true
    }
    pub(super) fn observe_item(&mut self, item: &Value, completed: bool) -> bool {
        let Some(id) = nonempty(&item["id"]) else {
            return true;
        };
        let file = item["type"] == "fileChange";
        if !file && item["type"] != "commandExecution" {
            return true;
        }
        let started = if file { "文件变更" } else { "命令执行" };
        let result = match item["status"].as_str() {
            Some("completed") => "操作完成",
            Some("failed") => "操作失败",
            Some("declined") => "操作已拒绝",
            _ => "操作结束，结果待核对",
        };
        if !self.policy.active {
            self.log_action(id, if completed { result } else { started });
            return true;
        }
        if id.len() > 512 || self.approvals.ended.len() >= 4096 {
            self.disconnect("操作记录过多，已断开");
            return false;
        }
        let mut changed = false;
        if completed {
            self.approvals.items.remove(id);
            self.approvals.ended.insert(id.into());
            let before = self.queue.len();
            self.queue
                .retain(|p| p.approval.as_ref().is_none_or(|a| a.item != id));
            changed = self.queue.len() != before;
            self.log_action(id, result);
        } else {
            if self.approvals.items.len() >= 64 || self.approvals.ended.contains(id) {
                self.disconnect("无法确认操作归属，已断开");
                return false;
            }
            let mut data = if file {
                files(item)
            } else {
                command(item, &self.cwd)
            };
            if self.approvals.items.get(id).is_some_and(|old| old != &data) {
                data = None;
            }
            for p in &mut self.queue {
                if let Some(a) = p.approval.as_mut().filter(|a| a.item == id) {
                    a.merge(&data);
                    p.key = key();
                    changed = true;
                }
            }
            self.remember_target(id, &data);
            self.approvals.items.insert(id.into(), data);
            self.log_action(id, started);
        }
        if changed {
            self.notice += 1;
        }
        true
    }
    pub(super) fn approval_snapshot(&self, tip: bool) -> Option<Value> {
        let p = self.queue.front()?;
        let a = p.approval.as_ref()?;
        if self.stopping.is_some() || self.policy_blocked || !self.policy.active {
            return None;
        }
        let summary = a
            .target
            .as_ref()
            .map_or("正在核对操作", |t| t.summary.as_str());
        let mut v = json!({"key":p.key,"summary":summary.chars().take(80).collect::<String>(),
            "accept":a.can_accept(tip) && !self.backlog,"decline":a.decline && !self.backlog,
            "review":!a.can_accept(true),"reason":a.blocked,"updating":self.backlog});
        if !tip {
            v["detail"] = json!(a.target.as_ref().map(|t| &t.detail));
        }
        Some(v)
    }
    pub(super) fn decide(&mut self, v: &Value, tip: bool) {
        if !self.policy.active
            || self.stopping.is_some()
            || self.policy_blocked
            || self.backlog
            || !self.busy
            || v["action"] != self.action
        {
            return;
        }
        let Some(p) = self.queue.front().filter(|p| v["key"] == p.key) else {
            return;
        };
        let Some(a) = &p.approval else { return };
        let event = match v["decision"].as_str() {
            Some("accept") if a.can_accept(tip) => "已提交仅允许本次",
            Some("decline") if a.decline => "已提交拒绝",
            _ => return,
        };
        let item = a.item.clone();
        let p = self.queue.pop_front().unwrap();
        self.remember_target(&item, &p.approval.unwrap().target);
        let sent = self.write(json!({"id":p.rpc,"result":{"decision":v["decision"]}}));
        self.log_action(
            &item,
            if sent {
                event
            } else {
                "提交失败，结果未知"
            },
        );
        self.notice += 1;
    }
    pub(super) fn resolve_approval(&mut self, id: &Value) -> bool {
        if let Some(item) = self.approvals.requests.remove(id) {
            self.log_action(&item, "审批已解决");
            return true;
        }
        // 解决通知可能先于请求到达。后续同编号不能再次产生可点击的审批。
        if self.policy.active
            && !self.seen.contains(id)
            && self.approvals.ids.len() < 4096
            && (id.is_i64() || id.is_u64() || nonempty(id).is_some_and(|s| s.len() <= 512))
        {
            self.approvals.ids.insert(id.clone());
        }
        false
    }
    pub(super) fn defer_approval(&mut self) {
        self.backlog = true;
        if let Some(p) = self.queue.front_mut().filter(|p| p.approval.is_some()) {
            p.key = key();
        }
    }
    pub(super) fn cancel_approvals(&mut self) {
        self.queue.retain(|p| p.approval.is_none());
    }
}
