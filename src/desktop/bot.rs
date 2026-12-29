//! 两个页面共用一个会话。桌面雪景始终穿透，仅在原生小窗接收交互。
pub(super) mod project;
use super::codex::Router;
use super::*;
use crate::runtime::access::{Access, Change};
use platform::{BOT_BUBBLE as TIP, BOT_CHAT as CHAT};

#[derive(Default)]
struct Page {
    created: bool,
    ready: bool,
    picking: bool,
    rect: Option<Rect>,
    review: Option<u64>,
    open_workspace: bool,
    focus_chat: bool,
}
pub(super) struct Bot {
    pub screen: Option<u64>,
    session: Router,
    editing: bool,
    quick_result: bool,
    resize: bool,
    chat: Page,
    tip: Page,
    hover: Option<(u64, u64)>,
    // 只有实际悬停后才展示对话。自动通知沿用原来的紧凑布局。
    preview_rows: Option<usize>,
    preview_extra: u16,
    until: u64,
    next: u64,
    last_notice: u64,
    pinned: bool,
    workspace: Workspace,
    file_request: Option<(u64, Value)>,
    file_ticket: u64,
    restore: Option<Rect>,
    minimized: bool,
    project: project::Project,
}
#[derive(Default)]
struct Workspace {
    revision: u64,
    confirmation: String,
    presented: Option<folders::Identity>,
    saved: Option<folders::Identity>,
    history: Value,
    warning: &'static str,
    retry: bool,
}
impl Bot {
    pub fn new(root: &std::path::Path) -> Self {
        Self {
            screen: None,
            session: Router::new(root),
            editing: false,
            quick_result: false,
            resize: false,
            chat: Page::default(),
            tip: Page::default(),
            hover: None,
            preview_rows: None,
            preview_extra: 0,
            until: 0,
            next: 0,
            last_notice: 0,
            pinned: false,
            workspace: Workspace::default(),
            file_request: None,
            file_ticket: 0,
            restore: None,
            minimized: false,
            project: project::Project::default(),
        }
    }
    fn page(&mut self, id: u64) -> &mut Page {
        if id == CHAT {
            &mut self.chat
        } else {
            &mut self.tip
        }
    }
    pub fn rect(&self, id: u64) -> Option<Rect> {
        if id == CHAT {
            self.chat.rect.filter(|_| !self.minimized)
        } else {
            self.tip.rect
        }
    }
    fn can_preview(&self) -> bool {
        self.rect(CHAT).is_some() || (!self.session.waiting() && !self.editing && !self.tip.picking)
    }
    fn track_hover(&mut self, over: Option<u64>, now: u64) -> Option<u64> {
        if self.hover.map(|v| v.0) != over {
            self.hover = over.map(|id| (id, now));
        }
        let hovered = self.hover.filter(|(_, at)| now >= at + 350).map(|v| v.0);
        if hovered.is_some()
            && (self.preview_rows.is_none() || hovered != self.screen)
            && self.can_preview()
        {
            // 首次定位就使用当前额度和提问的高度，避免窗口出现后再跳动。
            self.preview_rows = Some(0);
            self.tip_snapshot(&mut self.session.snapshot(true, false));
            self.resize = true;
        }
        hovered
    }
    fn tip_snapshot(&mut self, data: &mut Value) {
        data["editing"] = json!(self.editing);
        if self.tip.picking {
            for provider in ["codex", "antigravity", "pi"] {
                data["picker"][provider]["handoff"] = json!(false);
            }
        }
        if self.editing && !self.quick_result && data["busy"] != true {
            data["title"] = json!("新对话");
            data["messages"] = json!([]);
            data["plan"] = Value::Null;
            data["activity"] = Value::Null;
            if data["access"].is_object() {
                data["access"]["current"] = json!(false);
            }
        }
        if self.rect(CHAT).is_some() {
            data["previewOnly"] = json!(true);
            data["question"] = Value::Null;
            data["approval"] = Value::Null;
        }
        if let Some(count) = self.preview_rows
            && self.can_preview()
        {
            if data["provider"] == "Pi" {
                data["tokens"] = json!(self.session.pi_hover_tokens());
            }
            let turns = self.session.recent_turns();
            let mut extra = match data["provider"].as_str() {
                Some("Pi" | "Antigravity") if !data["tokens"].is_number() => 0,
                Some("Pi" | "Antigravity") => 52,
                _ if ["primary", "secondary"]
                    .iter()
                    .any(|key| data["limits"][*key]["usedPercent"].is_number()) => 118,
                _ => 52,
            };
            let error = data["error"].as_str().is_some_and(|s| !s.is_empty());
            // 与 renderProgress 保持一致，停止的未完成计划和被错误替代的提示不占高度。
            let plan = data["plan"].as_array().is_some_and(|steps| {
                !steps.is_empty()
                    && (data["busy"] == true || steps.iter().all(|s| s["status"] == "completed"))
            });
            if (turns.is_empty() && !error)
                || data["activity"].as_str().is_some_and(|s| !s.is_empty())
                || plan
            {
                extra += 36;
            }
            if error {
                extra += 40;
            }
            if count != turns.len() || self.preview_extra != extra {
                self.preview_extra = extra;
                self.preview_rows = Some(turns.len());
                self.resize = true;
            }
            data["recent"] = Value::Array(turns);
        }
    }
    fn tip_height(&self) -> f64 {
        if let Some(rows) = self.preview_rows
            && self.can_preview()
        {
            let composer = if self.rect(CHAT).is_some() { 0. } else { 86. };
            8. + rows as f64 * 33. + f64::from(self.preview_extra) + composer
        } else if self.tip.picking {
            330.
        } else if self.session.waiting() {
            398.
        } else if self.editing {
            364.
        } else {
            234.
        }
    }
}
#[cfg(target_os = "macos")]
fn avoid_dock(mut m: Monitor, dock: Option<crate::geometry::Dock>) -> Monitor {
    use crate::geometry::Edge;
    if let Some(dock) = dock {
        let r = m.global(dock.rect);
        let mut area = m.work;
        match dock.edge {
            Edge::Bottom => area.h = area.bottom().min(r.y) - area.y,
            Edge::Right => area.w = area.right().min(r.x) - area.x,
            Edge::Left => {
                let right = area.right();
                area.x = area.x.max(r.right());
                area.w = right - area.x;
            }
        }
        if area.valid() {
            m.work = area;
        }
    }
    m
}
fn place(m: Monitor, anchor: Option<Rect>, height: f64) -> Rect {
    let area = m.work;
    let s = m.ratio();
    let w = (if anchor.is_some() { 338. } else { 1040. } * s)
        .round()
        .min(area.w);
    let h = (height * s).round().min(area.h);
    let (x, y) = if let Some(r) = anchor {
        let above = r.y - h - 6. * s;
        let below = r.bottom() + 6. * s;
        if above >= area.y || below + h <= area.bottom() {
            (
                r.x + (r.w - w) / 2.,
                if above >= area.y { above } else { below },
            )
        } else {
            (
                if r.x - w >= area.x {
                    r.x - w
                } else {
                    r.right()
                },
                r.y - h / 2.,
            )
        }
    } else {
        (area.x + (area.w - w) / 2., area.y + (area.h - h) / 2.)
    };
    Rect::new(
        x.clamp(area.x, (area.right() - w).max(area.x)).round(),
        y.clamp(area.y, (area.bottom() - h).max(area.y)).round(),
        w.round(),
        h.round(),
    )
}
impl Desktop {
    fn start_chat(&mut self) {
        self.bot.session.start();
        self.inspect_workspace();
    }
    fn inspect_workspace(&mut self) {
        let session = &mut self.bot.session;
        let path = session.workspace();
        let view = &mut self.bot.workspace;
        view.revision += 1;
        view.presented = None;
        view.saved = None;
        view.history = Value::Null;
        if self.isolated.is_some() {
            view.warning = "隔离环境不使用目录授权";
        } else if let Some(data) = Access::read(&self.store.state) {
            view.presented = folders::hold_workspace(path, &self.store.root)
                .ok()
                .map(|v| v.0);
            view.saved = data.identity(path).cloned();
            view.history = data.history();
            view.warning = if view.retry {
                "撤销尚未保存，重启后需核对"
            } else if view.presented.is_none() {
                "无法核验目录或目录覆盖雪栖配置，保持只读"
            } else if view.saved.is_some() && view.saved != view.presented {
                "目录身份已变化，原授权未生效"
            } else {
                ""
            };
        } else {
            view.warning = "授权记录损坏或版本不兼容，保持只读";
        }
        view.confirmation = folders::digest(
            json!([view.revision, path, view.presented, view.saved, view.retry])
                .to_string()
                .as_bytes(),
        );
        let valid = view
            .saved
            .clone()
            .filter(|id| Some(id) == view.presented.as_ref());
        session.set_workspace(valid, false);
    }
    fn change_workspace(&mut self, v: &Value) {
        let view = &self.bot.workspace;
        let session = &mut self.bot.session;
        if self.isolated.is_some()
            || v["revision"] != view.revision
            || v["confirmation"] != view.confirmation
            || !session.current_action(v)
        {
            return;
        }
        if view.retry {
            if v["kind"] == "revokeWorkspace" && v["mode"] == "retry" {
                self.bot.workspace.retry = self.store.flush_state().is_err();
                self.inspect_workspace();
            }
            return;
        }
        let Some(data) = Access::read(&self.store.state) else {
            return;
        };
        let path = session.workspace().to_owned();
        if data.identity(&path) != view.saved.as_ref() {
            self.inspect_workspace();
            return;
        }
        if v["kind"] == "sessionAccess" {
            if let Some(expected) = view.presented.as_ref()
                && let Ok((id, _guard)) = folders::hold_workspace(&path, &self.store.root)
                && expected == &id
            {
                session.change_access(v, id);
            }
            self.inspect_workspace();
        } else if v["kind"] == "grantWorkspace" {
            if !session.can_grant() || view.saved.is_some() {
                return;
            }
            let Ok((id, _guard)) = folders::hold_workspace(&path, &self.store.root) else {
                self.inspect_workspace();
                return;
            };
            if Some(&id) != view.presented.as_ref() {
                self.inspect_workspace();
                self.bot.workspace.warning = "目录已变化，请重新核对授权";
                return;
            }
            let ok = data
                .commit(&mut self.store, &path, &id, Change::Grant, wall_ms())
                .is_ok();
            self.inspect_workspace();
            if !ok {
                self.bot.workspace.warning = "授权保存失败，保持只读";
            }
        } else if let Some(id) = &view.saved {
            let change = match v["mode"].as_str() {
                Some("nextTurn") => Change::NextTurn,
                Some("stopCurrent") => Change::StopCurrent,
                _ => return,
            };
            session.set_workspace(None, change == Change::StopCurrent);
            self.bot.workspace.retry = data
                .commit(&mut self.store, &path, id, change, wall_ms())
                .is_err();
            self.inspect_workspace();
        }
    }
    fn show_bot(&mut self, id: u64, r: Rect) {
        if !self.bot.page(id).created {
            if let Err(e) = self.native.create(id, 0, r, &view::bot(id == TIP)) {
                eprintln!("无法创建 dodo 窗口 {e}");
                return;
            }
            self.bot.page(id).created = true;
        }
        self.native.show(id, r, true, id == CHAT);
        self.bot.page(id).rect = Some(r);
        if id == TIP && self.bot.rect(CHAT).is_some() {
            // 预览不重连、不刷新工作台的授权确认标识，也不改变工作台焦点。
            self.sync_bot_pages([TIP]);
            return;
        }
        self.start_chat();
        self.sync_bot();
    }
    pub(super) fn open_bot(&mut self) {
        let Some(m) = nearest(&self.displays, self.pointer()) else {
            return;
        };
        self.hide_bot(TIP);
        self.bot.screen = Some(m.id);
        #[cfg(target_os = "macos")]
        let m = avoid_dock(m, self.surfaces.get(&m.id).and_then(|s| s.area.dock));
        self.bot.restore = None;
        self.bot.minimized = false;
        self.bot.project.refresh();
        self.show_bot(CHAT, place(m, None, 760.));
    }
    pub(super) fn open_bot_workspace(&mut self) {
        if !self.bot.session.using_codex() {
            self.notice("请先在 dodo 工作台切换到 Codex，再查看目录与权限。");
            return;
        }
        // 首次创建窗口时，等工作台就绪后随权限快照发送一次打开请求。
        self.bot.chat.open_workspace = true;
        if let Some(r) = self.bot.chat.rect {
            self.hide_bot(TIP);
            self.bot.chat.picking = false;
            self.bot.minimized = false;
            self.native.show(CHAT, r, true, true);
            self.sync_bot_pages([CHAT]);
        } else {
            self.open_bot();
            if self.bot.chat.rect.is_none() {
                self.bot.chat.open_workspace = false;
                self.notice("无法打开 dodo 工作台，请重试。");
            }
        }
    }
    #[cfg(target_os = "macos")]
    pub(super) fn reflow_bot(&mut self) {
        if self.bot.tip.rect.is_some() {
            self.bot.resize = true;
        }
        if let Some(r) = self.bot.rect(CHAT) {
            let center = Point::new(r.x + r.w / 2., r.y + r.h / 2.);
            if let Some(m) = nearest(&self.displays, Some(center)) {
                let m = avoid_dock(m, self.surfaces.get(&m.id).and_then(|s| s.area.dock));
                let bounds = if self.bot.restore.is_some() {
                    m.work
                } else if m.work.covers(r) {
                    r
                } else {
                    place(m, None, 760.)
                };
                self.native.show(CHAT, bounds, true, false);
                self.bot.chat.rect = Some(bounds);
                if self.bot.tip.rect.is_none() {
                    self.bot.screen = Some(m.id);
                }
            }
        }
    }
    fn resize_chat(&mut self, v: &Value) {
        let (Some(w), Some(h), Some(r)) = (
            v["width"].as_f64(),
            v["height"].as_f64(),
            self.native.bounds(CHAT),
        ) else {
            return;
        };
        let Some(m) = nearest(
            &self.displays,
            Some(Point::new(r.x + r.w / 2., r.y + r.h / 2.)),
        ) else {
            return;
        };
        #[cfg(target_os = "macos")]
        let m = avoid_dock(m, self.surfaces.get(&m.id).and_then(|s| s.area.dock));
        let s = m.ratio();
        let w = (w.max(420.) * s).round().min(m.work.w);
        let h = (h.max(350.) * s).round().min(m.work.h);
        let bounds = Rect::new(
            r.x.clamp(m.work.x, (m.work.right() - w).max(m.work.x)),
            r.y.clamp(m.work.y, (m.work.bottom() - h).max(m.work.y)),
            w,
            h,
        );
        if r != bounds {
            self.native.show(CHAT, bounds, true, false);
            self.bot.chat.rect = Some(bounds);
        }
    }
    fn zoom_bot(&mut self) {
        let Some(r) = self.native.bounds(CHAT) else {
            return;
        };
        let center = Point::new(r.x + r.w / 2., r.y + r.h / 2.);
        let Some(m) = nearest(&self.displays, Some(center)) else {
            return;
        };
        #[cfg(target_os = "macos")]
        let m = avoid_dock(m, self.surfaces.get(&m.id).and_then(|s| s.area.dock));
        let bounds = if let Some(previous) = self.bot.restore.take() {
            if m.work.covers(previous) {
                previous
            } else {
                place(m, None, 760.)
            }
        } else {
            self.bot.restore = Some(r);
            m.work
        };
        self.native.show(CHAT, bounds, true, true);
        self.bot.chat.rect = Some(bounds);
        self.sync_bot();
    }
    pub(super) fn bot_attachments(&mut self, ticket: u64, paths: Vec<std::path::PathBuf>) {
        if let Some((_, v)) = self.bot.file_request.take_if(|(id, _)| *id == ticket)
            && self.bot.chat.rect.is_some()
            && self.bot.chat.ready
            && self.isolated.is_none()
        {
            self.bot.session.poll();
            self.bot.session.attach(&v, paths);
            if v["kind"] == "chooseProject" {
                self.start_chat();
            }
            self.sync_bot();
        }
    }
    fn leave_workbench(&mut self) {
        if self.bot.rect(CHAT).is_some() && self.bot.tip.rect.is_some() {
            self.hide_bot(TIP);
        }
        self.bot.file_request = None;
        self.bot.chat.open_workspace = false;
        self.bot.restore = None;
        self.bot.minimized = false;
    }
    pub(super) fn hide_bot(&mut self, id: u64) {
        if id == CHAT {
            self.leave_workbench();
        }
        if let Some(r) = self.bot.page(id).rect.take() {
            // 浮窗隐藏后 WebView 会复用，显式停掉额度动画和倒计时。
            if id == TIP && self.bot.tip.ready {
                self.native.send(TIP, r#"{"kind":"tipHidden"}"#);
            }
            self.native.show(id, r, false, false);
        }
        self.bot.editing = false;
        self.bot.page(id).picking = false;
        self.bot.page(id).review = None;
        self.bot.resize = false;
        self.bot.pinned = id == CHAT && self.bot.session.waiting();
        self.bot.hover = None;
        self.bot.preview_rows = None;
        self.bot.until = 0;
    }
    pub(super) fn bot_lost(&mut self, id: u64) {
        if id == CHAT {
            self.leave_workbench();
        }
        self.native.close(id);
        *self.bot.page(id) = Page::default();
        self.bot.hover = None;
        self.bot.preview_rows = None;
        self.bot.pinned = false;
        self.bot.editing = false;
        self.bot.resize = false;
    }
    pub(super) fn bot_appearance(&self) -> Value {
        self.bot.session.appearance()
    }
    pub(super) fn change_bot_appearance(&mut self, v: &Value) {
        if self.bot.session.save_appearance(&v["value"]) {
            self.sync_bot();
        } else {
            self.notice("模型选择器外观保存失败，已恢复原设置。");
        }
        self.reply_bot_appearance(v);
    }
    pub(super) fn reply_bot_appearance(&mut self, v: &Value) {
        self.panel_send(json!({
            "kind":"appearance", "ticket":v["ticket"].as_u64(), "value":self.bot_appearance()
        }));
    }
    fn sync_bot(&mut self) {
        self.sync_bot_pages([CHAT, TIP]);
    }
    fn sync_bot_pages(&mut self, pages: impl IntoIterator<Item = u64>) {
        for id in pages {
            if self.bot.rect(id).is_some() && self.bot.page(id).ready {
                let picking = self.bot.page(id).picking;
                let mut data = self
                    .bot
                    .session
                    .snapshot(id == TIP && (!self.bot.editing || !self.bot.quick_result), picking);
                let view = &self.bot.workspace;
                let mut access = self.bot.session.access_snapshot(id == CHAT);
                access["saved"] = json!(view.saved.is_some());
                access["warning"] = json!(view.warning);
                if id == CHAT {
                    data["zoomed"] = json!(self.bot.restore.is_some());
                    if std::mem::take(&mut self.bot.chat.focus_chat) {
                        data["focusChat"] = json!(true);
                    }
                    if std::mem::take(&mut self.bot.chat.open_workspace) {
                        data["openWorkspace"] = json!(true);
                    }
                    if let Some(dir) = data["project"].as_str() {
                        let git = self.bot.project.request(std::path::Path::new(dir)).clone();
                        data["git"] = git;
                    } else {
                        self.bot.project = Default::default();
                    }
                    self.bot.session.composer_snapshot(&mut data);
                    if let Some(key) = self.bot.chat.review {
                        if data["approval"]["key"] == key {
                            self.bot.chat.review = None;
                        } else {
                            data["reviewChanged"] = json!(true);
                        }
                    }
                    access["history"] = view.history.clone();
                    access["revision"] = json!(view.revision);
                    access["confirmation"] = json!(view.confirmation);
                    access["path"] = json!(self.bot.session.workspace());
                    access["retry"] = json!(view.retry);
                    access["canGrant"] = json!(
                        view.presented.is_some() && !view.retry && self.bot.session.can_grant()
                    );
                } else {
                    data.as_object_mut().unwrap().remove("cwd");
                    data.as_object_mut().unwrap().remove("project");
                    if let Some(a) = data["approval"].as_object_mut() {
                        a.remove("detail");
                        if a.get("review") == Some(&Value::Bool(true)) {
                            a.insert("accept".into(), json!(false));
                        }
                    }
                }
                if data["provider"] == "Codex" {
                    data["access"] = access;
                }
                if id == TIP {
                    self.bot.tip_snapshot(&mut data);
                }
                self.native.send(id, &data.to_string());
            }
        }
    }
    pub(super) fn bot_message(&mut self, id: u64, text: &str) {
        if !self.bot.page(id).created || text.len() > 65536 {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let kind = v["kind"].as_str().unwrap_or("");
        if kind == "ready" {
            self.bot.page(id).ready = true;
            if id == TIP && self.bot.rect(CHAT).is_some() {
                self.sync_bot_pages([TIP]);
                return;
            }
            self.bot.session.poll();
            self.sync_bot();
            return;
        }
        if self.bot.rect(id).is_none() || !self.bot.page(id).ready {
            return;
        }
        // 工作台可见时，悬停预览只能刷新额度或定位到列表里的会话。
        if id == TIP && matches!(kind, "refresh" | "openRecent") {
            if self.bot.preview_rows.is_some() && v.get("attachments").is_none() {
                self.bot.session.poll();
                if self.bot.can_preview() {
                    if kind == "refresh" {
                        self.bot.session.command(&v, true);
                    } else if self.bot.session.open_recent(&v) {
                        self.bot.chat.focus_chat = true;
                        self.bot.chat.review = None;
                        self.bot.chat.picking = false;
                        self.bot.chat.open_workspace = false;
                        if let Some(r) = self.bot.chat.rect {
                            self.hide_bot(TIP);
                            self.bot.minimized = false;
                            self.bot.project.refresh();
                            self.show_bot(CHAT, r);
                        } else {
                            self.open_bot();
                        }
                        return;
                    }
                }
                self.sync_bot();
            }
            return;
        }
        if id == TIP && self.bot.rect(CHAT).is_some() && kind != "hide" {
            return;
        }
        match kind {
            "hide" => self.hide_bot(id),
            "open" if id == TIP => {
                self.bot.session.poll();
                self.bot.chat.review = v["approvalKey"].as_u64();
                self.open_bot();
            }
            "move" if id == CHAT && self.bot.restore.is_none() => self.native.move_chat(),
            "zoom" if id == CHAT && !self.bot.chat.picking => self.zoom_bot(),
            "minimize" if id == CHAT && !self.bot.chat.picking => self.native.minimize_chat(),
            "resize" if id == CHAT && self.bot.restore.is_none() && !self.bot.chat.picking => {
                self.resize_chat(&v)
            }
            "compose" if id == TIP && !self.bot.tip.picking && !self.bot.session.waiting() => {
                self.bot.session.poll();
                if self.bot.session.waiting() {
                    self.sync_bot();
                    return;
                }
                if self.bot.session.leave_blocked_chat() {
                    self.start_chat();
                }
                self.bot.quick_result = self.bot.session.busy();
                self.bot.editing = true;
                self.bot.resize = true;
                if let Some(r) = self.bot.tip.rect {
                    self.native.show(TIP, r, true, true);
                }
                self.sync_bot();
            }
            "blur" if id == TIP && self.bot.editing => {
                self.bot.editing = false;
                self.bot.resize = true;
                self.bot.until = self.ms() + 520;
                self.sync_bot();
            }
            "picker" => {
                self.bot.session.poll();
                let open = v["open"] == true && !self.bot.session.busy();
                self.picker(id, open);
                // 仅主动点击浮窗选择器时取焦，空列表也能按 Esc 返回。
                if open
                    && id == TIP
                    && !self.bot.editing
                    && let Some(r) = self.bot.tip.rect
                {
                    self.native.show(TIP, r, true, true);
                }
                self.sync_bot();
            }
            "models" | "piLevels" | "loginAgy" | "selectModel"
                if self.bot.page(id).picking =>
            {
                self.bot.session.poll();
                let prev = self.bot.session.revision();
                if id == TIP && kind == "selectModel" {
                    self.bot.session.quick_select(&v);
                } else {
                    self.bot.session.picker_command(&v);
                }
                if self.bot.session.revision() != prev {
                    self.inspect_workspace();
                }
                if self.bot.session.busy() {
                    self.picker(id, false);
                }
                self.sync_bot();
            }
            _ if self.bot.page(id).picking => {}
            "refreshProject" if id == CHAT => {
                self.bot.project.refresh();
                self.sync_bot();
            }
            "chooseFiles" | "chooseFolder" | "chooseProject"
                if id == CHAT && self.isolated.is_none() =>
            {
                self.bot.session.poll();
                if self.bot.file_request.is_none() && self.bot.session.can_attach(&v) {
                    self.bot.file_ticket += 1;
                    let purpose = match kind {
                        "chooseProject" => platform::ChatPicker::Project,
                        "chooseFolder" => platform::ChatPicker::Folder,
                        _ => platform::ChatPicker::Files,
                    };
                    self.bot.file_request = Some((self.bot.file_ticket, v));
                    self.native
                        .choose_attachments(self.bot.file_ticket, purpose);
                }
                self.sync_bot();
            }
            "removeFile" | "hideReferences" | "listReferences" | "addReference"
            | "adoptProject" | "clearProject" | "startDelegate"
                if id == CHAT && self.isolated.is_none() =>
            {
                self.bot.session.poll();
                self.bot.session.composer_command(&v);
                if matches!(kind, "adoptProject" | "clearProject") {
                    self.start_chat();
                }
                self.sync_bot();
            }
            "grantWorkspace" | "revokeWorkspace" | "sessionAccess" if id == CHAT => {
                self.bot.session.poll();
                self.change_workspace(&v);
                self.sync_bot();
            }
            "answer" | "decideApproval" | "send" | "stop" | "retry" | "new" | "refresh"
            | "delegate"
                if id == CHAT
                    || matches!(kind, "answer" | "decideApproval")
                    || (self.bot.editing && matches!(kind, "send" | "stop" | "retry")) =>
            {
                if id == TIP && v.get("attachments").is_some() {
                    return;
                }
                // 待发草稿还在本地。先消费停止请求，避免轮询刚好收到就绪回执并发出消息。
                if self.bot.session.cancel_quick_draft(&v) {
                    self.sync_bot();
                    return;
                }
                // Apply queued server changes before acting on a WebView snapshot.
                self.bot.session.poll();
                if id == CHAT {
                    self.bot.chat.review = None;
                }
                if id == TIP && kind == "send" {
                    if self.bot.session.quick_send(&v) {
                        self.bot.quick_result = true;
                        self.bot.chat.focus_chat = true;
                        self.start_chat();
                    }
                } else {
                    self.bot
                        .session
                        .command(&v, id == TIP && matches!(kind, "answer" | "decideApproval"));
                    if kind == "new" {
                        self.start_chat();
                    }
                }
                self.sync_bot();
            }
            _ => {}
        }
    }
    fn picker(&mut self, id: u64, open: bool) {
        self.bot.page(id).picking = open;
        if id == TIP {
            self.bot.resize = true;
            self.bot.until = self.ms() + 900;
        }
    }
    fn hover_over_chat(&self, p: Point) -> Option<u64> {
        // 工作台会挡住鼠标捕获窗，铺满屏幕时也要能预览。只检查可见轮廓，不接管点击。
        if !self.bot.rect(CHAT)?.contains(p) || self.native.left_pressed() {
            return None;
        }
        self.surfaces.values().find_map(|s| {
            let m = s.display.monitor;
            let target = s
                .scene
                .dodo
                .target(&s.scene.ledges.ground, Some(m.point(p)))?;
            s.view(self.native.bounds(s.web), Some(p), self.native.bounds(0))
                .checked(target)
                .map(|_| m.id)
        })
    }
    pub(super) fn bot_tick(&mut self) {
        let now = self.ms();
        if now < self.bot.next {
            return;
        }
        self.bot.next = now + 45;
        for s in self.surfaces.values_mut() {
            s.scene.bot_enabled = true;
            s.scene.bot_hover = (self.bot.tip.rect.is_some()
                && self.bot.screen == Some(s.display.monitor.id))
                || self
                    .bot
                    .hover
                    .is_some_and(|(id, _)| id == s.display.monitor.id);
        }
        let changed = self.bot.session.poll();
        let minimized = self.bot.chat.rect.is_some() && self.native.chat_minimized();
        if minimized != self.bot.minimized {
            self.bot.minimized = minimized;
            if minimized {
                self.hide_bot(TIP);
                self.bot.pinned = self.bot.session.waiting();
                self.bot.chat.picking = false;
            } else {
                self.hide_bot(TIP);
                self.bot.project.refresh();
                self.sync_bot();
            }
        }
        let refreshed =
            self.bot.rect(CHAT).is_some() && (self.bot.project.poll() || self.bot.project.due());
        if changed || refreshed {
            if self.bot.session.busy() {
                for id in [CHAT, TIP] {
                    if self.bot.page(id).picking {
                        self.picker(id, false);
                    }
                }
            }
            self.sync_bot()
        }
        let notice = self.bot.session.notice;
        let chat_open = self.bot.rect(CHAT).is_some();
        let fresh = !chat_open && notice != self.bot.last_notice;
        if chat_open {
            self.bot.last_notice = notice;
            self.bot.chat.rect = self.native.bounds(CHAT).or(self.bot.chat.rect);
        }
        if !self.screens_ready
            || !self.life.suspended.is_empty()
            || self.gate.down()
            || self.life.farewell.is_some()
        {
            let pending = self.bot.session.waiting() && (self.bot.pinned || fresh);
            self.hide_bot(TIP);
            self.bot.pinned = pending;
            return;
        }
        self.bot.last_notice = notice;
        let pointer = self.pointer();
        let over = self
            .gate
            .lease
            .filter(|l| l.key.id == crate::hit::DODO && pointer.is_some_and(|p| l.rect.contains(p)))
            .map(|l| l.key.owner.screen)
            .or_else(|| self.hover_over_chat(pointer?));
        let hovered = self.bot.track_hover(over, now);
        if fresh {
            if hovered.is_none() {
                self.bot.preview_rows = None;
            }
            self.bot.pinned = self.bot.session.waiting();
            self.bot.until = now + if self.bot.pinned { 0 } else { 4000 };
        }
        if !self.bot.session.waiting() && self.bot.pinned {
            self.bot.pinned = false;
            self.bot.resize = true;
            self.bot.until = now + 900;
        }
        if pointer.is_some_and(|p| self.bot.tip.rect.is_some_and(|r| r.contains(p)))
            || over.is_some() && self.bot.tip.rect.is_some()
        {
            self.bot.until = now + if self.bot.tip.picking { 1500 } else { 520 };
        }
        if !self.bot.pinned && !self.bot.editing && now >= self.bot.until && hovered.is_none() {
            if self.bot.tip.rect.is_some() {
                self.hide_bot(TIP)
            }
            return;
        }
        if self.bot.tip.rect.is_some() && !fresh && !self.bot.resize {
            let still_visible = self
                .bot
                .screen
                .and_then(|id| self.surfaces.get(&id))
                .is_some_and(|s| s.visible && s.scene.dodo.visible && !s.scene.dodo.bird());
            if !still_visible {
                self.hide_bot(TIP);
            }
            return;
        }
        let chosen = hovered.or(self.bot.screen);
        let Some((id, s)) = self
            .surfaces
            .iter()
            .filter(|(_, s)| s.visible && s.scene.dodo.visible && !s.scene.dodo.bird())
            .max_by_key(|(id, s)| (Some(**id) == chosen, s.display.monitor.primary))
        else {
            return;
        };
        let m = s.display.monitor;
        let Some(bounds) = s.scene.dodo.bounds(&s.scene.ledges.ground) else {
            return;
        };
        self.bot.screen = Some(*id);
        self.bot.resize = false;
        let height = self.bot.tip_height();
        #[cfg(target_os = "macos")]
        let (safe, anchor) = (avoid_dock(m, s.area.dock), m.global(bounds));
        #[cfg(windows)]
        let (safe, anchor) = {
            // Reserve the fully raised position once; never move choices under the mouse.
            let mut safe = m;
            let clearance = self.native.bottom_tray_height(m);
            safe.work.h = (safe.work.h - clearance).max(1.);
            let mut anchor = m.global(bounds);
            if (self.bot.session.waiting() || self.bot.tip.picking || self.bot.editing)
                && s.scene.dodo.events.perch.is_none()
            {
                let raised = (s.area.ground.bottom() - s.scene.ledges.ground.y) * m.ratio();
                anchor.y -= (clearance - raised).max(0.);
            }
            (safe, anchor)
        };
        self.show_bot(TIP, place(safe, Some(anchor), height));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quick_editor_hides_the_previous_chat_and_never_offers_to_forward_it() {
        let mut bot = Bot::new(&std::env::temp_dir().join("xueqi-hover-test"));
        bot.editing = true;
        bot.tip.picking = true;
        let mut data = json!({"title":"旧问题","messages":[{"role":"user","text":"旧问题"}],
            "plan":[{"status":"completed"}],"access":{"current":true},
            "picker":{"pi":{"handoff":true},"codex":{"handoff":true},"antigravity":{"handoff":true}}});
        bot.tip_snapshot(&mut data);
        assert_eq!(data["title"], "新对话");
        assert_eq!(data["messages"], json!([]));
        assert!(data["plan"].is_null());
        assert_eq!(data["access"]["current"], false);
        for provider in ["pi", "codex", "antigravity"] {
            assert_eq!(data["picker"][provider]["handoff"], false);
        }
    }
    #[test]
    fn hover_preview_requires_a_dwell_and_follows_workbench_visibility() {
        let mut bot = Bot::new(&std::env::temp_dir().join("xueqi-hover-test"));
        assert_eq!(bot.tip_height(), 234.);
        bot.chat.rect = Some(Rect::new(0., 0., 1040., 760.));
        assert_eq!(bot.track_hover(Some(1), 0), None);
        assert_eq!(bot.track_hover(Some(1), 349), None);
        assert_eq!(bot.track_hover(Some(2), 350), None);
        assert_eq!(bot.track_hover(None, 600), None);
        assert_eq!(bot.preview_rows, None);
        assert_eq!(bot.track_hover(Some(2), 700), None);
        assert_eq!(bot.track_hover(Some(2), 1050), Some(2));
        assert_eq!(bot.preview_rows, Some(0));
        assert_eq!(bot.tip_height(), 96.);
        bot.screen = Some(2);
        bot.resize = false;
        assert_eq!(bot.track_hover(Some(2), 1100), Some(2));
        assert!(!bot.resize);
        assert_eq!(bot.track_hover(Some(1), 1150), None);
        assert_eq!(bot.track_hover(Some(1), 1500), Some(1));
        assert!(bot.resize);
        bot.preview_rows = Some(3);
        bot.preview_extra = 118;
        assert_eq!(bot.tip_height(), 225.);
        bot.minimized = true;
        assert_eq!(bot.tip_height(), 311.);
        bot.editing = true;
        assert_eq!(bot.tip_height(), 364.);
        bot.tip.picking = true;
        assert_eq!(bot.tip_height(), 330.);
    }
    #[test]
    fn hover_preview_keeps_quota_and_leaves_decisions_to_the_workbench() {
        let mut bot = Bot::new(&std::env::temp_dir().join("xueqi-hover-test"));
        let mut notice = json!({"question":{"key":1}});
        bot.tip_snapshot(&mut notice);
        assert!(notice.get("recent").is_none());
        assert_eq!(notice["question"]["key"], 1);
        bot.chat.rect = Some(Rect::new(0., 0., 1040., 760.));
        bot.preview_rows = Some(3);
        let mut data = json!({"approval":{"key":2},"question":{"key":1},"limits":{"primary":{"usedPercent":23}}});
        bot.tip_snapshot(&mut data);
        assert_eq!(data["previewOnly"], true);
        assert!(data["approval"].is_null() && data["question"].is_null());
        assert_eq!(data["limits"]["primary"]["usedPercent"], 23);
        assert_eq!(data["recent"], json!([]));
        assert!(bot.resize);
        assert_eq!(bot.tip_height(), 162.);
        bot.resize = false;
        bot.tip_snapshot(&mut json!({"provider":"Antigravity","tokens":0}));
        assert!(bot.resize);
        assert_eq!(bot.tip_height(), 96.);
        let mut pi = json!({"provider":"Pi","tokens":42});
        bot.tip_snapshot(&mut pi);
        assert!(pi["tokens"].is_null());
        assert_eq!(bot.tip_height(), 44.);
        bot.tip_snapshot(&mut json!({"provider":"Pi","error":"连接失败"}));
        assert_eq!(bot.tip_height(), 48.);
        bot.preview_rows = None;
        let mut notice = json!({"provider":"Pi","tokens":42});
        bot.tip_snapshot(&mut notice);
        assert_eq!(notice["tokens"], 42);
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn mac_dock_uses_screen_points_and_never_subtracts_twice() {
        use crate::geometry::{Dock, Edge};
        let bounds = Rect::new(-1440., -50., 1440., 900.);
        let m = Monitor { id: 4, bounds, work: bounds, dpi: 2., windows: false, primary: false };
        for (edge, rect) in [
            (Edge::Bottom, Rect::new(360., 830., 720., 70.)),
            (Edge::Left, Rect::new(0., 100., 70., 640.)),
            (Edge::Right, Rect::new(1370., 100., 70., 640.)),
        ] {
            let dock = Some(Dock { edge, rect });
            let safe = avoid_dock(m, dock);
            assert_eq!(avoid_dock(safe, dock).work, safe.work);
            assert!(!safe.work.overlaps(m.global(rect)));
            assert_eq!(place(safe, None, 760.).w, 1040.);
            assert_eq!(place(safe, Some(m.global(rect)), 398.).w, 338.);
        }
    }
    #[test]
    fn popup_stays_inside_scaled_work_area() {
        for left in [-1920., 0.] {
            let area = Rect::new(left, -110., 1920., 980.);
            let monitor = Monitor {
                id: 2,
                bounds: area,
                work: area,
                dpi: 1.5,
                windows: true,
                primary: false,
            };
            for dpi in [1., 1.5, 2.] {
                let workbench = place(Monitor { dpi, ..monitor }, None, 760.);
                assert!(area.covers(workbench));
                assert_eq!(workbench.w, (1040. * dpi).min(area.w));
                assert_eq!(workbench.h, (760. * dpi).min(area.h));
            }
            for x in [area.x, area.right() - 85.] {
                for y in [area.y, area.bottom() - 85.] {
                    let pet = Rect::new(x, y, 85., 85.);
                    for dpi in [1., 1.25, 1.5, 1.75, 2.] {
                        let card = place(Monitor { dpi, ..monitor }, Some(pet), 368.);
                        assert!(area.covers(card) && !card.overlaps(pet));
                        assert_eq!(card.w, (338. * dpi).round());
                    }
                }
            }
        }
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "requires interactive Windows desktop and WebView2"]
    fn native_bot_windows() {
        let root = std::env::current_dir()
            .unwrap()
            .join("target")
            .join("bot-preview");
        std::fs::create_dir_all(&root).unwrap();
        let mut native = Native::start(platform::SessionMode::Scripted, &root).unwrap();
        let m = nearest(&native.displays(), None).unwrap();
        for id in [CHAT, TIP] {
            let area = m.work;
            let anchor = Rect::new(area.x + area.w * 0.5, area.bottom() - 100., 64., 64.);
            let r = if id == CHAT {
                place(m, None, 760.)
            } else {
                place(m, Some(anchor), 368.)
            };
            let probe = concat!(include_str!("../../tests/native/progress.js"), include_str!("../../tests/native/stream.js"), include_str!("../../tests/native/picker.js"), include_str!("../../tests/native/composer.js"), include_str!("../../tests/native/decisions.js"), r#"
                const receiveTest = window.xqPacket;
                window.xqPacket = async raw => {
                    if (document.body.classList.contains('chat')) {
                        await checkProgress(receiveTest, EXPECT_REACT);
                        await checkStream(receiveTest, EXPECT_REACT);
                        post({kind:'pickerChecked', expected:await checkPicker(receiveTest, EXPECT_REACT)});
                        await checkComposer(receiveTest, EXPECT_REACT);
                    }
                    receiveTest(raw);
                    const el=document.querySelector('#question button');
                    if(el)el.click()
                };
            </script>"#).replace("EXPECT_REACT", &cfg!(feature = "dodo-react").to_string());
            let html = view::bot(id == TIP).replace("</script>", &probe);
            native.create(id, 0, r, &html).unwrap();
            native.show(id, r, true, false);
            let now = Instant::now();
            let mut answered = false;
            let mut picker_packets = Vec::new();
            let mut echo_composer = false;
            while now.elapsed().as_secs() < 12 && !answered {
                native.pump(0.02);
                while let Some(event) = platform::next() {
                    match event {
                        Event::Lost(page) if page == id => panic!("lost webview {page}"),
                        Event::Web(page, raw) if page == id => {
                            let v: Value = serde_json::from_str(&raw).unwrap();
                            match v["kind"].as_str(){
                                Some("composerBegin" | "composerEnd") if id == CHAT => echo_composer = v["kind"] == "composerBegin",
                                Some(kind) if echo_composer && kind != "error" => native.send(id, &raw),
                                Some("ready")=>native.send(id,&json!({"ready":true,"status":"测试","busy":true,"messages":[],"question":{"key":19,"text":"测试选项","options":[{"label":"蓝色"}]},"plan":[]}).to_string()),
                                Some("answer")=>{assert_eq!(v["text"],"蓝色");assert_eq!(v["key"],19);answered=true}
                                Some("picker" | "models" | "piLevels" | "loginAgy" | "selectModel") => picker_packets.push(v),
                                Some("pickerChecked") => assert_eq!(json!(picker_packets), v["expected"]),
                                Some("error")=>panic!("web error {v}"),
                                _=>{}
                            }
                        }
                        _ => {}
                    }
                }
            }
            assert!(answered && native.bounds(id).is_some());
            native.close(id);
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires interactive Windows desktop and WebView2"]
    fn native_window_pickers() {
        let root = std::env::current_dir().unwrap().join("target/bot-preview");
        std::fs::create_dir_all(&root).unwrap();
        let mut native = Native::start(platform::SessionMode::Scripted, &root).unwrap();
        let m = nearest(&native.displays(), None).unwrap();
        let anchor = Rect::new(m.work.x + m.work.w / 2., m.work.bottom() - 94., 64., 64.);
        for id in [CHAT, TIP] {
            let card = |height| {
                if id == TIP {
                    place(m, Some(anchor), height)
                } else {
                    place(m, None, 760.)
                }
            };
            let html=view::bot(id == TIP).replace("</script>", r#"
            window.chrome.webview.addEventListener('message',e=>{
              const s=typeof e.data==='string'?JSON.parse(e.data):e.data;
              const $=s=>document.querySelector(s);
              const deadline=performance.now()+1500;
              requestAnimationFrame(function check(){
                // WebView2 can deliver the message one frame before the host resize.
                if (s.picking && $('#prompt') && innerHeight < 310 && performance.now()<deadline) {
                  requestAnimationFrame(check);
                  return;
                }
                if(document.body.scrollWidth>innerWidth+1 || document.body.scrollHeight>innerHeight+1) throw Error('window overflow');
                if(s.delegation){
                  if(!$('#delegateReview').open || !$('#delegateApprove').getBoundingClientRect().width) throw Error('missing review');
                  $('#delegateText').value='edited task';
                  $('#delegateApprove').click();
                }else if(s.picking){
                  if ($('#effortSettings, #applyModel, .sheet-title, .sheet-foot')) throw Error('obsolete picker controls');
                  const tier = $('#tiers button:last-child').getBoundingClientRect();
                  if (!tier.width || tier.bottom > innerHeight || tier.right > innerWidth) throw Error('tier out of bounds '+JSON.stringify(tier));
                  if (s.route) return $('#modelList button').click();
                  $('#tiers button:last-child').click();
                }else if(!s.route){
                  if(!$('#prompt')){
                    const model = $('#modelTrigger').getBoundingClientRect();
                    const send = $('#send').getBoundingClientRect();
                    if(model.right > send.left || send.left - model.right > 14 || Math.abs(model.top - send.top) > 5) throw Error('model button misplaced');
                    if($('.row').innerText.includes('换行')) throw Error('unexpected shortcut hint');
                  }
                  $('#modelTrigger').click();
                }else if($('#prompt') && !s.editing){
                  $('#prompt').click();
                }else{
                  if(document.activeElement!==$('textarea'))throw Error('no editor focus');
                  if($('#collaborate')) $('#collaborate').click();
                  $('textarea').value='local verification';
                  $('textarea').dispatchEvent(new Event('input'));
                  $('#send').click();
                }
              });
            });
        </script>"#);
            native.create(id, 0, card(234.), &html).unwrap();
            native.show(id, card(234.), true, id == CHAT);
            let mut state = json!({"ready":true,"status":"就绪","title":"雪栖","provider":"Codex","route":0,"action":3,"busy":false,"messages":[],"canCollaborate":true,
            "picker":{"selected":null,"locked":false,"codex":{"models":[{"id":"model","name":"A","efforts":["low","high"],"default":"low"}]},"antigravity":{"models":[]}}});
            let now = Instant::now();
            let mut sent = false;
            while now.elapsed().as_secs() < 12 && !sent {
                native.pump(0.01);
                while let Some(event) = platform::next() {
                    if let Event::Web(page, raw) = event
                        && page == id
                    {
                        let v: Value = serde_json::from_str(&raw).unwrap();
                        match v["kind"].as_str() {
                            Some("ready") => {}
                            Some("picker") => {
                                assert_eq!(v["open"], state["route"] == 0);
                                state["picking"] = v["open"].clone();
                                if id == TIP {
                                    let height = if v["open"] == true { 330. } else { 234. };
                                    native.show(id, card(height), true, false);
                                }
                            }
                            Some("selectModel") => {
                                assert_eq!(
                                    v["choice"],
                                    json!({"provider":"codex","model":"model","effort":"high"})
                                );
                                state["route"] = json!(1);
                                state["picker"]["selected"] = v["choice"].clone();
                            }
                            Some("compose") => {
                                state["editing"] = json!(true);
                                native.show(TIP, card(364.), true, true);
                            }
                            Some("send") => {
                                assert_eq!(v["route"], 1);
                                assert_eq!(v["action"], 3);
                                assert_eq!(v["text"], "local verification");
                                if id == TIP {
                                    sent = true;
                                    break;
                                }
                                assert_eq!(v["collaborate"], true);
                                state["busy"] = json!(true);
                                state["action"] = json!(4);
                                state["delegation"] = json!({"id":9,"target":"antigravity","name":"Antigravity",
                                    "task":"test task","models":[{"id":"other","name":"B","efforts":["low","high"],"default":"high"}]});
                            }
                            Some("delegate") => {
                                assert_eq!(
                                    v,
                                    json!({"kind":"delegate","action":4,"route":1,"id":9,"decision":"approve",
                                    "text":"edited task","choice":{"provider":"antigravity","model":"other","effort":"high"}})
                                );
                                sent = true;
                                break;
                            }
                            Some("error") => panic!("page error {v}"),
                            _ => continue,
                        }
                        native.send(id, &state.to_string());
                    }
                }
            }
            native.close(id);
            assert!(sent, "did not receive a prompt in the selected route");
        }
    }
}
