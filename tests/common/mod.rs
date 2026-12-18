use std::{
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// 故障注入只使用本次创建的临时目录。保留输出，便于复核异常现场。
pub fn fresh(label: &str) -> PathBuf {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let root = env::var_os("XQ_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"));
    let bucket = root.join("isolated-tests");
    assert!(!bucket.is_symlink());
    fs::create_dir_all(&bucket).unwrap();
    let id = SERIAL.fetch_add(1, Ordering::Relaxed);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = bucket.join(format!("{label}-{}-{stamp}-{id}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    dir.canonicalize().unwrap()
}
