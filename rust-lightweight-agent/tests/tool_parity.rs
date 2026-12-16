use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rust_lightweight_agent::agent::types::{Fields, ToolCall};
use rust_lightweight_agent::tools::ToolRegistry;
use rust_lightweight_agent::tools::path::WorkspaceRoot;
use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "agent-parity-{prefix}-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self { path: dir }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn fields(val: Value) -> Fields {
    match val {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn call(name: &str, args: &Fields) -> ToolCall {
    ToolCall {
        id: "call-1".into(),
        name: name.into(),
        arguments: args.clone(),
        metadata: Fields::new(),
    }
}

#[tokio::test(flavor = "current_thread")]
async fn file_tools_run_off_runtime_and_cancel() {
    let tmp = TempDir::new("cancel");
    let root = tmp.path.join("ws");
    for d in 0..200 {
        let dir = root.join(format!("d{d:03}"));
        fs::create_dir_all(&dir).unwrap();
        for f in 0..100 {
            fs::write(dir.join(format!("f{f:03}.txt")), "alpha beta gamma\n").unwrap();
        }
    }

    let ws = WorkspaceRoot::new(&root, true).unwrap();
    let registry = ToolRegistry::coding(ws, &[], false).unwrap();
    let cancel = CancellationToken::new();
    let canceller = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        canceller.cancel();
    });

    let args = fields(json!({ "pattern": "no-such-token-xyz" }));
    let started = Instant::now();
    let result = registry.execute(&call("grep", &args), &args, &cancel).await;
    let elapsed = started.elapsed();

    assert_eq!(result, Err("Operation aborted".to_string()));
    assert!(
        elapsed < Duration::from_secs(2),
        "grep took {elapsed:?} after cancellation"
    );
}
