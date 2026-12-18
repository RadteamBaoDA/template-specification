//! D-72: background shells (`run_in_background`, `shell_output`, `shell_kill`).

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rust_lightweight_agent::agent::types::{Block, Fields, ToolCall};
use rust_lightweight_agent::tools::ToolRegistry;
use rust_lightweight_agent::tools::path::WorkspaceRoot;
use rust_lightweight_agent::tools::shell::ShellSessionEnv;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "agent-bgshell-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn registry(root: &std::path::Path) -> ToolRegistry {
    let ws = WorkspaceRoot::new(root, true).unwrap();
    ToolRegistry::coding(ws, &[], false)
        .unwrap()
        .with_shell_env(ShellSessionEnv {
            output_dir: Some(root.join(".out")),
            ..Default::default()
        })
}

async fn run(reg: &ToolRegistry, name: &str, args: Value) -> Result<String, String> {
    let args: Fields = args.as_object().cloned().unwrap_or_default();
    let call = ToolCall {
        id: "c".into(),
        name: name.into(),
        arguments: args.clone(),
        metadata: Fields::new(),
    };
    reg.execute(&call, &args, &CancellationToken::new())
        .await
        .map(|res| {
            res.content
                .iter()
                .filter_map(|b| match b {
                    Block::Text { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
}

/// Starts a background command and returns its shell id.
async fn start(reg: &ToolRegistry, command: &str) -> String {
    let text = run(
        reg,
        "bash",
        json!({"command": command, "run_in_background": true}),
    )
    .await
    .unwrap();
    assert!(text.starts_with("Started background shell bg"), "{text}");
    text.split_whitespace().nth(3).unwrap().to_owned()
}

const LONG_SLEEP: &str = if cfg!(windows) {
    "cmd //C \"ping -n 30 127.0.0.1 > held.txt\""
} else {
    "sleep 30"
};

#[tokio::test(flavor = "current_thread")]
async fn partial_output_then_exit_code() {
    let tmp = TempDir::new();
    let reg = registry(&tmp.0);
    let id = start(&reg, "echo one; sleep 1; echo two; exit 3").await;
    let first = run(
        &reg,
        "shell_output",
        json!({"shell_id": id, "wait_ms": 5000}),
    )
    .await
    .unwrap();
    assert!(first.contains("one") && !first.contains("two"), "{first}");
    assert!(first.contains("Status: running"), "{first}");
    let mut rest = String::new();
    for _ in 0..10 {
        let text = run(
            &reg,
            "shell_output",
            json!({"shell_id": id, "wait_ms": 5000}),
        )
        .await
        .unwrap();
        rest.push_str(&text);
        if text.contains("exited (code 3)") {
            break;
        }
    }
    assert!(
        rest.contains("two") && rest.contains("exited (code 3)"),
        "{rest}"
    );
    assert!(
        !rest.contains("one"),
        "already-read output repeated: {rest}"
    );
    // Fully read and exited: the id is forgotten.
    let err = run(&reg, "shell_output", json!({"shell_id": id}))
        .await
        .unwrap_err();
    assert!(err.contains("Unknown shell_id"), "{err}");
}

#[tokio::test(flavor = "current_thread")]
async fn kill_reports_killed_and_stops_grandchild() {
    let tmp = TempDir::new();
    let reg = registry(&tmp.0);
    let id = start(&reg, LONG_SLEEP).await;
    #[cfg(windows)]
    while !tmp.0.join("held.txt").exists() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let text = run(&reg, "shell_kill", json!({"shell_id": id}))
        .await
        .unwrap();
    assert!(text.contains("Status: killed"), "{text}");
    #[cfg(windows)]
    {
        tokio::time::sleep(Duration::from_millis(500)).await;
        fs::remove_file(tmp.0.join("held.txt")).expect("grandchild still holds held.txt");
    }
    assert!(
        run(&reg, "shell_kill", json!({"shell_id": id}))
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "current_thread")]
async fn ninth_live_shell_is_refused() {
    let tmp = TempDir::new();
    let reg = registry(&tmp.0);
    for _ in 0..8 {
        start(&reg, "sleep 30").await;
    }
    let err = run(
        &reg,
        "bash",
        json!({"command": "sleep 30", "run_in_background": true}),
    )
    .await
    .unwrap_err();
    assert!(err.contains("at most 8"), "{err}");
}

#[tokio::test(flavor = "current_thread")]
async fn dropping_the_registry_kills_running_shells() {
    let tmp = TempDir::new();
    let reg = registry(&tmp.0);
    let id = start(&reg, &format!("echo $$ > pid.txt; {LONG_SLEEP}")).await;
    run(
        &reg,
        "shell_output",
        json!({"shell_id": id, "wait_ms": 1000}),
    )
    .await
    .unwrap();
    drop(reg);
    tokio::time::sleep(Duration::from_millis(500)).await;
    #[cfg(windows)]
    fs::remove_file(tmp.0.join("held.txt")).expect("grandchild still holds held.txt");
    #[cfg(unix)]
    {
        let pid = fs::read_to_string(tmp.0.join("pid.txt")).unwrap();
        let alive = std::process::Command::new("kill")
            .args(["-0", pid.trim()])
            .status()
            .unwrap()
            .success();
        let zombie = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", pid.trim()])
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim_start()
                    .starts_with('Z')
            })
            .unwrap_or(false);
        assert!(!alive || zombie, "shell survived the registry drop");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn unknown_id_and_bad_wait_are_errors() {
    let tmp = TempDir::new();
    let reg = registry(&tmp.0);
    let err = run(&reg, "shell_output", json!({"shell_id": "bg99"}))
        .await
        .unwrap_err();
    assert!(err.contains("Unknown shell_id"), "{err}");
    let id = start(&reg, "sleep 30").await;
    let err = run(
        &reg,
        "shell_output",
        json!({"shell_id": id, "wait_ms": 30001}),
    )
    .await
    .unwrap_err();
    assert!(err.contains("wait_ms"), "{err}");
}

#[test]
fn shell_output_and_kill_follow_the_shell_tools() {
    let tmp = TempDir::new();
    let ws = || WorkspaceRoot::new(&tmp.0, true).unwrap();
    let has = |tools: &[&str], name: &str| {
        let tools: Vec<String> = tools.iter().map(|s| (*s).to_owned()).collect();
        ToolRegistry::coding(ws(), &tools, false)
            .unwrap()
            .has_tool(name)
    };
    assert!(has(&["bash"], "shell_output") && has(&["bash"], "shell_kill"));
    assert!(!has(&["read"], "shell_output") && !has(&["read", "shell_kill"], "shell_kill"));
    assert!(
        !ToolRegistry::coding(ws(), &[], true)
            .unwrap()
            .has_tool("shell_kill")
    );
}
