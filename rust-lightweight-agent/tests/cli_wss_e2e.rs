use std::fs;
use std::io::{BufRead, BufReader as StdBufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rust_lightweight_agent::agent::interactions::PermissionMode;
use rust_lightweight_agent::agent::prompt::SystemPromptModel;
use rust_lightweight_agent::agent::trust::DefaultProjectTrust;
use rust_lightweight_agent::cli::{Command as CliCommand, parse_args};
use rust_lightweight_agent::harness::HarnessConfig;
use rust_lightweight_agent::provider::{
    ApiProtocol, ModelProvider as _, ModelSpec, OpenAiCompatibleConfig, OpenAiCompatibleProvider,
    ProviderRequest,
};
use rust_lightweight_agent::wss_stream::{
    AGENT_WSS_SUBPROTOCOL, WssLimits, WssServerConfig, serve_wss,
};
use rustls::{ClientConfig, RootCertStore};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::{Connector, connect_async_tls_with_config};
use tokio_util::sync::CancellationToken;

const BIN: &str = env!("CARGO_BIN_EXE_rust-lightweight-agent");
const TIMEOUT: Duration = Duration::from_secs(10);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "agent-e2e-{prefix}-{}-{}",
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

fn setup_workspace(root: &std::path::Path) {
    fs::create_dir_all(root.join(".agent").join("skills").join("code-review")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("AGENTS.md"), "Keep CRLF endings in src/lib.rs.").unwrap();
    fs::write(
        root.join(".agent")
            .join("skills")
            .join("code-review")
            .join("SKILL.md"),
        "---\nname: code-review\ndescription: Review Rust code\n---\nAlways read before editing.",
    )
    .unwrap();
    fs::write(
        root.join("src").join("lib.rs"),
        "pub fn status() -> &'static str {\r\n    \"old\"\r\n}\r\n",
    )
    .unwrap();
}

async fn spawn_mock_sse_server(turns: Vec<(Duration, Vec<Value>)>) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for (delay, chunks) in turns {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut reader = BufReader::new(&mut socket);
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).await.unwrap_or(0);
                if n == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; content_len];
            let _ = reader.read_exact(&mut body).await;

            let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
            if socket.write_all(header.as_bytes()).await.is_err() {
                continue;
            }
            for chunk in chunks {
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                let data = format!("data: {chunk}\n\n");
                let frame = format!("{:x}\r\n{}\r\n", data.len(), data);
                if socket.write_all(frame.as_bytes()).await.is_err() {
                    break;
                }
            }
            let done = "data: [DONE]\n\n";
            let done_frame = format!("{:x}\r\n{}\r\n0\r\n\r\n", done.len(), done);
            let _ = socket.write_all(done_frame.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });
    format!("http://{addr}")
}

#[test]
fn cli_inspect_loads_agents_md_skills_and_tools() {
    let tmp = TempDir::new("inspect");
    let ws = tmp.path.join("ws");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    setup_workspace(&ws);

    let out = Command::new(BIN)
        .args(["inspect", "--cwd"])
        .arg(&ws)
        .args(["--agent-dir"])
        .arg(&agent_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["instructions"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["skills"][0]["name"], "code-review");
    let sys = parsed["systemPrompt"].as_str().unwrap();
    assert!(sys.contains("<project_instructions"));
    assert!(sys.contains("<available_skills>"));
    assert!(!sys.contains(r"\\?\"));
    assert!(!sys.contains("//?/"));
}

#[tokio::test]
async fn cli_run_streams_jsonl_and_edits_workspace_e2e() {
    let tmp = TempDir::new("cli-run");
    setup_workspace(&tmp.path);

    let base_url = spawn_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"read","arguments":"{\"path\":\"src/lib.rs\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":50,"completion_tokens":10,"total_tokens":60}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c2","type":"function","function":{"name":"edit","arguments":"{\"path\":\"src/lib.rs\",\"edits\":[{\"oldText\":\"\\\"old\\\"\",\"newText\":\"\\\"new\\\"\"}]}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":70,"completion_tokens":15,"total_tokens":85}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"Done "}}]}),
                json!({"choices":[{"delta":{"content":"editing."},"finish_reason":"stop"}],"usage":{"prompt_tokens":90,"completion_tokens":5,"total_tokens":95}}),
            ],
        ),
    ])
    .await;

    let cwd = tmp.path.clone();
    let output = tokio::task::spawn_blocking(move || {
        Command::new(BIN)
            .args(["run", "--cwd"])
            .arg(&cwd)
            .args([
                "--format",
                "jsonl",
                "--api-url",
                &base_url,
                "--model",
                "mock-coder",
                "Inspect and update src/lib.rs",
            ])
            .output()
            .unwrap()
    })
    .await
    .unwrap();

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let events: Vec<Value> = stdout
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect();
    assert!(events.iter().any(|e| e["type"] == "agent_start"));
    assert!(
        events
            .iter()
            .any(|e| e["type"] == "tool_execution_start" && e["toolName"] == "read")
    );
    assert!(
        events
            .iter()
            .any(|e| e["type"] == "tool_execution_start" && e["toolName"] == "edit")
    );
    assert!(events.iter().any(|e| e["type"] == "message_update"));
    assert!(events.iter().any(|e| e["type"] == "agent_end"));

    assert_eq!(
        fs::read_to_string(tmp.path.join("src").join("lib.rs")).unwrap(),
        "pub fn status() -> &'static str {\r\n    \"new\"\r\n}\r\n"
    );
}

#[tokio::test]
async fn cli_rpc_mode_commands_and_streaming() {
    let tmp = TempDir::new("cli-rpc");
    let ws = tmp.path.join("ws");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    setup_workspace(&ws);

    let base_url = spawn_mock_sse_server(vec![(
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"content":"RPC ok."},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":5,"total_tokens":35}}),
        ],
    )])
    .await;

    let lines = tokio::task::spawn_blocking(move || {
        let mut child = Command::new(BIN)
            .args(["run", "--cwd"])
            .arg(&ws)
            .args(["--agent-dir"])
            .arg(&agent_dir)
            .args(["--rpc", "--api-url", &base_url, "--model", "mock-coder"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut reader = StdBufReader::new(stdout);

        writeln!(stdin, r#"{{"id":"1","type":"get_commands"}}"#).unwrap();
        stdin.flush().unwrap();
        let mut line1 = String::new();
        reader.read_line(&mut line1).unwrap();
        let resp1: Value = serde_json::from_str(&line1).unwrap();
        assert_eq!(resp1["command"], "get_commands");
        assert_eq!(resp1["data"]["commands"][0]["name"], "skill:code-review");

        writeln!(
            stdin,
            r#"{{"id":"2","type":"prompt","message":"/skill:code-review say hi"}}"#
        )
        .unwrap();
        stdin.flush().unwrap();

        let mut collected = vec![resp1];
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).unwrap();
            assert!(n > 0, "unexpected EOF waiting for agent_end");
            let val: Value = serde_json::from_str(&line).unwrap();
            let done = val["type"] == "event" && val["event"]["type"] == "agent_end";
            collected.push(val);
            if done {
                break;
            }
        }

        writeln!(stdin, r#"{{"id":"3","type":"get_state"}}"#).unwrap();
        writeln!(stdin, r#"{{"id":"4","type":"shutdown"}}"#).unwrap();
        stdin.flush().unwrap();
        drop(stdin);

        for line in reader.lines() {
            let text = line.unwrap();
            if !text.trim().is_empty() {
                collected.push(serde_json::from_str(&text).unwrap());
            }
        }
        let status = child.wait().unwrap();
        assert!(status.success());
        collected
    })
    .await
    .unwrap();

    assert!(
        lines
            .iter()
            .any(|v| v["command"] == "get_state" && v["data"]["usage"]["input"] == 30)
    );
    assert!(
        lines
            .iter()
            .any(|v| v["command"] == "shutdown" && v["success"] == true)
    );
}

#[allow(deprecated)]
fn build_ephemeral_tls() -> (Vec<u8>, Vec<u8>, Arc<ClientConfig>) {
    let mut ca_params = CertificateParams::new(vec![]).unwrap();
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca_key = KeyPair::generate().unwrap();
    let ca_cert = ca_params.self_signed(&ca_key).unwrap();
    let issuer = Issuer::new(ca_params, ca_key);

    let leaf_key = KeyPair::generate().unwrap();
    let leaf = CertificateParams::new(vec!["127.0.0.1".into()])
        .unwrap()
        .signed_by(&leaf_key, &issuer)
        .unwrap();

    let mut roots = RootCertStore::empty();
    roots.add(ca_cert.der().clone()).unwrap();
    let client_cfg =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();

    (
        leaf.der().to_vec(),
        leaf_key.serialize_der(),
        Arc::new(client_cfg),
    )
}

#[tokio::test]
async fn wss_stream_e2e_skills_tools_and_live_deltas() {
    let tmp = TempDir::new("wss-e2e");
    setup_workspace(&tmp.path);

    let base_url = spawn_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"w0","type":"function","function":{"name":"read","arguments":"{\"path\":\"src/lib.rs\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":35,"completion_tokens":6,"total_tokens":41}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"w1","type":"function","function":{"name":"edit","arguments":"{\"path\":\"src/lib.rs\",\"edits\":[{\"oldText\":\"\\\"old\\\"\",\"newText\":\"\\\"wss\\\"\"}]}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":40,"completion_tokens":12,"total_tokens":52}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"WSS "}}]}),
                json!({"choices":[{"delta":{"content":"complete."},"finish_reason":"stop"}],"usage":{"prompt_tokens":60,"completion_tokens":8,"total_tokens":68}}),
            ],
        ),
    ])
    .await;

    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    let mut h_cfg = HarnessConfig {
        cwd: tmp.path.clone(),
        ..Default::default()
    };
    h_cfg.model = SystemPromptModel {
        id: "mock-wss".into(),
        name: "mock-wss".into(),
        provider: "openai-compatible".into(),
    };

    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let p_cfg = OpenAiCompatibleConfig::new(base_url, "mock-wss");
    let srv = tokio::spawn(serve_wss(
        WssServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            cert_der,
            key_der,
            clients: vec![("default".into(), "secret-wss-token".into())],
            client_workspaces: None,
            client_wrapper: vec![],
            limits: WssLimits::default(),
            harness: h_cfg,
        },
        move || Ok(OpenAiCompatibleProvider::new(p_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));

    let addr = addr_rx.await.unwrap();
    let mut req = format!("wss://{addr}/stream")
        .into_client_request()
        .unwrap();
    req.headers_mut().insert(
        "authorization",
        HeaderValue::from_static("Bearer secret-wss-token"),
    );
    req.headers_mut().insert(
        "sec-websocket-protocol",
        HeaderValue::from_static(AGENT_WSS_SUBPROTOCOL),
    );
    let (mut ws, resp) = timeout(
        TIMEOUT,
        connect_async_tls_with_config(req, None, false, Some(Connector::Rustls(client_tls))),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        resp.headers()["sec-websocket-protocol"],
        AGENT_WSS_SUBPROTOCOL
    );

    ws.send(WsMessage::text(
        json!({"id":"p1","type":"prompt","message":"/skill:code-review update lib.rs"}).to_string(),
    ))
    .await
    .unwrap();

    let mut deltas = String::new();
    let mut saw_edit = false;
    loop {
        let msg = timeout(TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
        let WsMessage::Text(text) = msg else { continue };
        let val: Value = serde_json::from_str(&text).unwrap();
        if val["type"] == "event" {
            let ev = &val["event"];
            // Full mode: appending deltas still yields the whole text after coalescing.
            if ev["type"] == "message_update" && ev["assistantMessageEvent"]["type"] == "text_delta"
            {
                deltas.push_str(ev["assistantMessageEvent"]["delta"].as_str().unwrap());
            }
            if ev["type"] == "tool_execution_start" && ev["toolName"] == "edit" {
                saw_edit = true;
            }
            if ev["type"] == "agent_end" {
                break;
            }
        }
    }
    assert!(saw_edit);
    assert_eq!(deltas, "WSS complete.");
    assert_eq!(
        fs::read_to_string(tmp.path.join("src").join("lib.rs")).unwrap(),
        "pub fn status() -> &'static str {\r\n    \"wss\"\r\n}\r\n"
    );

    ws.send(WsMessage::text(
        json!({"id":"s1","type":"get_state"}).to_string(),
    ))
    .await
    .unwrap();
    let state_msg = timeout(TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
    let WsMessage::Text(state_txt) = state_msg else {
        panic!("expected text")
    };
    let state_val: Value = serde_json::from_str(&state_txt).unwrap();
    assert_eq!(state_val["data"]["usage"]["input"], 135);
    assert_eq!(state_val["data"]["usage"]["output"], 26);

    ws.send(WsMessage::text(
        json!({"id":"x","type":"shutdown"}).to_string(),
    ))
    .await
    .unwrap();
    cancel.cancel();
    assert!(timeout(TIMEOUT, srv).await.unwrap().unwrap().is_ok());
}

#[tokio::test]
async fn wss_stream_abort_cancels_active_turn() {
    let tmp = TempDir::new("wss-abort");
    setup_workspace(&tmp.path);

    let base_url = spawn_mock_sse_server(vec![(
        Duration::from_millis(80),
        vec![
            json!({"choices":[{"delta":{"content":"chunk1 "}}]}),
            json!({"choices":[{"delta":{"content":"chunk2 "}}]}),
            json!({"choices":[{"delta":{"content":"chunk3 "}}]}),
            json!({"choices":[{"delta":{"content":"chunk4 "}}]}),
            json!({"choices":[{"delta":{"content":"chunk5"},"finish_reason":"stop"}]}),
        ],
    )])
    .await;

    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    let h_cfg = HarnessConfig {
        cwd: tmp.path.clone(),
        ..Default::default()
    };
    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let p_cfg = OpenAiCompatibleConfig::new(base_url, "mock-abort");
    let srv = tokio::spawn(serve_wss(
        WssServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            cert_der,
            key_der,
            clients: vec![("default".into(), "abort-token".into())],
            client_workspaces: None,
            client_wrapper: vec![],
            limits: WssLimits::default(),
            harness: h_cfg,
        },
        move || Ok(OpenAiCompatibleProvider::new(p_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));

    let addr = addr_rx.await.unwrap();
    let mut req = format!("wss://{addr}/stream")
        .into_client_request()
        .unwrap();
    req.headers_mut().insert(
        "authorization",
        HeaderValue::from_static("Bearer abort-token"),
    );
    req.headers_mut().insert(
        "sec-websocket-protocol",
        HeaderValue::from_static(AGENT_WSS_SUBPROTOCOL),
    );
    let (mut ws, _) = timeout(
        TIMEOUT,
        connect_async_tls_with_config(req, None, false, Some(Connector::Rustls(client_tls))),
    )
    .await
    .unwrap()
    .unwrap();

    ws.send(WsMessage::text(
        json!({"id":"p1","type":"prompt","message":"write slow"}).to_string(),
    ))
    .await
    .unwrap();

    // Wait for first delta, then abort mid-stream
    loop {
        let msg = timeout(TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
        let WsMessage::Text(text) = msg else { continue };
        let val: Value = serde_json::from_str(&text).unwrap();
        if val["type"] == "event" && val["event"]["type"] == "message_update" {
            break;
        }
    }

    ws.send(WsMessage::text(
        json!({"id":"a1","type":"abort"}).to_string(),
    ))
    .await
    .unwrap();

    let mut saw_abort_resp = false;
    let mut saw_agent_end = false;
    for _ in 0..20 {
        let msg = timeout(TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
        let WsMessage::Text(text) = msg else { continue };
        let val: Value = serde_json::from_str(&text).unwrap();
        if val["command"] == "abort" && val["success"] == true {
            saw_abort_resp = true;
        }
        if val["type"] == "event"
            && (val["event"]["type"] == "agent_end" || val["event"]["type"] == "turn_error")
        {
            saw_agent_end = true;
            break;
        }
    }
    assert!(saw_abort_resp);
    assert!(saw_agent_end);

    cancel.cancel();
    let _ = timeout(TIMEOUT, srv).await;
}

#[test]
fn cli_skills_list_validate_and_show() {
    let tmp = TempDir::new("cli-skills");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    setup_workspace(&tmp.path);

    let list_out = Command::new(BIN)
        .args(["skills", "list", "--cwd"])
        .arg(&tmp.path)
        .args(["--agent-dir"])
        .arg(&agent_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(list_out.status.success());
    let list_json: Value = serde_json::from_slice(&list_out.stdout).unwrap();
    assert_eq!(list_json["skills"].as_array().unwrap().len(), 1);
    assert_eq!(list_json["skills"][0]["name"], "code-review");
    assert!(
        !list_json["skills"][0]["filePath"]
            .as_str()
            .unwrap()
            .contains(r"\\?\")
    );

    let val_out = Command::new(BIN)
        .args(["skills", "validate", "--cwd"])
        .arg(&tmp.path)
        .args(["--agent-dir"])
        .arg(&agent_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(val_out.status.success());
    let val_json: Value = serde_json::from_slice(&val_out.stdout).unwrap();
    assert_eq!(val_json["valid"], true);

    let show_out = Command::new(BIN)
        .args(["skills", "show", "code-review", "--cwd"])
        .arg(&tmp.path)
        .args(["--agent-dir"])
        .arg(&agent_dir)
        .output()
        .unwrap();
    assert!(show_out.status.success());
    let show_txt = String::from_utf8(show_out.stdout).unwrap();
    assert!(show_txt.contains("<skill name=\"code-review\""));
    assert!(show_txt.contains("Always read before editing."));
}

#[tokio::test]
async fn cli_run_accepts_piped_stdin_prompt() {
    let tmp = TempDir::new("cli-pipe");
    setup_workspace(&tmp.path);
    let base_url = spawn_mock_sse_server(vec![(
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"content":"Piped ok."},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}}),
        ],
    )])
    .await;

    let cwd = tmp.path.clone();
    let out = tokio::task::spawn_blocking(move || {
        let mut child = Command::new(BIN)
            .args(["run", "--cwd"])
            .arg(&cwd)
            .args([
                "--format",
                "jsonl",
                "--api-url",
                &base_url,
                "--model",
                "mock",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        {
            let mut stdin = child.stdin.take().unwrap();
            writeln!(stdin, "Check src/lib.rs").unwrap();
        }
        child.wait_with_output().unwrap()
    })
    .await
    .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("\"type\":\"agent_end\""));
}

/// Runs `rust-lightweight-agent run` against `api_url` and returns (exit code, stderr).
async fn run_one_shot(api_url: String, extra: &[&str]) -> (Option<i32>, String) {
    let tmp = TempDir::new("cli-exit");
    setup_workspace(&tmp.path);
    let cwd = tmp.path.clone();
    let extra: Vec<String> = extra.iter().map(|s| s.to_string()).collect();
    let out = tokio::task::spawn_blocking(move || {
        Command::new(BIN)
            .args(["run", "--cwd"])
            .arg(&cwd)
            .args(["--api-url", &api_url, "--model", "mock"])
            .args(&extra)
            .arg("Check src/lib.rs")
            .output()
            .unwrap()
    })
    .await
    .unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[tokio::test]
async fn run_exits_nonzero_on_provider_error() {
    let base_url = spawn_mock_sse_server(vec![(
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"content":"partial"}}]}),
            json!({"error":{"message":"boom"}}),
        ],
    )])
    .await;
    let (code, stderr) = run_one_shot(base_url, &[]).await;
    assert_eq!(code, Some(1), "stderr: {stderr}");
    assert!(stderr.contains("boom"), "stderr: {stderr}");
}

#[tokio::test]
async fn run_exits_3_on_max_turns() {
    let base_url = spawn_mock_sse_server(vec![(
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"read","arguments":"{\"path\":\"src/lib.rs\"}"}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":50,"completion_tokens":10,"total_tokens":60}}),
        ],
    )])
    .await;
    let (code, stderr) = run_one_shot(base_url, &["--max-turns", "1"]).await;
    assert_eq!(code, Some(3), "stderr: {stderr}");
    assert!(
        stderr.contains("stopped: reached --max-turns 1"),
        "stderr: {stderr}"
    );
}

#[tokio::test]
async fn run_exits_0_on_success() {
    let base_url = spawn_mock_sse_server(vec![(
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"content":"Done."},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}}),
        ],
    )])
    .await;
    let (code, stderr) = run_one_shot(base_url, &[]).await;
    assert_eq!(code, Some(0), "stderr: {stderr}");
}

#[tokio::test]
async fn run_exits_1_when_provider_unreachable() {
    // Port 1 on loopback refuses connections; --no-retry keeps the test fast.
    let (code, stderr) = run_one_shot("http://127.0.0.1:1".to_owned(), &["--no-retry"]).await;
    assert_eq!(code, Some(1), "stderr: {stderr}");
    assert!(stderr.contains("run failed"), "stderr: {stderr}");
}

#[tokio::test]
async fn cli_run_executes_bash_and_inspect_no_shell_disables_shell() {
    let tmp = TempDir::new("cli-bash");
    let ws = tmp.path.join("ws");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    setup_workspace(&ws);

    let default_inspect = Command::new(BIN)
        .args(["inspect", "--cwd"])
        .arg(&ws)
        .args(["--agent-dir"])
        .arg(&agent_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(default_inspect.status.success());
    let default_json: Value = serde_json::from_slice(&default_inspect.stdout).unwrap();
    let default_tools: Vec<&str> = default_json["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(default_tools.contains(&"bash"));

    let no_shell_inspect = Command::new(BIN)
        .args(["inspect", "--cwd"])
        .arg(&ws)
        .args(["--agent-dir"])
        .arg(&agent_dir)
        .args(["--no-shell", "--json"])
        .output()
        .unwrap();
    assert!(no_shell_inspect.status.success());
    let no_shell_json: Value = serde_json::from_slice(&no_shell_inspect.stdout).unwrap();
    let no_shell_tools: Vec<&str> = no_shell_json["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(!no_shell_tools.contains(&"bash"));
    assert!(!no_shell_tools.contains(&"powershell"));
    assert!(!no_shell_tools.contains(&"shell_output"));
    assert!(!no_shell_tools.contains(&"shell_kill"));
    assert!(no_shell_tools.contains(&"read"));
    assert!(no_shell_tools.contains(&"edit"));

    let base_url = spawn_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"b1","type":"function","function":{"name":"bash","arguments":"{\"command\":\"echo run-e2e-ok\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":8,"total_tokens":28}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"Bash output verified."},"finish_reason":"stop"}],"usage":{"prompt_tokens":35,"completion_tokens":6,"total_tokens":41}}),
            ],
        ),
    ])
    .await;

    let cwd = ws.clone();
    let out = tokio::task::spawn_blocking(move || {
        Command::new(BIN)
            .args(["run", "--cwd"])
            .arg(&cwd)
            .args(["--agent-dir"])
            .arg(&agent_dir)
            .args([
                "--format",
                "jsonl",
                "--api-url",
                &base_url,
                "--model",
                "mock-bash",
                "Run echo command",
            ])
            .output()
            .unwrap()
    })
    .await
    .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("\"toolName\":\"bash\""));
    assert!(stdout.contains("run-e2e-ok"));
    assert!(stdout.contains("Bash output verified."));
}

#[tokio::test]
#[allow(deprecated)]
async fn provider_retries_503_and_supports_anthropic_sse_and_wss_model_hot_swap() {
    // 1. Auto-retry 503 -> 200 on OpenAI completions + temperature/reasoning_effort/max_tokens
    let retry_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let retry_addr = retry_listener.local_addr().unwrap();
    let (body_tx, body_rx) = oneshot::channel();
    tokio::spawn(async move {
        let mut captured_req = String::new();
        for attempt in 0..2 {
            let Ok((mut sock, _)) = retry_listener.accept().await else {
                break;
            };
            let mut reader = BufReader::new(&mut sock);
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; content_len];
            let _ = reader.read_exact(&mut body).await;
            captured_req = String::from_utf8_lossy(&body).into_owned();

            if attempt == 0 {
                let _ = sock
                    .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy")
                    .await;
            } else {
                let sse = concat!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"Recovered ok.\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":4}}\n\n",
                    "data: [DONE]\n\n"
                );
                let _ = sock.write_all(sse.as_bytes()).await;
            }
            let _ = sock.shutdown().await;
        }
        let _ = body_tx.send(captured_req);
    });

    let mut cfg = OpenAiCompatibleConfig::new(format!("http://{retry_addr}/v1"), "gpt-test");
    cfg.temperature = Some(0.25);
    cfg.max_tokens = Some(512);
    cfg.cost_input_per_m = 2.0;
    cfg.cost_output_per_m = 6.0;
    let mut prov = OpenAiCompatibleProvider::new(cfg);
    let mut stream = prov
        .stream(
            ProviderRequest {
                model: "gpt-test".into(),
                messages: vec![],
                tools: vec![],
                thinking_level: "high".into(),
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();
    while stream.recv().await.is_some() {}
    let msg = stream.result().await.unwrap();
    let sent_body: Value = serde_json::from_str(&body_rx.await.unwrap()).unwrap();
    assert_eq!(sent_body["max_tokens"], 512);
    assert_eq!(sent_body["reasoning_effort"], "high");
    assert!(matches!(
        msg,
        rust_lightweight_agent::agent::types::Message::Assistant { .. }
    ));

    // 2. Native Anthropic Messages SSE + hot-swap via WSS RPC
    let an_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let an_addr = an_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let Ok((mut sock, _)) = an_listener.accept().await else {
            return;
        };
        let mut reader = BufReader::new(&mut sock);
        let mut path_line = String::new();
        let _ = reader.read_line(&mut path_line).await;
        let mut content_len = 0usize;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
            if let Some((k, v)) = line.split_once(':')
                && k.trim().eq_ignore_ascii_case("content-length")
            {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0u8; content_len];
        let _ = reader.read_exact(&mut body).await;
        assert!(path_line.contains("/v1/messages"), "got path: {path_line}");

        let sse = concat!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":15}}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"ponder\"}}\n\n",
            "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Anthropic reply.\"}}\n\n",
            "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":7}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
        );
        let _ = sock.write_all(sse.as_bytes()).await;
        let _ = sock.shutdown().await;
    });

    let tmp = TempDir::new("wss-swap");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    setup_workspace(&tmp.path);

    let mut params = CertificateParams::new(vec!["localhost".into()]).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca_kp = KeyPair::generate().unwrap();
    let ca_cert = params.self_signed(&ca_kp).unwrap();
    let issuer = Issuer::new(params, ca_kp);
    let leaf_kp = KeyPair::generate().unwrap();
    let leaf_cert = CertificateParams::new(vec!["localhost".into()])
        .unwrap()
        .signed_by(&leaf_kp, &issuer)
        .unwrap();

    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let wss_cfg = WssServerConfig {
        listen: "127.0.0.1:0".parse().unwrap(),
        cert_der: leaf_cert.der().to_vec(),
        key_der: leaf_kp.serialize_der(),
        clients: vec![("default".into(), "tok-swap".into())],
        client_workspaces: None,
        client_wrapper: vec![],
        limits: WssLimits::default(),
        harness: HarnessConfig {
            cwd: tmp.path.clone(),
            agent_dir: Some(agent_dir),
            model: SystemPromptModel {
                id: "initial-model".into(),
                name: "initial-model".into(),
                provider: "openai".into(),
            },
            ..Default::default()
        },
    };

    let an_url = format!("http://{an_addr}/v1");
    let mut base_prov_cfg = OpenAiCompatibleConfig::new(an_url.clone(), "initial-model");
    base_prov_cfg.available_models = vec![ModelSpec {
        id: "claude-sonnet".into(),
        name: "Claude Sonnet".into(),
        provider: "anthropic".into(),
        base_url: Some(an_url),
        api_key_env: None,
        api_protocol: ApiProtocol::AnthropicMessages,
        context_window: 200_000,
        max_tokens: Some(4096),
        reasoning: true,
        cost_input_per_m: 3.0,
        cost_output_per_m: 15.0,
        cost_cache_read_per_m: 0.0,
        cost_cache_write_per_m: 0.0,
        cache_retention: None,
    }];

    let srv = tokio::spawn(serve_wss(
        wss_cfg,
        move || Ok(OpenAiCompatibleProvider::new(base_prov_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));
    let wss_addr = timeout(TIMEOUT, addr_rx).await.unwrap().unwrap();

    let mut roots = RootCertStore::empty();
    roots.add(ca_cert.der().clone()).unwrap();
    let tls_cfg =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();

    let mut req = format!("wss://localhost:{}/", wss_addr.port())
        .into_client_request()
        .unwrap();
    req.headers_mut()
        .insert("authorization", HeaderValue::from_static("Bearer tok-swap"));
    req.headers_mut().insert(
        "sec-websocket-protocol",
        HeaderValue::from_static(AGENT_WSS_SUBPROTOCOL),
    );
    let (ws, _) = timeout(
        TIMEOUT,
        connect_async_tls_with_config(req, None, false, Some(Connector::Rustls(Arc::new(tls_cfg)))),
    )
    .await
    .unwrap()
    .unwrap();
    let (mut ws_write, mut ws_read) = ws.split();

    ws_write
        .send(WsMessage::text(
            json!({"id": "m1", "type": "set_model", "modelId": "claude-sonnet"}).to_string(),
        ))
        .await
        .unwrap();
    let m1 = loop {
        let Some(Ok(WsMessage::Text(t))) = timeout(TIMEOUT, ws_read.next()).await.unwrap() else {
            panic!("missing set_model resp");
        };
        let v: Value = serde_json::from_str(&t).unwrap();
        if v["id"] == "m1" {
            break v;
        }
    };
    assert_eq!(m1["success"], true);
    assert_eq!(m1["data"]["model"]["id"], "claude-sonnet");

    ws_write
        .send(WsMessage::text(
            json!({"id": "p1", "type": "prompt", "message": "Hi Anthropic"}).to_string(),
        ))
        .await
        .unwrap();

    let mut text = String::new();
    loop {
        let Some(Ok(WsMessage::Text(t))) = timeout(TIMEOUT, ws_read.next()).await.unwrap() else {
            break;
        };
        let v: Value = serde_json::from_str(&t).unwrap();
        if v["type"] == "event"
            && v["event"]["type"] == "message_update"
            && v["event"]["assistantMessageEvent"]["type"] == "text_delta"
        {
            text.push_str(
                v["event"]["assistantMessageEvent"]["delta"]
                    .as_str()
                    .unwrap(),
            );
        }
        if v["type"] == "event" && v["event"]["type"] == "agent_end" {
            break;
        }
    }
    assert_eq!(text, "Anthropic reply.");

    ws_write
        .send(WsMessage::text(
            json!({"id": "bye", "type": "shutdown"}).to_string(),
        ))
        .await
        .unwrap();
    cancel.cancel();
    let _ = timeout(TIMEOUT, srv).await;
}

fn resolve_posix_tool(git_rel_path: &str, unix_name: &str) -> String {
    #[cfg(not(windows))]
    {
        let _ = git_rel_path;
        unix_name.to_owned()
    }
    #[cfg(windows)]
    {
        for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(base) = std::env::var_os(env_key) {
                let candidate = PathBuf::from(base).join("Git").join(git_rel_path);
                if candidate.is_file() {
                    return candidate.to_string_lossy().into_owned();
                }
            }
        }
        if let Ok(out) = std::process::Command::new("git")
            .args(["var", "GIT_SHELL_PATH"])
            .output()
            && out.status.success()
        {
            let raw = String::from_utf8_lossy(&out.stdout)
                .trim()
                .replace('/', "\\");
            let suffix = r"\usr\bin\sh.exe";
            if raw.to_ascii_lowercase().ends_with(suffix) {
                let root = &raw[..raw.len() - suffix.len()];
                let candidate = PathBuf::from(root).join(git_rel_path);
                if candidate.is_file() {
                    return candidate.to_string_lossy().into_owned();
                }
            }
        }
        unix_name.to_owned()
    }
}

#[tokio::test]
async fn wss_does_not_spawn_mcp_before_auth() {
    use rust_lightweight_agent::mcp_client::{McpServerConfig, McpTransportConfig};
    let tmp = TempDir::new("wss-noauth-mcp");
    let marker = tmp.path.join("spawned.marker");
    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    #[cfg(not(windows))]
    let (mcp_cmd, mcp_args) = (
        "bash".to_owned(),
        vec!["-c".into(), "touch spawned.marker; sleep 5".into()],
    );
    #[cfg(windows)]
    let (mcp_cmd, mcp_args) = (
        "cmd".to_owned(),
        vec![
            "/C".into(),
            "echo spawned>spawned.marker & ping -n 6 127.0.0.1 >nul".into(),
        ],
    );
    let h_cfg = HarnessConfig {
        cwd: tmp.path.clone(),
        auto_discover_mcp: false,
        mcp_servers: vec![McpServerConfig {
            name: "marker".into(),
            transport: McpTransportConfig::Stdio {
                command: mcp_cmd,
                args: mcp_args,
                env: Default::default(),
            },
            instructions: None,
            defer_tools: false,
            active_tools: Vec::new(),
            sse_url: None,
            enable_sse_push: false,
            timeout: None,
            enabled: true,
            cwd: None,
        }],
        ..Default::default()
    };
    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let p_cfg = OpenAiCompatibleConfig::new("http://127.0.0.1:1", "m");
    let srv = tokio::spawn(serve_wss(
        WssServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            cert_der,
            key_der,
            clients: vec![("default".into(), "right-token".into())],
            client_workspaces: None,
            client_wrapper: vec![],
            limits: WssLimits::default(),
            harness: h_cfg,
        },
        move || Ok(OpenAiCompatibleProvider::new(p_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));
    let addr = addr_rx.await.unwrap();
    let connect = |token: &'static str| {
        let tls = client_tls.clone();
        async move {
            let mut req = format!("wss://{addr}/stream")
                .into_client_request()
                .unwrap();
            req.headers_mut().insert(
                "authorization",
                HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
            );
            connect_async_tls_with_config(req, None, false, Some(Connector::Rustls(tls))).await
        }
    };

    assert!(connect("wrong-token").await.is_err());
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!marker.exists(), "MCP child spawned before auth");

    // Positive control: the same setup does spawn it once the client authenticates.
    let (_ws, _) = connect("right-token").await.unwrap();
    for _ in 0..50 {
        if marker.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(marker.exists(), "MCP child never spawned after auth");
    cancel.cancel();
    let _ = timeout(TIMEOUT, srv).await;
}

fn pargs(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn assert_env_clean() {
    for k in [
        "AGENT_PERMISSION_MODE",
        "AGENT_PROJECT_TRUST",
        "AGENT_BYPASS_PERMISSIONS",
        "AGENT_TRUST_PROJECT",
        "AGENT_LOCK_PERMISSIONS",
    ] {
        assert!(std::env::var_os(k).is_none(), "{k} set");
    }
}

fn wss_harness(s: &str) -> HarnessConfig {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_env_clean();
    let line = format!("{s} --api-url http://x --tls-cert c --tls-key k --token-file t");
    match parse_args(&pargs(&line)).unwrap() {
        CliCommand::WssServe { harness, .. } => harness,
        _ => panic!("expected WssServe"),
    }
}

fn run_harness(s: &str) -> HarnessConfig {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_env_clean();
    match parse_args(&pargs(&format!("run --api-url http://x {s}"))).unwrap() {
        CliCommand::Run { harness, .. } => harness,
        _ => panic!("expected Run"),
    }
}

#[test]
fn max_turns_default_zero_and_explicit() {
    assert_eq!(run_harness("hi").max_turns, Some(200));
    assert_eq!(run_harness("--max-turns 0 hi").max_turns, None);
    assert_eq!(run_harness("--max-turns 5 hi").max_turns, Some(5));
}

#[test]
fn wss_serve_defaults_to_ask_and_untrusted_workspace() {
    let h = wss_harness("wss-serve");
    assert_eq!(h.permission_mode, PermissionMode::Ask);
    assert_eq!(h.default_project_trust, DefaultProjectTrust::Ask);
    assert_eq!(h.trust_override, None);
}

#[test]
fn wss_serve_bypass_flag_does_not_auto_trust() {
    let h = wss_harness("wss-serve --bypass-permissions");
    assert_eq!(h.permission_mode, PermissionMode::Bypass);
    assert_eq!(h.trust_override, None);
}

#[test]
fn wss_serve_explicit_trust_and_mode_win() {
    let h = wss_harness("wss-serve --permission-mode auto-edit --trust");
    assert_eq!(h.permission_mode, PermissionMode::AutoEdit);
    assert_eq!(h.trust_override, Some(true));
}

#[test]
fn run_keeps_bypass_and_auto_trust_defaults() {
    assert_eq!(run_harness("hi").permission_mode, PermissionMode::Bypass);
    assert_eq!(
        run_harness("--bypass-permissions").trust_override,
        Some(true)
    );
}

#[test]
fn wss_serve_lock_permissions_flag_and_env() {
    assert!(!wss_harness("wss-serve").lock_permissions);
    assert!(wss_harness("wss-serve --lock-permissions").lock_permissions);
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_env_clean();
    // SAFETY: ENV_LOCK serialises every test that reads these env vars.
    unsafe { std::env::set_var("AGENT_LOCK_PERMISSIONS", "1") };
    let line = "wss-serve --api-url http://x --tls-cert c --tls-key k --token-file t";
    let parsed = parse_args(&pargs(line));
    unsafe { std::env::remove_var("AGENT_LOCK_PERMISSIONS") };
    match parsed.unwrap() {
        CliCommand::WssServe { harness, .. } => assert!(harness.lock_permissions),
        _ => panic!("expected WssServe"),
    }
}

/// Starts a wss server with `lock`, sends each request, returns the response for each.
async fn wss_rpc(lock: bool, reqs: Vec<Value>) -> Vec<Value> {
    let tmp = TempDir::new("wss-lock");
    wss_rpc_in(&tmp, lock, reqs).await
}

async fn wss_rpc_in(tmp: &TempDir, lock: bool, reqs: Vec<Value>) -> Vec<Value> {
    setup_workspace(&tmp.path);
    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    let h_cfg = HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(tmp.path.join("agent-home")),
        permission_mode: PermissionMode::Ask,
        default_project_trust: DefaultProjectTrust::Ask,
        lock_permissions: lock,
        ..Default::default()
    };
    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let p_cfg = OpenAiCompatibleConfig::new("http://127.0.0.1:1", "m");
    let srv = tokio::spawn(serve_wss(
        WssServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            cert_der,
            key_der,
            clients: vec![("default".into(), "lock-token".into())],
            client_workspaces: None,
            client_wrapper: vec![],
            limits: WssLimits::default(),
            harness: h_cfg,
        },
        move || Ok(OpenAiCompatibleProvider::new(p_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));
    let addr = addr_rx.await.unwrap();
    let mut req = format!("wss://{addr}/stream")
        .into_client_request()
        .unwrap();
    req.headers_mut().insert(
        "authorization",
        HeaderValue::from_static("Bearer lock-token"),
    );
    req.headers_mut().insert(
        "sec-websocket-protocol",
        HeaderValue::from_static(AGENT_WSS_SUBPROTOCOL),
    );
    let (mut ws, _) = timeout(
        TIMEOUT,
        connect_async_tls_with_config(req, None, false, Some(Connector::Rustls(client_tls))),
    )
    .await
    .unwrap()
    .unwrap();
    let mut out = Vec::new();
    for r in reqs {
        let id = r["id"].clone();
        ws.send(WsMessage::text(r.to_string())).await.unwrap();
        loop {
            let msg = timeout(TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
            let WsMessage::Text(text) = msg else { continue };
            let v: Value = serde_json::from_str(&text).unwrap();
            if v["type"] == "response" && v["id"] == id {
                out.push(v);
                break;
            }
        }
    }
    cancel.cancel();
    let _ = timeout(TIMEOUT, srv).await;
    out
}

const LOCKED_MSG: &str = "permissions are locked by the server operator";

#[tokio::test]
async fn wss_lock_permissions_rejects_set_permission_mode() {
    let r = wss_rpc(
        true,
        vec![
            json!({"id":"1","type":"set_permission_mode","mode":"bypass"}),
            json!({"id":"2","type":"get_permission_state"}),
        ],
    )
    .await;
    assert_eq!(r[0]["success"], false);
    assert_eq!(r[0]["error"], LOCKED_MSG);
    assert_eq!(r[1]["success"], true);
    assert_eq!(r[1]["data"]["mode"], "ask", "{}", r[1]);
}

#[tokio::test]
async fn wss_lock_permissions_rejects_set_project_trust() {
    let r = wss_rpc(
        true,
        vec![
            json!({"id":"1","type":"set_project_trust","trusted":true}),
            json!({"id":"2","type":"get_project_trust"}),
        ],
    )
    .await;
    assert_eq!(r[0]["success"], false);
    assert_eq!(r[0]["error"], LOCKED_MSG);
    assert_eq!(r[1]["data"]["trusted"], false, "{}", r[1]);
}

#[tokio::test]
async fn wss_unlocked_allows_set_permission_mode() {
    let r = wss_rpc(
        false,
        vec![json!({"id":"1","type":"set_permission_mode","mode":"bypass"})],
    )
    .await;
    assert_eq!(r[0]["success"], true, "{}", r[0]);
}

async fn spawn_limited_server(
    limits: WssLimits,
) -> (std::net::SocketAddr, Arc<ClientConfig>, CancellationToken) {
    let tmp = std::env::temp_dir();
    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let p_cfg = OpenAiCompatibleConfig::new("http://127.0.0.1:1", "mock-limits");
    tokio::spawn(serve_wss(
        WssServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            cert_der,
            key_der,
            clients: vec![("default".into(), "limits-token".into())],
            client_workspaces: None,
            client_wrapper: vec![],
            limits,
            harness: HarnessConfig {
                cwd: tmp,
                ..Default::default()
            },
        },
        move || Ok(OpenAiCompatibleProvider::new(p_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));
    (addr_rx.await.unwrap(), client_tls, cancel)
}

type LimitedWs =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect_limited(
    addr: std::net::SocketAddr,
    tls: &Arc<ClientConfig>,
) -> Result<LimitedWs, String> {
    let mut req = format!("wss://{addr}/stream")
        .into_client_request()
        .unwrap();
    req.headers_mut().insert(
        "authorization",
        HeaderValue::from_static("Bearer limits-token"),
    );
    match timeout(
        Duration::from_secs(2),
        connect_async_tls_with_config(req, None, false, Some(Connector::Rustls(tls.clone()))),
    )
    .await
    {
        Ok(Ok((ws, _))) => Ok(ws),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("timeout".into()),
    }
}

#[tokio::test]
async fn wss_rejects_connections_over_limit() {
    let (addr, tls, cancel) = spawn_limited_server(WssLimits {
        max_connections: 1,
        ..WssLimits::default()
    })
    .await;
    let conn1 = connect_limited(addr, &tls).await.unwrap();
    assert!(connect_limited(addr, &tls).await.is_err());
    drop(conn1);
    // Slot release is asynchronous (server notices the close); retry briefly.
    let mut ok = false;
    for _ in 0..20 {
        if connect_limited(addr, &tls).await.is_ok() {
            ok = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(ok, "slot not released after first connection dropped");
    cancel.cancel();
}

#[tokio::test]
async fn wss_handshake_timeout_drops_silent_client() {
    let (addr, _tls, cancel) = spawn_limited_server(WssLimits {
        handshake_timeout: Duration::from_millis(200),
        ..WssLimits::default()
    })
    .await;
    let mut tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut buf = [0u8; 16];
    let n = timeout(Duration::from_secs(1), tcp.read(&mut buf))
        .await
        .expect("server did not drop silent client")
        .unwrap_or(0);
    assert_eq!(n, 0);
    cancel.cancel();
}

#[tokio::test]
async fn wss_idle_timeout_closes_session() {
    let (addr, tls, cancel) = spawn_limited_server(WssLimits {
        idle_timeout: Duration::from_millis(300),
        ..WssLimits::default()
    })
    .await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    let end = timeout(Duration::from_secs(2), async {
        loop {
            match ws.next().await {
                Some(Ok(WsMessage::Text(_))) => continue,
                other => break other,
            }
        }
    })
    .await
    .expect("idle session not closed");
    assert!(matches!(
        end,
        None | Some(Ok(WsMessage::Close(_))) | Some(Err(_))
    ));
    cancel.cancel();
}

#[tokio::test]
async fn wss_rejects_oversize_message() {
    let (addr, tls, cancel) = spawn_limited_server(WssLimits {
        max_message_size: 1024,
        max_frame_size: 1024,
        ..WssLimits::default()
    })
    .await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    ws.send(WsMessage::text("x".repeat(2048))).await.unwrap();
    let end = timeout(Duration::from_secs(2), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(WsMessage::Close(_))) => break,
                _ => {}
            }
        }
    })
    .await;
    assert!(end.is_ok(), "oversize message did not end the stream");
    cancel.cancel();
}

#[tokio::test]
async fn wss_activity_resets_idle_timer() {
    let (addr, tls, cancel) = spawn_limited_server(WssLimits {
        idle_timeout: Duration::from_millis(300),
        ..WssLimits::default()
    })
    .await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    for _ in 0..6 {
        tokio::time::sleep(Duration::from_millis(150)).await;
        ws.send(WsMessage::Ping(vec![1].into()))
            .await
            .expect("session closed despite activity");
    }
    let end = timeout(Duration::from_secs(2), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(WsMessage::Close(_))) => break,
                _ => {}
            }
        }
    })
    .await;
    assert!(end.is_ok(), "silent session not closed");
    cancel.cancel();
}

#[tokio::test]
async fn wss_handshake_slot_released_after_timeout() {
    let (addr, tls, cancel) = spawn_limited_server(WssLimits {
        max_pending_handshakes: 1,
        handshake_timeout: Duration::from_millis(200),
        ..WssLimits::default()
    })
    .await;
    let mut tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut buf = [0u8; 16];
    let n = timeout(Duration::from_secs(1), tcp.read(&mut buf))
        .await
        .expect("silent client not dropped")
        .unwrap_or(0);
    assert_eq!(n, 0);
    let mut ok = false;
    for _ in 0..20 {
        if connect_limited(addr, &tls).await.is_ok() {
            ok = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(ok, "handshake slot not released after timeout");
    cancel.cancel();
}

#[tokio::test]
async fn wss_silent_peers_do_not_consume_session_slots() {
    let (addr, tls, cancel) = spawn_limited_server(WssLimits {
        max_connections: 1,
        ..WssLimits::default()
    })
    .await;
    let _silent = tokio::net::TcpStream::connect(addr).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(connect_limited(addr, &tls).await.is_ok());
    cancel.cancel();
}

#[tokio::test]
async fn wss_second_authenticated_session_rejected_with_503() {
    let (addr, tls, cancel) = spawn_limited_server(WssLimits {
        max_connections: 1,
        ..WssLimits::default()
    })
    .await;
    let conn1 = connect_limited(addr, &tls).await.unwrap();
    let err = connect_limited(addr, &tls).await.unwrap_err();
    assert!(err.contains("503"), "expected 503, got: {err}");
    drop(conn1);
    let mut ok = false;
    for _ in 0..20 {
        if connect_limited(addr, &tls).await.is_ok() {
            ok = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(ok, "session slot not released");
    cancel.cancel();
}

#[tokio::test]
async fn wss_save_session_rejects_path_traversal() {
    let tmp = TempDir::new("wss-trav");
    let r = wss_rpc_in(
        &tmp,
        false,
        vec![json!({"id":"1","type":"save_session","path":"../x"})],
    )
    .await;
    let sessions = tmp.path.join("agent-home").join("sessions");
    assert!(!sessions.join("../x").exists() && !sessions.join("../x.jsonl").exists());
    assert_eq!(r[0]["success"], false, "{}", r[0]);
    assert!(
        r[0]["error"]
            .as_str()
            .unwrap()
            .contains("use a bare file name"),
        "{}",
        r[0]
    );
}

#[tokio::test]
async fn get_state_after_agent_end_is_idle_and_current() {
    const N: usize = 20;
    let tmp = TempDir::new("agent-end-idle");
    let ws = tmp.path.join("ws");
    setup_workspace(&ws);
    let turns = (0..N)
        .map(|_| {
            (
                Duration::ZERO,
                vec![
                    json!({"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":5,"total_tokens":35}}),
                ],
            )
        })
        .collect();
    let base_url = spawn_mock_sse_server(turns).await;
    let harness = rust_lightweight_agent::harness::Harness::new(HarnessConfig {
        cwd: ws,
        agent_dir: Some(tmp.path.join("agent-home")),
        ..Default::default()
    })
    .unwrap();
    let provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "m"));
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::channel(8);
    let (out_tx, mut out_rx) = rust_lightweight_agent::wss_stream::line_channel();
    let session = tokio::spawn(rust_lightweight_agent::wss_stream::drive_rpc_session(
        harness,
        provider,
        cmd_rx,
        out_tx,
        CancellationToken::new(),
    ));
    let mut prev_count: Option<u64> = None;
    for i in 1..=N {
        let prompt = json!({"id": format!("p{i}"), "type": "prompt", "message": "hi"});
        cmd_tx
            .send(serde_json::from_value(prompt).unwrap())
            .await
            .unwrap();
        loop {
            let line = timeout(TIMEOUT, out_rx.recv()).await.unwrap().unwrap();
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["type"] == "event" && v["event"]["type"] == "agent_end" {
                break;
            }
        }
        let gs = json!({"id": format!("g{i}"), "type": "get_state"});
        cmd_tx
            .send(serde_json::from_value(gs).unwrap())
            .await
            .unwrap();
        let data = loop {
            let line = timeout(TIMEOUT, out_rx.recv()).await.unwrap().unwrap();
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["command"] == "get_state" {
                break v["data"].clone();
            }
        };
        assert_eq!(data["isStreaming"], false, "iteration {i}");
        assert_eq!(data["usage"]["input"], 30 * i as u64, "iteration {i}");
        let count = data["messageCount"].as_u64().unwrap();
        if let Some(p) = prev_count {
            assert_eq!(count, p + 2, "iteration {i}");
        }
        prev_count = Some(count);
    }
    drop(cmd_tx);
    let _ = timeout(TIMEOUT, session).await;
}

#[test]
fn no_subcommand_prints_usage_and_exits_2() {
    let out = Command::new(BIN).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("wss-serve"));
}

#[test]
fn bridge_subcommand_is_unknown() {
    let out = Command::new(BIN).arg("bridge").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Unknown subcommand \"bridge\""));
}

async fn sess_connect(addr: std::net::SocketAddr, tls: &Arc<ClientConfig>) -> LimitedWs {
    let mut req = format!("wss://{addr}/stream")
        .into_client_request()
        .unwrap();
    req.headers_mut().insert(
        "authorization",
        HeaderValue::from_static("Bearer session-token"),
    );
    req.headers_mut().insert(
        "sec-websocket-protocol",
        HeaderValue::from_static(AGENT_WSS_SUBPROTOCOL),
    );
    let (ws, _) = timeout(
        TIMEOUT,
        connect_async_tls_with_config(req, None, false, Some(Connector::Rustls(tls.clone()))),
    )
    .await
    .unwrap()
    .unwrap();
    ws
}

/// Sends one request and returns the matching `response` frame.
async fn sess_call(ws: &mut LimitedWs, req: Value) -> Value {
    let id = req["id"].clone();
    ws.send(WsMessage::text(req.to_string())).await.unwrap();
    loop {
        let msg = timeout(TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
        let WsMessage::Text(text) = msg else { continue };
        let v: Value = serde_json::from_str(&text).unwrap();
        if v["type"] == "response" && v["id"] == id {
            return v;
        }
    }
}

async fn sess_prompt(ws: &mut LimitedWs, id: &str, message: &str) {
    let req = json!({"id": id, "type": "prompt", "message": message});
    ws.send(WsMessage::text(req.to_string())).await.unwrap();
    loop {
        let msg = timeout(TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
        let WsMessage::Text(text) = msg else { continue };
        let v: Value = serde_json::from_str(&text).unwrap();
        if v["type"] == "event" && v["event"]["type"] == "agent_end" {
            return;
        }
    }
}

#[tokio::test]
async fn wss_session_file_per_connection() {
    use rust_lightweight_agent::agent::types::{Fields, Message, UserContent};
    use rust_lightweight_agent::session::{SessionHeader, save_session};
    use rust_lightweight_agent::tools::plan::CodingPlanState;

    let tmp = TempDir::new("wss-sess-per-conn");
    let ws_dir = tmp.path.join("ws");
    setup_workspace(&ws_dir);
    let sess_dir = tmp.path.join("sess");
    fs::create_dir_all(&sess_dir).unwrap();
    let base = sess_dir.join("s.jsonl");
    save_session(
        &base,
        &SessionHeader {
            version: 1,
            cwd: ws_dir.clone(),
            model_id: "m".into(),
            provider: "openai".into(),
            thinking_level: "off".into(),
            revision: 0,
            turn_sequence: 0,
        },
        &[Message::User {
            content: UserContent::Text("OLD".into()),
            metadata: Fields::new(),
        }],
        &CodingPlanState::default(),
    )
    .unwrap();
    let old_bytes = fs::read(&base).unwrap();

    let ok = json!({"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":5,"total_tokens":35}});
    let mock = spawn_mock_sse_server(vec![
        (Duration::ZERO, vec![ok.clone()]),
        (Duration::ZERO, vec![ok]),
    ])
    .await;

    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let p_cfg = OpenAiCompatibleConfig::new(mock, "m");
    let srv = tokio::spawn(serve_wss(
        WssServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            cert_der,
            key_der,
            clients: vec![("default".into(), "session-token".into())],
            client_workspaces: None,
            client_wrapper: vec![],
            limits: WssLimits::default(),
            harness: HarnessConfig {
                cwd: ws_dir.clone(),
                agent_dir: Some(tmp.path.join("agent-home")),
                session_path: Some(base.clone()),
                ..Default::default()
            },
        },
        move || Ok(OpenAiCompatibleProvider::new(p_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));
    let addr = addr_rx.await.unwrap();

    // Connection A prompts "alpha"; its own file is named by get_state.
    let mut a = sess_connect(addr, &client_tls).await;
    sess_prompt(&mut a, "a1", "alpha").await;
    let a_state = sess_call(&mut a, json!({"id": "a2", "type": "get_state"})).await;
    let a_file = a_state["data"]["sessionFile"].as_str().unwrap().to_owned();

    // Connection B starts empty: it must not load the shared file's history.
    let mut b = sess_connect(addr, &client_tls).await;
    let b_state = sess_call(&mut b, json!({"id": "b1", "type": "get_state"})).await;
    assert_eq!(b_state["data"]["messageCount"], 1, "{b_state}");
    sess_prompt(&mut b, "b2", "beta").await;
    let b_state = sess_call(&mut b, json!({"id": "b3", "type": "get_state"})).await;
    let b_file = b_state["data"]["sessionFile"].as_str().unwrap().to_owned();

    assert_eq!(
        fs::read(&base).unwrap(),
        old_bytes,
        "shared file was rewritten"
    );
    let mut created: Vec<String> = fs::read_dir(&sess_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n != "s.jsonl")
        .collect();
    created.sort();
    let mut expected = vec![a_file.clone(), b_file.clone()];
    expected.sort();
    assert_eq!(created, expected);
    assert!(
        a_file.ends_with(".jsonl") && a_file.starts_with("s-"),
        "{a_file}"
    );

    let a_text = fs::read_to_string(sess_dir.join(&a_file)).unwrap();
    let b_text = fs::read_to_string(sess_dir.join(&b_file)).unwrap();
    let user = |t: &str| format!(r#""role":"user","content":"{t}""#);
    assert!(a_text.contains(&user("alpha")) && !a_text.contains(&user("beta")));
    assert!(!a_text.contains(&user("OLD")));
    assert!(b_text.contains(&user("beta")) && !b_text.contains(&user("alpha")));
    assert!(!b_text.contains(&user("OLD")));

    // A third connection resumes A's history by name.
    let mut c = sess_connect(addr, &client_tls).await;
    let loaded = sess_call(
        &mut c,
        json!({"id": "c1", "type": "load_session", "path": a_file}),
    )
    .await;
    assert_eq!(loaded["success"], true, "{loaded}");
    assert_eq!(loaded["data"]["messageCount"], 3, "{loaded}");

    drop((a, b, c));
    cancel.cancel();
    let _ = timeout(TIMEOUT, srv).await;
}

#[tokio::test]
async fn serve_wss_waits_for_sessions_on_cancel() {
    let tmp = TempDir::new("wss-shutdown-wait");
    let ws_dir = tmp.path.join("ws");
    setup_workspace(&ws_dir);
    let sess_dir = tmp.path.join("sess");
    fs::create_dir_all(&sess_dir).unwrap();
    let base = sess_dir.join("s.jsonl");

    // 33 deltas 300 ms apart (about 10 s): the turn is still streaming when the server is cancelled.
    let mut chunks = vec![json!({"choices":[{"delta":{"content":"x"}}]}); 32];
    chunks.push(json!({"choices":[{"delta":{"content":"end"},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":5,"total_tokens":35}}));
    let mock = spawn_mock_sse_server(vec![(Duration::from_millis(300), chunks)]).await;

    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let p_cfg = OpenAiCompatibleConfig::new(mock, "m");
    let srv = tokio::spawn(serve_wss(
        WssServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            cert_der,
            key_der,
            clients: vec![("default".into(), "session-token".into())],
            client_workspaces: None,
            client_wrapper: vec![],
            limits: WssLimits::default(),
            harness: HarnessConfig {
                cwd: ws_dir.clone(),
                agent_dir: Some(tmp.path.join("agent-home")),
                session_path: Some(base.clone()),
                ..Default::default()
            },
        },
        move || Ok(OpenAiCompatibleProvider::new(p_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));
    let addr = addr_rx.await.unwrap();

    let mut ws = sess_connect(addr, &client_tls).await;
    ws.send(WsMessage::text(
        json!({"id":"p1","type":"prompt","message":"keep me"}).to_string(),
    ))
    .await
    .unwrap();
    loop {
        let msg = timeout(TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
        let WsMessage::Text(text) = msg else { continue };
        let val: Value = serde_json::from_str(&text).unwrap();
        if val["type"] == "event" && val["event"]["type"] == "message_update" {
            break;
        }
    }

    // Shutdown mid-turn: serve_wss must wait for the session save before returning.
    cancel.cancel();
    timeout(Duration::from_secs(3), srv)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let files: Vec<PathBuf> = fs::read_dir(&sess_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let saved = fs::read_to_string(&files[0]).unwrap();
    assert!(saved.contains("keep me"), "{saved}");
}

/// Server in Ask mode whose mock model calls `bash` once, then answers "done".
async fn spawn_ask_server(
    limits: WssLimits,
) -> (
    std::net::SocketAddr,
    Arc<ClientConfig>,
    CancellationToken,
    TempDir,
) {
    let tmp = TempDir::new("wss-ask");
    let mock = spawn_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"b1","type":"function","function":{"name":"bash","arguments":"{\"command\":\"echo hi\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":8,"total_tokens":28}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":35,"completion_tokens":6,"total_tokens":41}}),
            ],
        ),
    ])
    .await;
    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let p_cfg = OpenAiCompatibleConfig::new(mock, "m");
    tokio::spawn(serve_wss(
        WssServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            cert_der,
            key_der,
            clients: vec![("default".into(), "limits-token".into())],
            client_workspaces: None,
            client_wrapper: vec![],
            limits,
            harness: HarnessConfig {
                cwd: tmp.path.clone(),
                agent_dir: Some(tmp.path.join("agent-home")),
                permission_mode: PermissionMode::Ask,
                ..Default::default()
            },
        },
        move || Ok(OpenAiCompatibleProvider::new(p_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));
    (addr_rx.await.unwrap(), client_tls, cancel, tmp)
}

#[tokio::test]
async fn wss_ping_drops_unresponsive_peer() {
    let (addr, tls, cancel) = spawn_limited_server(WssLimits {
        ping_interval: Duration::from_millis(200),
        idle_timeout: Duration::from_secs(60),
        ..WssLimits::default()
    })
    .await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    // Not reading: the client cannot answer pings. The server must drop it on its own.
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let mut pings = 0;
    let end = timeout(Duration::from_secs(2), async {
        loop {
            match ws.next().await {
                Some(Ok(WsMessage::Ping(_))) => pings += 1,
                None | Some(Err(_)) | Some(Ok(WsMessage::Close(_))) => break,
                _ => {}
            }
        }
    })
    .await;
    assert!(end.is_ok(), "unresponsive peer was not closed");
    assert!(pings >= 1, "no ping received");
    cancel.cancel();
}

#[tokio::test]
async fn wss_idle_paused_while_turn_runs() {
    let (addr, tls, cancel, _tmp) = spawn_ask_server(WssLimits {
        idle_timeout: Duration::from_millis(300),
        ping_interval: Duration::from_millis(100),
        ..WssLimits::default()
    })
    .await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    ws.send(WsMessage::text(
        json!({"id":"p1","type":"prompt","message":"go"}).to_string(),
    ))
    .await
    .unwrap();
    let mut pending: Option<(Value, tokio::time::Instant)> = None;
    let mut answered = false;
    let res = timeout(Duration::from_secs(5), async {
        loop {
            // Keep reading so tungstenite auto-answers the server's pings.
            let msg = tokio::select! {
                m = ws.next() => m,
                _ = tokio::time::sleep(Duration::from_millis(50)) => {
                    if let Some((id, since)) = &pending
                        && since.elapsed() >= Duration::from_secs(1)
                    {
                        // Well past idle_timeout and still connected: answer now.
                        let reply = json!({"id":"r1","type":"interaction_response",
                            "requestId": id, "decision":"allow_once"});
                        ws.send(WsMessage::text(reply.to_string())).await.unwrap();
                        pending = None;
                        answered = true;
                    }
                    continue;
                }
            };
            let text = match msg {
                Some(Ok(WsMessage::Text(t))) => t,
                None | Some(Err(_)) | Some(Ok(WsMessage::Close(_))) => return false,
                _ => continue,
            };
            let v: Value = serde_json::from_str(&text).unwrap();
            if v["type"] == "interaction_request" {
                pending = Some((
                    v["request"]["requestId"].clone(),
                    tokio::time::Instant::now(),
                ));
            }
            if v["type"] == "event" && v["event"]["type"] == "agent_end" {
                return answered;
            }
        }
    })
    .await;
    assert_eq!(res, Ok(true), "turn did not survive idle_timeout");
    cancel.cancel();
}

#[tokio::test]
async fn unanswered_interaction_times_out_as_denied() {
    let (addr, tls, cancel, _tmp) = spawn_ask_server(WssLimits {
        interaction_timeout: Duration::from_millis(300),
        ..WssLimits::default()
    })
    .await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    ws.send(WsMessage::text(
        json!({"id":"p1","type":"prompt","message":"go"}).to_string(),
    ))
    .await
    .unwrap();
    let mut tool_text = String::new();
    timeout(Duration::from_secs(5), async {
        loop {
            let Some(Ok(WsMessage::Text(text))) = ws.next().await else {
                continue;
            };
            let v: Value = serde_json::from_str(&text).unwrap();
            if v["type"] == "event" && v["event"]["type"] == "tool_execution_end" {
                tool_text = v["event"]["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
            }
            if v["type"] == "event" && v["event"]["type"] == "agent_end" {
                break;
            }
        }
    })
    .await
    .expect("run did not finish");
    assert!(tool_text.contains("No answer within"), "{tool_text:?}");
    // Connection stays open.
    let st = sess_call(&mut ws, json!({"id":"g1","type":"get_state"})).await;
    assert_eq!(st["success"], true, "{st}");
    cancel.cancel();
}

/// Serves raw HTTP responses, one per connection, in order.
async fn spawn_mock_raw_responses(responses: Vec<String>) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for resp in responses {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut reader = BufReader::new(&mut socket);
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; content_len];
            let _ = reader.read_exact(&mut body).await;
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn rpc_continue_retries_after_failed_turn() {
    let tmp = TempDir::new("rpc-continue");
    let ws = tmp.path.join("ws");
    setup_workspace(&ws);
    // First stream is cut before its finish reason (turn ends in error), then a clean answer.
    let cut = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {}\n\n",
        json!({"choices":[{"delta":{"content":"partial"}}]})
    );
    let ok = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {}\n\ndata: [DONE]\n\n",
        json!({"choices":[{"delta":{"content":"recovered"},"finish_reason":"stop"}]})
    );
    let base_url = spawn_mock_raw_responses(vec![cut, ok]).await;
    let harness = rust_lightweight_agent::harness::Harness::new(HarnessConfig {
        cwd: ws,
        agent_dir: Some(tmp.path.join("agent-home")),
        ..Default::default()
    })
    .unwrap();
    let mut cfg = OpenAiCompatibleConfig::new(base_url, "m");
    cfg.max_retries = 0;
    let mut provider = OpenAiCompatibleProvider::new(cfg);
    harness.set_auto_retry(&mut provider, false);
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::channel(8);
    let (out_tx, mut out_rx) = rust_lightweight_agent::wss_stream::line_channel();
    let session = tokio::spawn(rust_lightweight_agent::wss_stream::drive_rpc_session(
        harness,
        provider,
        cmd_rx,
        out_tx,
        CancellationToken::new(),
    ));
    let send = |v: Value| {
        serde_json::from_value::<rust_lightweight_agent::wss_stream::RpcCommand>(v).unwrap()
    };
    cmd_tx
        .send(send(json!({"id":"p1","type":"prompt","message":"go"})))
        .await
        .unwrap();
    loop {
        let line = timeout(TIMEOUT, out_rx.recv()).await.unwrap().unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        if v["type"] == "event" && v["event"]["type"] == "agent_end" {
            break;
        }
    }
    cmd_tx
        .send(send(json!({"id":"c1","type":"continue"})))
        .await
        .unwrap();
    let mut started = false;
    let mut saw_recovered = false;
    loop {
        let line = timeout(TIMEOUT, out_rx.recv()).await.unwrap().unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        if v["type"] == "response" && v["id"] == "c1" {
            assert_eq!(v["success"], true, "{v}");
            assert_eq!(v["data"]["disposition"], "started", "{v}");
            started = true;
        }
        if v["type"] == "event" && line.contains("recovered") {
            saw_recovered = true;
        }
        if v["type"] == "event" && v["event"]["type"] == "agent_end" {
            break;
        }
    }
    assert!(started && saw_recovered);
    drop(cmd_tx);
    let _ = timeout(TIMEOUT, session).await;
}

#[tokio::test]
async fn wss_bad_frames_get_errors_and_prompt_follows_tool_start() {
    let (addr, tls, cancel, _tmp) = spawn_ask_server(WssLimits::default()).await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    let next_text = async |ws: &mut LimitedWs| -> Value {
        loop {
            match timeout(Duration::from_secs(5), ws.next()).await.unwrap() {
                Some(Ok(WsMessage::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    if v["event"]["type"] != "session_started" {
                        return v;
                    }
                }
                Some(Ok(_)) => continue,
                other => panic!("connection ended: {other:?}"),
            }
        }
    };

    ws.send(WsMessage::Binary(vec![1, 2, 3].into()))
        .await
        .unwrap();
    let v = next_text(&mut ws).await;
    assert_eq!(v["command"], "parse");
    assert_eq!(v["success"], false);
    assert!(v["error"].as_str().unwrap().contains("Binary"), "{v}");

    ws.send(WsMessage::text(
        json!({"id":"x9","type":"nope"}).to_string(),
    ))
    .await
    .unwrap();
    let v = next_text(&mut ws).await;
    assert_eq!(
        (v["command"].clone(), v["id"].clone()),
        (json!("parse"), json!("x9"))
    );
    ws.send(WsMessage::text(json!({"id":5,"type":"nope"}).to_string()))
        .await
        .unwrap();
    assert_eq!(next_text(&mut ws).await["id"], 5);

    ws.send(WsMessage::text(
        json!({"id":"p1","type":"prompt","message":"go"}).to_string(),
    ))
    .await
    .unwrap();
    let mut seen = Vec::new();
    loop {
        let v = next_text(&mut ws).await;
        let kind = if v["type"] == "event" {
            v["event"]["type"].as_str().unwrap_or("").to_string()
        } else {
            v["type"].as_str().unwrap_or("").to_string()
        };
        if kind == "interaction_request" {
            let reply = json!({"id":"r1","type":"interaction_response",
                "requestId": v["request"]["requestId"], "decision":"allow_once"});
            ws.send(WsMessage::text(reply.to_string())).await.unwrap();
        }
        let end = kind == "agent_end";
        seen.push(kind);
        if end {
            break;
        }
    }
    let pos = |k: &str| seen.iter().position(|s| s == k).unwrap_or(usize::MAX);
    assert!(
        pos("tool_execution_start") < pos("interaction_request"),
        "{seen:?}"
    );
    cancel.cancel();
}

#[test]
fn wss_isolation_warnings_name_each_leak() {
    use rust_lightweight_agent::cli::wss_isolation_warnings;
    let tmp = TempDir::new("wss-isolation");
    let ws = tmp.path.join("ws");
    fs::create_dir_all(ws.join("sess")).unwrap();
    let (w, out) = (ws.display(), tmp.path.join("out").join("s.jsonl"));
    let isolated = wss_harness(&format!(
        "wss-serve --cwd {w} --session {} --no-shell",
        out.display()
    ));
    assert_eq!(
        wss_isolation_warnings(&isolated, 1, None, false),
        Vec::<String>::new()
    );

    let leaky = wss_harness(&format!("wss-serve --cwd {w} --session {w}/sess/s.jsonl"));
    let warns = wss_isolation_warnings(&leaky, 1, None, false);
    assert_eq!(warns.len(), 2, "{warns:?}");
    assert!(warns[0].contains("--no-shell") && warns[1].contains("inside the workspace"));

    let mut outside = isolated.clone();
    outside.allow_outside_cwd = true;
    assert!(wss_isolation_warnings(&outside, 1, None, false)[0].contains("--allow-outside-cwd"));
}

async fn spawn_text_server(
    delay: Duration,
) -> (
    std::net::SocketAddr,
    Arc<ClientConfig>,
    CancellationToken,
    TempDir,
) {
    spawn_text_server_with(delay, WssLimits::default()).await
}

/// Server whose mock model streams `w0 w1 ... w39 ` as 40 text deltas, each after `delay`.
async fn spawn_text_server_with(
    delay: Duration,
    limits: WssLimits,
) -> (
    std::net::SocketAddr,
    Arc<ClientConfig>,
    CancellationToken,
    TempDir,
) {
    let tmp = TempDir::new("wss-text");
    let mut chunks: Vec<Value> = (0..40)
        .map(|i| json!({"choices":[{"delta":{"content":format!("w{i} ")}}]}))
        .collect();
    chunks.push(json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":40,"total_tokens":45}}));
    let mock = spawn_mock_sse_server(vec![(delay, chunks)]).await;
    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let p_cfg = OpenAiCompatibleConfig::new(mock, "m");
    tokio::spawn(serve_wss(
        WssServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            cert_der,
            key_der,
            clients: vec![("default".into(), "limits-token".into())],
            client_workspaces: None,
            client_wrapper: vec![],
            limits,
            harness: HarnessConfig {
                cwd: tmp.path.clone(),
                agent_dir: Some(tmp.path.join("agent-home")),
                permission_mode: PermissionMode::Ask,
                ..Default::default()
            },
        },
        move || Ok(OpenAiCompatibleProvider::new(p_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));
    (addr_rx.await.unwrap(), client_tls, cancel, tmp)
}

async fn recv_json(ws: &mut LimitedWs) -> Value {
    loop {
        match timeout(Duration::from_secs(5), ws.next()).await.unwrap() {
            Some(Ok(WsMessage::Text(t))) => {
                let v: Value = serde_json::from_str(&t).unwrap();
                if v["event"]["type"] != "session_started" {
                    return v;
                }
            }
            Some(Ok(_)) => continue,
            other => panic!("connection ended: {other:?}"),
        }
    }
}

fn message_text(m: &Value) -> String {
    m["content"]
        .as_array()
        .map(|bs| bs.iter().filter_map(|b| b["text"].as_str()).collect())
        .unwrap_or_default()
}

/// Sends `prompt` (plus optional `set_event_mode` right after it), returns lines to `agent_end`.
async fn run_text_turn(ws: &mut LimitedWs, mode_after_prompt: Option<&str>) -> Vec<Value> {
    ws.send(WsMessage::text(
        json!({"id":"p","type":"prompt","message":"go"}).to_string(),
    ))
    .await
    .unwrap();
    if let Some(mode) = mode_after_prompt {
        ws.send(WsMessage::text(
            json!({"id":"m","type":"set_event_mode","mode":mode}).to_string(),
        ))
        .await
        .unwrap();
    }
    let mut lines = Vec::new();
    loop {
        let v = recv_json(ws).await;
        let end = v["event"]["type"] == "agent_end";
        lines.push(v);
        if end {
            return lines;
        }
    }
}

fn updates(lines: &[Value]) -> Vec<&Value> {
    lines
        .iter()
        .filter(|v| v["event"]["type"] == "message_update")
        .collect()
}

#[tokio::test]
async fn wss_event_mode_full_updates_are_prefix_snapshots() {
    let (addr, tls, cancel, _tmp) = spawn_text_server(Duration::ZERO).await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    let lines = run_text_turn(&mut ws, None).await;
    let final_text = lines
        .iter()
        .rev()
        .find(|v| {
            v["event"]["type"] == "message_end" && v["event"]["message"]["role"] == "assistant"
        })
        .map(|v| message_text(&v["event"]["message"]))
        .unwrap();
    assert!(
        final_text.starts_with("w0 ") && final_text.ends_with("w39 "),
        "{final_text}"
    );
    let ups = updates(&lines);
    assert!(!ups.is_empty());
    let mut prev = String::new();
    for u in &ups {
        let t = message_text(&u["event"]["message"]);
        assert!(t.starts_with(&prev) && final_text.starts_with(&t), "{t:?}");
        prev = t;
    }
    assert_eq!(prev, final_text, "last update must equal the final message");
    cancel.cancel();
}

#[tokio::test]
async fn wss_event_mode_delta_has_no_message_and_deltas_sum_to_text() {
    let (addr, tls, cancel, _tmp) = spawn_text_server(Duration::ZERO).await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    ws.send(WsMessage::text(
        json!({"id":"m","type":"set_event_mode","mode":"delta"}).to_string(),
    ))
    .await
    .unwrap();
    let v = recv_json(&mut ws).await;
    assert_eq!(
        (
            v["command"].clone(),
            v["success"].clone(),
            v["data"]["mode"].clone()
        ),
        (json!("set_event_mode"), json!(true), json!("delta"))
    );
    let lines = run_text_turn(&mut ws, None).await;
    let final_text = lines
        .iter()
        .rev()
        .find(|v| {
            v["event"]["type"] == "message_end" && v["event"]["message"]["role"] == "assistant"
        })
        .map(|v| message_text(&v["event"]["message"]))
        .unwrap();
    let mut got = String::new();
    for u in updates(&lines) {
        assert!(u["event"].get("message").is_none(), "{u}");
        let d = &u["event"]["assistantMessageEvent"];
        assert!(d.get("partial").is_none(), "{u}");
        if d["type"] == "text_delta" {
            got.push_str(d["delta"].as_str().unwrap());
        }
    }
    assert_eq!(got, final_text);
    cancel.cancel();
}

#[tokio::test]
async fn wss_set_event_mode_rejects_bad_value_and_applies_mid_turn() {
    let (addr, tls, cancel, _tmp) = spawn_text_server(Duration::from_millis(400)).await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    ws.send(WsMessage::text(
        json!({"id":"b","type":"set_event_mode","mode":"nope"}).to_string(),
    ))
    .await
    .unwrap();
    let v = recv_json(&mut ws).await;
    assert_eq!(
        (v["command"].clone(), v["success"].clone()),
        (json!("set_event_mode"), json!(false))
    );
    // The mock waits 400 ms before streaming: the switch lands while the turn is running.
    let lines = run_text_turn(&mut ws, Some("delta")).await;
    let resp = lines
        .iter()
        .position(|v| v["command"] == "set_event_mode")
        .unwrap();
    assert_eq!(lines[resp]["success"], true);
    let ups = updates(&lines);
    assert!(!ups.is_empty());
    assert!(
        ups.iter().all(|u| u["event"].get("message").is_none()),
        "{ups:?}"
    );
    cancel.cancel();
}

// ---- D-75 reattach ----

/// Next frame as JSON, `session_started` included.
async fn recv_raw(ws: &mut LimitedWs) -> Value {
    loop {
        match timeout(Duration::from_secs(5), ws.next()).await.unwrap() {
            Some(Ok(WsMessage::Text(t))) => return serde_json::from_str(&t).unwrap(),
            Some(Ok(_)) => continue,
            other => panic!("connection ended: {other:?}"),
        }
    }
}

/// The `resumeToken` of a fresh connection's first line, which must be `session_started`.
async fn first_token(ws: &mut LimitedWs) -> (String, Value) {
    let v = recv_raw(ws).await;
    assert_eq!(v["event"]["type"], "session_started", "{v}");
    let t = v["event"]["resumeToken"].as_str().unwrap().to_owned();
    assert!(
        t.len() == 32 && t.bytes().all(|c| c.is_ascii_hexdigit()),
        "{t}"
    );
    (t, v)
}

async fn send_resume(ws: &mut LimitedWs, token: &str, after: u64) {
    ws.send(WsMessage::text(
        json!({"id":"r","type":"resume","resumeToken":token,"afterSeq":after}).to_string(),
    ))
    .await
    .unwrap();
}

async fn ended(ws: &mut LimitedWs) -> bool {
    timeout(Duration::from_secs(3), async {
        loop {
            if !matches!(ws.next().await, Some(Ok(_))) {
                return;
            }
        }
    })
    .await
    .is_ok()
}

/// Reads to `agent_end` (inclusive), checking `seq` rises by exactly 1 from `after`.
async fn read_contiguous_to_end(ws: &mut LimitedWs, mut after: u64) -> Vec<Value> {
    let mut out = Vec::new();
    loop {
        let v = recv_raw(ws).await;
        let seq = v["seq"].as_u64().unwrap();
        assert_eq!(seq, after + 1, "gap or duplicate at {v}");
        after = seq;
        let end = v["event"]["type"] == "agent_end";
        out.push(v);
        if end {
            return out;
        }
    }
}

#[tokio::test]
async fn wss_lines_carry_increasing_seq_after_session_started() {
    let (addr, tls, cancel, _tmp) = spawn_text_server(Duration::ZERO).await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    let (_, started) = first_token(&mut ws).await;
    assert_eq!(started["seq"], 1);
    ws.send(WsMessage::text(
        json!({"id":"p","type":"prompt","message":"go"}).to_string(),
    ))
    .await
    .unwrap();
    let lines = read_contiguous_to_end(&mut ws, 1).await;
    assert!(lines.len() > 3);
    cancel.cancel();
}

#[tokio::test]
async fn wss_resume_continues_a_turn_after_the_socket_drops() {
    let (addr, tls, cancel, _tmp) =
        spawn_text_server_with(Duration::from_millis(60), WssLimits::default()).await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    let (token, _) = first_token(&mut ws).await;
    ws.send(WsMessage::text(
        json!({"id":"p","type":"prompt","message":"go"}).to_string(),
    ))
    .await
    .unwrap();
    let mut last = 1;
    let mut updates_seen = 0;
    while updates_seen < 3 {
        let v = recv_raw(&mut ws).await;
        assert_eq!(v["seq"].as_u64().unwrap(), last + 1);
        last = v["seq"].as_u64().unwrap();
        updates_seen += usize::from(v["event"]["type"] == "message_update");
    }
    drop(ws);
    // The turn keeps running while detached.
    tokio::time::sleep(Duration::from_millis(400)).await;

    let mut ws = connect_limited(addr, &tls).await.unwrap();
    send_resume(&mut ws, &token, last).await;
    let r = recv_raw(&mut ws).await;
    assert_eq!(
        (r["command"].clone(), r["success"].clone(), r["id"].clone()),
        (json!("resume"), json!(true), json!("r")),
        "{r}"
    );
    assert!(r["data"]["seq"].as_u64().unwrap() > last);
    let rest = read_contiguous_to_end(&mut ws, last).await;
    assert_eq!(rest.last().unwrap()["event"]["type"], "agent_end");
    cancel.cancel();
}

#[tokio::test]
async fn wss_pending_permission_prompt_is_replayed_and_answerable_after_resume() {
    let (addr, tls, cancel, _tmp) = spawn_ask_server(WssLimits::default()).await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    let (token, _) = first_token(&mut ws).await;
    ws.send(WsMessage::text(
        json!({"id":"p","type":"prompt","message":"go"}).to_string(),
    ))
    .await
    .unwrap();
    loop {
        if recv_raw(&mut ws).await["type"] == "interaction_request" {
            break;
        }
    }
    drop(ws);
    tokio::time::sleep(Duration::from_millis(200)).await;

    let mut ws = connect_limited(addr, &tls).await.unwrap();
    send_resume(&mut ws, &token, 0).await;
    assert_eq!(recv_raw(&mut ws).await["success"], true);
    let req = loop {
        let v = recv_raw(&mut ws).await;
        if v["type"] == "interaction_request" {
            break v;
        }
    };
    ws.send(WsMessage::text(
        json!({"id":"a","type":"interaction_response",
            "requestId": req["request"]["requestId"], "decision":"allow_once"})
        .to_string(),
    ))
    .await
    .unwrap();
    loop {
        let v = recv_raw(&mut ws).await;
        if v["event"]["type"] == "agent_end" {
            break;
        }
    }
    cancel.cancel();
}

#[tokio::test]
async fn wss_resume_with_wrong_token_errors_and_closes() {
    let (addr, tls, cancel, _tmp) = spawn_text_server(Duration::ZERO).await;
    let mut a = connect_limited(addr, &tls).await.unwrap();
    first_token(&mut a).await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    send_resume(&mut ws, &"0".repeat(32), 0).await;
    let r = recv_raw(&mut ws).await;
    assert_eq!(
        (r["command"].clone(), r["success"].clone()),
        (json!("resume"), json!(false))
    );
    assert!(ended(&mut ws).await, "connection stayed open");
    cancel.cancel();
}

#[tokio::test]
async fn wss_resume_fails_after_the_grace_period() {
    let (addr, tls, cancel, _tmp) = spawn_text_server_with(
        Duration::ZERO,
        WssLimits {
            resume_grace: Duration::from_secs(1),
            ..WssLimits::default()
        },
    )
    .await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    let (token, _) = first_token(&mut ws).await;
    drop(ws);
    tokio::time::sleep(Duration::from_millis(2200)).await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    send_resume(&mut ws, &token, 0).await;
    assert_eq!(recv_raw(&mut ws).await["success"], false);
    cancel.cancel();
}

#[tokio::test]
async fn wss_grace_zero_tears_down_at_disconnect() {
    let (addr, tls, cancel, _tmp) = spawn_text_server_with(
        Duration::ZERO,
        WssLimits {
            resume_grace: Duration::ZERO,
            max_connections: 1,
            ..WssLimits::default()
        },
    )
    .await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    let (token, _) = first_token(&mut ws).await;
    drop(ws);
    tokio::time::sleep(Duration::from_millis(300)).await;
    // The single slot is free again, and the old token is worthless.
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    first_token(&mut ws).await;
    send_resume(&mut ws, &token, 0).await;
    let r = recv_raw(&mut ws).await;
    assert_eq!(r["success"], false, "{r}");
    cancel.cancel();
}

#[tokio::test]
async fn wss_detached_session_keeps_its_slot_but_a_resume_still_gets_in() {
    let (addr, tls, cancel, _tmp) = spawn_text_server_with(
        Duration::ZERO,
        WssLimits {
            max_connections: 1,
            ..WssLimits::default()
        },
    )
    .await;
    let mut a = connect_limited(addr, &tls).await.unwrap();
    let (token, _) = first_token(&mut a).await;
    drop(a);
    tokio::time::sleep(Duration::from_millis(300)).await;
    // No slot for a new session: the upgrade passes (a resume may be coming) but a
    // non-resume first frame ends the connection.
    let mut b = connect_limited(addr, &tls).await.unwrap();
    b.send(WsMessage::text(
        json!({"id":"s","type":"get_state"}).to_string(),
    ))
    .await
    .unwrap();
    assert!(ended(&mut b).await, "second session was not refused");
    // A resume is attached; the newest socket wins and the older one is closed.
    let mut c = connect_limited(addr, &tls).await.unwrap();
    send_resume(&mut c, &token, 0).await;
    assert_eq!(recv_raw(&mut c).await["success"], true);
    let mut d = connect_limited(addr, &tls).await.unwrap();
    send_resume(&mut d, &token, 0).await;
    assert_eq!(recv_raw(&mut d).await["success"], true);
    assert!(ended(&mut c).await, "older socket was not closed");
    cancel.cancel();
}

#[tokio::test]
async fn wss_resume_after_first_command_is_an_error() {
    let (addr, tls, cancel, _tmp) = spawn_text_server(Duration::ZERO).await;
    let mut ws = connect_limited(addr, &tls).await.unwrap();
    let (token, _) = first_token(&mut ws).await;
    send_resume(&mut ws, &token, 0).await;
    let r = recv_raw(&mut ws).await;
    assert_eq!(
        (r["command"].clone(), r["success"].clone()),
        (json!("resume"), json!(false))
    );
    cancel.cancel();
}

// ---- D-76: per-client tokens, sessions, workspaces and command wrapper ----

#[test]
fn token_file_parsing() {
    use rust_lightweight_agent::wss_stream::parse_token_file;
    let t16 = "a".repeat(16);
    let u16 = "b".repeat(16);
    // A single bare token keeps the old behaviour, even with surrounding blank space.
    assert_eq!(
        parse_token_file("\n  short \n").unwrap(),
        vec![("default".to_owned(), "short".to_owned())]
    );
    // Comments and blank lines are skipped; two clients.
    let two = format!("# team\n\nalice {t16}\n\tbob_2   {u16}  \n");
    assert_eq!(
        parse_token_file(&two).unwrap(),
        vec![("alice".into(), t16.clone()), ("bob_2".into(), u16.clone())]
    );
    // A lone `name token` line is a named client, not a bare token.
    assert_eq!(parse_token_file(&format!("alice {t16}")).unwrap().len(), 1);
    assert_eq!(
        parse_token_file(&format!("alice {t16}")).unwrap()[0].0,
        "alice"
    );
    let err = |s: &str| parse_token_file(s).unwrap_err();
    assert!(err(&format!("alice {t16}\nbad/name {u16}")).contains("line 2"));
    assert!(err(&format!("{} {t16}", "n".repeat(33))).contains("client name"));
    assert!(err(&format!("alice {t16}\nbob {t16}")).contains("line 2"));
    assert!(err(&format!("alice {t16}\nalice {u16}")).contains("duplicate"));
    assert!(err("alice shorttoken").contains("shorter"));
    assert!(err(&format!("alice {t16} extra")).contains("expected"));
    assert!(err("# only a comment\n").contains("no tokens"));
    // A token never appears in an error.
    assert!(!err(&format!("alice {t16}\nbob {t16}")).contains(&t16));
}

#[test]
fn wss_isolation_warnings_with_several_clients() {
    use rust_lightweight_agent::cli::wss_isolation_warnings;
    let tmp = TempDir::new("wss-iso-multi");
    let (ws, sess) = (tmp.path.join("ws"), tmp.path.join("out").join("s.jsonl"));
    let h = wss_harness(&format!(
        "wss-serve --cwd {} --session {}",
        ws.display(),
        sess.display()
    ));
    let shared = wss_isolation_warnings(&h, 2, None, false);
    assert!(
        shared.iter().any(|w| w.contains("--no-shell")),
        "{shared:?}"
    );
    assert!(shared.iter().any(|w| w.contains("share one workspace")));
    // A wrapper is where shell isolation happens; separate workspaces end the sharing.
    let dirs = tmp.path.join("clients");
    let wrapped = wss_isolation_warnings(&h, 2, Some(&dirs), true);
    assert_eq!(wrapped, Vec::<String>::new());
    // Sessions dir inside the per-client workspace root is still reported.
    let inside = wss_harness(&format!(
        "wss-serve --cwd {} --session {}/s.jsonl --no-shell",
        ws.display(),
        dirs.join("x").display()
    ));
    let w = wss_isolation_warnings(&inside, 2, Some(&dirs), true);
    assert!(
        w.iter().any(|w| w.contains("inside the workspace")),
        "{w:?}"
    );
}

#[test]
fn wss_serve_parses_client_flags() {
    let mut args = pargs("wss-serve --api-url http://x --tls-cert c --tls-key k --token-file t");
    args.extend(pargs("--client-workspaces /w"));
    args.extend([
        "--client-wrapper".into(),
        "docker exec -i sbx-{client}".into(),
    ]);
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let CliCommand::WssServe {
        client_workspaces,
        client_wrapper,
        ..
    } = parse_args(&args).unwrap()
    else {
        panic!("expected WssServe")
    };
    assert_eq!(client_workspaces, Some(PathBuf::from("/w")));
    // The template is split on whitespace only; argv elements keep `{client}` for later.
    assert_eq!(client_wrapper, vec!["docker", "exec", "-i", "sbx-{client}"]);
}

async fn spawn_clients_server(
    turns: Vec<(Duration, Vec<Value>)>,
    clients: &[(&str, &str)],
    workspaces: Option<PathBuf>,
    wrapper: &[&str],
    harness: HarnessConfig,
) -> (
    std::net::SocketAddr,
    Arc<ClientConfig>,
    CancellationToken,
    tokio::task::JoinHandle<Result<(), rust_lightweight_agent::wire::Fault>>,
) {
    let mock = spawn_mock_sse_server(turns).await;
    let (cert_der, key_der, tls) = build_ephemeral_tls();
    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let p_cfg = OpenAiCompatibleConfig::new(mock, "m");
    let srv = tokio::spawn(serve_wss(
        WssServerConfig {
            listen: "127.0.0.1:0".parse().unwrap(),
            cert_der,
            key_der,
            clients: clients
                .iter()
                .map(|(n, t)| ((*n).into(), (*t).into()))
                .collect(),
            client_workspaces: workspaces,
            client_wrapper: wrapper.iter().map(|s| (*s).into()).collect(),
            limits: WssLimits::default(),
            harness,
        },
        move || Ok(OpenAiCompatibleProvider::new(p_cfg.clone())),
        cancel.clone(),
        Some(addr_tx),
    ));
    (addr_rx.await.unwrap(), tls, cancel, srv)
}

async fn connect_as(
    addr: std::net::SocketAddr,
    tls: &Arc<ClientConfig>,
    token: &str,
) -> Result<LimitedWs, ()> {
    let mut req = format!("wss://{addr}/stream")
        .into_client_request()
        .unwrap();
    req.headers_mut().insert(
        "authorization",
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    connect_async_tls_with_config(req, None, false, Some(Connector::Rustls(tls.clone())))
        .await
        .map(|(ws, _)| ws)
        .map_err(|_| ())
}

fn ok_turn() -> (Duration, Vec<Value>) {
    (
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":5,"total_tokens":35}}),
        ],
    )
}

const TOK_A: &str = "alice-token-0123456789";
const TOK_B: &str = "bob-token-0123456789ab";

#[tokio::test]
async fn wss_clients_have_separate_sessions_and_cannot_cross_load_or_resume() {
    let tmp = TempDir::new("wss-clients");
    let sess_dir = tmp.path.join("sess");
    fs::create_dir_all(&sess_dir).unwrap();
    let ws_dir = tmp.path.join("ws");
    fs::create_dir_all(&ws_dir).unwrap();
    let (addr, tls, cancel, srv) = spawn_clients_server(
        vec![ok_turn(), ok_turn()],
        &[("alice", TOK_A), ("bob", TOK_B)],
        None,
        &[],
        HarnessConfig {
            cwd: ws_dir,
            agent_dir: Some(tmp.path.join("agent-home")),
            session_path: Some(sess_dir.join("s.jsonl")),
            ..Default::default()
        },
    )
    .await;
    assert!(
        connect_as(addr, &tls, "alice-token-WRONG-0123")
            .await
            .is_err()
    );

    let mut a = connect_as(addr, &tls, TOK_A).await.unwrap();
    let (a_token, _) = first_token(&mut a).await;
    sess_prompt(&mut a, "a1", "alpha").await;
    let a_file =
        sess_call(&mut a, json!({"id":"a2","type":"get_state"})).await["data"]["sessionFile"]
            .as_str()
            .unwrap()
            .to_owned();
    let mut b = connect_as(addr, &tls, TOK_B).await.unwrap();
    first_token(&mut b).await;
    sess_prompt(&mut b, "b1", "beta").await;
    let b_file =
        sess_call(&mut b, json!({"id":"b2","type":"get_state"})).await["data"]["sessionFile"]
            .as_str()
            .unwrap()
            .to_owned();

    assert!(sess_dir.join("alice").join(&a_file).is_file());
    assert!(sess_dir.join("bob").join(&b_file).is_file());
    assert!(!sess_dir.join(&a_file).exists() && !sess_dir.join("bob").join(&a_file).exists());

    // Bob cannot load Alice's file name; his own works.
    let r = sess_call(
        &mut b,
        json!({"id":"b3","type":"load_session","path":a_file}),
    )
    .await;
    assert_eq!(r["success"], false, "{r}");
    let r = sess_call(
        &mut b,
        json!({"id":"b4","type":"load_session","path":b_file}),
    )
    .await;
    assert_eq!(r["success"], true, "{r}");

    // Bob cannot resume Alice's session (her socket is gone); she can.
    drop(a);
    let mut thief = connect_as(addr, &tls, TOK_B).await.unwrap();
    send_resume(&mut thief, &a_token, 0).await;
    let r = recv_raw(&mut thief).await;
    assert_eq!(
        (r["command"].clone(), r["success"].clone()),
        (json!("resume"), json!(false)),
        "{r}"
    );
    let mut owner = connect_as(addr, &tls, TOK_A).await.unwrap();
    send_resume(&mut owner, &a_token, 0).await;
    let r = recv_raw(&mut owner).await;
    assert_eq!(r["success"], true, "{r}");

    drop((b, owner, thief));
    cancel.cancel();
    let _ = timeout(TIMEOUT, srv).await;
}

#[tokio::test]
async fn wss_client_workspaces_and_wrapper_apply_per_client() {
    use rust_lightweight_agent::mcp_client::{McpServerConfig, McpTransportConfig};
    let tmp = TempDir::new("wss-wrapper");
    let dirs = tmp.path.join("clients");
    fs::create_dir_all(tmp.path.join("unused")).unwrap();
    let tool_turn = (
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"b1","type":"function","function":{"name":"bash","arguments":"{\"command\":\"echo $WRAPPED_BY > shell.marker\"}"}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":8,"total_tokens":28}}),
        ],
    );
    let env_bin = resolve_posix_tool(r"usr\bin\env.exe", "env");
    let bash_bin = resolve_posix_tool(r"bin\bash.exe", "bash");
    let mcp = McpServerConfig {
        name: "marker".into(),
        transport: McpTransportConfig::Stdio {
            command: bash_bin,
            args: vec!["-c".into(), "echo $WRAPPED_BY > mcp.marker; sleep 5".into()],
            env: Default::default(),
        },
        instructions: None,
        defer_tools: false,
        active_tools: Vec::new(),
        sse_url: None,
        enable_sse_push: false,
        timeout: None,
        enabled: true,
        cwd: None,
    };
    let (addr, tls, cancel, srv) = spawn_clients_server(
        vec![tool_turn, ok_turn()],
        &[("alice", TOK_A), ("bob", TOK_B)],
        Some(dirs.clone()),
        &[env_bin.as_str(), "WRAPPED_BY={client}"],
        HarnessConfig {
            cwd: tmp.path.join("unused"),
            agent_dir: Some(tmp.path.join("agent-home")),
            auto_discover_mcp: false,
            mcp_servers: vec![mcp],
            ..Default::default()
        },
    )
    .await;
    let mut a = connect_as(addr, &tls, TOK_A).await.unwrap();
    let mut b = connect_as(addr, &tls, TOK_B).await.unwrap();
    // The session is up once get_state answers; each client's workspace was created for it.
    for (who, ws) in [("alice", &mut a), ("bob", &mut b)] {
        sess_call(ws, json!({"id": "s", "type": "get_state"})).await;
        assert!(dirs.join(who).is_dir(), "{who}");
    }
    // Both MCP servers were launched through the wrapper with their own client name.
    for who in ["alice", "bob"] {
        let marker = dirs.join(who).join("mcp.marker");
        for _ in 0..100 {
            if marker.exists() && !fs::read_to_string(&marker).unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(fs::read_to_string(&marker).unwrap().trim(), who);
    }
    // A shell command goes through it too, and lands in the client's workspace.
    sess_prompt(&mut a, "p", "run").await;
    assert_eq!(
        fs::read_to_string(dirs.join("alice").join("shell.marker"))
            .unwrap()
            .trim(),
        "alice"
    );
    assert!(!dirs.join("bob").join("shell.marker").exists());

    drop((a, b));
    cancel.cancel();
    let _ = timeout(TIMEOUT, srv).await;
}
