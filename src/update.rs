//! 从 GitHub Release 检查新版本。下载与校验在后台线程完成，主循环只轮询状态。
//! macOS 包只有临时签名，新版本在应用退出后由独立脚本换入原位置。
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread,
    time::Duration,
};

const FEED: &str = "https://api.github.com/repos/waterbird-i/xueqi/releases/latest";
const PREFIX: &str = "https://github.com/waterbird-i/xueqi/releases/download/";
const RELEASES: &str = "https://github.com/waterbird-i/xueqi/releases/latest";
const TAGS: &str = "https://github.com/waterbird-i/xueqi/releases/tag/";
const EVERY_MS: u64 = 6 * 3_600_000;

pub fn parse_version(text: &str) -> Option<[u64; 3]> {
    let text = text.trim();
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut out = [0; 3];
    for slot in &mut out {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = part.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}
pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    MacZip,
    WinSetup,
    WinPortable,
}
pub fn pick_asset<'a>(assets: &'a [Value], flavor: Flavor, arch: &str) -> Option<&'a Value> {
    let mac = format!("macOS-{arch}");
    assets.iter().find(|a| {
        let Some(n) = a["name"].as_str() else {
            return false;
        };
        match flavor {
            Flavor::MacZip => n.contains(&mac) && n.ends_with(".zip"),
            Flavor::WinSetup => {
                arch == "x64" && n.contains("Windows-x64-Setup") && n.ends_with(".exe")
            }
            Flavor::WinPortable => {
                arch == "x64" && n.contains("Windows-x64-Portable") && n.ends_with(".exe")
            }
        }
    })
}
/// 兼容 `sha256sum` 与 `shasum -a 256` 的输出。
pub fn parse_sums(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (hash, rest) = line.trim_end().split_once(char::is_whitespace)?;
            let name = rest.trim_start().trim_start_matches('*');
            let hex =
                hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            (hex && !name.is_empty()).then(|| (name.to_owned(), hash.to_owned()))
        })
        .collect()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub version: String,
    pub page: Option<String>,
    /// 为空表示只能引导到下载页：缺安装包、缺校验清单或下载地址不属于本仓库。
    pub download: Option<(Asset, String)>,
}
pub fn plan_release(
    release: &Value,
    current: &str,
    flavor: Option<Flavor>,
    arch: &str,
    prefix: Option<&str>,
) -> Option<Plan> {
    if release["draft"] == true || release["prerelease"] == true {
        return None;
    }
    let tag = release["tag_name"].as_str()?;
    let version = tag.strip_prefix('v').unwrap_or(tag).to_owned();
    if !is_newer(&version, current) {
        return None;
    }
    let assets = release["assets"].as_array().map_or(&[][..], Vec::as_slice);
    let trusted = |a: &Value| {
        a["browser_download_url"]
            .as_str()
            .filter(|u| prefix.is_none_or(|p| u.starts_with(p)))
            .map(str::to_owned)
    };
    let package = flavor
        .and_then(|f| pick_asset(assets, f, arch))
        .and_then(|a| {
            Some(Asset {
                name: a["name"].as_str()?.to_owned(),
                size: a["size"].as_u64().unwrap_or(0),
                url: trusted(a)?,
            })
        });
    let sums = assets
        .iter()
        .find(|a| a["name"] == "SHA256SUMS")
        .and_then(trusted);
    Some(Plan {
        version,
        page: release["html_url"].as_str().map(str::to_owned),
        download: package.zip(sums),
    })
}

/// 最新版跳转的落地页只认本仓库的正式版本标签。
pub fn tag_from_page<'a>(url: &'a str, tags: &str) -> Option<&'a str> {
    let tag = url.trim().strip_prefix(tags)?;
    (tag.starts_with('v') && parse_version(tag).is_some()).then_some(tag)
}
/// 由同版 SHA256SUMS 拼出与 API 同构的发布信息。文件名要拼进下载地址，只收普通字符。
pub fn release_from_sums(tag: &str, page: &str, prefix: &str, sums: &str) -> Value {
    let plain = |n: &String| {
        n.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    let assets: Vec<Value> = parse_sums(sums)
        .into_keys()
        .filter(plain)
        .chain(["SHA256SUMS".to_owned()])
        .map(|name| {
            let url = format!("{prefix}{tag}/{name}");
            json!({"name": name, "size": 0, "browser_download_url": url})
        })
        .collect();
    json!({"tag_name": tag, "html_url": page, "assets": assets})
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Checking,
    Latest,
    Downloading,
    Ready,
    Manual,
    Error,
}
#[derive(Clone, Debug)]
pub struct Status {
    pub phase: Phase,
    pub version: Option<String>,
    pub progress: u8,
    pub page: String,
}
impl Status {
    fn new(phase: Phase, version: Option<&str>, progress: u8, page: &str) -> Self {
        Self {
            phase,
            version: version.map(str::to_owned),
            progress,
            page: page.to_owned(),
        }
    }
    pub fn to_json(&self) -> Value {
        let phase = match self.phase {
            Phase::Idle => "idle",
            Phase::Checking => "checking",
            Phase::Latest => "latest",
            Phase::Downloading => "downloading",
            Phase::Ready => "ready",
            Phase::Manual => "manual",
            Phase::Error => "error",
        };
        json!({"phase":phase,"version":self.version,"progress":self.progress,"page":self.page})
    }
}

struct Ready {
    home: PathBuf,
    next: PathBuf,
}
enum Message {
    Status(Status),
    Ready(Ready),
}
#[derive(Clone)]
struct Job {
    feed: String,
    prefix: Option<String>,
    flavor: Flavor,
    target: PathBuf,
    dir: PathBuf,
    manual: bool,
    local: bool,
}

#[cfg(target_os = "macos")]
fn detect() -> Option<(Flavor, PathBuf)> {
    let exe = std::env::current_exe().ok()?;
    let bundle = exe.parent()?.parent()?.parent()?.to_path_buf();
    (bundle.extension()? == "app").then_some((Flavor::MacZip, bundle))
}
#[cfg(windows)]
fn detect() -> Option<(Flavor, PathBuf)> {
    if let Some(launcher) = std::env::var_os("XQ_PORTABLE_LAUNCHER") {
        return Some((Flavor::WinPortable, PathBuf::from(launcher)));
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    (dir.file_name()? == "XueqiRust" && dir.parent()?.file_name()? == "Programs")
        .then_some((Flavor::WinSetup, exe))
}
#[cfg(not(any(target_os = "macos", windows)))]
fn detect() -> Option<(Flavor, PathBuf)> {
    None
}
fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    }
}
fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000 | 0x0000_0200);
    }
    cmd.stdin(Stdio::null()).stderr(Stdio::null())
}
fn curl(url: &str, accept: &str, local: bool) -> Command {
    #[cfg(windows)]
    let exe = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32\\curl.exe");
    #[cfg(not(windows))]
    let exe = PathBuf::from("/usr/bin/curl");
    let proto = if local { "=http,https" } else { "=https" };
    let mut cmd = Command::new(exe);
    cmd.args(["-fsSL", "--connect-timeout", "20", "--max-time", "1800"])
        .args([
            "--proto",
            proto,
            "--proto-redir",
            proto,
            "-A",
            "xueqi-updater",
            "-H",
        ])
        .arg(format!("Accept: {accept}"))
        .arg(url);
    hidden(&mut cmd);
    cmd
}
fn fetch(url: &str, accept: &str, local: bool) -> io::Result<Vec<u8>> {
    let out = curl(url, accept, local).stdout(Stdio::piped()).output()?;
    out.status
        .success()
        .then_some(out.stdout)
        .ok_or_else(|| io::Error::other("下载失败"))
}
// 匿名 API 按出口 IP 每小时限 60 次，共用网络时常被用完。改读网页的最新版跳转与同版校验清单。
fn latest_from_page(current: &str) -> io::Result<Value> {
    let out = curl(RELEASES, "text/html", false)
        .args(["-I", "-w", "\n%{url_effective}"])
        .stdout(Stdio::piped())
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let page = text.lines().last().filter(|_| out.status.success());
    let (page, tag) = page
        .and_then(|p| Some((p, tag_from_page(p, TAGS)?)))
        .ok_or_else(|| io::Error::other("无法获取最新版本"))?;
    if !is_newer(tag, current) {
        return Ok(json!({"tag_name": tag}));
    }
    let sums = fetch(&format!("{PREFIX}{tag}/SHA256SUMS"), "text/plain", false)?;
    Ok(release_from_sums(
        tag,
        page,
        PREFIX,
        &String::from_utf8_lossy(&sums),
    ))
}
fn run(program: &str, args: &[&Path]) -> io::Result<String> {
    let out = hidden(Command::new(program).args(args))
        .stdout(Stdio::piped())
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!("{program} 失败")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn sha256(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
#[cfg(target_os = "macos")]
fn writable(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}
impl Job {
    fn installable(&self) -> bool {
        #[cfg(target_os = "macos")]
        if self.flavor == Flavor::MacZip {
            // 从 DMG 或系统隔离转移路径运行时不可写，只能引导用户下载。
            return writable(&self.target) && self.target.parent().is_some_and(writable);
        }
        true
    }
    fn run(self, tx: Sender<Message>) {
        let send = |s: Status| {
            let _ = tx.send(Message::Status(s));
        };
        let result = (|| -> io::Result<()> {
            let current = env!("CARGO_PKG_VERSION");
            let release = match fetch(&self.feed, "application/vnd.github+json", self.local)
                .and_then(|body| serde_json::from_slice(&body).map_err(io::Error::other))
            {
                Ok(release) => release,
                Err(_) if self.prefix.is_some() => latest_from_page(current)?,
                Err(err) => return Err(err),
            };
            let prefix = self.prefix.as_deref();
            let plan = plan_release(&release, current, Some(self.flavor), arch(), prefix);
            let Some(plan) = plan else {
                let phase = if self.manual {
                    Phase::Latest
                } else {
                    Phase::Idle
                };
                send(Status::new(phase, None, 0, RELEASES));
                return Ok(());
            };
            let page = plan.page.as_deref().unwrap_or(RELEASES);
            let version = Some(plan.version.as_str());
            let Some((asset, sums)) = plan.download.as_ref().filter(|_| self.installable()) else {
                send(Status::new(Phase::Manual, version, 0, page));
                return Ok(());
            };
            send(Status::new(Phase::Downloading, version, 0, page));
            let ready = self.download(&plan.version, asset, sums, |p| {
                send(Status::new(Phase::Downloading, version, p, page))
            })?;
            let _ = tx.send(Message::Ready(ready));
            send(Status::new(Phase::Ready, version, 100, page));
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&self.dir);
            let phase = if self.manual {
                Phase::Error
            } else {
                Phase::Idle
            };
            send(Status::new(phase, None, 0, RELEASES));
        }
    }
    fn download(
        &self,
        version: &str,
        asset: &Asset,
        sums: &str,
        progress: impl Fn(u8),
    ) -> io::Result<Ready> {
        let list = String::from_utf8(fetch(sums, "application/octet-stream", self.local)?)
            .map_err(io::Error::other)?;
        let expected = parse_sums(&list)
            .remove(&asset.name)
            .ok_or_else(|| io::Error::other("校验清单缺少安装包"))?;
        let _ = fs::remove_dir_all(&self.dir);
        let home = self.dir.join(version);
        fs::create_dir_all(&home)?;
        if asset.name.contains(['/', '\\']) {
            return Err(io::Error::other("安装包名称无效"));
        }
        let file = home.join(&asset.name);
        let mut child = curl(&asset.url, "application/octet-stream", self.local)
            .arg("-o")
            .arg(&file)
            .stdout(Stdio::null())
            .spawn()?;
        let mut shown = u8::MAX;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if asset.size > 0 {
                let got = fs::metadata(&file).map_or(0, |m| m.len());
                let p = (got.saturating_mul(100) / asset.size).min(99) as u8;
                if p != shown {
                    shown = p;
                    progress(p);
                }
            }
            thread::sleep(Duration::from_millis(200));
        };
        if !status.success() || sha256(&file)? != expected {
            return Err(io::Error::other("安装包下载或校验失败"));
        }
        if self.flavor != Flavor::MacZip {
            return Ok(Ready { home, next: file });
        }
        let stage = home.join("stage");
        fs::create_dir(&stage)?;
        run(
            "/usr/bin/ditto",
            &[Path::new("-x"), Path::new("-k"), &file, &stage],
        )?;
        fs::remove_file(&file)?;
        let apps: Vec<PathBuf> = fs::read_dir(&stage)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "app"))
            .collect();
        let [next] = apps.as_slice() else {
            return Err(io::Error::other("安装包内容不完整"));
        };
        let read = |bundle: &Path, key: &str| {
            let plist = bundle.join("Contents/Info.plist");
            let args = [
                Path::new("-extract"),
                Path::new(key),
                Path::new("raw"),
                &plist,
            ];
            run("/usr/bin/plutil", &args)
        };
        if read(next, "CFBundleIdentifier")? != read(&self.target, "CFBundleIdentifier")?
            || read(next, "CFBundleShortVersionString")? != version
        {
            return Err(io::Error::other("安装包与当前应用不符"));
        }
        let verify = [
            Path::new("--verify"),
            Path::new("--deep"),
            Path::new("--strict"),
            next,
        ];
        run("/usr/bin/codesign", &verify)?;
        Ok(Ready {
            home,
            next: next.clone(),
        })
    }
}

const MAC_SCRIPT: &str = r#"pid=$1 target=$2 next=$3 backup=$4 relaunch=$5 home=$6
shift 6
n=0
while kill -0 "$pid" 2>/dev/null; do
  n=$((n + 1)); [ "$n" -gt 600 ] && exit 1
  sleep 0.1
done
if mv "$target" "$backup"; then
  if mv "$next" "$target"; then rm -rf "$home"; else mv "$backup" "$target"; fi
fi
[ "$relaunch" = 1 ] && exec "$@"
exit 0
"#;
// 安装版不带 /S 时由安装器在完成后启动新版本；静默安装只换文件。
const WIN_SCRIPT: &str = r#"param([int]$WaitPid, [string]$Kind, [string]$Source, [string]$Target, [int]$Relaunch)
Wait-Process -Id $WaitPid -Timeout 60 -ErrorAction SilentlyContinue
if ($Kind -eq 'setup') {
  if ($Relaunch) { Start-Process -FilePath $Source -Wait }
  else { Start-Process -FilePath $Source -ArgumentList '/S' -Wait }
} else {
  for ($i = 0; $i -lt 120; $i++) {
    try { Move-Item -LiteralPath $Source -Destination $Target -Force -ErrorAction Stop; break }
    catch { Start-Sleep -Milliseconds 500 }
  }
  if ($Relaunch) { Start-Process -FilePath $Target }
}
"#;

pub struct Updater {
    status: Status,
    job: Option<Job>,
    lab: Option<PathBuf>,
    rx: Option<Receiver<Message>>,
    ready: Option<Ready>,
    next_check: u64,
    relaunch: bool,
    spawned: bool,
}
impl Updater {
    /// 隔离试跑默认不联网，只有显式给出本机假发布源时才启用。
    pub fn new(profile: &Path, lab: Option<&Path>) -> Self {
        let feed = match lab {
            Some(_) => std::env::var("XQ_UPDATE_FEED").ok(),
            None => Some(FEED.to_owned()),
        };
        let job = feed.zip(detect()).map(|(feed, (flavor, target))| Job {
            local: lab.is_some(),
            prefix: lab.is_none().then(|| PREFIX.to_owned()),
            feed,
            flavor,
            target,
            dir: profile.join("updates"),
            manual: false,
        });
        if let Some(job) = &job {
            let _ = fs::remove_dir_all(&job.dir);
        }
        Self {
            status: Status::new(Phase::Idle, None, 0, RELEASES),
            next_check: if lab.is_some() { 3000 } else { 60_000 },
            job,
            lab: lab.map(Path::to_path_buf),
            rx: None,
            ready: None,
            relaunch: false,
            spawned: false,
        }
    }
    pub fn status(&self) -> Value {
        self.status.to_json()
    }
    /// 返回状态是否变化，供主循环决定是否通知面板。
    pub fn tick(&mut self, ms: u64, automatic: bool) -> bool {
        let mut changed = false;
        while let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Message::Status(s)) => {
                    self.status = s;
                    changed = true;
                }
                Ok(Message::Ready(r)) => self.ready = Some(r),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.rx = None,
            }
        }
        if self.job.is_some() && ms >= self.next_check {
            self.next_check = ms + EVERY_MS;
            if automatic {
                changed |= self.check(false);
            }
        }
        changed
    }
    pub fn check(&mut self, manual: bool) -> bool {
        let Some(job) = &self.job else {
            if manual {
                self.status = Status::new(Phase::Manual, None, 0, RELEASES);
            }
            return manual;
        };
        if self.rx.is_some() || self.ready.is_some() {
            return false;
        }
        let job = Job {
            manual,
            ..job.clone()
        };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.status = Status::new(Phase::Checking, None, 0, RELEASES);
        thread::spawn(move || job.run(tx));
        true
    }
    pub fn restart(&mut self) -> bool {
        self.relaunch = true;
        self.ready.is_some()
    }
    pub fn open_page(&self) {
        #[cfg(target_os = "macos")]
        let mut cmd = Command::new("/usr/bin/open");
        #[cfg(windows)]
        let mut cmd = Command::new("explorer.exe");
        #[cfg(any(target_os = "macos", windows))]
        {
            let _ = hidden(cmd.arg(&self.status.page).stdout(Stdio::null())).spawn();
        }
    }
    /// 应用退出前调用。没有已校验的新版本时什么也不做。
    pub fn finish(&mut self) -> io::Result<bool> {
        let (Some(ready), Some(job)) = (&self.ready, &self.job) else {
            return Ok(false);
        };
        if self.spawned {
            return Ok(false);
        }
        self.spawned = true;
        let pid = std::process::id().to_string();
        let relaunch = if self.relaunch { "1" } else { "0" };
        let mut cmd = if job.flavor == Flavor::MacZip {
            let script = ready.home.join("install.sh");
            fs::write(&script, MAC_SCRIPT)?;
            let mut cmd = Command::new("/bin/sh");
            cmd.arg(script).arg(&pid).arg(&job.target).arg(&ready.next);
            cmd.arg(ready.home.join("previous.app"))
                .arg(relaunch)
                .arg(&ready.home);
            // 试跑须带着同一隔离目录直接重开，正式版交给 LaunchServices。
            match (&self.lab, std::env::current_exe()?.file_name()) {
                (Some(root), Some(exe)) => cmd
                    .arg(job.target.join("Contents/MacOS").join(exe))
                    .arg("--lab")
                    .arg(root),
                _ => cmd.arg("/usr/bin/open").arg(&job.target),
            };
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
            cmd
        } else {
            let script = ready.home.join("install.ps1");
            fs::write(&script, WIN_SCRIPT)?;
            let kind = if job.flavor == Flavor::WinSetup {
                "setup"
            } else {
                "portable"
            };
            let mut cmd = Command::new("powershell.exe");
            cmd.args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
            ])
            .args(["-WindowStyle", "Hidden", "-File"])
            .arg(script)
            .args(["-WaitPid", &pid, "-Kind", kind, "-Source"])
            .arg(&ready.next)
            .arg("-Target")
            .arg(&job.target)
            .args(["-Relaunch", relaunch]);
            cmd
        };
        hidden(&mut cmd).stdout(Stdio::null()).spawn()?;
        Ok(true)
    }
}
