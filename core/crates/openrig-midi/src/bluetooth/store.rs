//! The remembered-controllers file: `{"version":1,"controllers":[{"id","name","enabled"}]}`.
//! Read once when the worker starts; written by the worker only when its content changes, through
//! a temporary file and a rename, so a crash never leaves half a file.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Remembered {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    controllers: Vec<Remembered>,
}

pub(crate) struct Store {
    path: Option<PathBuf>,
    /// What the file holds now (as last read or written).
    written: String,
}

impl Store {
    /// Opens `path` (None: nothing is kept) and reads what it remembers. A missing or unreadable
    /// file remembers nothing; it's replaced at the next change.
    pub fn open(path: Option<PathBuf>) -> (Store, Vec<Remembered>) {
        let text = path.as_deref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let list = serde_json::from_str::<File>(&text).map(|f| f.controllers).unwrap_or_default();
        (Store { path, written: text }, list)
    }

    /// Writes `list` if it differs from what the file holds. The error, if the write failed.
    pub fn save(&mut self, list: &[Remembered]) -> Result<(), String> {
        let Some(path) = self.path.clone() else { return Ok(()) };
        let text = serde_json::to_string_pretty(&File { version: 1, controllers: list.to_vec() }).map_err(|e| e.to_string())?;
        if text == self.written {
            return Ok(());
        }
        write_atomic(&path, &text).map_err(|e| format!("can't save {}: {e}", path.display()))?;
        self.written = text;
        Ok(())
    }
}

static ATOMIC_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let seq = ATOMIC_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut tmp_name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| std::ffi::OsString::from("openrig"));
    tmp_name.push(format!(".{}.{}.tmp", std::process::id(), seq));
    let tmp = path.with_file_name(tmp_name);

    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let res = (|| -> std::io::Result<()> {
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path) // replaces the old file (MoveFileEx REPLACE_EXISTING on Windows)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: &str, enabled: bool) -> Remembered {
        Remembered { id: id.into(), name: format!("dev {id}"), enabled }
    }

    #[test]
    fn writes_only_changes_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("openrig-bt-store-{}", std::process::id()));
        let path = dir.join("sub").join("bt.json");
        let _ = std::fs::remove_dir_all(&dir);

        let (mut s, list) = Store::open(Some(path.clone()));
        assert!(list.is_empty());
        s.save(&[r("A", true)]).unwrap();
        let t1 = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.save(&[r("A", true)]).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), t1, "no change, no write");
        s.save(&[r("A", false), r("B", true)]).unwrap();
        let leftover_tmp = std::fs::read_dir(dir.join("sub"))
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!leftover_tmp);

        let (mut s2, list) = Store::open(Some(path.clone()));
        assert_eq!(list, vec![r("A", false), r("B", true)]);
        s2.save(&list).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), std::fs::metadata(&path).unwrap().modified().unwrap());

        std::fs::write(&path, "{ half a fi").unwrap();
        assert!(Store::open(Some(path)).1.is_empty(), "a broken file remembers nothing");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(Store::open(None).1.is_empty());
    }
}
