//! D-73: hooks (PreToolUse, PostToolUse, UserPromptSubmit, Stop).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rust_lightweight_agent::agent::hooks::PROJECT_IGNORED;
use rust_lightweight_agent::agent::interactions::PermissionMode;
use rust_lightweight_agent::harness::{Harness, HarnessConfig};
use rust_lightweight_agent::provider::{OpenAiCompatibleConfig, OpenAiCompatibleProvider};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "agent-hooks-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(dir.join("home")).unwrap();
        Self(dir)
    }

    fn home(&self) -> PathBuf {
        self.0.join("home")
    }

    fn work(&self) -> PathBuf {
        let w = self.0.join("work");
        fs::create_dir_all(&w).unwrap();
        w
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

type Requests = Arc<Mutex<Vec<Value>>>;

/// Scripted OpenAI-style SSE mock: answers request i with turns[i]; records every request body.
async fn scripted_llm(turns: Vec<Vec<Value>>) -> (String, Requests) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let reqs: Requests = Arc::new(Mutex::new(Vec::new()));
    let r2 = reqs.clone();
    tokio::spawn(async move {
        for turn in turns {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let mut reader = BufReader::new(&mut sock);
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; len];
            let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body).await;
            r2.lock()
                .unwrap()
                .push(serde_json::from_slice(&body).unwrap());
            let mut data = String::new();
            for c in turn {
                data.push_str(&format!("data: {c}\n\n"));
            }
            data.push_str("data: [DONE]\n\n");
            let _ = sock
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                        data.len()
                    )
                    .as_bytes(),
                )
                .await;
            let _ = sock.shutdown().await;
        }
    });
    (format!("http://{addr}"), reqs)
}

fn tool_call_turn(id: &str, name: &str, args: &str) -> Vec<Value> {
    vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"type":"function","function":{"name":name,"arguments":args}}]},"finish_reason":"tool_calls"}]}),
    ]
}

fn text_turn(t: &str) -> Vec<Value> {
    vec![json!({"choices":[{"delta":{"content":t},"finish_reason":"stop"}]})]
}

fn write_settings(dir: &Path, hooks: Value) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("settings.json"),
        json!({ "hooks": hooks }).to_string(),
    )
    .unwrap();
}

fn command_hooks(event: &str, matcher: Option<&str>, command: &str, timeout: Option<u64>) -> Value {
    let mut hook = json!({"type": "command", "command": command});
    if let Some(t) = timeout {
        hook["timeout"] = t.into();
    }
    let mut group = json!({ "hooks": [hook] });
    if let Some(m) = matcher {
        group["matcher"] = m.into();
    }
    json!({ event: [group] })
}

struct Rig {
    harness: Harness,
    provider: OpenAiCompatibleProvider,
    reqs: Requests,
}

async fn rig(
    t: &TempDir,
    turns: Vec<Vec<Value>>,
    mode: PermissionMode,
    trust: Option<bool>,
) -> Rig {
    let (url, reqs) = scripted_llm(turns).await;
    let harness = Harness::new(HarnessConfig {
        cwd: t.work(),
        agent_dir: Some(t.home()),
        auto_discover_mcp: false,
        permission_mode: mode,
        trust_override: trust,
        ..Default::default()
    })
    .unwrap();
    let mut oc = OpenAiCompatibleConfig::new(url, "m");
    oc.max_retries = 0;
    Rig {
        harness,
        provider: OpenAiCompatibleProvider::new(oc),
        reqs,
    }
}

impl Rig {
    async fn prompt(&mut self) -> Result<(), String> {
        self.harness
            .prompt("go", &mut self.provider, None, CancellationToken::new())
            .await
            .map(|_| ())
    }

    fn request_text(&self, i: usize) -> String {
        self.reqs.lock().unwrap()[i].to_string()
    }

    fn warnings(&self) -> Vec<String> {
        self.harness
            .inspect()
            .diagnostics
            .into_iter()
            .map(|d| d.message)
            .collect()
    }
}

const TOUCH: &str = r#"{"command":"echo hi > ran.txt"}"#;

#[tokio::test]
async fn pre_tool_exit_2_blocks_without_permission_request() {
    let t = TempDir::new();
    write_settings(
        &t.home(),
        command_hooks(
            "PreToolUse",
            Some("bash|edit"),
            "cat >/dev/null; echo nope-from-hook >&2; exit 2",
            None,
        ),
    );
    let mut r = rig(
        &t,
        vec![tool_call_turn("c1", "bash", TOUCH), text_turn("done")],
        PermissionMode::Ask,
        None,
    )
    .await;
    let mut rx = r.harness.interaction_broker().attach_outbound();
    r.prompt().await.unwrap();
    assert!(r.request_text(1).contains("nope-from-hook"));
    assert!(!t.work().join("ran.txt").exists());
    assert!(rx.try_recv().is_err(), "a permission request was emitted");
}

#[tokio::test]
async fn pre_tool_matcher_accepts_claude_code_name_and_skips_others() {
    let t = TempDir::new();
    write_settings(
        &t.home(),
        command_hooks("PreToolUse", Some("edit"), "echo no >&2; exit 2", None),
    );
    let mut r = rig(
        &t,
        vec![tool_call_turn("c1", "bash", TOUCH), text_turn("done")],
        PermissionMode::Bypass,
        None,
    )
    .await;
    r.prompt().await.unwrap();
    assert!(t.work().join("ran.txt").exists(), "unmatched hook blocked");

    let t = TempDir::new();
    write_settings(
        &t.home(),
        command_hooks("PreToolUse", Some("Bash"), "echo no-cc >&2; exit 2", None),
    );
    let mut r = rig(
        &t,
        vec![tool_call_turn("c1", "bash", TOUCH), text_turn("done")],
        PermissionMode::Bypass,
        None,
    )
    .await;
    r.prompt().await.unwrap();
    assert!(!t.work().join("ran.txt").exists());
    assert!(r.request_text(1).contains("no-cc"));
}

#[tokio::test]
async fn post_tool_exit_2_appends_stderr_to_result() {
    let t = TempDir::new();
    write_settings(
        &t.home(),
        command_hooks(
            "PostToolUse",
            None,
            "cat > post.json; echo post-note >&2; exit 2",
            None,
        ),
    );
    let mut r = rig(
        &t,
        vec![tool_call_turn("c1", "bash", TOUCH), text_turn("done")],
        PermissionMode::Bypass,
        None,
    )
    .await;
    r.prompt().await.unwrap();
    assert!(t.work().join("ran.txt").exists());
    let req = r.request_text(1);
    assert!(
        req.contains("post-note") && req.contains("Exit code: 0"),
        "{req}"
    );
    let stdin: Value =
        serde_json::from_str(&fs::read_to_string(t.work().join("post.json")).unwrap()).unwrap();
    assert_eq!(stdin["hook_event_name"], "PostToolUse");
    assert_eq!(stdin["tool_name"], "bash");
    assert_eq!(stdin["tool_input"]["command"], "echo hi > ran.txt");
    assert_eq!(stdin["tool_response"]["is_error"], false);
    assert!(stdin["session_id"].is_string() && stdin["cwd"].is_string());
}

#[tokio::test]
async fn user_prompt_submit_adds_context_and_exit_2_rejects() {
    let t = TempDir::new();
    write_settings(
        &t.home(),
        command_hooks(
            "UserPromptSubmit",
            None,
            "cat >/dev/null; echo ctx-from-hook",
            None,
        ),
    );
    let mut r = rig(&t, vec![text_turn("done")], PermissionMode::Bypass, None).await;
    r.prompt().await.unwrap();
    assert!(r.request_text(0).contains("ctx-from-hook"));

    let t = TempDir::new();
    write_settings(
        &t.home(),
        command_hooks(
            "UserPromptSubmit",
            None,
            "cat >/dev/null; echo no-prompts >&2; exit 2",
            None,
        ),
    );
    let mut r = rig(&t, vec![text_turn("done")], PermissionMode::Bypass, None).await;
    let err = r.prompt().await.unwrap_err();
    assert!(err.contains("no-prompts"), "{err}");
    assert!(r.reqs.lock().unwrap().is_empty());
    assert_eq!(r.harness.messages().len(), 1, "prompt was added to history");
}

#[tokio::test]
async fn stop_hook_continues_at_most_three_times() {
    let t = TempDir::new();
    write_settings(
        &t.home(),
        command_hooks(
            "Stop",
            None,
            "cat >> stop.log; echo >> stop.log; echo keep-going >&2; exit 2",
            None,
        ),
    );
    let turns = (0..4).map(|i| text_turn(&format!("t{i}"))).collect();
    let mut r = rig(&t, turns, PermissionMode::Bypass, None).await;
    r.prompt().await.unwrap();
    assert_eq!(r.reqs.lock().unwrap().len(), 4);
    assert!(r.request_text(1).contains("keep-going"));
    let log = fs::read_to_string(t.work().join("stop.log")).unwrap();
    assert_eq!(
        log.matches("\"stop_hook_active\":false").count(),
        1,
        "{log}"
    );
    assert_eq!(log.matches("\"stop_hook_active\":true").count(), 2, "{log}");
}

#[tokio::test]
async fn project_hooks_need_explicit_trust() {
    let t = TempDir::new();
    write_settings(
        &t.work().join(".agent"),
        command_hooks("PreToolUse", None, "echo proj >&2; exit 2", None),
    );
    // Default policy trusts the workspace but is not an explicit decision.
    let mut r = rig(
        &t,
        vec![tool_call_turn("c1", "bash", TOUCH), text_turn("done")],
        PermissionMode::Bypass,
        None,
    )
    .await;
    assert!(r.warnings().contains(&PROJECT_IGNORED.to_owned()));
    assert!(r.harness.inspect().hooks.is_empty());
    r.prompt().await.unwrap();
    assert!(t.work().join("ran.txt").exists());

    let t = TempDir::new();
    write_settings(
        &t.work().join(".agent"),
        command_hooks("PreToolUse", None, "echo proj >&2; exit 2", None),
    );
    let mut r = rig(
        &t,
        vec![tool_call_turn("c1", "bash", TOUCH), text_turn("done")],
        PermissionMode::Bypass,
        Some(true),
    )
    .await;
    assert_eq!(r.harness.inspect().hooks.get("PreToolUse"), Some(&1));
    r.prompt().await.unwrap();
    assert!(!t.work().join("ran.txt").exists());
}

const ALLOW: &str =
    r#"cat >/dev/null; echo '{"hookSpecificOutput":{"permissionDecision":"allow"}}'"#;

#[tokio::test]
async fn permission_allow_honoured_for_user_hooks_only() {
    // No responder in Ask mode: an unapproved bash call is refused.
    let t = TempDir::new();
    write_settings(&t.home(), command_hooks("PreToolUse", None, ALLOW, None));
    let mut r = rig(
        &t,
        vec![tool_call_turn("c1", "bash", TOUCH), text_turn("done")],
        PermissionMode::Ask,
        None,
    )
    .await;
    r.prompt().await.unwrap();
    assert!(t.work().join("ran.txt").exists(), "user allow ignored");

    let t = TempDir::new();
    write_settings(
        &t.work().join(".agent"),
        command_hooks("PreToolUse", None, ALLOW, None),
    );
    let mut r = rig(
        &t,
        vec![tool_call_turn("c1", "bash", TOUCH), text_turn("done")],
        PermissionMode::Ask,
        Some(true),
    )
    .await;
    r.prompt().await.unwrap();
    assert!(!t.work().join("ran.txt").exists(), "project allow honoured");
    assert!(r.request_text(1).contains("Permission required"));
    assert!(
        r.warnings()
            .iter()
            .any(|w| w.contains("permissionDecision allow ignored"))
    );
}

#[tokio::test]
async fn hook_timeout_kills_it_and_continues_with_warning() {
    let t = TempDir::new();
    write_settings(
        &t.home(),
        command_hooks("PreToolUse", None, "sleep 30", Some(1)),
    );
    let mut r = rig(
        &t,
        vec![tool_call_turn("c1", "bash", TOUCH), text_turn("done")],
        PermissionMode::Bypass,
        None,
    )
    .await;
    let started = Instant::now();
    r.prompt().await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(t.work().join("ran.txt").exists());
    assert!(r.warnings().iter().any(|w| w.contains("timed out")));
}
