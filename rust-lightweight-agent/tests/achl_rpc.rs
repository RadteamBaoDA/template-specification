#[allow(dead_code)]
#[path = "support/achl.rs"]
mod achl_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const TIMEOUT: Duration = Duration::from_secs(10);

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn future_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600
}

fn write_launch_fixture(root: &Path, proxy_url: &str, mcp_servers: Value) -> (PathBuf, PathBuf) {
    let pkg = root.join("package");
    fs::create_dir_all(pkg.join("prompts")).unwrap();
    fs::create_dir_all(pkg.join("skills")).unwrap();
    let prompt_bytes = b"ACHL_CONTRACT_MARKER: Follow task rules.\n".to_vec();
    let skill_bytes =
        b"---\nname: reader\ndescription: Read workspace files\n---\nUse read.\n".to_vec();
    fs::write(pkg.join("prompts/p.md"), &prompt_bytes).unwrap();
    fs::write(pkg.join("skills/s.md"), &skill_bytes).unwrap();

    let manifest = json!({
        "schema": 1,
        "release": "rpc-1",
        "family": "office",
        "profile": "local-q4",
        "image": "rust-build-07",
        "policy": "office-ro-v1",
        "prompt": "p@1",
        "skill": "s@1",
        "active": ["read", "ls"],
        "deferred": [],
        "checks": ["office.open"],
        "limits": {"turns": 5, "repairs": 1, "delegates": 0}
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(pkg.join("manifest.json"), &manifest_bytes).unwrap();

    let assignment = json!({
        "schema": 1,
        "binding": "bind-rpc-001",
        "expiresAt": future_unix_secs(),
        "image": "rust-build-07",
        "profile": "local-q4",
        "policy": "office-ro-v1",
        "family": "office",
        "packageDigest": sha256_hex(&manifest_bytes),
        "maxPackageBytes": 65536,
        "allowedTools": ["read", "ls"],
        "mcpServers": mcp_servers,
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
            "language": "en",
            "policy": "office-ro-v1",
            "requiredCapabilities": ["streaming", "tool_calls"],
            "supportedCapabilities": ["streaming", "tool_calls"],
            "contextWindow": 16384,
            "maxTokens": 1024
        },
        "catalog": [
            {
                "id": "p@1",
                "kind": "prompt",
                "path": "prompts/p.md",
                "bytes": prompt_bytes.len(),
                "sha256": sha256_hex(&prompt_bytes),
                "language": "en"
            },
            {
                "id": "s@1",
                "kind": "skill",
                "path": "skills/s.md",
                "bytes": skill_bytes.len(),
                "sha256": sha256_hex(&skill_bytes),
                "language": "en"
            }
        ],
        "contract": {
            "templateId": "tpl-1",
            "family": "office",
            "language": "en",
            "constraints": ["No remote writes."],
            "outputContract": "Return JSON.",
            "requiredChecks": ["office.open"],
            "sourceHandles": ["src-1"]
        }
    });
    let assignment_path = root.join("assignment.json");
    fs::write(
        &assignment_path,
        serde_json::to_vec_pretty(&assignment).unwrap(),
    )
    .unwrap();
    (assignment_path, pkg)
}

#[tokio::test]
async fn restricted_commands() {
    let tmp = achl_support::TempDir::new("achl-rpc");
    let ws = tmp.path.join("ws");
    fs::create_dir_all(ws.join(".agent").join("prompts")).unwrap();
    fs::write(
        ws.join(".agent").join("prompts").join("project-cmd.md"),
        "EXPANDED_PROJECT_CMD_MARKER",
    )
    .unwrap();

    let server = achl_support::spawn_recording_mock_sse_server(vec![(
        Duration::ZERO,
        vec![
            json!({"choices":[{"delta":{"content":"achl ok"}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":5,"total_tokens":35}}),
        ],
    )])
    .await;

    let (assignment_path, pkg_dir) = write_launch_fixture(&tmp.path, &server.base_url, json!([]));

    // 1. Flags rejected without --rpc.
    let out = Command::new(achl_support::BIN)
        .args(["run", "--achl-assignment"])
        .arg(&assignment_path)
        .args(["--achl-package"])
        .arg(&pkg_dir)
        .arg("hello")
        .output()
        .unwrap();
    assert!(!out.status.success(), "ACHL flags must fail without --rpc");

    // 2. Single flag rejected.
    let out = Command::new(achl_support::BIN)
        .args(["run", "--rpc", "--achl-assignment"])
        .arg(&assignment_path)
        .output()
        .unwrap();
    assert!(!out.status.success(), "single ACHL flag must fail");

    // 3. Conflicting CLI flag rejected.
    let out = Command::new(achl_support::BIN)
        .args(["run", "--rpc", "--bypass-permissions", "--achl-assignment"])
        .arg(&assignment_path)
        .args(["--achl-package"])
        .arg(&pkg_dir)
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "conflicting --bypass-permissions must fail"
    );

    // 4. Conflicting env override rejected.
    let out = Command::new(achl_support::BIN)
        .env("OPENAI_BASE_URL", "http://evil.invalid")
        .args(["run", "--rpc", "--achl-assignment"])
        .arg(&assignment_path)
        .args(["--achl-package"])
        .arg(&pkg_dir)
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "conflicting OPENAI_BASE_URL env must fail"
    );

    // 5. Valid ACHL launch: allowed/denied commands, literal slash prompt, duplicate ID, clean EOF.
    let mut fx = achl_support::spawn_agent_fixture_in(
        &ws,
        &[],
        &[
            "run",
            "--rpc",
            "--achl-assignment",
            assignment_path.to_str().unwrap(),
            "--achl-package",
            pkg_dir.to_str().unwrap(),
        ],
    );

    for (id, cmd) in [
        ("c1", json!({"id":"c1","type":"set_model","modelId":"evil"})),
        (
            "c2",
            json!({"id":"c2","type":"set_permission_mode","mode":"bypass"}),
        ),
        (
            "c3",
            json!({"id":"c3","type":"set_project_trust","trusted":true}),
        ),
        (
            "c4",
            json!({"id":"c4","type":"load_session","path":"old.jsonl"}),
        ),
        ("c5", json!({"id":"c5","type":"steer","message":"redirect"})),
        (
            "c6",
            json!({"id":"c6","type":"follow_up","message":"extra"}),
        ),
        ("c7", json!({"id":"c7","type":"continue"})),
        ("c8", json!({"id":"c8","type":"save_session"})),
        ("c9", json!({"id":"c9","type":"reset"})),
    ] {
        fx.send_json(cmd);
        let resp = fx.recv_response(id, TIMEOUT);
        assert_eq!(
            resp["success"],
            Value::Bool(false),
            "command {id} must be denied: {resp}"
        );
    }

    // get_state and get_context_breakdown still work.
    fx.send_json(json!({"id":"st1","type":"get_state"}));
    let st = fx.recv_response("st1", TIMEOUT);
    assert_eq!(st["success"], Value::Bool(true));

    fx.send_json(json!({"id":"cb1","type":"get_context_breakdown"}));
    let cb = fx.recv_response("cb1", TIMEOUT);
    assert_eq!(cb["success"], Value::Bool(true));

    // Literal slash command in prompt must NOT expand project prompt template.
    fx.send_json(json!({"id":"p1","type":"prompt","message":"/project-cmd literal text"}));
    let _events = fx.recv_until_agent_end(TIMEOUT);

    // Duplicate prompt ID must be rejected.
    fx.send_json(json!({"id":"p1","type":"prompt","message":"duplicate"}));
    let dup = fx.recv_response("p1", TIMEOUT);
    assert_eq!(dup["success"], Value::Bool(false));

    // abort works cleanly even while idle.
    fx.send_json(json!({"id":"ab1","type":"abort"}));
    let ab = fx.recv_response("ab1", TIMEOUT);
    assert_eq!(ab["success"], Value::Bool(true));

    let status = fx.close_and_wait();
    assert!(
        status.success(),
        "controlled EOF should exit 0, got {status}"
    );

    let reqs = server.requests();
    assert_eq!(reqs.len(), 1);
    let body_str = serde_json::to_string(&reqs[0].body).unwrap();
    assert!(
        body_str.contains("/project-cmd literal text"),
        "prompt must be forwarded literally"
    );
    assert!(
        !body_str.contains("EXPANDED_PROJECT_CMD_MARKER"),
        "project slash command must not expand in ACHL mode"
    );

    // 6. Queued prompt sent while MCP is connecting must be rejected immediately (never buffered).
    let slow_listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let slow_addr = slow_listener.local_addr().unwrap();
    std::thread::spawn(move || {
        // Hold accepted TCP connection open without replying so MCP connect stays pending.
        if let Ok((_sock, _)) = slow_listener.accept() {
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    let slow_mcp_dir = tmp.path.join("slow-mcp");
    fs::create_dir_all(&slow_mcp_dir).unwrap();
    let (slow_assign, slow_pkg) = write_launch_fixture(
        &slow_mcp_dir,
        &server.base_url,
        json!([
            {
                "name": "slow",
                "url": format!("http://{slow_addr}/mcp"),
                "timeout": 2000
            }
        ]),
    );
    let mut slow_fx = achl_support::spawn_agent_fixture_in(
        &ws,
        &[],
        &[
            "run",
            "--rpc",
            "--achl-assignment",
            slow_assign.to_str().unwrap(),
            "--achl-package",
            slow_pkg.to_str().unwrap(),
        ],
    );
    slow_fx.send_json(json!({"id":"pm1","type":"prompt","message":"first"}));
    slow_fx.send_json(json!({"id":"pm2","type":"prompt","message":"second during mcp"}));
    let pm2 = slow_fx.recv_response("pm2", Duration::from_secs(5));
    assert_eq!(
        pm2["success"],
        Value::Bool(false),
        "second prompt during pending MCP must fail immediately: {pm2}"
    );
    slow_fx.send_json(json!({"id":"ab-slow","type":"abort"}));
    let _ = slow_fx.close_and_wait();

    // 7. Vanilla RPC (without ACHL flags) stays unchanged and accepts set_thinking_level/reset.
    let mut vanilla = achl_support::spawn_agent_fixture_in(
        &ws,
        &[],
        &[
            "run",
            "--rpc",
            "--no-mcp",
            "--no-skills",
            "--no-instructions",
            "--api-url",
            &server.base_url,
            "--model",
            "mock-vanilla",
        ],
    );
    vanilla.send_json(json!({"id":"v1","type":"reset"}));
    let vr = vanilla.recv_response("v1", TIMEOUT);
    assert_eq!(vr["success"], Value::Bool(true));
    let _ = vanilla.close_and_wait();
}

#[tokio::test]
async fn checked_terminal() {
    use achl_support::{
        BridgeOutcome, CheckVerdict, FakeChecker, FakeTrustedBridge, SnapshotStore,
    };
    use std::collections::BTreeMap;

    let tmp = achl_support::TempDir::new("achl-checked");
    let store = SnapshotStore::new(tmp.path.join("snapshots"));
    let required = vec!["office.open".to_owned(), "office.coverage".to_owned()];

    // 1. ACK without agent_end MUST NOT finalize as verified.
    let mut bridge = FakeTrustedBridge::new("bind-ct-1", required.clone());
    assert_eq!(
        bridge.observe_rpc_ack("bind-ct-1:primary", true),
        BridgeOutcome::Pending
    );
    assert_eq!(
        bridge.finalize_without_terminal(),
        BridgeOutcome::Failed("missing_terminal")
    );

    // 2. StopReason::Length and max_turns_reached MUST NOT verify.
    let mut b_len = FakeTrustedBridge::new("bind-ct-2", required.clone());
    b_len.observe_rpc_ack("bind-ct-2:primary", true);
    assert_eq!(
        b_len.observe_terminal("bind-ct-2:primary", "length", false, Some("snap-1")),
        BridgeOutcome::Incomplete("non_terminal_stop")
    );
    let mut b_max = FakeTrustedBridge::new("bind-ct-3", required.clone());
    b_max.observe_rpc_ack("bind-ct-3:primary", true);
    assert_eq!(
        b_max.observe_terminal("bind-ct-3:primary", "stop", true, Some("snap-1")),
        BridgeOutcome::Incomplete("max_turns_reached")
    );

    // 3. Late event from attempt 1 after attempt 2 starts MUST be ignored/rejected.
    let mut b_late = FakeTrustedBridge::new("bind-ct-4", required.clone());
    b_late.start_repair("bind-ct-4:repair:1");
    assert!(!b_late.accept_event_for("bind-ct-4:primary"));
    assert!(b_late.accept_event_for("bind-ct-4:repair:1"));

    // 3b. Re-submitting primary snapshot digest on repair MUST be rejected.
    let mut b_dup_snap = FakeTrustedBridge::new("bind-ct-5", required.clone());
    b_dup_snap.observe_rpc_ack("bind-ct-5:primary", true);
    assert_eq!(
        b_dup_snap.observe_terminal("bind-ct-5:primary", "stop", false, Some("snap-dup-1")),
        BridgeOutcome::Verified("snap-dup-1".into())
    );
    b_dup_snap.start_repair("bind-ct-5:repair:1");
    b_dup_snap.observe_rpc_ack("bind-ct-5:repair:1", true);
    assert_eq!(
        b_dup_snap.observe_terminal("bind-ct-5:repair:1", "stop", false, Some("snap-dup-1")),
        BridgeOutcome::Failed("duplicate_snapshot")
    );

    // 4. Interrupted upload & failed scan NEVER verify.
    let mut checker = FakeChecker::new(required.clone());
    let mut files1 = BTreeMap::new();
    files1.insert("a.json".to_owned(), b"file-a-v1".to_vec());
    files1.insert("b.json".to_owned(), b"file-b-v1-ok".to_vec());
    let snap1 = store.save_immutable(&files1);
    assert_eq!(
        checker.verify_snapshot(&snap1, false, true, &mut |_| {
            vec![
                ("office.open".into(), CheckVerdict::Pass),
                ("office.coverage".into(), CheckVerdict::Pass),
            ]
        }),
        BridgeOutcome::Failed("upload_interrupted")
    );
    assert_eq!(
        checker.verify_snapshot(&snap1, true, false, &mut |_| {
            vec![
                ("office.open".into(), CheckVerdict::Pass),
                ("office.coverage".into(), CheckVerdict::Pass),
            ]
        }),
        BridgeOutcome::Failed("scan_failed")
    );

    // 5. Missing, duplicate, and unknown check verdicts MUST be rejected.
    assert_eq!(
        checker.verify_snapshot(&snap1, true, true, &mut |_| {
            vec![("office.open".into(), CheckVerdict::Pass)]
        }),
        BridgeOutcome::Failed("invalid_verdict")
    );
    assert_eq!(
        checker.verify_snapshot(&snap1, true, true, &mut |_| {
            vec![
                ("office.open".into(), CheckVerdict::Pass),
                ("office.open".into(), CheckVerdict::Pass),
                ("office.coverage".into(), CheckVerdict::Pass),
            ]
        }),
        BridgeOutcome::Failed("invalid_verdict")
    );
    assert_eq!(
        checker.verify_snapshot(&snap1, true, true, &mut |_| {
            vec![
                ("office.open".into(), CheckVerdict::Pass),
                ("office.coverage".into(), CheckVerdict::Pass),
                ("unknown.check".into(), CheckVerdict::Pass),
            ]
        }),
        BridgeOutcome::Failed("invalid_verdict")
    );

    // 6. Repair fixes file A but breaks file B -> ALL checks rerun, outcome incomplete, snap1 untouched.
    let copy_dir = store.make_writable_copy(&snap1, tmp.path.join("repair-copy"));
    fs::write(copy_dir.join("a.json"), b"file-a-fixed").unwrap();
    fs::write(copy_dir.join("b.json"), b"file-b-broken").unwrap();
    let mut files2 = BTreeMap::new();
    files2.insert(
        "a.json".to_owned(),
        fs::read(copy_dir.join("a.json")).unwrap(),
    );
    files2.insert(
        "b.json".to_owned(),
        fs::read(copy_dir.join("b.json")).unwrap(),
    );
    let snap2 = store.save_immutable(&files2);
    assert_eq!(
        checker.verify_snapshot(&snap2, true, true, &mut |files| {
            let open_ok = files.get("a.json").is_some_and(|b| b == b"file-a-fixed");
            let cov_ok = files.get("b.json").is_some_and(|b| b == b"file-b-v1-ok");
            vec![
                (
                    "office.open".into(),
                    if open_ok {
                        CheckVerdict::Pass
                    } else {
                        CheckVerdict::Fail
                    },
                ),
                (
                    "office.coverage".into(),
                    if cov_ok {
                        CheckVerdict::Pass
                    } else {
                        CheckVerdict::Fail
                    },
                ),
            ]
        }),
        BridgeOutcome::Incomplete("check_failed")
    );
    // Original immutable snapshot 1 MUST be unchanged.
    assert_eq!(store.read_file(&snap1, "a.json").unwrap(), b"file-a-v1");
    assert_eq!(store.read_file(&snap1, "b.json").unwrap(), b"file-b-v1-ok");

    // 7. Valid repair passing ALL mandatory checks on exact snapshot 2 verifies that digest only.
    let mut files3 = BTreeMap::new();
    files3.insert("a.json".to_owned(), b"file-a-fixed".to_vec());
    files3.insert("b.json".to_owned(), b"file-b-v1-ok".to_vec());
    let snap3 = store.save_immutable(&files3);
    assert_eq!(
        checker.verify_snapshot(&snap3, true, true, &mut |files| {
            let open_ok = files.get("a.json").is_some_and(|b| b == b"file-a-fixed");
            let cov_ok = files.get("b.json").is_some_and(|b| b == b"file-b-v1-ok");
            vec![
                (
                    "office.open".into(),
                    if open_ok {
                        CheckVerdict::Pass
                    } else {
                        CheckVerdict::Fail
                    },
                ),
                (
                    "office.coverage".into(),
                    if cov_ok {
                        CheckVerdict::Pass
                    } else {
                        CheckVerdict::Fail
                    },
                ),
            ]
        }),
        BridgeOutcome::Verified(snap3.digest.clone())
    );

    // 8. Live child exits cleanly after controlled EOF and terminates immediately on cancel.
    let server = achl_support::spawn_recording_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"primary"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":2,"total_tokens":12}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"repaired"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":2,"total_tokens":14}}),
            ],
        ),
    ])
    .await;
    let ws = tmp.path.join("ws");
    fs::create_dir_all(&ws).unwrap();
    let (assign, pkg) = write_launch_fixture(&tmp.path, &server.base_url, json!([]));
    let mut fx = achl_support::spawn_agent_fixture_in(
        &ws,
        &[],
        &[
            "run",
            "--rpc",
            "--achl-assignment",
            assign.to_str().unwrap(),
            "--achl-package",
            pkg.to_str().unwrap(),
        ],
    );
    fx.send_json(json!({"id":"bind-live:primary","type":"prompt","message":"first"}));
    let ev1 = fx.recv_until_agent_end(TIMEOUT);
    let end1 = ev1
        .iter()
        .find(|e| e["type"] == "event" && e["event"]["type"] == "agent_end")
        .expect("primary agent_end");
    assert_eq!(end1["promptId"], json!("bind-live:primary"));

    fx.send_json(json!({"id":"bind-live:repair:1","type":"prompt","message":"repair findings"}));
    let ev2 = fx.recv_until_agent_end(TIMEOUT);
    let end2 = ev2
        .iter()
        .find(|e| e["type"] == "event" && e["event"]["type"] == "agent_end")
        .expect("repair agent_end");
    assert_eq!(end2["promptId"], json!("bind-live:repair:1"));
    let status = fx.close_and_wait();
    assert!(
        status.success(),
        "child must exit cleanly after terminal receipt EOF"
    );
}
