//! Port of Pi packages/coding-agent/src/core/tools/file-mutation-queue.ts (MIT, see third_party/pi/LICENSE).
//! Serializes mutating operations targeting the same file while allowing distinct files to run concurrently.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

use crate::pi::skills::canonical_key;
use crate::tools::path::clean_path;

#[derive(Clone, Debug, Default)]
pub struct FileMutationQueue {
    queues: Arc<Mutex<HashMap<String, Arc<AsyncMutex<()>>>>>,
}

/// Normalize a path into a canonical queue key (resolved realpath when present, lexical path otherwise).
pub fn mutation_queue_key(file_path: &Path) -> String {
    let resolved = if file_path.is_absolute() {
        clean_path(file_path.to_path_buf())
    } else {
        clean_path(
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(file_path),
        )
    };
    let canonical = match fs::canonicalize(&resolved) {
        Ok(real) => clean_path(real),
        Err(_) => resolved,
    };
    canonical_key(&canonical)
}

impl FileMutationQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn with_file_mutation_queue<F, Fut, T>(&self, file_path: &Path, f: F) -> T
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = T>,
    {
        self.with_file_mutation_queues(std::slice::from_ref(&file_path.to_path_buf()), f)
            .await
    }

    pub async fn with_file_mutation_queues<F, Fut, T>(&self, file_paths: &[PathBuf], f: F) -> T
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = T>,
    {
        let mut keys = BTreeSet::new();
        for path in file_paths {
            keys.insert(mutation_queue_key(path));
        }

        let mutexes: Vec<Arc<AsyncMutex<()>>> = {
            let mut map = self.queues.lock().unwrap();
            keys.iter()
                .map(|key| {
                    map.entry(key.clone())
                        .or_insert_with(|| Arc::new(AsyncMutex::new(())))
                        .clone()
                })
                .collect()
        };

        let mut guards: Vec<OwnedMutexGuard<()>> = Vec::with_capacity(mutexes.len());
        for mutex in mutexes {
            guards.push(mutex.lock_owned().await);
        }

        let out = f().await;
        drop(guards);

        {
            let mut map = self.queues.lock().unwrap();
            for key in keys {
                if let Some(entry) = map.get(&key)
                    && Arc::strong_count(entry) == 1
                {
                    map.remove(&key);
                }
            }
        }

        out
    }
}
