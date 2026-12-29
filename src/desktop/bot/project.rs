//! 工作台可见时在后台读取本地 Git。状态栏不触发 fetch，也不在绘制线程等待子进程。
use serde_json::{Value, json};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Project {
    cwd: PathBuf,
    snapshot: Value,
    pending: Option<mpsc::Receiver<Value>>,
    refreshed: Option<Instant>,
}

impl Project {
    pub(super) fn request(&mut self, cwd: &Path) -> &Value {
        if cwd != self.cwd {
            *self = Self {
                cwd: cwd.to_owned(),
                ..Default::default()
            };
        }
        if !cwd.is_absolute()
            || self.pending.is_some()
            || self.refreshed.is_some_and(|t| t.elapsed().as_secs() < 15)
        {
            return &self.snapshot;
        }
        self.refreshed = Some(Instant::now());
        let dir = self.cwd.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(inspect(&dir).unwrap_or(Value::Null));
        });
        &self.snapshot
    }

    pub(super) fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Value::Null,
        };
        self.pending = None;
        let changed = self.snapshot != result;
        self.snapshot = result;
        changed
    }

    pub(super) fn refresh(&mut self) {
        self.refreshed = None;
    }
    pub(super) fn due(&self) -> bool {
        self.cwd.is_absolute()
            && self.pending.is_none()
            && self.refreshed.is_none_or(|t| t.elapsed().as_secs() >= 15)
    }
}

pub(in crate::desktop) fn git(cwd: &Path, args: &[&str]) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/git");
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let git = std::env::split_paths(&std::env::var_os("PATH")?)
            .filter(|dir| dir.is_absolute() && !dir.starts_with(cwd))
            .map(|dir| dir.join("git.exe"))
            .find(|exe| exe.is_file())?;
        let mut cmd = Command::new(git);
        cmd.creation_flags(0x08000000);
        cmd
    };
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_EXTERNAL_DIFF",
    ] {
        cmd.env_remove(name);
    }
    let mut child = cmd
        .current_dir(cwd)
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdout.take()?.take(1024 * 1024 + 1);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if pipe.read_to_end(&mut bytes).is_ok() {
            let _ = tx.send(bytes);
        }
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                return rx
                    .recv_timeout(Duration::from_secs(1))
                    .ok()
                    .filter(|b| b.len() <= 1024 * 1024);
            }
            Ok(Some(_)) => return None,
            Ok(None) if start.elapsed().as_secs() < 4 => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn inspect(cwd: &Path) -> Option<Value> {
    if !cwd.ancestors().any(|p| p.join(".git").exists()) {
        return None;
    }
    let Some(status) = git(
        cwd,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--no-renames",
            "--untracked-files=all",
            "-z",
        ],
    ) else {
        return Some(json!({"notice":"Git 状态暂不可用，可能超时或结果过大"}));
    };
    let mut head = None;
    let mut oid = None;
    let mut behind = None;
    let mut ahead = None;
    let mut upstream = None;
    let mut other = Vec::new();
    for record in status.split(|b| *b == 0) {
        let row = String::from_utf8_lossy(record);
        if let Some(s) = row.strip_prefix("# branch.head ") {
            head = Some(s.to_owned())
        }
        if let Some(s) = row.strip_prefix("# branch.oid ") {
            oid = Some(s.to_owned())
        }
        if let Some(s) = row.strip_prefix("# branch.upstream ") {
            upstream = Some(s.to_owned())
        }
        if let Some(s) = row.strip_prefix("# branch.ab ") {
            let (a, b) = s.split_once(" -")?;
            ahead = a.strip_prefix('+')?.parse::<usize>().ok();
            behind = b.parse::<usize>().ok();
        }
        if let Some(s) = row.strip_prefix("? ") {
            other.push(s.to_owned())
        }
    }
    let head = head?;
    let oid = oid?;
    let unborn = oid == "(initial)";
    let short = oid.chars().take(8).collect::<String>();
    let branch = if head == "(detached)" {
        format!("HEAD · {short}")
    } else {
        head
    };
    let mut view = json!({"branch":branch,"behind":behind,"ahead":ahead,"upstream":upstream,
        "unborn":unborn,"untracked":other.len(),"other":other.iter().take(60).collect::<Vec<_>>()});
    if unborn {
        view["notice"] = json!("尚无提交，暂不统计相对 HEAD 的变化");
    } else if let Some(diff) = git(
        cwd,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--numstat",
            "-z",
            &oid,
            "--",
        ],
    )
    .and_then(|raw| numstat(&raw))
    {
        view["diff"] = diff;
    } else {
        view["notice"] = json!("改动统计暂不可用");
    }
    Some(view)
}

fn numstat(raw: &[u8]) -> Option<Value> {
    let (mut added, mut removed, mut count) = (0u64, 0u64, 0usize);
    let mut files = Vec::new();
    for record in raw.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let line = String::from_utf8_lossy(record);
        let mut parts = line.splitn(3, '\t');
        let (a, b, path) = (parts.next()?, parts.next()?, parts.next()?);
        let stats = if (a, b) == ("-", "-") {
            None
        } else {
            let plus = a.parse::<u64>().ok()?;
            let minus = b.parse::<u64>().ok()?;
            added = added.checked_add(plus)?;
            removed = removed.checked_add(minus)?;
            Some([plus, minus])
        };
        count += 1;
        if files.len() < 80 {
            files.push(json!({"path":path,"lines":stats}));
        }
    }
    Some(json!({"added":added,"removed":removed,"count":count,"files":files}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binary_and_odd_names_are_distinct_from_text() {
        let s = numstat(b"4\t2\ta\tb\0-\t-\tpic.png\0").unwrap();
        assert_eq!(s["added"], 4);
        assert_eq!(s["removed"], 2);
        assert_eq!(s["count"], 2);
        assert_eq!(s["files"][0]["path"], "a\tb");
        assert!(s["files"][1]["lines"].is_null());
        assert!(numstat(b"bad").is_none());
    }
    #[test]
    #[ignore = "读取当前工作树的本地 Git 状态"]
    fn local_checkout() {
        let state = inspect(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(state["branch"].is_string());
        assert!(state["diff"]["count"].is_number());
        println!(
            "branch={} count={} +{} -{} behind={}",
            state["branch"],
            state["diff"]["count"],
            state["diff"]["added"],
            state["diff"]["removed"],
            state["behind"]
        );
    }
    #[test]
    fn pending_refresh_and_late_results_are_scoped_to_the_directory() {
        let (tx, rx) = mpsc::channel();
        let mut project = Project {
            cwd: std::env::current_dir().unwrap(),
            pending: Some(rx),
            refreshed: Some(Instant::now()),
            ..Default::default()
        };
        project.refresh();
        assert!(!project.due());
        tx.send(Value::Null).unwrap();
        assert!(!project.poll());
        assert!(project.due());
        let (tx, rx) = mpsc::channel();
        project.pending = Some(rx);
        assert!(project.request(Path::new("")).is_null());
        assert!(tx.send(json!({"branch":"old"})).is_err());
        assert!(!project.due());
    }

    #[test]
    fn no_repository_has_no_invented_branch() {
        assert!(inspect(Path::new("/")).is_none());
    }
}
