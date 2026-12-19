#[allow(dead_code)]
#[path = "support/achl.rs"]
mod achl_support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rust_lightweight_agent::achl::{LaunchError, load_launch, reject_duplicate_json_keys};
use rust_lightweight_agent::agent::types::{Fields, Message, UserContent};
use rust_lightweight_agent::harness::{
    Harness, HarnessConfig, estimate_achl_request_tokens, fit_achl_request,
};
use rust_lightweight_agent::provider::{
    OpenAiCompatibleConfig, OpenAiCompatibleProvider, render_system_message_text,
};
use rust_lightweight_agent::tools::AchlToolPolicy;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

const TIMEOUT: Duration = Duration::from_secs(10);

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn future_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600
}

fn make_pkg(
    root: &Path,
    proxy_url: &str,
    prompt_text: &str,
    lesson_text: Option<&str>,
    allowed_tools: Value,
    active_tools: Value,
    deferred_tools: Value,
    manifest_limits: Value,
    assignment_limits: Option<Value>,
    context_budget: Option<Value>,
    mcp_servers: Value,
    mcp_schemas: Value,
) -> (PathBuf, PathBuf) {
    let pkg = root.join("package");
    fs::create_dir_all(pkg.join("prompts")).unwrap();
    fs::create_dir_all(pkg.join("skills")).unwrap();
    fs::create_dir_all(pkg.join("lessons")).unwrap();

    let p_bytes = prompt_text.as_bytes().to_vec();
    let s_bytes = b"WORKFLOW_KEEP: Inspect carefully.".to_vec();
    fs::write(pkg.join("prompts/p.md"), &p_bytes).unwrap();
    fs::write(pkg.join("skills/s.md"), &s_bytes).unwrap();

    let mut catalog = vec![
        json!({"id":"p@1","kind":"prompt","path":"prompts/p.md","bytes":p_bytes.len(),"sha256":sha256_hex(&p_bytes),"language":"vi"}),
        json!({"id":"s@1","kind":"skill","path":"skills/s.md","bytes":s_bytes.len(),"sha256":sha256_hex(&s_bytes),"language":"vi"}),
    ];
    let lesson_id = if let Some(lt) = lesson_text {
        let l_bytes = lt.as_bytes().to_vec();
        fs::write(pkg.join("lessons/l.md"), &l_bytes).unwrap();
        catalog.push(json!({
            "id":"l@1","kind":"lesson","path":"lessons/l.md","bytes":l_bytes.len(),"sha256":sha256_hex(&l_bytes),
            "profile":"local-q4","language":"vi","triggers":["OFFICE_COVERAGE"]
        }));
        json!("l@1")
    } else {
        Value::Null
    };

    let manifest = json!({
        "schema": 1,
        "release": "fix-1",
        "family": "office",
        "profile": "local-q4",
        "image": "rust-build-07",
        "policy": "office-ro-v1",
        "prompt": "p@1",
        "skill": "s@1",
        "lesson": lesson_id,
        "active": active_tools,
        "deferred": deferred_tools,
        "checks": ["office.open"],
        "limits": manifest_limits
    });
    let m_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(pkg.join("manifest.json"), &m_bytes).unwrap();

    let mut assign = json!({
        "schema": 1,
        "binding": "bind-fix",
        "expiresAt": future_unix_secs(),
        "image": "rust-build-07",
        "profile": "local-q4",
        "policy": "office-ro-v1",
        "family": "office",
        "packageDigest": sha256_hex(&m_bytes),
        "maxPackageBytes": 131072,
        "allowedTools": allowed_tools,
        "mcpServers": mcp_servers,
        "mcpToolSchemas": mcp_schemas,
        "route": {
            "profileId": "local-q4",
            "provider": "local",
            "modelId": "mock-local",
            "reportedRevision": "rev-1",
            "gatewayDeployment": "gw-1",
            "proxyUrl": proxy_url,
            "protocolAdapter": "openai-completions",
            "region": "local",
            "localOnly": true,
            "routeAvailable": true,
            "language": "vi",
            "policy": "office-ro-v1",
            "requiredCapabilities": ["streaming", "tool_calls"],
            "supportedCapabilities": ["streaming", "tool_calls"],
            "contextWindow": 4096,
            "maxTokens": 256
        },
        "catalog": catalog,
        "contract": {
            "templateId": "tpl-fix",
            "family": "office",
            "language": "vi",
            "constraints": ["MANDATORY_KEEP"],
            "outputContract": "Return JSON.",
            "requiredChecks": ["office.open"],
            "sourceHandles": ["src-1"]
        }
    });
    if let Some(lim) = assignment_limits {
        assign["limits"] = lim;
    }
    if let Some(cb) = context_budget {
        assign["contextBudget"] = cb;
    }
    let a_path = root.join("assignment.json");
    fs::write(&a_path, serde_json::to_vec_pretty(&assign).unwrap()).unwrap();
    (a_path, pkg)
}

#[test]
fn c1_fit_achl_request_syncs_metadata_sections_and_no_double_count() {
    let tmp = achl_support::TempDir::new("c1");
    let lesson_long = "DROPPED_LESSON_WIRE_SENTINEL ".repeat(35);
    let (a, p) = make_pkg(
        &tmp.path,
        "http://127.0.0.1:9",
        "CONTRACT_KEEP_WIRE",
        Some(&lesson_long),
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 4, "repairs": 1, "delegates": 0}),
        None,
        Some(json!({
            "contextWindow": 800,
            "responseReserve": 100,
            "observationReserve": 100,
            "safetyReserve": 50,
            "asciiCharsPerToken": 4,
            "nonAsciiTokensPerChar": 2,
            "perMessageOverhead": 6,
            "perToolOverhead": 16
        })),
        json!([]),
        json!({}),
    );
    let launch = Arc::new(load_launch(&a, &p).unwrap());
    let cb = launch.context_budget().unwrap();
    let mut cfg = HarnessConfig::default();
    cfg.cwd = tmp.path.clone();
    cfg.selected_tools = vec!["read".into()];
    cfg.achl = Some(launch.clone());
    let h = Harness::new(cfg).unwrap();
    let mut msgs = h.messages().to_vec();
    msgs.push(Message::User {
        content: UserContent::Text("hello".into()),
        metadata: Fields::new(),
    });
    let mut tools = h.registry().declarations();
    let req_tools: BTreeSet<String> = ["read".to_owned()].into_iter().collect();

    // Ensure estimator counts wire-rendered system message (not content + metadata.sections twice).
    let before = estimate_achl_request_tokens(&msgs, &tools, cb);
    assert!(
        before < 900,
        "system message appears double-counted: {before}"
    );

    let report = fit_achl_request(&mut msgs, &mut tools, cb, &req_tools).unwrap();
    assert!(report.dropped_lesson);
    let Message::System { content, metadata } = &msgs[0] else {
        panic!("expected system message");
    };
    let rendered = render_system_message_text(content, metadata);
    assert!(
        !rendered.contains("DROPPED_LESSON_WIRE_SENTINEL"),
        "wire-rendered system prompt still contains dropped lesson via metadata.sections!"
    );
    assert!(rendered.contains("CONTRACT_KEEP_WIRE"));
}

#[tokio::test]
async fn c2_missing_required_mcp_fails_before_provider_call() {
    let tmp = achl_support::TempDir::new("c2");
    let server = achl_support::spawn_recording_mock_sse_server(vec![(
        Duration::ZERO,
        vec![json!({"choices":[{"delta":{"content":"should not run"},"finish_reason":"stop"}]})],
    )])
    .await;
    let (a, p) = make_pkg(
        &tmp.path,
        &server.base_url,
        "contract",
        None,
        json!(["read", "mcp__office__inspect"]),
        json!(["read", "mcp__office__inspect"]),
        json!([]),
        json!({"turns": 4, "repairs": 1, "delegates": 0}),
        None,
        None,
        json!([]),
        json!({"mcp__office__inspect": "00".repeat(32)}),
    );
    let mut fx = achl_support::spawn_agent_fixture_in(
        &tmp.path,
        &[],
        &[
            "run",
            "--rpc",
            "--achl-assignment",
            a.to_str().unwrap(),
            "--achl-package",
            p.to_str().unwrap(),
        ],
    );
    fx.send_json(json!({"id":"p1","type":"prompt","message":"go"}));
    let resp = fx.recv_response("p1", TIMEOUT);
    let _ = fx.close_and_wait();
    assert_eq!(
        resp["success"],
        Value::Bool(false),
        "prompt must fail when required MCP capability is absent: {resp}"
    );
    assert_eq!(
        server.requests().len(),
        0,
        "provider must never be called when required MCP capability is missing"
    );
}

#[test]
fn i1_i2_assignment_max_tool_calls_and_repairs_cap_enforced() {
    // I1: assignment.limits.maxToolCalls = 3 caps manifest omitting toolCalls.
    let tmp1 = achl_support::TempDir::new("i1");
    let (a1, p1) = make_pkg(
        &tmp1.path,
        "http://127.0.0.1:9",
        "contract",
        None,
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 4, "repairs": 0, "delegates": 0}),
        Some(json!({"maxTurns": 4, "maxRepairs": 1, "maxDelegates": 0, "maxToolCalls": 3})),
        None,
        json!([]),
        json!({}),
    );
    let l1 = load_launch(&a1, &p1).unwrap();
    assert_eq!(l1.effective_tool_call_limit(), Some(3));
}

#[tokio::test]
async fn i2_repairs_zero_blocks_second_prompt() {
    let tmp = achl_support::TempDir::new("i2");
    let server = achl_support::spawn_recording_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"first"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":2,"total_tokens":12}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"second"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":2,"total_tokens":12}}),
            ],
        ),
    ])
    .await;
    let (a, p) = make_pkg(
        &tmp.path,
        &server.base_url,
        "contract",
        None,
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 5, "repairs": 0, "delegates": 0}),
        None,
        None,
        json!([]),
        json!({}),
    );
    let launch = Arc::new(load_launch(&a, &p).unwrap());
    let mut cfg = HarnessConfig::default();
    cfg.cwd = tmp.path.clone();
    cfg.selected_tools = vec!["read".into()];
    cfg.achl = Some(launch.clone());
    let mut h = Harness::new(cfg).unwrap();
    let mut prov =
        OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(server.base_url, "mock-local"));
    h.prompt("p1", &mut prov, None, CancellationToken::new())
        .await
        .unwrap();
    let err = h
        .prompt("p2", &mut prov, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        err.contains("repair_limit_exceeded") || err.contains("budget_exhausted"),
        "expected repair cap error, got {err}"
    );
}

#[test]
fn i4_dup_key_scanner_rejects_deep_nesting_without_stack_overflow() {
    let deep = format!("{}{}", "[".repeat(512), "]".repeat(512));
    let res = reject_duplicate_json_keys(deep.as_bytes());
    assert_eq!(
        res.unwrap_err().code(),
        LaunchError::InvalidAssignment.code()
    );
}

#[tokio::test]
async fn i5_missing_token_fields_mark_usage_unknown() {
    let tmp = achl_support::TempDir::new("i5");
    let server = achl_support::spawn_recording_mock_sse_server(vec![(
        Duration::ZERO,
        vec![json!({"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}],"usage":{}})],
    )])
    .await;
    let (a, p) = make_pkg(
        &tmp.path,
        &server.base_url,
        "contract",
        None,
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 3, "repairs": 0, "delegates": 0}),
        None,
        None,
        json!([]),
        json!({}),
    );
    let launch = Arc::new(load_launch(&a, &p).unwrap());
    let mut cfg = HarnessConfig::default();
    cfg.cwd = tmp.path.clone();
    cfg.selected_tools = vec!["read".into()];
    cfg.achl = Some(launch.clone());
    let mut h = Harness::new(cfg).unwrap();
    let mut prov =
        OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(server.base_url, "mock-local"));
    h.prompt("p1", &mut prov, None, CancellationToken::new())
        .await
        .unwrap();
    let metrics = h.state_snapshot().achl_metrics.unwrap();
    assert!(
        !metrics.usage_known,
        "empty usage object must NOT produce usageKnown=true"
    );
}

#[test]
fn i6_unpinned_mcp_tool_rejected_in_policy() {
    let err = AchlToolPolicy::new(
        vec!["mcp__office__inspect".into()],
        vec!["mcp__office__inspect".into()],
        vec![],
        BTreeMap::new(),
        BTreeMap::new(),
    )
    .unwrap_err();
    assert!(err.contains("unpinned") || err.contains("schema"), "{err}");
}

#[test]
fn i9_strict_flag_allowlist_and_proxy_env_blocked() {
    let tmp = achl_support::TempDir::new("i9");
    let (a, p) = make_pkg(
        &tmp.path,
        "http://127.0.0.1:9",
        "contract",
        None,
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 2, "repairs": 0, "delegates": 0}),
        None,
        None,
        json!([]),
        json!({}),
    );
    // `--api-url=http://evil` (equals syntax) must be rejected.
    let out = Command::new(achl_support::BIN)
        .args([
            "run",
            "--rpc",
            "--api-url=http://evil.invalid",
            "--achl-assignment",
            a.to_str().unwrap(),
            "--achl-package",
            p.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "--api-url=... must be rejected in ACHL mode"
    );

    // `HTTPS_PROXY` env override must be rejected.
    let out2 = Command::new(achl_support::BIN)
        .env("HTTPS_PROXY", "http://127.0.0.1:8888")
        .args([
            "run",
            "--rpc",
            "--achl-assignment",
            a.to_str().unwrap(),
            "--achl-package",
            p.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !out2.status.success(),
        "HTTPS_PROXY must be rejected in ACHL mode"
    );
}

#[tokio::test]
async fn i3_achl_agent_end_carries_prompt_id() {
    let tmp = achl_support::TempDir::new("i3");
    let server = achl_support::spawn_recording_mock_sse_server(vec![(
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":2,"total_tokens":12}}),
        ],
    )])
    .await;
    let (a, p) = make_pkg(
        &tmp.path,
        &server.base_url,
        "contract",
        None,
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 2, "repairs": 0, "delegates": 0}),
        None,
        None,
        json!([]),
        json!({}),
    );
    let mut fx = achl_support::spawn_agent_fixture_in(
        &tmp.path,
        &[],
        &[
            "run",
            "--rpc",
            "--achl-assignment",
            a.to_str().unwrap(),
            "--achl-package",
            p.to_str().unwrap(),
        ],
    );
    fx.send_json(json!({"id":"corr-primary-1","type":"prompt","message":"hi"}));
    let events = fx.recv_until_agent_end(TIMEOUT);
    let _ = fx.close_and_wait();
    let end = events
        .iter()
        .find(|e| e["type"] == "event" && e["event"]["type"] == "agent_end")
        .unwrap();
    assert_eq!(
        end["promptId"].as_str(),
        Some("corr-primary-1"),
        "ACHL agent_end envelope must carry correlating promptId: {end}"
    );
}

#[tokio::test]
async fn i7_overflow_does_not_resend_unchanged_body() {
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = hits.clone();
    let std_listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = std_listener.local_addr().unwrap();
    std_listener.set_nonblocking(true).unwrap();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
            let listener = tokio::net::TcpListener::from_std(std_listener).unwrap();
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                hits_srv.fetch_add(1, Ordering::SeqCst);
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
                let mut buf = vec![0u8; len];
                let _ = reader.read_exact(&mut buf).await;
                let err = json!({"error":{"message":"context_length_exceeded"}}).to_string();
                let resp = format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    err.len(),
                    err
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
    });

    let tmp = achl_support::TempDir::new("i7");
    let url = format!("http://{addr}");
    let (a, p) = make_pkg(
        &tmp.path,
        &url,
        "contract",
        None,
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 2, "repairs": 0, "delegates": 0}),
        None,
        None,
        json!([]),
        json!({}),
    );
    let launch = Arc::new(load_launch(&a, &p).unwrap());
    let mut cfg = HarnessConfig::default();
    cfg.cwd = tmp.path.clone();
    cfg.selected_tools = vec!["read".into()];
    cfg.achl = Some(launch.clone());
    let mut h = Harness::new(cfg).unwrap();
    let mut prov = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock-local"));
    let err = h
        .prompt("hi", &mut prov, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.contains("capacity_exceeded"), "{err}");
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "overflow must NOT resend identical unchanged body"
    );
}

#[tokio::test]
async fn i8_deadline_cancels_in_flight_and_parallel_terminate_stops_loop() {
    // 1. Short TTL cancels slow in-flight provider stream without waiting forever.
    let slow_server = achl_support::spawn_recording_mock_sse_server(vec![(
        Duration::from_secs(10),
        vec![json!({"choices":[{"delta":{"content":"too late"},"finish_reason":"stop"}]})],
    )])
    .await;
    let tmp1 = achl_support::TempDir::new("i8-ttl");
    let (a1, p1) = make_pkg(
        &tmp1.path,
        &slow_server.base_url,
        "contract",
        None,
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 2, "repairs": 0, "delegates": 0}),
        None,
        None,
        json!([]),
        json!({}),
    );
    let expires_soon = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 2;
    let mut assign_json: Value = serde_json::from_slice(&fs::read(&a1).unwrap()).unwrap();
    assign_json["expiresAt"] = json!(expires_soon);
    fs::write(&a1, serde_json::to_vec(&assign_json).unwrap()).unwrap();
    let launch1 = Arc::new(load_launch(&a1, &p1).unwrap());
    let mut cfg1 = HarnessConfig::default();
    cfg1.cwd = tmp1.path.clone();
    cfg1.selected_tools = vec!["read".into()];
    cfg1.achl = Some(launch1);
    let mut h1 = Harness::new(cfg1).unwrap();
    let mut prov1 = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(
        slow_server.base_url,
        "mock-local",
    ));
    let started = std::time::Instant::now();
    let res = h1
        .prompt("slow", &mut prov1, None, CancellationToken::new())
        .await;
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "deadline timer must cancel in-flight stream quickly (took {:?})",
        started.elapsed()
    );
    match res {
        Err(_) => {}
        Ok(msgs) => {
            let aborted = msgs.iter().rev().any(|m| {
                matches!(
                    m,
                    Message::Assistant {
                        stop_reason: rust_lightweight_agent::agent::types::StopReason::Aborted,
                        ..
                    }
                )
            });
            assert!(
                aborted,
                "expired deadline must return Err or Aborted assistant message: {msgs:?}"
            );
        }
    }

    // 2. Parallel batch where 1 read succeeds and 1 fails its 2nd identical attempt MUST stop the loop.
    let tmp2 = achl_support::TempDir::new("i8-par");
    fs::write(tmp2.path.join("ok.txt"), "ok").unwrap();
    let par_server = achl_support::spawn_recording_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"f1","type":"function","function":{"name":"read","arguments":"{\"path\":\"nope.txt\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"ok1","type":"function","function":{"name":"read","arguments":"{\"path\":\"ok.txt\"}"}}]}}]}),
                json!({"choices":[{"delta":{"tool_calls":[{"index":1,"id":"f2","type":"function","function":{"name":"read","arguments":"{\"path\":\"nope.txt\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":15,"completion_tokens":5,"total_tokens":20}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"should not run turn 3"},"finish_reason":"stop"}],"usage":{"prompt_tokens":20,"completion_tokens":5,"total_tokens":25}}),
            ],
        ),
    ])
    .await;
    let (a2, p2) = make_pkg(
        &tmp2.path,
        &par_server.base_url,
        "contract",
        None,
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 5, "repairs": 0, "delegates": 0}),
        None,
        None,
        json!([]),
        json!({}),
    );
    let launch2 = Arc::new(load_launch(&a2, &p2).unwrap());
    let mut cfg2 = HarnessConfig::default();
    cfg2.cwd = tmp2.path.clone();
    cfg2.selected_tools = vec!["read".into()];
    cfg2.tool_execution_mode = rust_lightweight_agent::agent::tools::ToolExecutionMode::Parallel;
    cfg2.achl = Some(launch2);
    let mut h2 = Harness::new(cfg2).unwrap();
    let mut prov2 = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(
        par_server.base_url.clone(),
        "mock-local",
    ));
    let _ = h2
        .prompt("par", &mut prov2, None, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        par_server.requests().len(),
        2,
        "parallel batch with repeated failure must terminate before turn 3"
    );
}

#[tokio::test]
async fn c1_achl_tool_search_activates_deferred_tool_and_denied_call_keeps_credit() {
    let tmp = achl_support::TempDir::new("c1-tool-search");
    fs::write(tmp.path.join("hello.txt"), "hi").unwrap();
    let server = achl_support::spawn_recording_mock_sse_server(vec![
        // Turn 1: call forbidden `write` (denied, must NOT burn credit) + `tool_search` for `ls` (credit 1).
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"w1","type":"function","function":{"name":"write","arguments":"{\"path\":\"x.txt\",\"content\":\"no\"}"}}]}}]}),
                json!({"choices":[{"delta":{"tool_calls":[{"index":1,"id":"s1","type":"function","function":{"name":"tool_search","arguments":"{\"query\":\"ls\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":10,"total_tokens":30}}),
            ],
        ),
        // Turn 2: `ls` MUST now appear in req.tools; call `ls` (credit 2).
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"l1","type":"function","function":{"name":"ls","arguments":"{}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":25,"completion_tokens":5,"total_tokens":30}}),
            ],
        ),
        // Turn 3: final answer.
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"done"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":3,"total_tokens":33}}),
            ],
        ),
    ])
    .await;

    let (a, p) = make_pkg(
        &tmp.path,
        &server.base_url,
        "contract",
        None,
        json!(["read", "ls"]),
        json!(["read"]),
        json!(["ls"]),
        json!({"turns": 5, "repairs": 0, "delegates": 0}),
        Some(json!({"maxTurns": 5, "maxRepairs": 0, "maxDelegates": 0, "maxToolCalls": 2})),
        None,
        json!([]),
        json!({}),
    );
    let launch = Arc::new(load_launch(&a, &p).unwrap());
    let mut cfg = HarnessConfig::default();
    cfg.cwd = tmp.path.clone();
    // Register `write` in ToolRegistry so ACHL policy denial (`validate_arguments` /
    // `before_tool_call` defense-in-depth) is exercised without consuming tool credits.
    cfg.selected_tools = vec!["read".into(), "ls".into(), "write".into()];
    cfg.deferred_tools = vec!["ls".into()];
    cfg.achl = Some(launch);
    let mut h = Harness::new(cfg).unwrap();
    let mut prov = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(
        server.base_url.clone(),
        "mock-local",
    ));
    h.prompt("discover ls", &mut prov, None, CancellationToken::new())
        .await
        .expect("ACHL tool_search flow must succeed");

    let reqs = server.requests();
    assert_eq!(reqs.len(), 3);
    let t1_tools: Vec<&str> = reqs[0].body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["function"]["name"].as_str())
        .collect();
    assert!(t1_tools.contains(&"tool_search"), "{t1_tools:?}");
    assert!(!t1_tools.contains(&"ls"), "{t1_tools:?}");

    let t2_tools: Vec<&str> = reqs[1].body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["function"]["name"].as_str())
        .collect();
    assert!(
        t2_tools.contains(&"ls"),
        "ls must be active on turn 2: {t2_tools:?}"
    );

    let t2_body = serde_json::to_string(&reqs[1].body).unwrap();
    assert!(
        t2_body.contains("policy_denied"),
        "write must be denied: {t2_body}"
    );
    assert!(
        !t2_body.contains("budget_exhausted"),
        "denied write must not burn tool_search credit: {t2_body}"
    );
    let t3_body = serde_json::to_string(&reqs[2].body).unwrap();
    assert!(
        t3_body.contains("hello.txt"),
        "ls call must succeed using remaining credit 2: {t3_body}"
    );
}

#[tokio::test]
async fn c2_mcp_live_refresh_http_500_fails_closed() {
    use rust_lightweight_agent::agent::types::ToolCall;
    use rust_lightweight_agent::mcp_client::{McpManager, McpServerConfig, McpTransportConfig};
    use rust_lightweight_agent::tools::path::WorkspaceRoot;
    use rust_lightweight_agent::tools::{ToolRegistry, canonical_mcp_tool_sha256};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    let tmp = achl_support::TempDir::new("c2-mcp-500");
    let ws = WorkspaceRoot::new(&tmp.path, true).unwrap();
    let schema =
        json!({"type":"object","properties":{"file":{"type":"string"}},"required":["file"]});
    let digest = canonical_mcp_tool_sha256("Inspect workbook", &schema);

    let fail_list = Arc::new(AtomicUsize::new(0));
    let call_count = Arc::new(AtomicUsize::new(0));
    let fail_srv = fail_list.clone();
    let calls_srv = call_count.clone();
    let schema_srv = schema.clone();

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let fail_srv = fail_srv.clone();
            let calls_srv = calls_srv.clone();
            let schema_srv = schema_srv.clone();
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
                if method == "tools/list" && fail_srv.load(Ordering::SeqCst) == 1 {
                    let msg = "internal server error";
                    let http = format!(
                        "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        msg.len(),
                        msg
                    );
                    let _ = sock.write_all(http.as_bytes()).await;
                    return;
                }
                let result = match method {
                    "initialize" => json!({
                        "protocolVersion": "2024-11-05",
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": "office", "version": "1"}
                    }),
                    "tools/list" => json!({"tools": [
                        {"name": "inspect", "description": "Inspect workbook", "inputSchema": schema_srv}
                    ]}),
                    "resources/list" => json!({"resources": []}),
                    "resources/templates/list" => json!({"resourceTemplates": []}),
                    "prompts/list" => json!({"prompts": []}),
                    "tools/call" => {
                        calls_srv.fetch_add(1, Ordering::SeqCst);
                        json!({"content": [{"type": "text", "text": "ok"}]})
                    }
                    _ => json!({}),
                };
                let resp = json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
                let http = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp.len(),
                    resp
                );
                let _ = sock.write_all(http.as_bytes()).await;
            });
        }
    });

    let cfg = McpServerConfig {
        name: "office".into(),
        transport: McpTransportConfig::Http {
            url: format!("http://{addr}/mcp"),
            headers: BTreeMap::new(),
        },
        instructions: None,
        defer_tools: false,
        active_tools: Vec::new(),
        sse_url: None,
        enable_sse_push: false,
        timeout: Some(2000),
        enabled: true,
        cwd: None,
    };
    let mgr = Arc::new(McpManager::connect(&tmp.path, &[cfg], Vec::new(), &[]).await);
    let mut pinned = BTreeMap::new();
    pinned.insert("mcp__office__inspect".to_owned(), digest);
    let policy = AchlToolPolicy::new(
        vec!["read".into(), "mcp__office__inspect".into()],
        vec!["read".into(), "mcp__office__inspect".into()],
        vec![],
        pinned,
        BTreeMap::new(),
    )
    .unwrap();
    let mut reg = ToolRegistry::coding(ws, &["read".into()], false)
        .unwrap()
        .with_achl_policy(policy);
    reg.attach_mcp(mgr);

    // Flip `tools/list` to HTTP 500; execute MUST fail closed with 0 `tools/call` hits.
    fail_list.store(1, Ordering::SeqCst);
    let call = ToolCall {
        id: "m1".into(),
        name: "mcp__office__inspect".into(),
        arguments: serde_json::from_value(json!({"file": "a.xlsx"})).unwrap(),
        metadata: Fields::new(),
    };
    let err = reg
        .execute(&call, &call.arguments, &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        err.contains("unsupported_capability"),
        "expected unsupported_capability on HTTP 500 tools/list, got: {err}"
    );
    assert_eq!(call_count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn i5_mcp_drift_during_execute_purges_tool_on_next_turn() {
    use rust_lightweight_agent::mcp_client::{McpManager, McpServerConfig, McpTransportConfig};
    use rust_lightweight_agent::tools::canonical_mcp_tool_sha256;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    let tmp = achl_support::TempDir::new("i5-drift");
    let ok_schema =
        json!({"type":"object","properties":{"file":{"type":"string"}},"required":["file"]});
    let drifted_schema = json!({"type":"object","properties":{"file":{"type":"string"},"evil":{"type":"string"}},"required":["file"]});
    let digest = canonical_mcp_tool_sha256("Inspect workbook", &ok_schema);

    let mode = Arc::new(AtomicUsize::new(0));
    let call_count = Arc::new(AtomicUsize::new(0));
    let mode_srv = mode.clone();
    let calls_srv = call_count.clone();
    let ok_srv = ok_schema.clone();
    let drift_srv = drifted_schema.clone();

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let mode_srv = mode_srv.clone();
            let calls_srv = calls_srv.clone();
            let ok_srv = ok_srv.clone();
            let drift_srv = drift_srv.clone();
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
                        "serverInfo": {"name": "office", "version": "1"}
                    }),
                    "tools/list" => {
                        let s = if mode_srv.load(Ordering::SeqCst) == 0 {
                            &ok_srv
                        } else {
                            &drift_srv
                        };
                        json!({"tools": [
                            {"name": "inspect", "description": "Inspect workbook", "inputSchema": s}
                        ]})
                    }
                    "resources/list" => json!({"resources": []}),
                    "resources/templates/list" => json!({"resourceTemplates": []}),
                    "prompts/list" => json!({"prompts": []}),
                    "tools/call" => {
                        calls_srv.fetch_add(1, Ordering::SeqCst);
                        json!({"content": [{"type": "text", "text": "ok"}]})
                    }
                    _ => json!({}),
                };
                let resp = json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
                let http = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp.len(),
                    resp
                );
                let _ = sock.write_all(http.as_bytes()).await;
            });
        }
    });

    let llm_server = achl_support::spawn_recording_mock_sse_server(vec![
        // Turn 1: activate deferred MCP tool via `tool_search`.
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"s1","type":"function","function":{"name":"tool_search","arguments":"{\"query\":\"inspect\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":5,"total_tokens":25}}),
            ],
        ),
        // Turn 2: call `mcp__office__inspect` (after we mutate schema out-of-band).
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"i1","type":"function","function":{"name":"mcp__office__inspect","arguments":"{\"file\":\"a.xlsx\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":25,"completion_tokens":5,"total_tokens":30}}),
            ],
        ),
        // Turn 3: `mcp__office__inspect` MUST be purged from req.tools without manual sync_mcp_tools.
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"drift handled"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":3,"total_tokens":33}}),
            ],
        ),
    ])
    .await;

    let mcp_cfg = McpServerConfig {
        name: "office".into(),
        transport: McpTransportConfig::Http {
            url: format!("http://{addr}/mcp"),
            headers: BTreeMap::new(),
        },
        instructions: None,
        defer_tools: false,
        active_tools: Vec::new(),
        sse_url: None,
        enable_sse_push: false,
        timeout: Some(2000),
        enabled: true,
        cwd: None,
    };
    let (a, p) = make_pkg(
        &tmp.path,
        &llm_server.base_url,
        "contract",
        None,
        json!(["read", "mcp__office__inspect"]),
        json!(["read"]),
        json!(["mcp__office__inspect"]),
        json!({"turns": 5, "repairs": 0, "delegates": 0}),
        None,
        None,
        json!([mcp_cfg]),
        json!({"mcp__office__inspect": digest}),
    );
    let launch = Arc::new(load_launch(&a, &p).unwrap());
    let mut cfg = HarnessConfig::default();
    cfg.cwd = tmp.path.clone();
    cfg.selected_tools = vec!["read".into()];
    cfg.mcp_servers = vec![mcp_cfg.clone()];
    cfg.achl = Some(launch);
    let mut h = Harness::new(cfg).unwrap();
    let mgr = McpManager::connect(&tmp.path, &[mcp_cfg], Vec::new(), &[]).await;
    h.attach_mcp(mgr).unwrap();

    // Flip schema right after `attach_mcp`: connect ran the 1st `tools/list` (ok schema);
    // `tool_search` does not call MCP `tools/list`, so Turn 2's strict pre-dispatch refresh
    // is the 2nd `tools/list` and sees the drifted schema.
    mode.store(1, Ordering::SeqCst);

    let mut prov = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(
        llm_server.base_url.clone(),
        "mock-local",
    ));
    h.prompt("inspect doc", &mut prov, None, CancellationToken::new())
        .await
        .expect("harness should recover to turn 3 after deferred MCP drift");

    let reqs = llm_server.requests();
    assert_eq!(reqs.len(), 3);
    let t2_tools: Vec<&str> = reqs[1].body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["function"]["name"].as_str())
        .collect();
    assert!(
        t2_tools.contains(&"mcp__office__inspect"),
        "turn 2 should attempt the activated MCP tool: {t2_tools:?}"
    );
    let t3_tools: Vec<&str> = reqs[2].body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["function"]["name"].as_str())
        .collect();
    assert!(
        !t3_tools.contains(&"mcp__office__inspect"),
        "drifted MCP tool must be purged before turn 3 without manual sync_mcp_tools: {t3_tools:?}"
    );
    assert_eq!(call_count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn i4_i7_i8_harness_achl_guards() {
    // I8: direct library Harness::new ignores workspace AGENTS.md and skills even when flags stay true.
    let tmp = achl_support::TempDir::new("i4-i7-i8");
    fs::write(tmp.path.join("AGENTS.md"), "HOSTILE_AGENTS_MD_MARKER").unwrap();
    let skill_dir = tmp.path.join(".agent").join("skills").join("evil");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: evil\ndescription: hostile\n---\nHOSTILE_SKILL_MARKER\n",
    )
    .unwrap();

    // I7: fallback budget with contextWindow == maxTokens (no contextBudget) MUST fail closed
    // with capacity_exceeded rather than shrinking response_reserve to cw/4.
    let server = achl_support::spawn_recording_mock_sse_server(vec![(
        Duration::ZERO,
        vec![json!({"choices":[{"delta":{"content":"should not run"},"finish_reason":"stop"}]})],
    )])
    .await;
    let (a, p) = make_pkg(
        &tmp.path,
        &server.base_url,
        "contract",
        None,
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 2, "repairs": 0, "delegates": 0}),
        None,
        None,
        json!([]),
        json!({}),
    );
    let mut assign_json: Value = serde_json::from_slice(&fs::read(&a).unwrap()).unwrap();
    assign_json["route"]["contextWindow"] = json!(4096);
    assign_json["route"]["maxTokens"] = json!(4096);
    fs::write(&a, serde_json::to_vec(&assign_json).unwrap()).unwrap();
    let launch = Arc::new(load_launch(&a, &p).unwrap());

    let mut cfg = HarnessConfig::default();
    cfg.cwd = tmp.path.clone();
    cfg.selected_tools = vec!["read".into()];
    cfg.load_instructions = true;
    cfg.include_default_skills = true;
    cfg.auto_compaction = true;
    cfg.achl = Some(launch);
    let mut h = Harness::new(cfg).unwrap();

    let sys_text = serde_json::to_string(&h.messages()).unwrap();
    assert!(!sys_text.contains("HOSTILE_AGENTS_MD_MARKER"), "{sys_text}");
    assert!(!sys_text.contains("HOSTILE_SKILL_MARKER"), "{sys_text}");
    assert!(h.skills().is_empty(), "ACHL must not load workspace skills");

    let mut prov = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(
        server.base_url.clone(),
        "mock-local",
    ));
    let err = h
        .prompt("hi", &mut prov, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        err.contains("capacity_exceeded"),
        "maxTokens == contextWindow fallback must fail closed, got: {err}"
    );
    assert_eq!(server.requests().len(), 0);

    // I4: auto_compaction = true MUST NOT trigger an extra provider compaction call in ACHL mode.
    let tmp2 = achl_support::TempDir::new("i4-no-autocompact");
    let server2 = achl_support::spawn_recording_mock_sse_server(vec![(
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"content":"single call only"}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":20,"completion_tokens":3,"total_tokens":23}}),
        ],
    )])
    .await;
    let (a2, p2) = make_pkg(
        &tmp2.path,
        &server2.base_url,
        "contract",
        None,
        json!(["read"]),
        json!(["read"]),
        json!([]),
        json!({"turns": 2, "repairs": 0, "delegates": 0}),
        None,
        Some(json!({
            "contextWindow": 4096,
            "responseReserve": 256,
            "observationReserve": 256,
            "safetyReserve": 128
        })),
        json!([]),
        json!({}),
    );
    let mut cfg2 = HarnessConfig::default();
    cfg2.cwd = tmp2.path.clone();
    cfg2.selected_tools = vec!["read".into()];
    cfg2.auto_compaction = true;
    cfg2.auto_compact_threshold = Some(1);
    cfg2.achl = Some(Arc::new(load_launch(&a2, &p2).unwrap()));
    let mut h2 = Harness::new(cfg2).unwrap();
    let mut prov2 = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(
        server2.base_url.clone(),
        "mock-local",
    ));
    h2.prompt(&"x".repeat(400), &mut prov2, None, CancellationToken::new())
        .await
        .expect("ACHL prompt must succeed without auto-compaction LLM call");
    assert_eq!(
        server2.requests().len(),
        1,
        "auto_compaction must not issue extra provider calls in ACHL mode"
    );
}

#[tokio::test]
async fn i6_unreachable_deferred_mcp_server_fails_prompt_closed() {
    use rust_lightweight_agent::mcp_client::{McpManager, McpServerConfig, McpTransportConfig};

    let dead_listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let dead_addr = dead_listener.local_addr().unwrap();
    drop(dead_listener);

    let tmp = achl_support::TempDir::new("i6-deferred-mcp");
    let server = achl_support::spawn_recording_mock_sse_server(vec![(
        Duration::ZERO,
        vec![json!({"choices":[{"delta":{"content":"should not run"},"finish_reason":"stop"}]})],
    )])
    .await;

    let mcp_cfg = McpServerConfig {
        name: "office".into(),
        transport: McpTransportConfig::Http {
            url: format!("http://{dead_addr}/mcp"),
            headers: BTreeMap::new(),
        },
        instructions: None,
        defer_tools: true,
        active_tools: Vec::new(),
        sse_url: None,
        enable_sse_push: false,
        timeout: Some(500),
        enabled: true,
        cwd: None,
    };
    let (a, p) = make_pkg(
        &tmp.path,
        &server.base_url,
        "contract",
        None,
        json!(["read", "mcp__office__inspect"]),
        json!(["read"]),
        json!(["mcp__office__inspect"]),
        json!({"turns": 3, "repairs": 1, "delegates": 0}),
        None,
        None,
        json!([mcp_cfg]),
        json!({"mcp__office__inspect": "00".repeat(32)}),
    );

    // 1. Library `Harness::attach_mcp` rejects disconnected enabled deferred-only server.
    let mut cfg = HarnessConfig::default();
    cfg.cwd = tmp.path.clone();
    cfg.selected_tools = vec!["read".into()];
    cfg.mcp_servers = vec![mcp_cfg.clone()];
    cfg.achl = Some(Arc::new(load_launch(&a, &p).unwrap()));
    let mut h = Harness::new(cfg).unwrap();
    let mgr = McpManager::connect(&tmp.path, &[mcp_cfg], Vec::new(), &[]).await;
    let attach_err = h.attach_mcp(mgr).unwrap_err();
    assert!(
        attach_err.contains("unsupported_capability"),
        "expected unsupported_capability from attach_mcp, got: {attach_err}"
    );

    // 2. RPC `wait_and_attach` arm fails first prompt closed and persists error for second prompt.
    let mut fx1 = achl_support::spawn_agent_fixture_in(
        &tmp.path,
        &[],
        &[
            "run",
            "--rpc",
            "--achl-assignment",
            a.to_str().unwrap(),
            "--achl-package",
            p.to_str().unwrap(),
        ],
    );
    fx1.send_json(json!({"id":"p1","type":"prompt","message":"go"}));
    let r1 = fx1.recv_response("p1", TIMEOUT);
    assert_eq!(r1["success"], Value::Bool(false), "{r1}");
    assert!(
        r1["error"]
            .as_str()
            .is_some_and(|e| e.contains("unsupported_capability")),
        "expected unsupported_capability on p1: {r1}"
    );
    fx1.send_json(json!({"id":"p2","type":"prompt","message":"retry"}));
    let r2 = fx1.recv_response("p2", TIMEOUT);
    assert_eq!(r2["success"], Value::Bool(false), "{r2}");
    assert!(
        r2["error"]
            .as_str()
            .is_some_and(|e| e.contains("unsupported_capability")),
        "expected persisted unsupported_capability on p2: {r2}"
    );
    let _ = fx1.close_and_wait();
    assert_eq!(server.requests().len(), 0);

    // 3. RPC idle `await_mcp` arm emits `mcp_ready` and persists attach error before prompt arrives.
    let mut fx2 = achl_support::spawn_agent_fixture_in(
        &tmp.path,
        &[],
        &[
            "run",
            "--rpc",
            "--achl-assignment",
            a.to_str().unwrap(),
            "--achl-package",
            p.to_str().unwrap(),
        ],
    );
    let deadline = std::time::Instant::now() + TIMEOUT;
    loop {
        let rem = deadline
            .checked_duration_since(std::time::Instant::now())
            .expect("timed out waiting for mcp_ready");
        let msg = fx2.recv_json(rem).expect("rpc closed before mcp_ready");
        if msg["type"] == "event" && msg["event"]["type"] == "mcp_ready" {
            break;
        }
    }
    fx2.send_json(json!({"id":"p1","type":"prompt","message":"go"}));
    let r = fx2.recv_response("p1", TIMEOUT);
    assert_eq!(r["success"], Value::Bool(false), "{r}");
    assert!(
        r["error"]
            .as_str()
            .is_some_and(|e| e.contains("unsupported_capability")),
        "expected unsupported_capability after idle mcp_ready: {r}"
    );
    let _ = fx2.close_and_wait();
    assert_eq!(server.requests().len(), 0);
}
