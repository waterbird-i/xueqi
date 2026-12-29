//! 系统选择器和当前对话的原生索引提供路径，页面只能用编号引用。
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Read;

const LIMIT: usize = 8;
const IMAGE: usize = 4 * 1024 * 1024;
const TEXT: usize = 128 * 1024;
pub(super) const PREFIX: &str = "[Dodo attachment: quoted file data]\n";

struct FilePart {
    name: String,
    size: usize,
    reference: Option<PathBuf>,
    input: Value,
}

fn parse(name: String, data: Vec<u8>) -> Result<FilePart, &'static str> {
    let size = data.len();
    let mime = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(&[255, 216, 255]) {
        Some("image/jpeg")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    };
    let input = if let Some(mime) = mime {
        json!({"type":"image","url":format!("data:{mime};base64,{}", STANDARD.encode(data))})
    } else {
        if data.starts_with(b"%PDF-") || data.contains(&0) {
            return Err("仅支持 UTF-8 文本和 PNG、JPEG、WebP 图片");
        }
        if size > TEXT {
            return Err("单份文本不能超过 128 KiB");
        }
        let text = String::from_utf8(data).map_err(|_| "请使用 UTF-8 文本或受支持的图片")?;
        let payload = json!({"filename":name,"content":text});
        json!({"type":"text","text":format!("{PREFIX}{payload}")})
    };
    Ok(FilePart {
        name,
        size,
        reference: None,
        input,
    })
}

fn read(path: PathBuf) -> Result<FilePart, &'static str> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.chars().any(char::is_control))
        .ok_or("附件名称无效")?;
    let mut opts = std::fs::File::options();
    opts.read(true);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = opts.open(&path).map_err(|_| "无法打开附件，请重新选择")?;
    let meta = file.metadata().map_err(|_| "无法读取附件信息")?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err("请先将附件保存为本地文件");
        }
    }
    if !meta.is_file() || meta.len() > IMAGE as u64 {
        return Err("请选择不超过 4 MiB 的普通文件");
    }
    let mut data = Vec::new();
    file.take(IMAGE as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| "附件读取失败")?;
    if data.len() != meta.len() as usize || data.is_empty() {
        return Err("附件为空或读取期间发生变化");
    }
    parse(name.to_owned(), data)
}

type Batch = Result<Vec<FilePart>, &'static str>;
#[derive(Default)]
pub(super) struct Attachments {
    items: Vec<(u64, FilePart)>,
    serial: u64,
    loading: Option<Receiver<Batch>>,
    error: &'static str,
}
impl Attachments {
    pub(super) fn reference(&mut self, path: &Path, folder: bool) {
        if self.loading.is_some() {
            return;
        }
        if self.items.len() >= LIMIT {
            self.error = "每次最多添加 8 个附件";
            return;
        }
        let Some(raw) = path
            .to_str()
            .filter(|s| s.len() <= 4096 && !s.chars().any(char::is_control))
        else {
            self.error = "引用路径无效";
            return;
        };
        if !path.is_absolute()
            || path.is_symlink()
            || (if folder {
                !path.is_dir()
            } else {
                !path.is_file()
            })
        {
            self.error = "引用已变化，请重新选择";
            return;
        }
        let basename = path.file_name().and_then(|x| x.to_str()).unwrap_or(raw);
        let name = if folder {
            format!("文件夹 · {basename}")
        } else {
            format!("@{basename}")
        };
        let meta = json!({"reference":if folder{"directory"}else{"file"},"path":raw});
        self.serial += 1;
        self.items.push((
            self.serial,
            FilePart {
                name,
                size: 0,
                reference: Some(path.to_owned()),
                input: json!({"type":"text","text":format!("{PREFIX}{meta}")}),
            },
        ));
        self.error = "";
    }
    pub(super) fn load(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || self.loading.is_some() {
            return;
        }
        if paths.len() + self.items.len() > LIMIT {
            self.error = "每次最多添加 8 个附件";
            return;
        }
        let (tx, rx) = mpsc::channel();
        let mut total = self.items.iter().map(|(_, f)| f.size).sum::<usize>();
        self.error = "";
        self.loading = Some(rx);
        thread::spawn(move || {
            let batch = paths
                .into_iter()
                .map(|p| {
                    let part = read(p)?;
                    total += part.size;
                    if total > 8 * 1024 * 1024 {
                        return Err("附件合计不能超过 8 MiB");
                    }
                    Ok(part)
                })
                .collect();
            let _ = tx.send(batch);
        });
    }
    pub(super) fn poll(&mut self) -> bool {
        let Some(rx) = &self.loading else {
            return false;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("附件读取中断"),
            Ok(v) => v,
        };
        self.loading = None;
        match result {
            Ok(parts) => {
                for part in parts {
                    self.serial += 1;
                    self.items.push((self.serial, part));
                }
            }
            Err(e) => self.error = e,
        }
        true
    }
    pub(super) fn snapshot(&self) -> Value {
        let items: Vec<_> = self
            .items
            .iter()
            .map(|(id, p)| json!({"id":id,"name":p.name,"size":p.size,"path":p.reference}))
            .collect();
        json!({"items":items,"loading":self.loading.is_some(),"error":self.error})
    }
    pub(super) fn remove(&mut self, id: u64) {
        self.error = "";
        self.items.retain(|(i, _)| *i != id);
    }
    pub(super) fn clear(&mut self) {
        self.items.clear();
        self.loading = None;
        self.error = "";
    }
    pub(super) fn validate(&self, ids: &Value) -> bool {
        self.loading.is_none()
            && !self.items.is_empty()
            && ids.as_array().is_some_and(|v| {
                v.len() == self.items.len() && self.items.iter().zip(v).all(|((id, _), a)| a == id)
            })
    }
    pub(super) fn describe(&self, text: &str) -> String {
        let names = self
            .items
            .iter()
            .map(|(_, p)| p.name.as_str())
            .collect::<Vec<_>>()
            .join("、");
        if text.is_empty() {
            format!("附件：{names}")
        } else {
            format!("{text}\n附件：{names}")
        }
    }
    pub(super) fn append(&self, input: &mut Value) {
        if let Some(a) = input.as_array_mut() {
            a.extend(self.items.iter().map(|(_, p)| p.input.clone()))
        }
    }
}

#[derive(Default)]
pub(super) struct References {
    outputs: Vec<PathBuf>,
    paths: Vec<PathBuf>,
    listing: Option<Receiver<Vec<PathBuf>>>,
    generation: u64,
    query: String,
    visible: bool,
}
fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        && path
            .to_str()
            .is_some_and(|s| s.len() <= 1024 && !s.chars().any(char::is_control))
}

fn list_files(root: &Path) -> Vec<PathBuf> {
    if root.ancestors().any(|dir| dir.join(".git").exists()) {
        return crate::desktop::bot::project::git(
            root,
            &[
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
                "--",
                ".",
            ],
        )
        .unwrap_or_default()
        .split(|b| *b == 0)
        .filter_map(|b| std::str::from_utf8(b).ok())
        .map(PathBuf::from)
        .filter(|p| safe_relative(p))
        .take(10000)
        .collect();
    }
    let mut dirs = VecDeque::from([PathBuf::new()]);
    let mut paths = Vec::new();
    let mut budget = 10000;
    while let Some(dir) = dirs.pop_front() {
        let Ok(entries) = std::fs::read_dir(root.join(&dir)) else {
            continue;
        };
        for e in entries.flatten() {
            if budget == 0 {
                return paths;
            }
            budget -= 1;
            let name = e.file_name();
            if name.to_string_lossy().starts_with('.') || name == "node_modules" || name == "target"
            {
                continue;
            }
            let path = dir.join(name);
            if !safe_relative(&path) {
                continue;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                dirs.push_back(path)
            } else if t.is_file() {
                paths.push(path)
            }
        }
    }
    paths.sort();
    paths
}
impl References {
    pub(super) fn observe(&mut self, root: &Path, item: &Value) {
        if item["type"] != "fileChange" || item["status"] != "completed" {
            return;
        }
        for change in item["changes"].as_array().into_iter().flatten().take(64) {
            let Some(path) =
                nonempty(&change["kind"]["move_path"]).or_else(|| nonempty(&change["path"]))
            else {
                continue;
            };
            let path = Path::new(path);
            let rel = path.strip_prefix(root).unwrap_or(path);
            if !safe_relative(rel) {
                continue;
            }
            self.outputs.retain(|p| p != rel);
            if matches!(change["kind"]["type"].as_str(), Some("add" | "update")) {
                self.outputs.insert(0, rel.to_owned());
                self.outputs.truncate(32);
            }
            self.generation += 1;
        }
    }
    pub(super) fn list(&mut self, root: &Path, query: &str, refresh: bool) {
        self.visible = true;
        self.query = query.chars().take(120).collect::<String>().to_lowercase();
        if self.listing.is_some() || (!refresh && !self.paths.is_empty()) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let dir = root.to_owned();
        self.listing = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(list_files(&dir));
        });
    }
    pub(super) fn poll(&mut self) -> bool {
        let Some(rx) = &self.listing else {
            return false;
        };
        self.paths = match rx.try_recv() {
            Ok(paths) => paths,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => vec![],
        };
        self.listing = None;
        self.generation += 1;
        true
    }
    pub(super) fn hide(&mut self) {
        self.visible = false;
    }
    pub(super) fn snapshot(&self) -> Value {
        let files: Vec<_> = if self.visible && self.listing.is_none() {
            self.paths
                .iter()
                .enumerate()
                .filter(|(_, p)| p.to_string_lossy().to_lowercase().contains(&self.query))
                .take(60)
                .map(|(i, p)| json!({"id":i,"name":p}))
                .collect()
        } else {
            vec![]
        };
        json!({"files":files,"artifacts":self.outputs,"loading":self.listing.is_some(),"generation":self.generation})
    }
    pub(super) fn attach(&mut self, root: &Path, v: &Value, files: &mut Attachments) {
        if v["generation"] != self.generation {
            return;
        }
        let Some(i) = v["id"].as_u64().and_then(|i| usize::try_from(i).ok()) else {
            return;
        };
        let output = v["artifact"] == true;
        let Some(rel) = (if output {
            self.outputs.get(i)
        } else {
            self.paths.get(i)
        }) else {
            return;
        };
        let full = root.join(rel);
        self.visible = false;
        if !safe_relative(rel)
            || !full.is_file()
            || full.is_symlink()
            || !root
                .canonicalize()
                .is_ok_and(|r| full.canonicalize().is_ok_and(|p| p == r.join(rel)))
        {
            files.error = "引用已失效或超出项目范围，请重新选择";
            return;
        }
        if output {
            files.load(vec![full]);
        } else {
            files.reference(&full, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn references_are_generation_bound_and_never_embed_file_contents() {
        let root = std::env::current_dir().unwrap().canonicalize().unwrap();
        let mut refs = References {
            paths: vec!["BOT.md".into(), "../escape".into()],
            generation: 7,
            ..Default::default()
        };
        let mut files = Attachments::default();
        refs.attach(&root, &json!({"generation":6,"id":0}), &mut files);
        refs.attach(&root, &json!({"generation":7,"id":1}), &mut files);
        assert!(files.items.is_empty());
        refs.attach(&root, &json!({"generation":7,"id":0}), &mut files);
        files.reference(&root, true);
        let mut input = json!([]);
        files.append(&mut input);
        assert_eq!(input.as_array().unwrap().len(), 2);
        for (i, kind) in ["file", "directory"].iter().enumerate() {
            let meta: Value = serde_json::from_str(
                input[i]["text"]
                    .as_str()
                    .unwrap()
                    .strip_prefix(PREFIX)
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(meta["reference"], *kind);
            assert!(meta.get("content").is_none());
        }
        refs.observe(&root,&json!({"type":"fileChange","status":"completed","changes":[{"path":"BOT.md","kind":{"type":"add"}},{"path":"../outside","kind":{"type":"add"}}]}));
        assert_eq!(refs.outputs, vec![PathBuf::from("BOT.md")]);
    }
    #[test]
    fn only_current_references_can_send_private_parts() {
        let mut f = Attachments::default();
        f.items.push((
            2,
            parse("note.md".into(), b"private text".to_vec()).unwrap(),
        ));
        assert!(!f.validate(&json!([1])));
        assert!(!f.validate(&json!([2, 2])));
        assert!(f.validate(&json!([2])));
        assert!(!f.snapshot().to_string().contains("private text"));
        let mut input = json!([]);
        f.append(&mut input);
        assert!(input[0]["text"].as_str().unwrap().contains("private text"));
        assert!(parse("x".into(), vec![0; 10]).is_err());
        assert!(parse("x".into(), vec![65; TEXT + 1]).is_err());
        let image = parse(
            "pic.png".into(),
            include_bytes!("../../../assets/dodo/idle.png").to_vec(),
        )
        .unwrap();
        assert_eq!(image.input["type"], "image");
        f.remove(2);
        assert!(!f.validate(&json!([2])));
    }
}
