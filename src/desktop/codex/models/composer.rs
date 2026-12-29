use super::*;
use crate::folders::{Identity, hold_workspace};

impl Session {
    pub(super) fn restore_directory(&mut self) {
        let Some(record) = std::fs::read(&self.saved)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        else {
            return;
        };
        let Some(path) = nonempty(&record["cwd"])
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        else {
            return;
        };
        if nonempty(&record["id"]).is_none() {
            return;
        }
        let profile = self.saved.parent().unwrap();
        match record.get("project") {
            Some(Value::Null)
                if path
                    .parent()
                    .is_some_and(|p| p == profile.join("workspace"))
                    && path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("chat-"))
                    && hold_workspace(&path, profile).is_ok() =>
            {
                self.cwd = path
            }
            Some(value) if !value.is_null() => {
                if let Ok((id, _)) = hold_workspace(&path, profile)
                    && json!(id) == *value
                {
                    self.cwd = path;
                    self.project = Some(id);
                } else {
                    self.error = "上次对话的目录已变化，请重新选择项目或新建无项目对话".into();
                    self.recovery = Recovery::Blocked;
                }
            }
            None => self.legacy = Some(path),
            _ => {
                self.error = "上次对话的工作目录不可用，请新建对话".into();
                self.recovery = Recovery::Blocked;
            }
        }
    }
}

impl Router {
    pub fn can_attach(&self, v: &Value) -> bool {
        self.current_action(v)
            && !self.busy()
            && (self.using_codex() || v["kind"] == "chooseProject")
    }

    pub(super) fn replace_chat(&mut self, binding: Option<(PathBuf, Identity)>, resume: bool) {
        self.remember_chat();
        let mut next = Session::new(self.config.parent().unwrap());
        if let Some((dir, id)) = binding {
            next.cwd = dir;
            next.project = Some(id);
        }
        next.approvals.events = std::mem::take(&mut self.codex.approvals.events);
        next.selection = self.codex.selection.clone();
        next.action = self.codex.action + 1;
        if !resume {
            next.recovery = Recovery::Fresh;
            next.pending_new = true;
            if !self.codex.thread.is_empty() {
                next.previous_threads.insert(self.codex.thread.clone());
            }
            self.exclude_recent_threads(&mut next);
        }
        self.revision += 1;
        self.chat_id = self.revision;
        next.segment = self.revision;
        self.codex = next;
        self.ag.reset();
        self.ag.segment = self.revision;
        self.ag.project = self.codex.project.as_ref().map(|_| self.codex.cwd.clone());
        self.pi.reset();
        self.pi.segment = self.revision;
        self.warning = "";
    }

    fn select_project(&mut self, dir: PathBuf, resume: bool) {
        let profile = self.config.parent().unwrap();
        if dir.is_absolute()
            && dir.to_str().is_some()
            && let Ok((id, _)) = hold_workspace(&dir, profile)
        {
            if !resume && self.codex.cwd == dir && self.codex.project.as_ref() == Some(&id) {
                return;
            }
            self.replace_chat(Some((dir, id)), resume);
        } else {
            self.warning = INVALID_PROJECT;
        }
    }

    pub fn attach(&mut self, v: &Value, mut paths: Vec<PathBuf>) {
        if paths.is_empty() || !self.can_attach(v) {
            return;
        }
        match v["kind"].as_str() {
            Some("chooseProject") if paths.len() == 1 && v["confirmed"] == true => {
                self.select_project(paths.pop().unwrap(), false)
            }
            Some("chooseFolder") if paths.len() == 1 => self.codex.files.reference(&paths[0], true),
            Some("chooseFiles") | None => self.codex.files.load(paths),
            _ => {}
        }
    }
    pub fn composer_snapshot(&self, s: &mut Value) {
        if self.using_codex() {
            s["attachments"] = self.codex.files.snapshot();
            s["usage"] = self.codex.usage.snapshot();
            s["references"] = self.codex.references.snapshot();
        }
    }
    pub fn composer_command(&mut self, v: &Value) {
        if !self.current_action(v) || self.busy() {
            return;
        }
        match v["kind"].as_str() {
            Some("clearProject") if v["confirmed"] == true => self.replace_chat(None, false),
            Some("adoptProject") if v["confirmed"] == true && self.using_codex() => {
                if let Some(dir) = self.codex.legacy.clone() {
                    self.select_project(dir, true);
                }
            }
            Some("startDelegate") => self.start_delegate(v),
            _ if !self.using_codex() => {}
            Some("removeFile") => {
                if let Some(id) = v["id"].as_u64() {
                    self.codex.files.remove(id);
                }
            }
            Some("listReferences")
                if self.codex.project.is_some() && self.codex.prepare_directory().is_ok() =>
            {
                self.codex.references.list(
                    &self.codex.cwd,
                    v["query"].as_str().unwrap_or(""),
                    v["refresh"] == true,
                )
            }
            Some("hideReferences") => self.codex.references.hide(),
            Some("addReference") => {
                let cx = &mut self.codex;
                if cx.prepare_directory().is_ok() {
                    cx.references.attach(&cx.cwd, v, &mut cx.files);
                }
            }
            _ => {}
        }
    }
    pub fn change_access(&mut self, v: &Value, id: Identity) {
        if !self.current_action(v) || !self.can_grant() || v["confirmed"] != true {
            return;
        }
        let mode = match v["mode"].as_str() {
            Some("standard") => policy::Mode::Standard,
            Some("auto") => policy::Mode::Auto,
            Some("full") => policy::Mode::Full,
            _ => return,
        };
        self.codex.change_mode(mode, id);
    }
}
