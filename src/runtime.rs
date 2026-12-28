//! 主进程调度。外部时钟负责本地民用时间，所有决策可用毫秒时间戳重放。
use crate::{companion::Character, scene::Command, settings::Settings};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(any(windows, test))]
pub(crate) mod access;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    // 原样保留旧版收藏，避免保存其他偏好时覆盖历史记录。
    #[serde(skip_serializing_if = "Value::is_null")]
    pub christmas: Value,
    pub snoozed_until: u64,
    pub next_plow_at: u64,
    pub first_run: bool,
    pub folders: BTreeMap<PathBuf, Value>,
    #[cfg(any(windows, test))]
    #[serde(skip_serializing_if = "Value::is_null")]
    pub dodo_access: Value,
}
impl Default for State {
    fn default() -> Self {
        Self {
            christmas: Value::Null,
            snoozed_until: 0,
            next_plow_at: 0,
            first_run: true,
            folders: BTreeMap::new(),
            #[cfg(any(windows, test))]
            dodo_access: Value::Null,
        }
    }
}
impl State {
    pub fn from_value(v: &Value, external_copy: bool) -> Self {
        Self {
            christmas: v["christmas"].clone(),
            snoozed_until: v["snoozedUntil"].as_u64().unwrap_or(0),
            next_plow_at: v["nextPlowAt"].as_u64().unwrap_or(0),
            first_run: v["firstRun"].as_bool().unwrap_or(true),
            // 不从隔离副本继承授权。原样保留未知版本，但仅接受已知格式。
            #[cfg(any(windows, test))]
            dodo_access: if external_copy {
                Value::Null
            } else {
                v["dodoAccess"].clone()
            },
            folders: if external_copy {
                BTreeMap::new()
            } else {
                serde_json::from_value(v["folders"].clone()).unwrap_or_default()
            },
        }
    }
}
pub fn read_json(file: &Path) -> Value {
    if !crate::folders::regular(file).unwrap_or(false) {
        return Value::Null;
    }
    fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}
/// 同目录排他创建临时文件。失败时原文件完整保留，不跟随现有临时文件或符号链接。
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static SERIAL: AtomicU64 = AtomicU64::new(1);
    let Some(parent) = path.parent() else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    if path.is_symlink() || parent.is_symlink() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    fs::create_dir_all(parent)?;
    let (mut file, temp) = loop {
        let n = SERIAL.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(".xueqi-rust-{}-{n}.tmp", std::process::id()));
        let mut opts = OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&temp) {
            Ok(f) => break (f, temp),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temp, path)?;
    #[cfg(unix)]
    {
        fs::File::open(parent)?.sync_all()?;
    }
    Ok(())
}
#[derive(Debug, Clone)]
pub struct Store {
    pub root: PathBuf,
    pub settings: Settings,
    pub state: State,
    due: Option<u64>,
}
impl Store {
    pub fn open(root: PathBuf) -> Self {
        let settings = Settings::from_value(&read_json(&root.join("settings.json")), false);
        let value = read_json(&root.join("state.json"));
        let mut state = State::from_value(&value, false);
        // 损坏的首启、定时状态回退默认，图标恢复索引则独立保全。
        // 索引只在本应用授权写入时更新。读取索引不发起自动还原，也不访问旧配置。
        crate::folders::recover_index(
            &mut state.folders,
            read_json(&root.join("folder-index-rust.json")),
        );
        Self {
            root,
            settings,
            state,
            due: None,
        }
    }
    /// 仅供显式指定的隔离副本使用。禁止发现旧目录、携带旧图标路径或写入登录项。
    pub fn import_copy(&mut self, settings: &Value, state: &Value, now: u64) {
        let folders = std::mem::take(&mut self.state.folders);
        let login = self.settings.launch_at_login;
        self.settings = Settings::from_value(settings, true);
        self.settings.launch_at_login = login;
        self.state = State::from_value(state, true);
        self.state.folders = folders;
        self.dirty(now);
    }
    pub fn dirty(&mut self, now: u64) {
        self.due = Some(now.saturating_add(250));
    }
    pub fn flush_if_due(&mut self, now: u64) -> io::Result<bool> {
        if self.due.is_some_and(|t| now >= t) {
            self.flush()?;
            return Ok(true);
        }
        Ok(false)
    }
    pub fn flush_state(&self) -> io::Result<()> {
        atomic_write(
            &self.root.join("state.json"),
            &serde_json::to_vec_pretty(&self.state)?,
        )
    }
    pub fn flush(&mut self) -> io::Result<()> {
        atomic_write(
            &self.root.join("settings.json"),
            &serde_json::to_vec_pretty(&self.settings)?,
        )?;
        self.flush_state()?;
        self.due = None;
        Ok(())
    }
    pub fn snoozed(&self, now: u64) -> bool {
        self.state.snoozed_until > now
    }
    pub fn active(&self, now: u64) -> bool {
        self.settings.enabled && !self.snoozed(now)
    }
    pub fn panel_state(&self, now: u64) -> Value {
        serde_json::json!({
            "settings": self.settings,
            "runtime": {
                "active": self.active(now),
                "enabled": self.settings.enabled,
                "snoozedUntil": self.state.snoozed_until,
                "nextPlowAt": self.state.next_plow_at,
            }
        })
    }
    fn next(&self, now: u64) -> u64 {
        now.saturating_add(self.settings.plow_interval_min * 60_000)
    }
    pub fn setting(&mut self, key: &str, value: &Value, now: u64) -> Vec<Effect> {
        let mut effects = vec![];
        if !self.settings.apply(key, value) {
            return effects;
        }
        match key {
            "cursorInteraction" | "quality" | "dodo" | "dodoCharacter" => {
                effects.push(Effect::Reset)
            }
            "plowIntervalMin" => {
                let next = self.next(now);
                if self.state.next_plow_at == 0 || self.state.next_plow_at > next {
                    self.state.next_plow_at = next;
                }
            }
            "enabled" => {
                if self.settings.enabled {
                    self.wake(&mut effects)
                } else {
                    effects.push(Effect::Send(Command::Snooze));
                }
            }
            "launchAtLogin" => effects.push(Effect::Login(self.settings.launch_at_login)),
            _ => {}
        }
        self.dirty(now);
        effects.push(Effect::Settings);
        effects.push(Effect::Panel);
        effects
    }
    fn wake(&mut self, effects: &mut Vec<Effect>) {
        self.state.snoozed_until = 0;
        if self.settings.enabled {
            effects.push(Effect::Send(Command::Wake));
        }
    }
    pub fn action(
        &mut self,
        name: &str,
        arg: &Value,
        now: u64,
        tomorrow_8: u64,
        screen: u64,
    ) -> Vec<Effect> {
        if !self.settings.enabled && matches!(name, "bury" | "plow" | "dodo") {
            return vec![Effect::Notice("请先开启降雪")];
        }
        let mut out = vec![];
        match name {
            "dodo" => {
                return vec![if !self.active(now) {
                    Effect::Notice("请先恢复降雪")
                } else if !self.settings.dodo {
                    Effect::Notice("请先打开伙伴开关")
                } else {
                    Effect::Throw(screen)
                }];
            }
            "bury" | "plow" => {
                if !self.active(now) {
                    self.wake(&mut out);
                }
                if name == "plow" {
                    out.push(Effect::Send(Command::Plow));
                    self.state.next_plow_at = self.next(now);
                } else {
                    out.push(Effect::Send(Command::Bury));
                }
            }
            "clear" => return vec![Effect::Send(Command::Clear)],
            "snooze" => {
                let until = if arg == "tomorrow" {
                    tomorrow_8
                } else {
                    let minutes = if arg.as_u64() == Some(15) || arg == "15" {
                        15
                    } else {
                        60
                    };
                    now.saturating_add(minutes * 60000)
                };
                self.state.snoozed_until = until;
                out.push(Effect::Send(Command::Snooze));
            }
            "wake" => self.wake(&mut out),
            _ => return out,
        }
        self.dirty(now);
        out.push(Effect::Panel);
        out
    }
    pub fn tick(&mut self, now: u64) -> Vec<Effect> {
        let mut out = vec![];
        let mut changed = false;
        let mut publish = false;
        if self.state.snoozed_until != 0 && now >= self.state.snoozed_until {
            self.wake(&mut out);
            changed = true;
            publish = true;
        }
        if self.active(now) {
            let next = self.state.next_plow_at;
            if next == 0 || now >= next {
                if next != 0 && now - next <= 6 * 3_600_000 {
                    out.push(Effect::Send(Command::Timer));
                    publish = true;
                }
                self.state.next_plow_at = self.next(now);
                changed = true;
            }
        }
        if changed {
            self.dirty(now);
        }
        // 与原 tick 一致。首次设定或过旧重排只持久化，下一次显示面板时读取；
        // 实际派车以及定时恢复才会主动推送新状态。
        if publish {
            out.push(Effect::Panel);
        }
        out
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Reset,
    Send(Command),
    Throw(u64),
    Settings,
    Login(bool),
    Panel,
    Notice(&'static str),
    Show,
}
#[derive(Debug, Default)]
pub struct Lifecycle {
    pub suspended: BTreeSet<String>,
    pub farewell: Option<BTreeSet<u64>>,
    pub deadline: u64,
    pub started: u64,
    shown_once: bool,
}
impl Lifecycle {
    pub fn panel_opened(&mut self) {
        self.shown_once = true;
    }
    pub fn new(now: u64) -> Self {
        Self {
            started: now,
            ..Default::default()
        }
    }
    pub fn startup(&mut self, store: &mut Store, now: u64) -> Vec<Effect> {
        let mut out = vec![];
        if store.state.first_run {
            let elapsed = now.saturating_sub(self.started);
            if !self.shown_once && elapsed >= 900 {
                out.push(Effect::Show);
                self.shown_once = true;
            }
            if elapsed >= 5000 {
                store.state.first_run = false;
                store.dirty(now);
            }
        }
        out
    }
    pub fn power(&mut self, reason: &str, paused: bool) -> bool {
        if paused {
            self.suspended.insert(reason.into());
        } else {
            self.suspended.remove(reason);
        }
        !self.suspended.is_empty()
    }
    pub fn quit(
        &mut self,
        store: &Store,
        visible: impl IntoIterator<Item = u64>,
        now: u64,
    ) -> bool {
        if self.farewell.is_some()
            || !store.active(now)
            || !self.suspended.is_empty()
            || !store.settings.dodo
            || store.settings.dodo_character != Character::Dodo
        {
            return true;
        }
        let pending = visible.into_iter().collect::<BTreeSet<_>>();
        if pending.is_empty() {
            return true;
        }
        self.farewell = Some(pending);
        self.deadline = now + 1500;
        false
    }
    pub fn finished(&mut self, screen: u64) {
        if let Some(f) = &mut self.farewell {
            f.remove(&screen);
        }
    }
    pub fn can_exit(&self, now: u64) -> bool {
        self.farewell
            .as_ref()
            .is_some_and(|f| f.is_empty() || now >= self.deadline)
    }
}
