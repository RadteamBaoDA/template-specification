#[allow(dead_code)]
#[path = "support/achl.rs"]
mod achl_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rust_lightweight_agent::harness::AchlRunMetrics;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const TIMEOUT: Duration = Duration::from_secs(10);
const SECRET_SENTINEL: &str = "SECRET_SENTINEL_ACHL_9F3A";
const MAX_TOKENS_CEILING: u64 = 10_000_000;
const MAX_DURATION_MS_CEILING: u64 = 3_600_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Verified,
    Incomplete,
    Failed,
    Cancelled,
    Expired,
    Killed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_camel_case_types)]
enum ReasonCode {
    OK,
    PROF_MISSING_OUTPUT,
    LEGAL_SOURCE,
    OFFICE_COVERAGE,
    WEB_ACTION,
    CODE_REGRESSION,
    CAPACITY,
    INVALID_TOOL,
    TIMEOUT,
    POLICY_DENIED,
    PROVIDER_ERROR,
    CHECK_UNAVAILABLE,
    UNKNOWN,
}

/// Closed test-only schema-1 projection oracle matching SPEC-ACHL-001 §5.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MeasurementProjection {
    schema: u32,
    outcome: Outcome,
    code: ReasonCode,
    turns: u64,
    tool_calls: u64,
    invalid_calls: u64,
    input_tokens: u64,
    output_tokens: u64,
    duration_ms: u64,
    repairs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    first_code: Option<ReasonCode>,
}

fn validate_projection(raw: &Value, usage_known: bool) -> Result<MeasurementProjection, String> {
    let proj: MeasurementProjection =
        serde_json::from_value(raw.clone()).map_err(|e| format!("schema_invalid: {e}"))?;
    if proj.schema != 1 {
        return Err("schema_version_mismatch".into());
    }
    if proj.input_tokens > MAX_TOKENS_CEILING || proj.output_tokens > MAX_TOKENS_CEILING {
        return Err("tokens_over_ceiling".into());
    }
    if proj.duration_ms > MAX_DURATION_MS_CEILING {
        return Err("duration_over_ceiling".into());
    }
    if proj.repairs > 1 {
        return Err("repairs_over_ceiling".into());
    }
    if !usage_known {
        return Err("usage_unknown_cannot_coerce_zero".into());
    }
    Ok(proj)
}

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

fn write_fixture(root: &Path, proxy_url: &str) -> (PathBuf, PathBuf) {
    let pkg = root.join("package");
    fs::create_dir_all(pkg.join("prompts")).unwrap();
    fs::create_dir_all(pkg.join("skills")).unwrap();
    let p_bytes = b"Numeric boundary test prompt.\n".to_vec();
    let s_bytes = b"Numeric boundary workflow.\n".to_vec();
    fs::write(pkg.join("prompts/p.md"), &p_bytes).unwrap();
    fs::write(pkg.join("skills/s.md"), &s_bytes).unwrap();

    let manifest = json!({
        "schema": 1,
        "release": "proj-1",
        "family": "office",
        "profile": "local-q4",
        "image": "rust-build-07",
        "policy": "office-ro-v1",
        "prompt": "p@1",
        "skill": "s@1",
        "active": ["read", "ls"],
        "deferred": [],
        "checks": ["office.coverage"],
        "limits": {"turns": 6, "repairs": 1, "delegates": 0}
    });
    let m_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(pkg.join("manifest.json"), &m_bytes).unwrap();

    let assign = json!({
        "schema": 1,
        "binding": "bind-proj-1",
        "expiresAt": future_unix_secs(),
        "image": "rust-build-07",
        "profile": "local-q4",
        "policy": "office-ro-v1",
        "family": "office",
        "packageDigest": sha256_hex(&m_bytes),
        "maxPackageBytes": 65536,
        "allowedTools": ["read", "ls"],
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
            {"id":"p@1","kind":"prompt","path":"prompts/p.md","bytes":p_bytes.len(),"sha256":sha256_hex(&p_bytes),"language":"en"},
            {"id":"s@1","kind":"skill","path":"skills/s.md","bytes":s_bytes.len(),"sha256":sha256_hex(&s_bytes),"language":"en"}
        ],
        "contract": {
            "templateId": "tpl-proj",
            "family": "office",
            "language": "en",
            "constraints": ["No content leakage."],
            "outputContract": "Return JSON.",
            "requiredChecks": ["office.coverage"],
            "sourceHandles": ["wb-1"]
        }
    });
    let a_path = root.join("assignment.json");
    fs::write(&a_path, serde_json::to_vec_pretty(&assign).unwrap()).unwrap();
    (a_path, pkg)
}

#[tokio::test]
async fn projection_boundary() {
    // 1. Validate checked-in fixtures (valid & invalid).
    let fixtures: Value =
        serde_json::from_str(&fs::read_to_string("tests/fixtures/achl/measurements.json").unwrap())
            .unwrap();
    for valid in fixtures["valid"].as_array().unwrap() {
        let proj = validate_projection(valid, true).expect("valid fixture must pass");
        let serialized = serde_json::to_string(&proj).unwrap();
        assert!(!serialized.contains(SECRET_SENTINEL));
        assert!(!serialized.contains("tenantId"));
        assert!(!serialized.contains("userId"));
    }
    for inv in fixtures["invalid"].as_array().unwrap() {
        assert!(
            validate_projection(&inv["payload"], true).is_err(),
            "invalid fixture {} must be rejected",
            inv["label"]
        );
    }

    // Missing usage MUST NOT coerce to zero-cost win.
    assert!(validate_projection(&fixtures["valid"][0], false).is_err());

    // 2. Plant secret sentinel in filename, tool args, stdout, and assistant response.
    let tmp = achl_support::TempDir::new("achl-proj");
    let ws = tmp.path.join("ws");
    fs::create_dir_all(&ws).unwrap();
    let secret_file = format!("{SECRET_SENTINEL}.txt");
    fs::write(ws.join(&secret_file), format!("stdout {SECRET_SENTINEL}")).unwrap();

    let server = achl_support::spawn_recording_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"p1","type":"function","function":{"name":"read","arguments":format!("{{\"path\":\"{secret_file}\"}}")}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":110,"completion_tokens":15,"total_tokens":125}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":format!("answer {SECRET_SENTINEL}")}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":130,"completion_tokens":10,"total_tokens":140}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"repaired ok"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":140,"completion_tokens":8,"total_tokens":148}}),
            ],
        ),
    ])
    .await;

    let (assign, pkg) = write_fixture(&tmp.path, &server.base_url);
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
    fx.send_json(json!({"id":"r1","type":"prompt","message":format!("read {SECRET_SENTINEL}")}));
    let _ = fx.recv_until_agent_end(TIMEOUT);
    // Simulate authorized repair prompt after first OFFICE_COVERAGE failure.
    fx.send_json(json!({"id":"r2","type":"prompt","message":"repair coverage"}));
    let _ = fx.recv_until_agent_end(TIMEOUT);

    fx.send_json(json!({"id":"s1","type":"get_state"}));
    let state = fx.recv_response("s1", TIMEOUT);
    let _ = fx.close_and_wait();

    // Raw get_state MUST be rejected by closed schema-1 oracle.
    assert!(validate_projection(&state["data"], true).is_err());

    let metrics_val = state["data"]["achlMetrics"].clone();
    let metrics_str = serde_json::to_string(&metrics_val).unwrap();
    assert!(!metrics_str.contains(SECRET_SENTINEL));
    let _typed: AchlRunMetrics = serde_json::from_value(metrics_val.clone()).unwrap();
    assert_eq!(metrics_val["turns"].as_u64().unwrap(), 3);
    assert_eq!(metrics_val["toolCalls"].as_u64().unwrap(), 1);
    assert_eq!(metrics_val["invalidCalls"].as_u64().unwrap(), 0);
    assert_eq!(metrics_val["repairs"].as_u64().unwrap(), 1);
    assert_eq!(metrics_val["usageKnown"], Value::Bool(true));

    // Match provider-metered totals against projected body with distinct firstCode counter.
    let projected_json = json!({
        "schema": 1,
        "outcome": "verified",
        "code": "OK",
        "turns": metrics_val["turns"],
        "toolCalls": metrics_val["toolCalls"],
        "invalidCalls": metrics_val["invalidCalls"],
        "inputTokens": state["data"]["usage"]["input"],
        "outputTokens": state["data"]["usage"]["output"],
        "durationMs": 500,
        "repairs": metrics_val["repairs"],
        "firstCode": "OFFICE_COVERAGE"
    });
    let proj = validate_projection(
        &projected_json,
        metrics_val["usageKnown"].as_bool().unwrap(),
    )
    .expect("strict projection should pass");
    assert_eq!(proj.outcome, Outcome::Verified);
    assert_eq!(proj.code, ReasonCode::OK);
    assert_eq!(proj.first_code, Some(ReasonCode::OFFICE_COVERAGE));
    assert_eq!(proj.input_tokens, 110 + 130 + 140);
    assert_eq!(proj.output_tokens, 15 + 10 + 8);
    let out_str = serde_json::to_string(&proj).unwrap();
    assert!(!out_str.contains(SECRET_SENTINEL));
}
