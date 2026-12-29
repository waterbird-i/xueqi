//! 主会话权限。协作进程没有此状态，也不读取目录授权。
use super::*;
use crate::folders::{Identity, hold_workspace};
use std::fs::File;

// 只有通过 BOT-WORKBENCH-PLAN 第 4 节的 Windows 沙箱、人工审核和重复越界实测后
// 才能登记对应的 codex.exe。不能根据版本字符串或页面参数推断兼容性。
#[cfg(windows)]
const VERIFIED_WINDOWS_CLI: &[&str] = &[];
// 每个平台独立验收。仅记录通过实际目录边界、联网和单次审批验证的原生程序。
#[cfg(target_os = "macos")]
const VERIFIED_MAC_CLI: &[&str] = &[];

pub(super) fn verified_executable(exe: &Path) -> Option<File> {
    #[cfg(windows)]
    let verified = VERIFIED_WINDOWS_CLI;
    #[cfg(target_os = "macos")]
    let verified = VERIFIED_MAC_CLI;
    pinned(exe, verified)
}

// 会话模式名单只包含已实测目录边界、临时目录和联网限制的 macOS ARM64 版本。
#[cfg(target_os = "macos")]
const SESSION_MAC_CLI: &[&str] =
    &["80203a1d83c9e8ec14ae4089f33adc3cd0d9df1007498cb129f14b2fe811316c"];

#[cfg(all(test, target_os = "macos"))]
pub(super) fn verified_session_for_test(exe: &Path) -> bool {
    pinned(exe, SESSION_MAC_CLI).is_some()
}

fn pinned(exe: &Path, verified: &[&str]) -> Option<File> {
    if verified.is_empty() {
        return None;
    }
    use sha2::{Digest, Sha256};
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = options.open(exe).ok()?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash).ok()?;
    verified
        .contains(&format!("{:x}", hash.finalize()).as_str())
        .then_some(file)
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum Mode {
    #[default]
    Standard,
    Auto,
    Full,
}
impl Mode {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Auto => "auto",
            Self::Full => "full",
        }
    }
    fn reviewer(self) -> &'static str {
        if self == Self::Auto {
            "auto_review"
        } else {
            "user"
        }
    }
    fn approval(self) -> &'static str {
        if self == Self::Full {
            "never"
        } else {
            "on-request"
        }
    }
    fn scope(self, cwd: &Path) -> Value {
        if self == Self::Full {
            json!({"type":"dangerFullAccess"})
        } else if self == Self::Auto {
            json!({"type":"workspaceWrite","writableRoots":[],"networkAccess":false,
              "excludeTmpdirEnvVar":true,"excludeSlashTmp":true})
        } else {
            sandbox(cwd)
        }
    }
}

struct Change {
    mode: Mode,
    id: Identity,
    since: Instant,
    sent: bool,
    ack: bool,
    event: bool,
}

#[derive(Default)]
pub(super) struct Policy {
    pub(super) mode: Mode,
    pub(super) saved: Option<Identity>,
    pub(super) session: Option<Identity>,
    pub(super) session_cli: bool,
    pub(super) checking: Option<Receiver<bool>>,
    change: Option<Change>,
    pub(super) verified: bool,
    pub(super) reconnect: bool,
    pub(super) confirmed: Option<Identity>,
    opening: Option<Identity>,
    pub(super) active: bool,
    handles: Vec<File>,
}

impl Policy {
    pub(super) fn launch(&mut self, cwd: &Path, exe: &Path) -> io::Result<Pipe> {
        self.session_cli = false;
        self.checking = None;
        #[cfg(target_os = "macos")]
        let before = exe.metadata()?;
        let pipe = Pipe::launch(cwd, exe)?;
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::MetadataExt;
            // 大文件校验不阻塞窗口，连接更换后丢弃旧结果。
            let (tx, rx) = mpsc::channel();
            let exe = exe.to_owned();
            thread::spawn(move || {
                let matched = pinned(&exe, SESSION_MAC_CLI)
                    .and_then(|f| f.metadata().ok())
                    .is_some_and(|m| {
                        before.dev() == m.dev()
                            && before.ino() == m.ino()
                            && before.ctime() == m.ctime()
                            && before.ctime_nsec() == m.ctime_nsec()
                    });
                let _ = tx.send(matched);
            });
            self.checking = Some(rx);
        }
        Ok(pipe)
    }
    pub(super) fn poll_verification(&mut self) -> bool {
        let Some(rx) = &self.checking else {
            return false;
        };
        self.session_cli = match rx.try_recv() {
            Ok(valid) => valid,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => false,
        };
        self.checking = None;
        true
    }
    pub(super) fn changing(&self) -> bool {
        self.change.is_some()
    }
    pub(super) fn updating(&self) -> bool {
        self.change.as_ref().is_some_and(|c| c.sent)
    }
    pub(super) fn timed_out(&self) -> bool {
        self.change
            .as_ref()
            .is_some_and(|c| c.since.elapsed().as_secs() >= 15)
    }
    pub(super) fn desired(&self) -> Option<&Identity> {
        if self.mode == Mode::Standard {
            self.saved.as_ref().filter(|_| self.verified)
        } else {
            self.session.as_ref().filter(|_| self.session_cli)
        }
    }
    pub(super) fn clear(&mut self) {
        self.change = None;
        self.session = None;
        self.confirmed = None;
        self.end_turn();
    }
    pub(super) fn end_turn(&mut self) {
        self.active = false;
        self.opening = None;
        self.handles.clear();
    }
    fn hold(&mut self, cwd: &Path, saved: &Path) -> bool {
        let Some(expected) = self.desired() else {
            return true;
        };
        let Ok((id, handles)) = hold_workspace(cwd, saved.parent().unwrap()) else {
            return false;
        };
        if &id != expected {
            return false;
        }
        self.handles = handles;
        true
    }
}

fn sandbox(cwd: &Path) -> Value {
    json!({"type":"workspaceWrite","writableRoots":[cwd],"networkAccess":true,
        "excludeTmpdirEnvVar":true,"excludeSlashTmp":true})
}

#[cfg(test)]
fn matches_policy(value: &Value, cwd: &Path, write: bool, update: bool) -> bool {
    matches_mode(value, cwd, write, update, Mode::Standard)
}

fn matches_mode(value: &Value, cwd: &Path, write: bool, update: bool, mode: Mode) -> bool {
    let scope = &value[if update { "sandboxPolicy" } else { "sandbox" }];
    if !write {
        return mode == Mode::Standard
            && value["approvalPolicy"] == "never"
            && (scope == &json!({"type":"readOnly","networkAccess":false})
                || (!update && scope == &json!({"type":"readOnly"})));
    }
    value["approvalPolicy"] == mode.approval()
        && value["approvalsReviewer"] == mode.reviewer()
        && scope == &mode.scope(cwd)
        && [
            "additionalPermissions",
            "permissionProfile",
            "permissions",
            "activePermissionProfile",
        ]
        .iter()
        .all(|k| value[*k].is_null())
}

impl Session {
    // 权限变化后丢弃旧进程内可能保留的审核状态。下一次轮询重新初始化并核对恢复指针。
    pub(super) fn rebind_scope(&mut self, status: &str) {
        self.disconnect("");
        self.policy.reconnect = true;
        self.status = status.into();
    }
    pub(super) fn set_grant(&mut self, id: Option<Identity>) {
        if self.policy.saved == id {
            return;
        }
        let revoked = self.policy.saved.is_some() && id.is_none();
        self.policy.saved = id;
        if revoked && self.policy.session.is_some() {
            self.policy.session = None;
            if !self.policy.active {
                self.rebind_scope("正在收回会话权限");
            }
            return;
        }
        if !self.policy.verified || self.policy.active {
            return;
        }
        if self
            .awaiting
            .as_ref()
            .is_some_and(|r| matches!(r.kind, Call::Create | Call::Resume))
        {
            self.disconnect("目录授权已变化，尚未发送，请重新连接");
        } else if !self.thread.is_empty() && self.pipe.is_some() && self.ready {
            self.rebind_scope("正在核对新权限");
        }
    }
    pub(super) fn configure_thread(&mut self, params: &mut Value) -> bool {
        self.policy.opening = self.policy.desired().cloned();
        if self.policy.opening.is_some() {
            if !self.policy.hold(&self.cwd, &self.saved) {
                return false;
            }
            let mode = self.policy.mode;
            params["approvalPolicy"] = json!(mode.approval());
            params["approvalsReviewer"] = json!(mode.reviewer());
            if mode == Mode::Full {
                params["sandbox"] = json!("danger-full-access");
                return true;
            }
            params["sandbox"] = json!("workspace-write");
            params["config"] = json!({"sandbox_workspace_write":{
                "writable_roots":if mode == Mode::Auto {json!([])} else {json!([self.cwd])},"network_access":mode!=Mode::Auto,
                "exclude_tmpdir_env_var":true,"exclude_slash_tmp":true
            }});
        }
        true
    }
    pub(super) fn confirm_thread(&mut self, r: &Value) -> bool {
        if self.policy.opening.as_ref() != self.policy.desired()
            || !matches_mode(
                r,
                &self.cwd,
                self.policy.opening.is_some(),
                false,
                self.policy.mode,
            )
            || !self.policy.hold(&self.cwd, &self.saved)
        {
            return false;
        }
        self.policy.confirmed = self.policy.opening.take();
        true
    }
    pub(super) fn activate(&mut self) -> bool {
        if self.project.is_some() && self.prepare_directory().is_err() {
            return false;
        }
        if self.policy.confirmed.as_ref() != self.policy.desired()
            || !self.policy.hold(&self.cwd, &self.saved)
        {
            return false;
        }
        self.policy.active = self.policy.confirmed.is_some();
        true
    }
    pub(super) fn turn_policy(&self, params: &mut Value) {
        if self.policy.active {
            let mode = self.policy.mode;
            params["approvalPolicy"] = json!(mode.approval());
            params["approvalsReviewer"] = json!(mode.reviewer());
            params["sandboxPolicy"] = mode.scope(&self.cwd);
        }
    }
    pub(super) fn valid_settings(&self, settings: &Value) -> bool {
        settings["cwd"]
            .as_str()
            .is_some_and(|s| Path::new(s) == self.cwd)
            && matches_mode(
                settings,
                &self.cwd,
                self.policy.confirmed.is_some(),
                true,
                self.policy.mode,
            )
    }
}

impl Session {
    pub(super) fn change_mode(&mut self, mode: Mode, id: Identity) {
        if !self.policy.session_cli || self.policy.mode == mode || self.policy.changing() {
            return;
        }
        self.policy.change = Some(Change {
            mode,
            id,
            since: Instant::now(),
            sent: false,
            ack: false,
            event: false,
        });
        self.ready = false;
        self.action += 1;
        self.error.clear();
        self.status = "正在核对会话权限".into();
        self.call(Call::Requirements, json!({}));
    }
    pub(super) fn cancel_mode(&mut self, reason: &str) {
        self.policy.change = None;
        self.error = reason.into();
        self.ready = true;
        self.status = "权限未切换".into();
    }
    pub(super) fn requirements_ready(&mut self, result: &Value) {
        let Some(change) = &self.policy.change else {
            return;
        };
        let mode = change.mode;
        let r = &result["requirements"];
        let permits = |key: &str, name: &str| {
            r[key].is_null()
                || r[key]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|n| n == name))
        };
        let sandbox = match mode {
            Mode::Auto => "workspace-write",
            Mode::Full => "danger-full-access",
            Mode::Standard => "read-only",
        };
        let approval = if mode == Mode::Standard {
            "never"
        } else {
            mode.approval()
        };
        if result.get("requirements").is_none()
            || !(r.is_null() || r.is_object())
            || r["allowLocal"] == false
            || !permits("allowedApprovalPolicies", approval)
            || !permits("allowedApprovalsReviewers", mode.reviewer())
            || !permits("allowedSandboxModes", sandbox)
        {
            self.cancel_mode("Codex 管理策略不允许此权限，未切换");
            return;
        }
        let Ok((id, handles)) = hold_workspace(&self.cwd, self.saved.parent().unwrap()) else {
            self.disconnect("无法确认工作目录，请重连");
            return;
        };
        if id != change.id || self.project.as_ref().is_some_and(|p| p != &id) {
            self.disconnect("项目目录已变化，请重新选择");
            return;
        }
        self.policy.handles = handles;
        if self.thread.is_empty() {
            self.policy.change = None;
            self.policy.mode = mode;
            self.policy.session = (mode != Mode::Standard).then_some(id);
            self.thread_start(false);
        } else {
            self.policy.change.as_mut().unwrap().sent = true;
            let scope = if mode == Mode::Standard {
                json!({"type":"readOnly","networkAccess":false})
            } else {
                mode.scope(&self.cwd)
            };
            self.call(
                Call::Settings,
                json!({"threadId":self.thread,"approvalPolicy":approval,
                "approvalsReviewer":mode.reviewer(),"sandboxPolicy":scope}),
            );
        }
    }
    pub(super) fn fail_update(&mut self) {
        if self.policy.change.as_ref().is_some_and(|c| c.event) {
            self.disconnect("权限回执冲突，请重连核对");
        } else {
            self.policy.handles.clear();
            self.cancel_mode("Codex 拒绝了权限切换，请核对本机策略");
        }
    }
    // 空响应和设置通知可以乱序到达，二者都匹配后才允许下一轮。
    pub(super) fn settings_ack(&mut self) {
        if let Some(c) = &mut self.policy.change {
            c.ack = true;
        }
        self.commit_mode();
    }
    pub(super) fn settings_event(&mut self, s: &Value) {
        let Some(c) = &mut self.policy.change else {
            return;
        };
        if s["cwd"] != json!(self.cwd)
            || !matches_mode(s, &self.cwd, c.mode != Mode::Standard, true, c.mode)
        {
            self.disconnect("Codex 返回的权限范围与选择不符，请重连核对");
            return;
        }
        c.event = true;
        self.commit_mode();
    }
    fn commit_mode(&mut self) {
        let Some(c) = self.policy.change.take_if(|c| c.ack && c.event) else {
            return;
        };
        self.policy.mode = c.mode;
        self.policy.session = (c.mode != Mode::Standard).then_some(c.id);
        if !self.policy.hold(&self.cwd, &self.saved) {
            self.disconnect("项目目录已变化，请重连");
            return;
        }
        self.policy.confirmed = self.policy.desired().cloned();
        self.policy.end_turn();
        self.ready = true;
        self.status = "就绪".into();
        self.action += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writable_scope_requires_exact_roots_network_exclusions_and_reviewer() {
        let cwd = Path::new("workspace");
        let base = json!({"approvalPolicy":"on-request","approvalsReviewer":"user","sandbox":sandbox(cwd)});
        assert!(matches_policy(&base, cwd, true, false));
        for (k, v) in [
            ("networkAccess", json!(false)),
            ("writableRoots", json!([])),
            ("writableRoots", json!([cwd, "other"])),
            ("excludeTmpdirEnvVar", json!(false)),
            ("excludeSlashTmp", Value::Null),
            ("future", json!(true)),
        ] {
            let mut changed = base.clone();
            changed["sandbox"][k] = v;
            assert!(!matches_policy(&changed, cwd, true, false));
        }
        let mut changed = base.clone();
        changed["approvalsReviewer"] = json!("auto_review");
        assert!(!matches_policy(&changed, cwd, true, false));
        assert!(!matches_policy(&base, cwd, false, false));
    }
    #[test]
    fn expired_permission_change_disconnects_and_forgets_the_session() {
        let mut s = Session::new(Path::new("test"));
        let id: Identity = serde_json::from_value(json!({"volume":1,"file":1})).unwrap();
        s.policy.change = Some(Change {
            mode: Mode::Full,
            id: id.clone(),
            since: Instant::now() - std::time::Duration::from_secs(16),
            sent: true,
            ack: true,
            event: false,
        });
        s.policy.session = Some(id);
        s.policy.session_cli = true;
        s.policy.mode = Mode::Auto;
        assert!(s.poll());
        assert!(!s.ready && !s.policy.changing() && s.policy.desired().is_none());
        assert!(s.error.contains("权限回执超时"));
    }
    #[test]
    fn stored_choice_does_not_enable_unverified_cli() {
        let mut s = Session::new(Path::new("test"));
        s.policy.saved = Some(serde_json::from_value(json!({"volume":1,"file":1})).unwrap());
        let mut params = json!({"sandbox":"read-only","approvalPolicy":"never"});
        assert!(s.configure_thread(&mut params));
        assert_eq!(params["sandbox"], "read-only");
        assert!(s.policy.desired().is_none());
    }
}
