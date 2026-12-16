use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rust_lightweight_agent::agent::types::{Fields, ToolCall};
use rust_lightweight_agent::tools::ToolRegistry;
use rust_lightweight_agent::tools::path::WorkspaceRoot;
use rust_lightweight_agent::tools::truncate::{Keep, truncate_output};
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

fn numbered_lines(count: usize) -> String {
    (0..count).map(|i| format!("line {i}\n")).collect()
}

#[test]
fn truncate_head_spills_and_hints() {
    let tmp = TempDir::new("truncate-head");
    let original = numbered_lines(3000);
    let out = truncate_output(&original, Keep::Head, &tmp.path);

    assert!(out.truncated);
    let spilled = out.spilled.clone().expect("spill file");
    assert_eq!(fs::read_to_string(&spilled).unwrap(), original);
    assert_eq!(fs::read_to_string(&spilled).unwrap().lines().count(), 3000);
    let hint = format!(
        "The tool call succeeded but the output was truncated. Full output saved to: {}\nUse grep to search the full content or read with offset/limit to view specific sections.",
        spilled.display()
    );
    assert!(out.text.ends_with(&hint), "text: {}", out.text);
    assert!(out.text.contains("...1000 lines truncated...\n\n"));
    let preview = out.text.split("\n\n...").next().unwrap();
    assert!(preview.lines().count() <= 2000);
    assert!(preview.starts_with("line 0\n"));
}

#[test]
fn truncate_tail_keeps_last_lines() {
    let tmp = TempDir::new("truncate-tail");
    let original = numbered_lines(3000);
    let out = truncate_output(&original, Keep::Tail, &tmp.path);

    assert!(out.truncated);
    let spilled = out.spilled.clone().expect("spill file");
    assert!(out.text.starts_with(&format!(
        "...output truncated...\n\nFull output saved to: {}\n\n",
        spilled.display()
    )));
    assert!(out.text.contains("line 2999"));
    assert!(!out.text.contains("line 0\n"));
}

#[test]
fn truncate_noop_under_limits() {
    let tmp = TempDir::new("truncate-noop");
    let original = numbered_lines(10);
    let out = truncate_output(&original, Keep::Head, &tmp.path);

    assert!(!out.truncated);
    assert_eq!(out.text, original);
    assert_eq!(out.spilled, None);
}
