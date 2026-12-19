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
        + 1;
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
        started.elapsed() < Duration::from_secs(4),
        "deadline timer must cancel in-flight stream quickly (took {:?})",
        started.elapsed()
    );
    let _ = res;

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
