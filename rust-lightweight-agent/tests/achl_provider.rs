#[allow(dead_code)]
#[path = "support/achl.rs"]
mod achl_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rust_lightweight_agent::achl::{LaunchError, load_launch, validate_profile};
use rust_lightweight_agent::provider::{
    ApiProtocol, ModelProvider as _, ModelSpec, OpenAiCompatibleConfig, OpenAiCompatibleProvider,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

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

fn write_profile_fixture(root: &Path, route: Value) -> (PathBuf, PathBuf) {
    let pkg = root.join("package");
    fs::create_dir_all(pkg.join("prompts")).unwrap();
    fs::create_dir_all(pkg.join("skills")).unwrap();
    let prompt_bytes = b"Solve task using pinned solver route.\n".to_vec();
    let skill_bytes = b"---\nname: reader\ndescription: Read file\n---\nUse read.\n".to_vec();
    fs::write(pkg.join("prompts/p.md"), &prompt_bytes).unwrap();
    fs::write(pkg.join("skills/s.md"), &skill_bytes).unwrap();

    let profile_id = route["profileId"].as_str().unwrap().to_owned();
    let policy = route["policy"].as_str().unwrap().to_owned();
    let manifest = json!({
        "schema": 1,
        "release": "route-rel-1",
        "family": "office",
        "profile": profile_id,
        "image": "rust-build-07",
        "policy": policy,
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
        "binding": format!("bind-{profile_id}"),
        "expiresAt": future_unix_secs(),
        "image": "rust-build-07",
        "profile": profile_id,
        "policy": policy,
        "family": "office",
        "packageDigest": sha256_hex(&manifest_bytes),
        "maxPackageBytes": 65536,
        "allowedTools": ["read", "ls"],
        "route": route,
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
            "constraints": ["No vendor credentials inside sandbox."],
            "outputContract": "Return result.",
            "requiredChecks": ["office.open"],
            "sourceHandles": ["doc-1"]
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

fn spec_for_route(route: &Value) -> ModelSpec {
    ModelSpec {
        id: route["modelId"].as_str().unwrap().to_owned(),
        name: route["profileId"].as_str().unwrap().to_owned(),
        provider: route["provider"].as_str().unwrap().to_owned(),
        base_url: route["proxyUrl"].as_str().map(str::to_owned),
        api_key_env: None,
        api_protocol: ApiProtocol::OpenaiCompletions,
        context_window: route["contextWindow"].as_u64().unwrap(),
        max_tokens: Some(route["maxTokens"].as_u64().unwrap() as u32),
        reasoning: false,
        cost_input_per_m: 0.0,
        cost_output_per_m: 0.0,
        cost_cache_read_per_m: 0.0,
        cost_cache_write_per_m: 0.0,
        cache_retention: None,
    }
}

#[tokio::test]
async fn profile_binding() {
    let routes_raw = fs::read_to_string("tests/fixtures/achl/routes.json").unwrap();
    let routes_doc: Value = serde_json::from_str(&routes_raw).unwrap();
    let routes = routes_doc["routes"].as_array().unwrap();
    assert_eq!(routes.len(), 5);

    let ws = achl_support::TempDir::new("achl-provider-ws");
    fs::write(ws.path.join("sample.txt"), "hello route\n").unwrap();

    // AC-24: All 5 solver profiles run through the fixed mock BE Chat Completions proxy.
    for route_template in routes {
        let server = achl_support::spawn_recording_mock_sse_server(vec![
            (
                Duration::ZERO,
                vec![
                    json!({"choices":[{"delta":{"reasoning_content":"SECRET_REASONING_TRACE_42","tool_calls":[{"index":0,"id":"tc-1","type":"function","function":{"name":"read","arguments":"{\"path\":\"sam"}}]}}]}),
                    json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"ple.txt\"}"}}]}}]}),
                    json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":40,"completion_tokens":8,"total_tokens":48}}),
                ],
            ),
            (
                Duration::ZERO,
                vec![
                    json!({"choices":[{"delta":{"content":"route verified"}}]}),
                    json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":55,"completion_tokens":4,"total_tokens":59}}),
                ],
            ),
        ])
        .await;

        let mut route = route_template.clone();
        route["proxyUrl"] = json!(server.base_url);
        let tmp = achl_support::TempDir::new("achl-prof");
        let (assign_path, pkg_dir) = write_profile_fixture(&tmp.path, route.clone());
        let launch = load_launch(&assign_path, &pkg_dir).unwrap();
        let spec = spec_for_route(&route);
        validate_profile(&launch, &spec).expect("valid route should pass validate_profile");

        let mut fx = achl_support::spawn_agent_fixture_in(
            &ws.path,
            &[],
            &[
                "run",
                "--rpc",
                "--achl-assignment",
                assign_path.to_str().unwrap(),
                "--achl-package",
                pkg_dir.to_str().unwrap(),
            ],
        );
        fx.send_json(json!({"id":"p1","type":"prompt","message":"Read sample.txt"}));
        let events = fx.recv_until_agent_end(TIMEOUT);
        assert!(
            events.iter().any(|e| {
                e["type"] == "event"
                    && e["event"]["type"] == "tool_execution_end"
                    && e["event"]["toolCallId"] == "tc-1"
                    && e["event"]["isError"] == Value::Bool(false)
            }),
            "profile {} failed tool round-trip with fragmented args",
            route["profileId"]
        );
        fx.send_json(json!({"id":"st-1","type":"get_state"}));
        let state_resp = fx.recv_response("st-1", TIMEOUT);
        let state_str = serde_json::to_string(&state_resp).unwrap();
        assert!(
            !state_str.contains("SECRET_REASONING_TRACE_42"),
            "reasoning_content leaked into get_state/achlMetrics for profile {}",
            route["profileId"]
        );
        let status = fx.close_and_wait();
        assert!(status.success());

        let reqs = server.requests();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0].path, "/v1/chat/completions");
        assert_eq!(reqs[0].body["model"], route["modelId"]);
        // Verify tool_call_id continuity on turn 2.
        let turn2_str = serde_json::to_string(&reqs[1].body).unwrap();
        assert!(turn2_str.contains("tc-1"));
        assert!(!reqs[0].headers.contains_key("authorization"));
    }

    // AC-25: Local-only unavailable route fails closed with 0 vendor requests.
    {
        let mut route = routes[0].clone();
        route["proxyUrl"] = json!("http://127.0.0.1:9");
        route["routeAvailable"] = json!(false);
        let tmp = achl_support::TempDir::new("achl-local-unavail");
        let (assign_path, pkg_dir) = write_profile_fixture(&tmp.path, route.clone());
        let launch = load_launch(&assign_path, &pkg_dir).unwrap();
        let spec = spec_for_route(&route);
        assert_eq!(
            validate_profile(&launch, &spec).unwrap_err().code(),
            LaunchError::UnsupportedCapability.code()
        );
    }

    // AC-25: Local-only job bound to hosted provider rejected.
    {
        let mut route = routes[1].clone();
        route["proxyUrl"] = json!("http://127.0.0.1:9");
        route["localOnly"] = json!(true);
        let tmp = achl_support::TempDir::new("achl-local-hosted");
        let (assign_path, pkg_dir) = write_profile_fixture(&tmp.path, route.clone());
        let launch = load_launch(&assign_path, &pkg_dir).unwrap();
        let spec = spec_for_route(&route);
        assert_eq!(
            validate_profile(&launch, &spec).unwrap_err().code(),
            LaunchError::InvalidRoute.code()
        );
    }

    // Forbidden vendor API key env name in route rejected.
    {
        let mut route = routes[1].clone();
        route["proxyUrl"] = json!("http://127.0.0.1:9");
        route["scopedGrantEnv"] = json!("OPENAI_API_KEY");
        let tmp = achl_support::TempDir::new("achl-vendor-key");
        let (assign_path, pkg_dir) = write_profile_fixture(&tmp.path, route.clone());
        let launch = load_launch(&assign_path, &pkg_dir).unwrap();
        let spec = spec_for_route(&route);
        assert_eq!(
            validate_profile(&launch, &spec).unwrap_err().code(),
            LaunchError::InvalidRoute.code()
        );
    }

    // Non-Chat-Completions direct sandbox protocol rejected.
    {
        let mut route = routes[2].clone();
        route["proxyUrl"] = json!("http://127.0.0.1:9");
        route["protocolAdapter"] = json!("anthropic-messages");
        let tmp = achl_support::TempDir::new("achl-direct-proto");
        let (assign_path, pkg_dir) = write_profile_fixture(&tmp.path, route.clone());
        let launch = load_launch(&assign_path, &pkg_dir).unwrap();
        let spec = spec_for_route(&route);
        assert_eq!(
            validate_profile(&launch, &spec).unwrap_err().code(),
            LaunchError::UnsupportedCapability.code()
        );
    }

    // Missing required capability rejected before provider call.
    {
        let mut route = routes[1].clone();
        route["proxyUrl"] = json!("http://127.0.0.1:9");
        route["supportedCapabilities"] = json!(["streaming"]);
        let tmp = achl_support::TempDir::new("achl-missing-cap");
        let (assign_path, pkg_dir) = write_profile_fixture(&tmp.path, route.clone());
        let launch = load_launch(&assign_path, &pkg_dir).unwrap();
        let spec = spec_for_route(&route);
        assert_eq!(
            validate_profile(&launch, &spec).unwrap_err().code(),
            LaunchError::UnsupportedCapability.code()
        );
    }

    // Environment override via OPENAI_API_KEY rejected before any request.
    {
        let mut route = routes[0].clone();
        route["proxyUrl"] = json!("http://127.0.0.1:9");
        let tmp = achl_support::TempDir::new("achl-env-key");
        let (assign_path, pkg_dir) = write_profile_fixture(&tmp.path, route);
        let out = Command::new(achl_support::BIN)
            .env("OPENAI_API_KEY", "sk-secret-vendor")
            .args(["run", "--rpc", "--achl-assignment"])
            .arg(&assign_path)
            .args(["--achl-package"])
            .arg(&pkg_dir)
            .output()
            .unwrap();
        assert!(!out.status.success());
    }

    // Mismatched ModelSpec base_url / model_id rejected by validate_profile.
    {
        let mut route = routes[1].clone();
        route["proxyUrl"] = json!("http://127.0.0.1:1111");
        let tmp = achl_support::TempDir::new("achl-mismatch-spec");
        let (assign_path, pkg_dir) = write_profile_fixture(&tmp.path, route.clone());
        let launch = load_launch(&assign_path, &pkg_dir).unwrap();
        let mut spec = spec_for_route(&route);
        spec.base_url = Some("http://evil.invalid".into());
        assert_eq!(
            validate_profile(&launch, &spec).unwrap_err().code(),
            LaunchError::InvalidRoute.code()
        );
    }

    // AC-26: Reasoning text is never present in get_state snapshot; standalone native protocols intact.
    {
        let mut cfg_openai = OpenAiCompatibleConfig::new("http://127.0.0.1:1", "m1");
        cfg_openai.api_protocol = ApiProtocol::OpenaiCompletions;
        let p1 = OpenAiCompatibleProvider::new(cfg_openai);
        assert_eq!(
            p1.active_model().unwrap().api_protocol,
            ApiProtocol::OpenaiCompletions
        );

        let mut cfg_anthropic = OpenAiCompatibleConfig::new("http://127.0.0.1:1", "m2");
        cfg_anthropic.api_protocol = ApiProtocol::AnthropicMessages;
        let p2 = OpenAiCompatibleProvider::new(cfg_anthropic);
        assert_eq!(
            p2.active_model().unwrap().api_protocol,
            ApiProtocol::AnthropicMessages
        );
    }
}
