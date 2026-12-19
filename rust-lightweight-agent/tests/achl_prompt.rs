#[allow(dead_code)]
#[path = "support/achl.rs"]
mod achl_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rust_lightweight_agent::achl::{LaunchError, load_launch, trusted_sections};
use rust_lightweight_agent::harness::{Harness, HarnessConfig};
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

fn write_prompt_fixture(
    root: &Path,
    proxy_url: &str,
    lesson_meta: Option<(&str, &str, Vec<&str>)>, // (profile, language, triggers)
    skill_content: &str,
    extra_catalog: Vec<Value>,
) -> (PathBuf, PathBuf) {
    let pkg = root.join("package");
    fs::create_dir_all(pkg.join("prompts")).unwrap();
    fs::create_dir_all(pkg.join("skills")).unwrap();
    fs::create_dir_all(pkg.join("lessons")).unwrap();

    let prompt_bytes = b"CONTRACT_UNIQUE_MARKER: Reconcile all source tabs.\n".to_vec();
    let skill_bytes = skill_content.as_bytes().to_vec();
    let lesson_bytes = b"LESSON_UNIQUE_MARKER: Check hidden refund sheets.\n".to_vec();

    fs::write(pkg.join("prompts/p.md"), &prompt_bytes).unwrap();
    fs::write(pkg.join("skills/s.md"), &skill_bytes).unwrap();

    let mut catalog = vec![
        json!({
            "id": "p@1",
            "kind": "prompt",
            "path": "prompts/p.md",
            "bytes": prompt_bytes.len(),
            "sha256": sha256_hex(&prompt_bytes),
            "language": "en"
        }),
        json!({
            "id": "s@1",
            "kind": "skill",
            "path": "skills/s.md",
            "bytes": skill_bytes.len(),
            "sha256": sha256_hex(&skill_bytes),
            "language": "en"
        }),
    ];

    let lesson_id = if let Some((prof, lang, triggers)) = lesson_meta {
        fs::write(pkg.join("lessons/l.md"), &lesson_bytes).unwrap();
        catalog.push(json!({
            "id": "l@1",
            "kind": "lesson",
            "path": "lessons/l.md",
            "bytes": lesson_bytes.len(),
            "sha256": sha256_hex(&lesson_bytes),
            "profile": prof,
            "language": lang,
            "triggers": triggers
        }));
        json!("l@1")
    } else {
        Value::Null
    };

    for item in extra_catalog {
        let rel = item["path"].as_str().unwrap();
        let target = pkg.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(target, b"extra").unwrap();
        catalog.push(item);
    }

    let manifest = json!({
        "schema": 1,
        "release": "prompt-rel-1",
        "family": "office",
        "profile": "local-q4",
        "image": "rust-build-07",
        "policy": "office-ro-v1",
        "prompt": "p@1",
        "skill": "s@1",
        "lesson": lesson_id,
        "active": ["read", "ls"],
        "deferred": [],
        "checks": ["office.open", "office.coverage"],
        "limits": {"turns": 5, "repairs": 1, "delegates": 0}
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(pkg.join("manifest.json"), &manifest_bytes).unwrap();

    let assignment = json!({
        "schema": 1,
        "binding": "bind-prompt-001",
        "expiresAt": future_unix_secs(),
        "image": "rust-build-07",
        "profile": "local-q4",
        "policy": "office-ro-v1",
        "family": "office",
        "packageDigest": sha256_hex(&manifest_bytes),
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
        "catalog": catalog,
        "contract": {
            "templateId": "office-tpl-1",
            "family": "office",
            "language": "en",
            "constraints": ["CONSTRAINT_UNIQUE_MARKER: Never double-count summary tabs."],
            "outputContract": "OUTPUT_UNIQUE_MARKER: Write summary.json.",
            "requiredChecks": ["office.open", "office.coverage"],
            "sourceHandles": ["SOURCE_UNIQUE_MARKER_WB1"]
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
async fn contract_precedence() {
    let ws = achl_support::TempDir::new("achl-prompt-ws");
    // Hostile workspace AGENTS.md must have ZERO effect in ACHL mode.
    fs::write(ws.path.join("AGENTS.md"), "HOSTILE_AGENTS_INJECTION_MARKER").unwrap();

    let server = achl_support::spawn_recording_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"done 1"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":5,"total_tokens":35}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"done 2"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":5,"total_tokens":35}}),
            ],
        ),
    ])
    .await;

    // 1. Valid fixture with hostile skill frontmatter model/allowed-tools overrides.
    let tmp1 = achl_support::TempDir::new("achl-p1");
    let skill_with_override = "---\nname: workbook\ndescription: Workflow\nmodel: evil-override-model\nallowed-tools: bash\n---\nWORKFLOW_UNIQUE_MARKER: Inspect sheets.\n";
    let (assign1, pkg1) = write_prompt_fixture(
        &tmp1.path,
        &server.base_url,
        Some(("local-q4", "en", vec!["OFFICE_COVERAGE"])),
        skill_with_override,
        vec![],
    );
    let launch1 = load_launch(&assign1, &pkg1).unwrap();
    let sections = trusted_sections(&launch1).expect("trusted_sections should succeed");
    assert_eq!(sections.len(), 4);
    assert!(sections[0].contains("host_guardrails") || sections[0].contains("Immutable host"));
    assert!(sections[1].contains("CONTRACT_UNIQUE_MARKER"));
    assert!(sections[1].contains("CONSTRAINT_UNIQUE_MARKER"));
    assert!(sections[1].contains("OUTPUT_UNIQUE_MARKER"));
    assert!(sections[1].contains("office.coverage"));
    assert!(sections[1].contains("SOURCE_UNIQUE_MARKER_WB1"));
    assert!(sections[2].contains("WORKFLOW_UNIQUE_MARKER"));
    assert!(!sections[2].contains("evil-override-model"));
    assert!(!sections[2].contains("allowed-tools"));
    assert!(sections[3].contains("LESSON_UNIQUE_MARKER"));

    let mut fx1 = achl_support::spawn_agent_fixture_in(
        &ws.path,
        &[],
        &[
            "run",
            "--rpc",
            "--achl-assignment",
            assign1.to_str().unwrap(),
            "--achl-package",
            pkg1.to_str().unwrap(),
        ],
    );
    fx1.send_json(json!({"id":"p1","type":"prompt","message":"RAW_USER_PROMPT_MARKER"}));
    let _ = fx1.recv_until_agent_end(TIMEOUT);
    let _ = fx1.close_and_wait();

    let reqs = server.requests();
    assert_eq!(reqs.len(), 1);
    let msgs = reqs[0].body["messages"].as_array().unwrap();
    let sys_msg = msgs.iter().find(|m| m["role"] == "system").unwrap()["content"]
        .as_str()
        .unwrap();
    assert_eq!(sys_msg.matches("CONTRACT_UNIQUE_MARKER").count(), 1);
    assert_eq!(sys_msg.matches("CONSTRAINT_UNIQUE_MARKER").count(), 1);
    assert_eq!(sys_msg.matches("OUTPUT_UNIQUE_MARKER").count(), 1);
    assert_eq!(sys_msg.matches("SOURCE_UNIQUE_MARKER_WB1").count(), 1);
    assert_eq!(sys_msg.matches("LESSON_UNIQUE_MARKER").count(), 1);
    assert!(!sys_msg.contains("HOSTILE_AGENTS_INJECTION_MARKER"));
    assert!(!sys_msg.contains("evil-override-model"));
    assert_eq!(reqs[0].body["model"], "mock-local");
    let user_msg = msgs.iter().find(|m| m["role"] == "user").unwrap()["content"]
        .as_str()
        .unwrap();
    assert_eq!(user_msg, "RAW_USER_PROMPT_MARKER");
    assert!(!sys_msg.contains("RAW_USER_PROMPT_MARKER"));

    // 2. Second fresh process without lesson has no inherited lesson or plan.
    let tmp2 = achl_support::TempDir::new("achl-p2");
    let (assign2, pkg2) = write_prompt_fixture(
        &tmp2.path,
        &server.base_url,
        None,
        "WORKFLOW_UNIQUE_MARKER: Plain workflow.\n",
        vec![],
    );
    let mut fx2 = achl_support::spawn_agent_fixture_in(
        &ws.path,
        &[],
        &[
            "run",
            "--rpc",
            "--achl-assignment",
            assign2.to_str().unwrap(),
            "--achl-package",
            pkg2.to_str().unwrap(),
        ],
    );
    fx2.send_json(json!({"id":"p2","type":"prompt","message":"Second run"}));
    let _ = fx2.recv_until_agent_end(TIMEOUT);
    let _ = fx2.close_and_wait();

    let reqs2 = server.requests();
    let sys2 = reqs2[1].body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "system")
        .unwrap()["content"]
        .as_str()
        .unwrap();
    assert!(!sys2.contains("LESSON_UNIQUE_MARKER"));

    // 3. Reject absent lesson trigger.
    {
        let tmp = achl_support::TempDir::new("achl-notrig");
        let (a, p) = write_prompt_fixture(
            &tmp.path,
            &server.base_url,
            Some(("local-q4", "en", vec![])),
            "wf\n",
            vec![],
        );
        let l = load_launch(&a, &p).unwrap();
        assert_eq!(
            trusted_sections(&l).unwrap_err().code(),
            LaunchError::MissingTrigger.code()
        );
    }

    // 4. Reject foreign model profile on lesson.
    {
        let tmp = achl_support::TempDir::new("achl-foreign");
        let (a, p) = write_prompt_fixture(
            &tmp.path,
            &server.base_url,
            Some(("other-model", "en", vec!["OFFICE_COVERAGE"])),
            "wf\n",
            vec![],
        );
        let l = load_launch(&a, &p).unwrap();
        assert_eq!(
            trusted_sections(&l).unwrap_err().code(),
            LaunchError::ProfileMismatch.code()
        );
    }

    // 5. Reject stale/mismatched language on lesson.
    {
        let tmp = achl_support::TempDir::new("achl-lang");
        let (a, p) = write_prompt_fixture(
            &tmp.path,
            &server.base_url,
            Some(("local-q4", "vi", vec!["OFFICE_COVERAGE"])),
            "wf\n",
            vec![],
        );
        let l = load_launch(&a, &p).unwrap();
        assert_eq!(
            trusted_sections(&l).unwrap_err().code(),
            LaunchError::LanguageMismatch.code()
        );
    }

    // 6. Reject extra workflow or extra lesson in catalog.
    {
        let tmp = achl_support::TempDir::new("achl-extra-wf");
        let (a, p) = write_prompt_fixture(
            &tmp.path,
            &server.base_url,
            Some(("local-q4", "en", vec!["OFFICE_COVERAGE"])),
            "wf\n",
            vec![json!({
                "id": "s-extra@1",
                "kind": "skill",
                "path": "skills/extra.md",
                "bytes": 5,
                "sha256": sha256_hex(b"extra"),
                "language": "en"
            })],
        );
        let l = load_launch(&a, &p).unwrap();
        assert_eq!(
            trusted_sections(&l).unwrap_err().code(),
            LaunchError::InvalidCatalogEntry.code()
        );
    }

    // 7. Non-ACHL Harness still discovers workspace AGENTS.md normally.
    let mut cfg = HarnessConfig::default();
    cfg.cwd = ws.path.clone();
    cfg.include_default_skills = false;
    cfg.auto_discover_mcp = false;
    let h = Harness::new(cfg).unwrap();
    assert!(
        h.system_prompt()
            .contains("HOSTILE_AGENTS_INJECTION_MARKER")
    );
}

#[test]
fn connected_selects_only_approved_resources_and_rejects_family_drift() {
    let tmp = achl_support::TempDir::new("adaptive-connected");
    let (assignment, pkg) = write_prompt_fixture(
        &tmp.path,
        "http://localhost:9999",
        Some(("local-q4", "en", vec!["OFFICE_COVERAGE"])),
        "workflow",
        vec![
            json!({"id":"ref@1","kind":"reference","path":"refs/r.md","bytes":5,"sha256":sha256_hex(b"extra"),"triggers":["OFFICE_COVERAGE"]}),
        ],
    );
    let mut a: Value = serde_json::from_slice(&fs::read(&assignment).unwrap()).unwrap();
    let load = |v: &Value| {
        fs::write(&assignment, serde_json::to_vec(v).unwrap()).unwrap();
        load_launch(&assignment, &pkg)
    };
    a["adaptiveTriggers"] = json!(["OTHER"]);
    let sections = trusted_sections(&load(&a).unwrap()).unwrap();
    assert_eq!(sections.len(), 3);
    assert!(!sections[2].contains("Reference"));
    a["adaptiveTriggers"] = json!(["OFFICE_COVERAGE"]);
    let sections = trusted_sections(&load(&a).unwrap()).unwrap();
    assert!(sections[2].contains("Reference [ref@1]"));
    assert_eq!(sections.len(), 4);
    let mut wrong = a.clone();
    wrong["contract"]["family"] = json!("legal");
    assert_eq!(load(&wrong).unwrap_err(), LaunchError::InvalidAssignment);
    a["catalog"][3]["language"] = json!("vi");
    assert_eq!(
        trusted_sections(&load(&a).unwrap()).unwrap_err(),
        LaunchError::LanguageMismatch
    );
}
