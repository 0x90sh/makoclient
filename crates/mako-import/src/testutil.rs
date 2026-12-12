use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::Env;

static NEXT: AtomicU32 = AtomicU32::new(0);

pub(crate) struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("mako-import-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn write(&self, relative: &str, content: &str) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    pub fn write_bytes(&self, relative: &str, content: &[u8]) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    pub fn set_modified(&self, relative: &str, time: std::time::SystemTime) {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(self.0.join(relative))
            .unwrap();
        file.set_modified(time).unwrap();
    }

    pub fn env(&self) -> Env {
        Env {
            home: Some(self.0.clone()),
            appdata: Some(self.0.clone()),
            minecraft_dir: None,
            launcher_minecraft_dir: None,
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
