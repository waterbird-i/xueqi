//! 目录授权与单次审批分开保存。只有主控制器可提交状态变更。
use super::*;
use crate::folders::{Identity, digest};

const HISTORY: usize = 200;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Grant {
    path: PathBuf,
    identity: Identity,
    workspace_write: bool,
    network_access: bool,
    granted_at: u64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Change {
    Grant,
    NextTurn,
    StopCurrent,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    at: u64,
    directory: String,
    change: Change,
    saved: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Access {
    version: u8,
    grants: Vec<Grant>,
    history: Vec<Record>,
}

impl Access {
    pub(crate) fn read(state: &State) -> Option<Self> {
        if state.dodo_access.is_null() {
            return Some(Self {
                version: 1,
                grants: vec![],
                history: vec![],
            });
        }
        let data: Self = serde_json::from_value(state.dodo_access.clone()).ok()?;
        let mut paths = BTreeSet::new();
        let mut identities = BTreeSet::new();
        if data.version != 1
            || data.history.len() > HISTORY
            || data.history.iter().any(|r| {
                r.directory.len() != 12 || !r.directory.bytes().all(|b| b.is_ascii_hexdigit())
            })
            || data.grants.iter().any(|g| {
                !g.workspace_write
                    || !g.network_access
                    || !g.path.is_absolute()
                    || g.path.parent().is_none()
                    || !paths.insert(&g.path)
                    || !identities.insert(serde_json::to_vec(&g.identity).unwrap_or_default())
            })
        {
            return None;
        }
        Some(data)
    }

    pub(crate) fn identity(&self, path: &Path) -> Option<&Identity> {
        self.grants
            .iter()
            .find(|g| g.path == path)
            .map(|g| &g.identity)
    }

    pub(crate) fn history(&self) -> Value {
        serde_json::json!(self.history)
    }

    pub(crate) fn commit(
        mut self,
        store: &mut Store,
        path: &Path,
        identity: &Identity,
        change: Change,
        at: u64,
    ) -> io::Result<()> {
        if (change != Change::Grant && self.identity(path) != Some(identity))
            || (change == Change::Grant
                && self
                    .grants
                    .iter()
                    .any(|g| g.path == path || &g.identity == identity))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.grants.retain(|g| g.path != path);
        if change == Change::Grant {
            self.grants.push(Grant {
                path: path.into(),
                identity: identity.clone(),
                granted_at: at,
                workspace_write: true,
                network_access: true,
            });
        }
        if self.history.len() == HISTORY {
            self.history.remove(0);
        }
        self.history.push(Record {
            at,
            change,
            saved: true,
            directory: digest(&serde_json::to_vec(identity)?)[..12].to_owned(),
        });
        let old = std::mem::replace(&mut store.state.dodo_access, serde_json::to_value(self)?);
        let result = store.flush_state();
        // 授权失败不能被后续延时保存写回。撤销失败则保持内存收窄，允许重试写盘。
        if result.is_err() && change == Change::Grant {
            store.state.dodo_access = old;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> (Store, PathBuf, Identity) {
        let dir = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!(
                "access-{}-{:?}-{}",
                std::process::id(),
                std::thread::current().id(),
                crate::profile::wall_ms()
            ));
        let id = serde_json::from_value(json!({"volume":1,"file":2})).unwrap();
        (Store::open(dir.clone()), dir.join("workspace"), id)
    }

    #[test]
    fn grant_survives_restart_but_not_import_or_revoke() {
        let (mut store, path, id) = fixture();
        store.state.first_run = false;
        Access::read(&store.state)
            .unwrap()
            .commit(&mut store, &path, &id, Change::Grant, 1)
            .unwrap();
        let mut reopened = Store::open(store.root.clone());
        let grants = Access::read(&reopened.state).unwrap();
        assert_eq!(grants.identity(&path), Some(&id));
        assert!(grants.identity(&path.join("nested")).is_none());
        let mut other = id.clone();
        other.file += 1;
        assert_ne!(grants.identity(&path), Some(&other));
        let copy = State::from_value(&json!(reopened.state), true);
        assert!(copy.dodo_access.is_null());
        grants
            .commit(&mut reopened, &path, &id, Change::NextTurn, 2)
            .unwrap();
        let restored = Store::open(store.root);
        let result = Access::read(&restored.state).unwrap();
        assert!(result.identity(&path).is_none());
        assert_eq!(result.history().as_array().unwrap().len(), 2);
        assert!(!result.history().to_string().contains("workspace"));
        assert!(!restored.state.first_run);
        assert!(restored.panel_state(1).get("dodoAccess").is_none());
    }

    #[test]
    fn errors_do_not_reactivate_grants() {
        let (mut store, path, id) = fixture();
        let root = store.root.clone();
        fs::create_dir_all(&root).unwrap();
        let bad = root.join("not-a-directory");
        fs::write(&bad, b"fixture").unwrap();
        store.root = bad.clone();
        let change = |store: &mut Store, kind| {
            Access::read(&store.state)
                .unwrap()
                .commit(store, &path, &id, kind, 1)
        };
        assert!(change(&mut store, Change::Grant).is_err());
        assert!(store.state.dodo_access.is_null());
        store.root = root;
        change(&mut store, Change::Grant).unwrap();
        store.root = bad;
        assert!(change(&mut store, Change::StopCurrent).is_err());
        assert!(
            Access::read(&store.state)
                .unwrap()
                .identity(&path)
                .is_none()
        );
    }

    #[test]
    fn malformed_or_future_access_never_grants_permissions() {
        let mut state = State::default();
        for raw in [
            json!({"version":2,"grants":[],"history":[]}),
            json!({"version":1,"grants":[{}],"history":[]}),
        ] {
            state.dodo_access = raw;
            assert!(Access::read(&state).is_none());
        }
    }

    #[test]
    fn history_limits_do_not_discard_other_directories_or_overwrite_icons() {
        let (mut store, path, id) = fixture();
        let second = path.with_file_name("other");
        let mut other = id.clone();
        other.file += 1;
        store
            .state
            .folders
            .insert(path.clone(), json!({"keep":"icon"}));
        let mut data = Access::read(&store.state).unwrap();
        for at in 0..200 {
            data.history.push(Record {
                at,
                directory: "0123456789ab".into(),
                change: Change::NextTurn,
                saved: true,
            });
        }
        data.commit(&mut store, &path, &id, Change::Grant, 200)
            .unwrap();
        Access::read(&store.state)
            .unwrap()
            .commit(&mut store, &second, &other, Change::Grant, 201)
            .unwrap();
        let mut conflict = store.state.clone();
        conflict.dodo_access["grants"][1]["identity"] = json!(id);
        assert!(Access::read(&conflict).is_none());
        Access::read(&store.state)
            .unwrap()
            .commit(&mut store, &path, &id, Change::NextTurn, 202)
            .unwrap();
        let data = Access::read(&store.state).unwrap();
        assert_eq!(data.history.len(), HISTORY);
        assert_eq!(data.identity(&second), Some(&other));
        assert!(data.identity(&path).is_none());
        assert_eq!(store.state.folders[&path]["keep"], "icon");
    }
}
