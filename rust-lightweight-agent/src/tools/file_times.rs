//! Read-before-edit and stale-file guard: remembers each file's mtime and length when the
//! model read it (or last wrote it) and refuses mutations of files it never read or that
//! changed on disk since.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::tools::path::clean_path;

type Stamp = (SystemTime, u64);

#[derive(Clone, Debug, Default)]
pub struct FileTimes(Arc<Mutex<HashMap<PathBuf, Stamp>>>);

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Canonical key so read, edit and write agree on the same file.
fn key(path: &Path) -> PathBuf {
    match fs::canonicalize(path) {
        Ok(real) => clean_path(real),
        Err(_) => path.to_path_buf(),
    }
}

impl FileTimes {
    /// Stores the current mtime and length of `path`. Failures drop the entry, forcing a re-read.
    pub fn record(&self, path: &Path) {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match stamp(path) {
            Some(s) => {
                map.insert(key(path), s);
            }
            None => {
                map.remove(&key(path));
            }
        }
    }

    /// Fails if `path` was never recorded, or if it changed since it was recorded.
    /// `rel` is the workspace-relative path shown to the model.
    pub fn check(&self, path: &Path, rel: &str) -> Result<(), String> {
        let map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(current) = stamp(path) else {
            // Gone from disk: let the tool report the missing file itself.
            return Ok(());
        };
        match map.get(&key(path)) {
            None => Err(format!(
                "You must read {rel} before editing it. Use the read tool first."
            )),
            Some(recorded) if *recorded != current => Err(format!(
                "{rel} has been modified since it was last read. Read it again before editing."
            )),
            Some(_) => Ok(()),
        }
    }
}
