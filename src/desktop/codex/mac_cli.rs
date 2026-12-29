//! Finder 启动时没有交互式 shell 的 PATH。只解析已安装的可执行文件，不执行 shell 配置。
use super::*;
use std::{env, fs, os::unix::fs::PermissionsExt, os::unix::process::CommandExt};

fn directories(home: Option<PathBuf>, path: &std::ffi::OsStr) -> impl Iterator<Item = PathBuf> + '_ {
    home.into_iter()
        .map(|home| home.join(".local/bin"))
        .chain([
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ])
        .chain(env::split_paths(path))
        .filter(|dir| dir.is_absolute())
}

// 各服务和协作进程的当前目录不同，都要排除主工程与应用数据目录。
fn excluded(cwd: &Path) -> io::Result<Vec<PathBuf>> {
    let cwd = cwd.canonicalize()?;
    let root = cwd
        .ancestors()
        .find(|dir| dir.ends_with(crate::settings::APP_ID))
        .unwrap_or(&cwd);
    let mut roots = vec![root.to_owned()];
    if let Some(project) = project_root() {
        roots.push(project.canonicalize()?);
    }
    Ok(roots)
}

fn allowed(path: &Path, roots: &[PathBuf]) -> bool {
    !roots.iter().any(|root| path.starts_with(root))
}

fn candidate(dir: &Path, name: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    if !dir.is_absolute() || !allowed(&dir.canonicalize().ok()?, roots) {
        return None;
    }
    let target = dir.join(name).canonicalize().ok()?;
    if !allowed(&target, roots) {
        return None;
    }
    let meta = fs::metadata(&target).ok()?;
    (meta.is_file() && meta.permissions().mode() & 0o111 != 0).then_some(target)
}

pub(super) fn from_dir(dir: &Path, name: &str, cwd: &Path) -> Option<PathBuf> {
    candidate(dir, name, &excluded(cwd).ok()?)
}
pub(super) fn executable(name: &str, cwd: &Path) -> Option<PathBuf> {
    let roots = excluded(cwd).ok()?;
    let path = env::var_os("PATH").unwrap_or_default();
    directories(env::var_os("HOME").map(PathBuf::from), &path)
        .find_map(|dir| candidate(&dir, name, &roots))
}

pub(super) fn command(exe: &Path, cwd: &Path) -> Command {
    let mut cmd = Command::new(exe);
    // npm 安装的入口可能由 /usr/bin/env 启动 node，仅补充子进程环境。
    let path = env::var_os("PATH").unwrap_or_default();
    let roots = excluded(cwd).unwrap_or_else(|_| vec![PathBuf::from("/")]);
    let dirs = directories(env::var_os("HOME").map(PathBuf::from), &path)
        .chain([PathBuf::from("/usr/bin"), PathBuf::from("/bin")])
        .filter(|dir| dir.canonicalize().is_ok_and(|path| allowed(&path, &roots)));
    cmd.env(
        "PATH",
        env::join_paths(dirs).unwrap_or_else(|_| "/usr/bin:/bin".into()),
    );
    cmd.process_group(0);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finder_paths_resolve_links_but_never_run_the_workspace_copy() {
        let home = env::temp_dir().join(format!(
            "xq-finder-{}-{}",
            std::process::id(),
            crate::profile::wall_ms()
        ));
        let dir = home.join(".local/bin");
        let profile = home.join(crate::settings::APP_ID);
        let workspace = profile.join("workspace");
        let worker = profile.join("antigravity/worker");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        fs::create_dir_all(&worker).unwrap();
        let roots = excluded(&worker).unwrap();
        let dirs: Vec<_> = directories(Some(home), ":relative:/usr/bin".as_ref()).collect();
        assert_eq!(dirs[0], dir);
        assert!(dirs.iter().all(|p| p.is_absolute()));
        std::os::unix::fs::symlink("/usr/bin/true", dir.join("codex")).unwrap();
        assert_eq!(
            candidate(&dir, "codex", &roots),
            Some(PathBuf::from("/usr/bin/true"))
        );
        fs::write(dir.join("agy"), b"not executable").unwrap();
        assert_eq!(candidate(&dir, "agy", &roots), None);
        fs::copy("/usr/bin/true", workspace.join("tool")).unwrap();
        std::os::unix::fs::symlink(workspace.join("tool"), dir.join("fake")).unwrap();
        assert_eq!(candidate(&dir, "fake", &roots), None);
        assert_eq!(candidate(&workspace, "tool", &roots), None);
        if let Some(project) = project_root() {
            assert!(!allowed(&project.join("bin/agy"), &roots));
        }
    }

    #[test]
    fn stop_reaps_the_owned_cli_process() {
        let mut child = cli_command(Path::new("/bin/sleep"), Path::new("/private/tmp"))
            .arg("30")
            .spawn()
            .unwrap();
        assert_eq!(unsafe { libc::getpgid(child.id() as i32) }, child.id() as i32);
        stop_child(&mut child);
        assert!(!child.try_wait().unwrap().unwrap().success());
    }

    #[test]
    #[ignore = "只探测已登录的三个本机 CLI 和模型目录，不发送对话"]
    fn mac_local_catalogs() {
        let root = env::temp_dir().join(format!(
            "xq-catalog-{}-{}",
            std::process::id(),
            crate::profile::wall_ms()
        ));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let mut router = Router::new(&root);
        router.start();
        router.picker_command(&json!({"kind":"models","provider":"antigravity"}));
        router.picker_command(&json!({"kind":"models","provider":"pi"}));
        let start = Instant::now();
        loop {
            router.poll();
            let state = router.snapshot(false, true);
            let picker = &state["picker"];
            let loaded = |service: &str| {
                picker[service]["models"].as_array().is_some_and(|m| !m.is_empty())
            };
            if loaded("codex") && loaded("antigravity") && loaded("pi") {
                assert_eq!(state["ready"], true);
                assert!(!router.busy());
                break;
            }
            if start.elapsed().as_secs() > 35 {
                panic!(
                    "服务目录未就绪，Codex={}，Antigravity={}，Pi={}",
                    loaded("codex"),
                    loaded("antigravity"),
                    loaded("pi")
                );
            }
            thread::sleep(std::time::Duration::from_millis(40));
        }
    }
}
