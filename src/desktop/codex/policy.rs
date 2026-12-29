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

#[derive(Default)]
pub(super) struct Policy {
    pub(super) saved: Option<Identity>,
    pub(super) verified: bool,
    pub(super) reconnect: bool,
    pub(super) confirmed: Option<Identity>,
    opening: Option<Identity>,
    pub(super) active: bool,
    handles: Vec<File>,
}

impl Policy {
    pub(super) fn desired(&self) -> Option<&Identity> {
        self.saved.as_ref().filter(|_| self.verified)
    }
    pub(super) fn clear(&mut self) {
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

fn matches_policy(value: &Value, cwd: &Path, write: bool, update: bool) -> bool {
    let scope = &value[if update { "sandboxPolicy" } else { "sandbox" }];
    if !write {
        return value["approvalPolicy"] == "never"
            && (scope == &json!({"type":"readOnly","networkAccess":false})
                || (!update && scope == &json!({"type":"readOnly"})));
    }
    value["approvalPolicy"] == "on-request"
        && value["approvalsReviewer"] == "user"
        && scope == &sandbox(cwd)
        && ["additionalPermissions", "permissionProfile", "permissions"]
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
        self.policy.saved = id;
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
            params["sandbox"] = json!("workspace-write");
            params["approvalPolicy"] = json!("on-request");
            params["approvalsReviewer"] = json!("user");
            params["config"] = json!({"sandbox_workspace_write":{
                "writable_roots":[self.cwd],"network_access":true,
                "exclude_tmpdir_env_var":true,"exclude_slash_tmp":true
            }});
        }
        true
    }
    pub(super) fn confirm_thread(&mut self, r: &Value) -> bool {
        if self.policy.opening.as_ref() != self.policy.desired()
            || !matches_policy(r, &self.cwd, self.policy.opening.is_some(), false)
            || !self.policy.hold(&self.cwd, &self.saved)
        {
            return false;
        }
        self.policy.confirmed = self.policy.opening.take();
        true
    }
    pub(super) fn activate(&mut self) -> bool {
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
            params["approvalPolicy"] = json!("on-request");
            params["approvalsReviewer"] = json!("user");
            params["sandboxPolicy"] = sandbox(&self.cwd);
        }
    }
    pub(super) fn valid_settings(&self, settings: &Value) -> bool {
        settings["cwd"]
            .as_str()
            .is_some_and(|s| Path::new(s) == self.cwd)
            && matches_policy(settings, &self.cwd, self.policy.confirmed.is_some(), true)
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
    fn stored_choice_does_not_enable_unverified_cli() {
        let mut s = Session::new(Path::new("test"));
        s.policy.saved = Some(serde_json::from_value(json!({"volume":1,"file":1})).unwrap());
        let mut params = json!({"sandbox":"read-only","approvalPolicy":"never"});
        assert!(s.configure_thread(&mut params));
        assert_eq!(params["sandbox"], "read-only");
        assert!(s.policy.desired().is_none());
    }
}
