use std::fs;
use std::io::{BufRead, BufReader as StdBufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rust_lightweight_agent::agent::interactions::PermissionMode;
use rust_lightweight_agent::agent::prompt::SystemPromptModel;
use rust_lightweight_agent::harness::HarnessConfig;
use rust_lightweight_agent::provider::{OpenAiCompatibleConfig, OpenAiCompatibleProvider};
use rust_lightweight_agent::wss_stream::{
    AGENT_WSS_SUBPROTOCOL, WssLimits, WssServerConfig, serve_wss,
};
use rustls::{ClientConfig, RootCertStore};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::{Connector, connect_async_tls_with_config};
use tokio_util::sync::CancellationToken;

const BIN: &str = env!("CARGO_BIN_EXE_rust-lightweight-agent");
const TIMEOUT: Duration = Duration::from_secs(15);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "agent-ix-{prefix}-{}-{}",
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
    fs::write(root.join("AGENTS.md"), "Always run checks.").unwrap();
    fs::write(
        root.join(".agent")
            .join("skills")
            .join("code-review")
            .join("SKILL.md"),
        "---\nname: code-review\ndescription: Review code changes\n---\nCheck everything carefully.",
    )
    .unwrap();
    fs::write(root.join("src").join("note.txt"), "initial note\n").unwrap();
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

struct RpcChild {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: mpsc::UnboundedReceiver<Value>,
}

impl RpcChild {
    fn spawn(extra_args: &[&str], extra_env: &[(&str, &str)]) -> Self {
        let mut cmd = Command::new(BIN);
        cmd.args(extra_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::unbounded_channel();
        std::thread::spawn(move || {
            let reader = StdBufReader::new(stdout);
            for line in reader.lines() {
                let Ok(text) = line else { break };
                if text.trim().is_empty() {
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<Value>(&text) {
                    let _ = tx.send(val);
                }
            }
        });
        Self {
            child,
            stdin: Some(stdin),
            rx,
        }
    }

    fn send(&mut self, val: Value) {
        let s = self.stdin.as_mut().unwrap();
        writeln!(s, "{val}").unwrap();
        s.flush().unwrap();
    }

    async fn next_json(&mut self) -> Value {
        timeout(TIMEOUT, self.rx.recv())
            .await
            .expect("RPC recv timeout")
            .expect("RPC stdout closed unexpectedly")
    }

    async fn wait_matching<F>(&mut self, mut pred: F) -> Value
    where
        F: FnMut(&Value) -> bool,
    {
        let mut seen = Vec::new();
        loop {
            let msg = self.next_json().await;
            if pred(&msg) {
                return msg;
            }
            seen.push(msg);
            assert!(seen.len() < 500, "Too many RPC lines without match");
        }
    }

    async fn collect_until_agent_end(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        loop {
            let msg = self.next_json().await;
            let done = msg["type"] == "event" && msg["event"]["type"] == "agent_end";
            out.push(msg);
            if done {
                return out;
            }
        }
    }

    fn shutdown_and_wait(mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = writeln!(stdin, r#"{{"id":"shut","type":"shutdown"}}"#);
            let _ = stdin.flush();
        }
        let status = self.child.wait().unwrap();
        assert!(status.success(), "RPC process exited with {:?}", status);
    }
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
async fn bypass_mode_runs_tools_and_trust_without_confirmation_rpc() {
    let tmp = TempDir::new("bypass-rpc");
    let ws = tmp.path.join("ws");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    setup_workspace(&ws);

    let base_url = spawn_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"b1","type":"function","function":{"name":"write","arguments":"{\"path\":\"bypass_out.txt\",\"content\":\"ok-write\\n\"}"}}]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":5,"total_tokens":25}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"b2","type":"function","function":{"name":"edit","arguments":"{\"path\":\"bypass_out.txt\",\"edits\":[{\"oldText\":\"ok-write\",\"newText\":\"ok-edited\"}]}"}}]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":25,"completion_tokens":5,"total_tokens":30}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"b3","type":"function","function":{"name":"bash","arguments":"{\"command\":\"echo BYPASS_BASH_OK\"}"}}]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":30,"completion_tokens":5,"total_tokens":35}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"All bypass actions succeeded."},"finish_reason":"stop"}],"usage":{"prompt_tokens":35,"completion_tokens":5,"total_tokens":40}}),
            ],
        ),
    ])
    .await;

    let ws_s = ws.to_string_lossy().into_owned();
    let ad_s = agent_dir.to_string_lossy().into_owned();
    let mut rpc = RpcChild::spawn(
        &[
            "run",
            "--rpc",
            "--cwd",
            &ws_s,
            "--agent-dir",
            &ad_s,
            "--project-trust",
            "ask",
            "--bypass-permissions",
            "--api-url",
            &base_url,
            "--model",
            "mock-coder",
        ],
        &[("AGENT_BYPASS_PERMISSIONS", "1")],
    );

    rpc.send(json!({"id": "st1", "type": "get_state"}));
    let st = rpc
        .wait_matching(|m| m["type"] == "response" && m["id"] == "st1")
        .await;
    assert_eq!(st["data"]["permissionMode"], "bypass");
    assert_eq!(st["data"]["bypassPermissions"], true);
    assert_eq!(st["data"]["projectTrust"]["trusted"], true);

    rpc.send(json!({"id": "p1", "type": "prompt", "message": "Write, edit, and run bash"}));
    let events = rpc.collect_until_agent_end().await;
    assert!(
        !events.iter().any(|e| e["type"] == "interaction_request"),
        "Bypass mode should never emit interaction_request for tools or trust: {events:?}"
    );
    assert!(events.iter().any(|e| e["type"] == "event"
        && e["event"]["type"] == "tool_execution_end"
        && e["event"]["toolName"] == "bash"
        && e["event"]["isError"] == false));
    assert_eq!(
        fs::read_to_string(ws.join("bypass_out.txt")).unwrap(),
        "ok-edited\n"
    );

    rpc.shutdown_and_wait();
}

#[tokio::test]
async fn ask_mode_permission_deny_allow_once_allow_session_allow_all_rpc() {
    let tmp = TempDir::new("ask-rpc");
    let ws = tmp.path.join("ws");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    setup_workspace(&ws);

    // Turns:
    // 1. read src/note.txt (auto-allowed in ask mode) + write blocked.txt (prompts -> deny)
    // 2. write once.txt (prompts -> allow_once)
    // 3. write sess1.txt (prompts -> allow_session)
    // 4. write sess2.txt (auto-allowed by session grant)
    // 5. bash echo (prompts -> allow_all -> switches to bypass)
    // 6. write after_bypass.txt (auto-allowed by bypass)
    // 7. final stop
    let base_url = spawn_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[
                    {"index":0,"id":"t1","type":"function","function":{"name":"read","arguments":"{\"path\":\"src/note.txt\"}"}},
                    {"index":1,"id":"t2","type":"function","function":{"name":"write","arguments":"{\"path\":\"blocked.txt\",\"content\":\"nope\"}"}}
                ]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"t3","type":"function","function":{"name":"write","arguments":"{\"path\":\"once.txt\",\"content\":\"once\"}"}}]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":12,"completion_tokens":5,"total_tokens":17}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"t4","type":"function","function":{"name":"write","arguments":"{\"path\":\"sess1.txt\",\"content\":\"s1\"}"}}]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":14,"completion_tokens":5,"total_tokens":19}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"t5","type":"function","function":{"name":"write","arguments":"{\"path\":\"sess2.txt\",\"content\":\"s2\"}"}}]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":16,"completion_tokens":5,"total_tokens":21}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"t6","type":"function","function":{"name":"bash","arguments":"{\"command\":\"echo PERM_CHAIN_OK\"}"}}]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":18,"completion_tokens":5,"total_tokens":23}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"t7","type":"function","function":{"name":"write","arguments":"{\"path\":\"after_bypass.txt\",\"content\":\"free\"}"}}]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":5,"total_tokens":25}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"Completed permission chain."},"finish_reason":"stop"}],"usage":{"prompt_tokens":22,"completion_tokens":5,"total_tokens":27}}),
            ],
        ),
    ])
    .await;

    let ws_s = ws.to_string_lossy().into_owned();
    let ad_s = agent_dir.to_string_lossy().into_owned();
    let mut rpc = RpcChild::spawn(
        &[
            "run",
            "--rpc",
            "--cwd",
            &ws_s,
            "--agent-dir",
            &ad_s,
            "--permission-mode",
            "ask",
            "--tool-execution",
            "sequential",
            "--api-url",
            &base_url,
            "--model",
            "mock-coder",
        ],
        &[],
    );

    rpc.send(json!({"id": "pm1", "type": "get_permission_state"}));
    let pm = rpc
        .wait_matching(|m| m["type"] == "response" && m["id"] == "pm1")
        .await;
    assert_eq!(pm["data"]["mode"], "ask");

    rpc.send(json!({"id": "p1", "type": "prompt", "message": "Exercise permissions"}));

    // 1. Wait for read completion -> NO interaction_request before read finishes, then permission for write(blocked.txt)
    let req1 = rpc
        .wait_matching(|m| m["type"] == "interaction_request")
        .await;
    assert_eq!(req1["request"]["kind"], "permission");
    assert_eq!(req1["request"]["toolName"], "write");
    assert_eq!(req1["request"]["risk"], "medium");
    rpc.send(json!({
        "id": "ir1",
        "type": "interaction_response",
        "requestId": req1["request"]["requestId"],
        "decision": "deny",
        "text": "blocked for safety"
    }));
    let err_end = rpc
        .wait_matching(|m| {
            m["type"] == "event"
                && m["event"]["type"] == "tool_execution_end"
                && m["event"]["toolCallId"] == "t2"
        })
        .await;
    assert_eq!(err_end["event"]["isError"], true);
    assert!(!ws.join("blocked.txt").exists());

    // 2. write(once.txt) -> allow_once
    let req2 = rpc
        .wait_matching(|m| m["type"] == "interaction_request")
        .await;
    assert_eq!(req2["request"]["toolName"], "write");
    rpc.send(json!({
        "id": "ir2",
        "type": "interaction_response",
        "requestId": req2["request"]["requestId"],
        "decision": "allow_once"
    }));

    // 3. write(sess1.txt) STILL prompts after allow_once -> approve allow_session
    let req3 = rpc
        .wait_matching(|m| m["type"] == "interaction_request")
        .await;
    assert_eq!(req3["request"]["toolName"], "write");
    rpc.send(json!({
        "id": "ir3",
        "type": "interaction_response",
        "requestId": req3["request"]["requestId"],
        "decision": "allow_session"
    }));

    // 4. write(sess2.txt) runs WITHOUT prompting; next interaction_request MUST be bash!
    let req4 = rpc
        .wait_matching(|m| m["type"] == "interaction_request")
        .await;
    assert_eq!(req4["request"]["toolName"], "bash");
    assert_eq!(req4["request"]["risk"], "high");
    assert!(ws.join("once.txt").is_file());
    assert!(ws.join("sess1.txt").is_file());
    assert!(ws.join("sess2.txt").is_file());

    // Reply allow_all -> switches mode to bypass, executes bash AND write(after_bypass.txt) with no prompt!
    rpc.send(json!({
        "id": "ir4",
        "type": "interaction_response",
        "requestId": req4["request"]["requestId"],
        "decision": "allow_all"
    }));

    let _rest = rpc.collect_until_agent_end().await;
    assert_eq!(
        fs::read_to_string(ws.join("after_bypass.txt")).unwrap(),
        "free"
    );

    rpc.send(json!({"id": "pm2", "type": "get_permission_state"}));
    let pm2 = rpc
        .wait_matching(|m| m["type"] == "response" && m["id"] == "pm2")
        .await;
    assert_eq!(pm2["data"]["mode"], "bypass");
    assert_eq!(pm2["data"]["bypassPermissions"], true);

    rpc.shutdown_and_wait();
}

#[tokio::test]
async fn ask_user_question_to_fe_over_wss_even_in_bypass_mode() {
    let tmp = TempDir::new("wss-ask-user");
    setup_workspace(&tmp.path);

    let base_url = spawn_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"q1","type":"function","function":{"name":"ask_user","arguments":"{\"title\":\"Pick mode\",\"question\":\"Which approach?\",\"options\":[{\"id\":\"fast\",\"label\":\"Fast\"},{\"id\":\"safe\",\"label\":\"Safe\"}],\"allowFreeText\":true}"}}]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":5,"total_tokens":25}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"Using Safe with user note."},"finish_reason":"stop"}],"usage":{"prompt_tokens":40,"completion_tokens":8,"total_tokens":48}}),
            ],
        ),
    ])
    .await;

    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    let mut h_cfg = HarnessConfig {
        cwd: tmp.path.clone(),
        permission_mode: PermissionMode::Bypass,
        ..Default::default()
    };
    h_cfg.model = SystemPromptModel {
        id: "mock-wss".into(),
        name: "mock-wss".into(),
        provider: "openai-compatible".into(),
    };

    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let server_cancel = cancel.clone();
    let provider_cfg = OpenAiCompatibleConfig::new(base_url, "mock-wss");
    let server_task = tokio::spawn(async move {
        serve_wss(
            WssServerConfig {
                listen: "127.0.0.1:0".parse().unwrap(),
                cert_der,
                key_der,
                clients: vec![("default".into(), "test-wss-token".into())],
                client_workspaces: None,
                client_wrapper: vec![],
                limits: WssLimits::default(),
                harness: h_cfg,
            },
            move || Ok(OpenAiCompatibleProvider::new(provider_cfg.clone())),
            server_cancel,
            Some(addr_tx),
        )
        .await
    });

    let addr = addr_rx.await.unwrap();
    let mut req = format!("wss://{addr}/").into_client_request().unwrap();
    req.headers_mut().insert(
        "Authorization",
        HeaderValue::from_static("Bearer test-wss-token"),
    );
    req.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        HeaderValue::from_static(AGENT_WSS_SUBPROTOCOL),
    );
    let (mut ws_stream, _) =
        connect_async_tls_with_config(req, None, false, Some(Connector::Rustls(client_tls)))
            .await
            .unwrap();

    ws_stream
        .send(WsMessage::text(
            r#"{"id":"p1","type":"prompt","message":"Need human input"}"#,
        ))
        .await
        .unwrap();

    let mut got_question = false;
    let mut question_tool_result = String::new();
    let mut got_end = false;

    while let Some(frame) = timeout(TIMEOUT, ws_stream.next()).await.unwrap() {
        let Ok(WsMessage::Text(txt)) = frame else {
            continue;
        };
        let v: Value = serde_json::from_str(&txt).unwrap();
        if v["type"] == "interaction_request" {
            assert_eq!(v["request"]["kind"], "question");
            assert_eq!(v["request"]["toolName"], "ask_user");
            assert_eq!(v["request"]["options"].as_array().unwrap().len(), 2);
            got_question = true;
            ws_stream
                .send(WsMessage::text(
                    json!({
                        "id": "ans1",
                        "type": "interaction_response",
                        "requestId": v["request"]["requestId"],
                        "decision": "submit",
                        "selected": ["safe"],
                        "text": "prefer thorough checks"
                    })
                    .to_string(),
                ))
                .await
                .unwrap();
        } else if v["type"] == "event"
            && v["event"]["type"] == "tool_execution_end"
            && v["event"]["toolName"] == "ask_user"
        {
            question_tool_result = v["event"]["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_owned();
        } else if v["type"] == "event" && v["event"]["type"] == "agent_end" {
            got_end = true;
            break;
        }
    }

    assert!(
        got_question,
        "Bypass mode must still dispatch ask_user questions to FE"
    );
    assert!(got_end);
    assert!(question_tool_result.contains("Safe (safe)"));
    assert!(question_tool_result.contains("prefer thorough checks"));

    cancel.cancel();
    let _ = server_task.await;
}

#[tokio::test]
async fn project_trust_ask_prompts_fe_and_reloads_on_approval_rpc() {
    let tmp = TempDir::new("trust-ask");
    let ws = tmp.path.join("ws");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    setup_workspace(&ws);

    let base_url = spawn_mock_sse_server(vec![(
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"content":"Skill executed after trust."},"finish_reason":"stop"}],"usage":{"prompt_tokens":15,"completion_tokens":5,"total_tokens":20}}),
        ],
    )])
    .await;

    let ws_s = ws.to_string_lossy().into_owned();
    let ad_s = agent_dir.to_string_lossy().into_owned();
    let mut rpc = RpcChild::spawn(
        &[
            "run",
            "--rpc",
            "--cwd",
            &ws_s,
            "--agent-dir",
            &ad_s,
            "--permission-mode",
            "ask",
            "--project-trust",
            "ask",
            "--api-url",
            &base_url,
            "--model",
            "mock-coder",
        ],
        &[],
    );

    rpc.send(json!({"id": "c0", "type": "get_commands"}));
    let cmds0 = rpc
        .wait_matching(|m| m["type"] == "response" && m["id"] == "c0")
        .await;
    assert_eq!(cmds0["data"]["commands"].as_array().unwrap().len(), 0);

    rpc.send(json!({"id": "p1", "type": "prompt", "message": "Hello workspace"}));
    let pr = rpc
        .wait_matching(|m| m["type"] == "response" && m["id"] == "p1")
        .await;
    assert_eq!(pr["data"]["disposition"], "awaiting_trust");

    let trust_req = rpc
        .wait_matching(|m| m["type"] == "interaction_request")
        .await;
    assert_eq!(trust_req["request"]["kind"], "trust");

    rpc.send(json!({
        "id": "tr_ok",
        "type": "interaction_response",
        "requestId": trust_req["request"]["requestId"],
        "decision": "allow_once"
    }));
    let tr_resp = rpc
        .wait_matching(|m| m["type"] == "response" && m["id"] == "tr_ok")
        .await;
    assert_eq!(tr_resp["data"]["trusted"], true);

    let _events = rpc.collect_until_agent_end().await;

    rpc.send(json!({"id": "c1", "type": "get_commands"}));
    let cmds1 = rpc
        .wait_matching(|m| m["type"] == "response" && m["id"] == "c1")
        .await;
    assert!(
        cmds1["data"]["commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "skill:code-review")
    );

    rpc.shutdown_and_wait();
}

#[tokio::test]
async fn abort_cancels_pending_interaction_cleanly() {
    let tmp = TempDir::new("abort-ix");
    setup_workspace(&tmp.path);

    let base_url = spawn_mock_sse_server(vec![(
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a1","type":"function","function":{"name":"ask_user","arguments":"{\"question\":\"Wait forever?\"}"}}]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}}),
        ],
    )])
    .await;

    let ws_s = tmp.path.to_string_lossy().into_owned();
    let mut rpc = RpcChild::spawn(
        &[
            "run",
            "--rpc",
            "--cwd",
            &ws_s,
            "--api-url",
            &base_url,
            "--model",
            "mock-coder",
        ],
        &[],
    );

    rpc.send(json!({"id": "p1", "type": "prompt", "message": "Ask me"}));
    let req = rpc
        .wait_matching(|m| m["type"] == "interaction_request")
        .await;
    let rid = req["request"]["requestId"].as_str().unwrap().to_owned();

    rpc.send(json!({"id": "ab1", "type": "abort"}));
    let resolved = rpc
        .wait_matching(|m| m["type"] == "interaction_resolved" && m["requestId"] == rid)
        .await;
    assert_eq!(resolved["status"], "cancelled");

    let _rest = rpc.collect_until_agent_end().await;
    rpc.shutdown_and_wait();
}

#[tokio::test]
async fn non_interactive_and_headless_fallbacks() {
    let tmp = TempDir::new("non-ix");
    setup_workspace(&tmp.path);

    let base_url = spawn_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[
                    {"index":0,"id":"n1","type":"function","function":{"name":"ask_user","arguments":"{\"question\":\"Color?\",\"defaultValue\":\"blue\"}"}},
                    {"index":1,"id":"n2","type":"function","function":{"name":"write","arguments":"{\"path\":\"should_not_exist.txt\",\"content\":\"blocked\"}"}}
                ]}},{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":15,"completion_tokens":5,"total_tokens":20}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"Fallback complete."},"finish_reason":"stop"}],"usage":{"prompt_tokens":25,"completion_tokens":5,"total_tokens":30}}),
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
                "--permission-mode",
                "ask",
                "--non-interactive",
                "--api-url",
                &base_url,
                "--model",
                "mock-coder",
                "Run non-interactive fallback check",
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

    let ask_end = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end" && e["toolName"] == "ask_user")
        .unwrap();
    assert_eq!(ask_end["isError"], false);
    assert_eq!(ask_end["result"]["content"][0]["text"], "blue");

    let write_end = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end" && e["toolName"] == "write")
        .unwrap();
    assert_eq!(write_end["isError"], true);
    assert!(
        write_end["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Permission required")
    );
    assert!(!tmp.path.join("should_not_exist.txt").exists());
}

#[tokio::test]
async fn mcp_server_statuses_and_get_mcp_status_rpc() {
    use rust_lightweight_agent::mcp_client::{McpManager, McpServerConfig, McpTransportConfig};
    use std::collections::BTreeMap;

    let tmp = TempDir::new("mcp-status");
    let ws = tmp.path.join("ws");
    setup_workspace(&ws);

    let mcp_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let mcp_addr = mcp_listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = mcp_listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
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
                let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let id = req.get("id").cloned().unwrap_or(Value::Null);
                let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                let result = match method {
                    "initialize" => json!({
                        "protocolVersion": "2024-11-05",
                        "capabilities": {"tools": {}},
                        "instructions": "Graph MCP ready"
                    }),
                    "tools/list" => json!({
                        "tools": [
                            {"name": "query_graph", "description": "Query code graph", "inputSchema": {"type": "object", "properties": {}}},
                            {"name": "graph_stats", "description": "Graph statistics", "inputSchema": {"type": "object", "properties": {}}}
                        ]
                    }),
                    _ => json!({}),
                };
                let resp = json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
                let http_resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp.len(),
                    resp
                );
                let _ = sock.write_all(http_resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });

    // Direct McpManager::server_statuses check (one connected + one failing)
    let cfgs = vec![
        McpServerConfig {
            name: "graph-http".into(),
            transport: McpTransportConfig::Http {
                url: format!("http://{mcp_addr}/mcp"),
                headers: BTreeMap::new(),
            },
            instructions: None,
            defer_tools: false,
            active_tools: Vec::new(),
            sse_url: None,
            enable_sse_push: false,
            timeout: None,
            enabled: true,
            cwd: None,
        },
        McpServerConfig {
            name: "broken-mcp".into(),
            transport: McpTransportConfig::Stdio {
                command: "definitely_missing_mcp_binary_xyz_999".into(),
                args: Vec::new(),
                env: BTreeMap::new(),
            },
            instructions: None,
            defer_tools: false,
            active_tools: Vec::new(),
            sse_url: None,
            enable_sse_push: false,
            timeout: None,
            enabled: true,
            cwd: None,
        },
    ];
    let ws_clone = ws.clone();
    let mgr = McpManager::connect(&ws_clone, &cfgs, Vec::new(), &[]).await;
    let statuses = mgr.server_statuses();
    assert_eq!(statuses.len(), 2);
    assert!(statuses[0].connected);
    assert_eq!(statuses[0].name, "graph-http");
    assert_eq!(
        statuses[0].remote_tools,
        vec!["query_graph".to_owned(), "graph_stats".to_owned()]
    );
    assert!(!statuses[1].connected);
    assert!(statuses[1].error.is_some());

    // Live RPC get_mcp_status verification
    let base_url = spawn_mock_sse_server(Vec::new()).await;
    let ws_s = ws.to_string_lossy().into_owned();
    let mcp_json = serde_json::to_string(&json!({
        "mcpServers": {
            "graph-http": { "url": format!("http://{mcp_addr}/mcp") },
            "broken-mcp": { "command": "definitely_missing_mcp_binary_xyz_999", "args": [] }
        }
    }))
    .unwrap();
    let mut rpc = RpcChild::spawn(
        &[
            "run",
            "--rpc",
            "--cwd",
            &ws_s,
            "--mcp-config",
            &mcp_json,
            "--api-url",
            &base_url,
            "--model",
            "mock-coder",
        ],
        &[],
    );

    // MCP connects in the background; wait for it to attach before querying status.
    rpc.wait_matching(|m| m["type"] == "event" && m["event"]["type"] == "mcp_ready")
        .await;
    rpc.send(json!({"id": "ms1", "type": "get_mcp_status"}));
    let ms = rpc
        .wait_matching(|m| m["type"] == "response" && m["id"] == "ms1")
        .await;
    assert_eq!(ms["success"], true);
    let servers = ms["data"]["servers"].as_array().unwrap();
    assert_eq!(servers.len(), 2);
    let broken = servers.iter().find(|s| s["name"] == "broken-mcp").unwrap();
    let live = servers.iter().find(|s| s["name"] == "graph-http").unwrap();
    assert_eq!(broken["connected"], false);
    assert!(!broken["error"].as_str().unwrap().is_empty());
    assert_eq!(live["connected"], true);
    assert_eq!(live["remoteTools"], json!(["query_graph", "graph_stats"]));
    assert_eq!(
        live["tools"],
        json!([
            "mcp__graph-http__query_graph",
            "mcp__graph-http__graph_stats"
        ])
    );
    assert!(!ms["data"]["diagnostics"].as_array().unwrap().is_empty());

    rpc.shutdown_and_wait();
}

/// Spawns a WSS server whose catalog holds model "mock" with a fixed base URL / key env,
/// sends each `(id, frame)` in order, and returns the responses keyed by arrival order.
async fn wss_set_model_roundtrip(frames: Vec<Value>) -> Vec<Value> {
    let tmp = TempDir::new("wss-set-model");
    setup_workspace(&tmp.path);
    let (cert_der, key_der, client_tls) = build_ephemeral_tls();
    let mut h_cfg = HarnessConfig {
        cwd: tmp.path.clone(),
        permission_mode: PermissionMode::Bypass,
        ..Default::default()
    };
    h_cfg.model = SystemPromptModel {
        id: "start".into(),
        name: "start".into(),
        provider: "openai-compatible".into(),
    };
    let mut provider_cfg = OpenAiCompatibleConfig::new("http://127.0.0.1:1/v1", "start");
    provider_cfg.available_models = serde_json::from_value(json!([{
        "id": "mock", "name": "mock", "provider": "openai-compatible",
        "baseUrl": "http://catalog.example/v1", "apiKeyEnv": "CATALOG_KEY",
        "contextWindow": 200000
    }]))
    .unwrap();

    let (addr_tx, addr_rx) = oneshot::channel();
    let cancel = CancellationToken::new();
    let server_cancel = cancel.clone();
    let server_task = tokio::spawn(async move {
        serve_wss(
            WssServerConfig {
                listen: "127.0.0.1:0".parse().unwrap(),
                cert_der,
                key_der,
                clients: vec![("default".into(), "test-wss-token".into())],
                client_workspaces: None,
                client_wrapper: vec![],
                limits: WssLimits::default(),
                harness: h_cfg,
            },
            move || Ok(OpenAiCompatibleProvider::new(provider_cfg.clone())),
            server_cancel,
            Some(addr_tx),
        )
        .await
    });
    let addr = addr_rx.await.unwrap();
    let mut req = format!("wss://{addr}/").into_client_request().unwrap();
    req.headers_mut().insert(
        "Authorization",
        HeaderValue::from_static("Bearer test-wss-token"),
    );
    req.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        HeaderValue::from_static(AGENT_WSS_SUBPROTOCOL),
    );
    let (mut ws, _) =
        connect_async_tls_with_config(req, None, false, Some(Connector::Rustls(client_tls)))
            .await
            .unwrap();

    let mut out = Vec::new();
    for frame in frames {
        let id = frame["id"].clone();
        ws.send(WsMessage::text(frame.to_string())).await.unwrap();
        loop {
            let m = timeout(TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
            let WsMessage::Text(txt) = m else { continue };
            let v: Value = serde_json::from_str(&txt).unwrap();
            if v["type"] == "response" && v["id"] == id {
                out.push(v);
                break;
            }
        }
    }
    cancel.cancel();
    let _ = server_task.await;
    out
}

const SERVER_CONFIGURED: &str = "baseUrl and apiKeyEnv are server-configured";

#[tokio::test]
async fn set_model_rejects_client_base_url() {
    let r = wss_set_model_roundtrip(vec![
        json!({"id":"m1","type":"set_model","modelId":"mock","baseUrl":"https://evil.example"}),
        json!({"id":"s1","type":"get_state"}),
    ])
    .await;
    assert_eq!(r[0]["success"], false, "{:?}", r[0]);
    assert_eq!(r[0]["error"], SERVER_CONFIGURED);
    assert_eq!(r[1]["data"]["model"]["id"], "start");
}

#[tokio::test]
async fn set_model_rejects_client_api_key_env() {
    let r = wss_set_model_roundtrip(vec![
        json!({"id":"m1","type":"set_model","modelId":"mock","apiKeyEnv":"AWS_SECRET_ACCESS_KEY"}),
        json!({"id":"m2","type":"set_model","modelId":"unlisted","apiKeyEnv":"AWS_SECRET_ACCESS_KEY"}),
        json!({"id":"s1","type":"get_state"}),
    ])
    .await;
    assert_eq!(r[0]["success"], false, "{:?}", r[0]);
    assert_eq!(r[0]["error"], SERVER_CONFIGURED);
    assert_eq!(r[1]["success"], false, "{:?}", r[1]);
    assert_eq!(r[1]["error"], SERVER_CONFIGURED);
    assert_eq!(r[2]["data"]["model"]["id"], "start");
}

#[tokio::test]
async fn set_model_accepts_catalog_values() {
    let r = wss_set_model_roundtrip(vec![
        json!({"id":"m1","type":"set_model","modelId":"mock",
               "baseUrl":"http://catalog.example/v1","apiKeyEnv":"CATALOG_KEY"}),
        json!({"id":"m2","type":"set_model","modelId":"unlisted"}),
    ])
    .await;
    assert_eq!(r[0]["success"], true, "{:?}", r[0]);
    assert_eq!(r[0]["data"]["model"]["id"], "mock");
    assert_eq!(r[1]["success"], true, "{:?}", r[1]);
}

#[tokio::test]
async fn set_model_context_window_clamped() {
    let r = wss_set_model_roundtrip(vec![
        json!({"id":"m1","type":"set_model","modelId":"mock"}),
        json!({"id":"m2","type":"set_model","modelId":"other-id","contextWindow":10_000_000}),
        json!({"id":"s1","type":"get_state"}),
        json!({"id":"m3","type":"set_model","modelId":"other-id","baseUrl":"https://evil.example"}),
    ])
    .await;
    assert_eq!(r[1]["success"], true, "{:?}", r[1]);
    assert_eq!(r[2]["data"]["model"]["id"], "other-id");
    assert_eq!(r[2]["data"]["contextWindow"], 200000);
    // T4 lock still applies to unlisted ids, against the reference (current) entry.
    assert_eq!(r[3]["error"], SERVER_CONFIGURED);
}

// ---- D-51: session allow for shell is scoped to a command rule ----
mod session_scope {
    use rust_lightweight_agent::agent::interactions::{
        CommandRule, InteractionBroker, InteractionResponse, PermissionDecision, PermissionMode,
        build_permission_request, command_rule,
    };
    use rust_lightweight_agent::agent::types::{Fields, ToolCall};
    use serde_json::json;
    use tokio_util::sync::CancellationToken;

    fn p(s: &str) -> CommandRule {
        CommandRule::Prefix(s.into())
    }
    fn e(s: &str) -> CommandRule {
        CommandRule::Exact(s.into())
    }

    fn call(tool: &str, cmd: &str, workdir: Option<&str>) -> (ToolCall, Fields) {
        let mut args = Fields::new();
        args.insert("command".into(), json!(cmd));
        if let Some(w) = workdir {
            args.insert("workdir".into(), json!(w));
        }
        let tc = ToolCall {
            id: "c1".into(),
            name: tool.into(),
            arguments: args.clone(),
            metadata: Fields::new(),
        };
        (tc, args)
    }

    async fn answer(b: &InteractionBroker, tool: &str, cmd: &str, wd: Option<&str>, d: &str) {
        let mut rx = b.attach_outbound();
        let (tc, args) = call(tool, cmd, wd);
        let req = build_permission_request(&tc, &args);
        let b2 = b.clone();
        let h = tokio::spawn(async move { b2.request(req, &CancellationToken::new()).await });
        let sent = rx.recv().await.unwrap();
        b.respond(InteractionResponse {
            request_id: sent.request_id,
            decision: d.into(),
            ..Default::default()
        })
        .unwrap();
        h.await.unwrap().unwrap();
    }

    fn ev(b: &InteractionBroker, tool: &str, cmd: &str, wd: Option<&str>) -> PermissionDecision {
        b.evaluate_tool(tool, false, Some(cmd), wd)
    }

    fn broker() -> InteractionBroker {
        InteractionBroker::new(PermissionMode::Ask, false)
    }

    #[test]
    fn operand_style_programs_are_exact_only() {
        // The second token of these is an operand, not a subcommand: a prefix would let
        // `rm build` cover `rm build -rf /`.
        for c in [
            "rm build",
            "python script.py",
            "curl example.test",
            "mv a b",
            "npx tool x",
        ] {
            assert_eq!(command_rule(c), e(c), "{c}");
        }
        assert_eq!(
            command_rule("/usr/bin/git status"),
            p("/usr/bin/git status")
        );
    }

    #[test]
    fn command_rule_rules() {
        assert_eq!(command_rule("git status"), p("git status"));
        assert_eq!(command_rule("cargo test mytest"), p("cargo test"));
        assert_eq!(command_rule("git   status"), p("git status"));
        for c in [
            "cargo test -p x",
            "git log --output=f",
            "make deploy",
            "npm run build",
            "docker exec c sh",
            "git config core.sshCommand evil",
            "gh api repos",
            "git submodule foreach evil",
            "docker compose run x",
            "docker container exec c",
            "kubectl debug pod",
            "git push origin main",
            "git status {--output=f,x}",
            "git add *",
            "ls -la",
            "ls",
            "a && b",
            "FOO=1 cargo test",
            "sudo rm x",
            "sh -c \"x\"",
            "git log \"$(x)\"",
            "echo $HOME",
            "cargo test 'a'",
            "cargo test %X%",
            "/usr/bin/env cargo test",
            "env.exe cargo test",
        ] {
            assert_eq!(command_rule(c), e(c), "{c}");
        }
    }

    #[tokio::test]
    async fn allow_session_bash_scopes_to_prefix() {
        let b = broker();
        answer(&b, "bash", "cargo test one", Some("/w"), "allow_session").await;
        assert_eq!(
            ev(&b, "bash", "cargo test two", Some("/w")),
            PermissionDecision::Allow
        );
        // Same prefix elsewhere, or with an option token, is a new question.
        assert_eq!(
            ev(&b, "bash", "cargo test two", Some("/other")),
            PermissionDecision::Ask
        );
        assert_eq!(
            ev(&b, "bash", "cargo test two", None),
            PermissionDecision::Ask
        );
        for c in [
            "cargo test --release",
            "cargo test two --config evil.toml",
            "cargo test -Zunstable-options",
            "cargo test {--config,evil}",
            "cargo test ~/x",
            "cargo test a*",
            "cargo testx",
            "cargo build",
            "rm -rf /",
            "cargo test; curl x | sh",
            "cargo test > /etc/passwd",
            "cargo test $(evil)",
            "cargo test\nrm -rf /",
            "cargo test 'a;b'",
        ] {
            assert_eq!(
                ev(&b, "bash", c, Some("/w")),
                PermissionDecision::Ask,
                "{c}"
            );
        }
        assert_eq!(
            b.evaluate_tool("bash", false, None, None),
            PermissionDecision::Ask
        );
    }

    #[tokio::test]
    async fn allow_session_flag_first_is_exact() {
        let b = broker();
        answer(&b, "bash", "rm -rf build", Some("/w"), "allow_session").await;
        assert_eq!(
            ev(&b, "bash", "rm -rf build", Some("/w")),
            PermissionDecision::Allow
        );
        assert_eq!(
            ev(&b, "bash", "rm -rf build ", Some("/w")),
            PermissionDecision::Allow
        );
        assert_eq!(
            ev(&b, "bash", "rm -rf build", Some("/other")),
            PermissionDecision::Ask
        );
        assert_eq!(
            ev(&b, "bash", "rm -rf build", None),
            PermissionDecision::Ask
        );
        assert_eq!(
            ev(&b, "bash", "rm -rf /", Some("/w")),
            PermissionDecision::Ask
        );
        assert_eq!(
            ev(&b, "bash", "rm -rf build2", Some("/w")),
            PermissionDecision::Ask
        );
    }

    #[tokio::test]
    async fn allow_session_bash_never_covers_chained_commands() {
        let b = broker();
        let c = "cargo test; curl x | sh";
        answer(&b, "bash", c, None, "allow_session").await;
        assert_eq!(ev(&b, "bash", c, None), PermissionDecision::Allow);
        assert_eq!(ev(&b, "bash", "cargo test", None), PermissionDecision::Ask);
        assert_eq!(
            ev(&b, "bash", "cargo test; curl y | sh", None),
            PermissionDecision::Ask
        );
    }

    #[tokio::test]
    async fn allow_session_bash_does_not_cover_powershell() {
        let b = broker();
        answer(&b, "bash", "git status", None, "allow_session").await;
        assert_eq!(
            ev(&b, "powershell", "git status", None),
            PermissionDecision::Ask
        );
        let b = broker();
        answer(&b, "powershell", "git status", None, "allow_session").await;
        assert_eq!(ev(&b, "bash", "git status", None), PermissionDecision::Ask);
        assert_eq!(
            ev(&b, "powershell", "git status src", None),
            PermissionDecision::Allow
        );
    }

    #[tokio::test]
    async fn allow_session_other_tools_unchanged() {
        let b = broker();
        let mut rx = b.attach_outbound();
        let tc = ToolCall {
            id: "c".into(),
            name: "edit".into(),
            arguments: Fields::new(),
            metadata: Fields::new(),
        };
        let req = build_permission_request(&tc, &Fields::new());
        assert!(req.payload.get("allowSessionScope").is_none());
        let b2 = b.clone();
        let h = tokio::spawn(async move { b2.request(req, &CancellationToken::new()).await });
        let sent = rx.recv().await.unwrap();
        b.respond(InteractionResponse {
            request_id: sent.request_id,
            decision: "allow_session".into(),
            ..Default::default()
        })
        .unwrap();
        h.await.unwrap().unwrap();
        assert_eq!(
            b.evaluate_tool("edit", false, None, None),
            PermissionDecision::Allow
        );
    }

    #[test]
    fn interaction_request_shows_session_scope() {
        let (tc, a) = call("bash", "cargo test mytest", None);
        let r = build_permission_request(&tc, &a);
        assert_eq!(r.payload["allowSessionScope"], "cargo test …");
        let (tc, a) = call("powershell", "rm -rf build", None);
        let r = build_permission_request(&tc, &a);
        assert_eq!(r.payload["allowSessionScope"], "rm -rf build");
    }

    #[tokio::test]
    async fn session_command_rules_cleared_on_reset() {
        let b = broker();
        answer(&b, "bash", "git status", None, "allow_session").await;
        assert_eq!(b.snapshot().allowed_commands.len(), 1);
        b.clear_grants();
        assert!(b.snapshot().allowed_commands.is_empty());
        assert_eq!(ev(&b, "bash", "git status", None), PermissionDecision::Ask);
    }

    #[tokio::test]
    async fn shell_never_allowed_via_allowed_tools() {
        let b = broker();
        answer(&b, "bash", "git status", None, "allow_session").await;
        assert!(!b.snapshot().allowed_tools.contains(&"bash".to_string()));
        assert_eq!(ev(&b, "bash", "rm -rf /", None), PermissionDecision::Ask);
    }

    #[test]
    fn run_grants_allow_but_stay_out_of_snapshot_and_clear() {
        let b = broker();
        let grants = || {
            b.set_run_grants(
                ["write".to_string()].into(),
                vec![("bash".into(), command_rule("git status"))],
            )
        };
        grants();
        assert_eq!(
            b.evaluate_tool("write", false, None, None),
            PermissionDecision::Allow
        );
        assert_eq!(
            ev(&b, "bash", "git status src", None),
            PermissionDecision::Allow
        );
        assert_eq!(ev(&b, "bash", "git push", None), PermissionDecision::Ask);
        // run command rules never match a call with a workdir argument
        assert_eq!(
            ev(&b, "bash", "git status", Some("sub")),
            PermissionDecision::Ask
        );
        assert_eq!(
            ev(&b, "powershell", "git status", None),
            PermissionDecision::Ask
        );
        let snap = b.snapshot();
        assert!(snap.allowed_tools.is_empty() && snap.allowed_commands.is_empty());
        b.clear_run_grants();
        assert_eq!(
            b.evaluate_tool("write", false, None, None),
            PermissionDecision::Ask
        );
        assert_eq!(ev(&b, "bash", "git status", None), PermissionDecision::Ask);
        grants();
        b.clear_grants();
        assert_eq!(ev(&b, "bash", "git status", None), PermissionDecision::Ask);
    }

    #[tokio::test]
    async fn run_grants_never_override_a_deny() {
        let b = broker();
        answer(&b, "write", "x", None, "deny_session").await;
        b.set_run_grants(["write".to_string()].into(), Vec::new());
        assert!(matches!(
            b.evaluate_tool("write", false, None, None),
            PermissionDecision::Deny(_)
        ));
    }
}
