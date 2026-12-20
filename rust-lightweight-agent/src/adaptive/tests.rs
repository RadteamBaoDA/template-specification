use super::*;
use crate::agent::types::Block;
use crate::tools::path::WorkspaceRoot;
fn plan(input: &str) -> Plan {
    let registry = ToolRegistry::coding(
        WorkspaceRoot::new(".", true).unwrap(),
        &["read".into(), "calculator".into()],
        false,
    )
    .unwrap();
    let mut cfg = Adaptive::new("auto").unwrap();
    cfg.require_json = true;
    cfg.select(input, "mock", 32000, &registry).unwrap()
}
fn reply(s: &str) -> Vec<Block> {
    vec![Block::Text {
        text: s.into(),
        metadata: Default::default(),
    }]
}
const REQUEST: &str = r#"Python code. Read fn.py. Evaluate price(4). Reply with {"answer": N}."#;
#[test]
fn versioned_business_pack_loads_and_is_pinned() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("benchmarks/adaptive/business-v1.json");
    let catalog = Adaptive::load("auto", &path, None, false).unwrap();
    assert_eq!(catalog.revision(), "business-v1");
    assert!(Adaptive::load("auto", &path, Some(catalog.digest()), false).is_ok());
    assert!(Adaptive::load("auto", &path, Some("wrong"), false).is_err());
}
#[test]
fn strict_answer_contract() {
    let p = plan(REQUEST);
    for bad in [
        r#"{"answer":1074,"extra":true}"#,
        "{}",
        r#"{"answer":"1073"}"#,
        r#"{"answer":1073.0}"#,
        r#"{"answer":1073,"answer":1073}"#,
    ] {
        assert!(p.check(&reply(bad), Some(1073)).is_err(), "{bad}");
    }
    assert!(p.check(&reply(r#"{"answer":1073}"#), Some(1073)).is_ok());
    assert!(
        plan("Write JSON about Python")
            .check(&reply(r#"{"price":1,"currency":"USD"}"#), None)
            .is_ok()
    );
}
#[test]
fn missing_answer_schema_is_rejected_even_without_arithmetic() {
    assert!(
        plan(r#"Legal contract. Reply only with {"answer": N} where N is the integer."#)
            .check(&reply("{}"), None)
            .is_err()
    );
}
#[test]
fn wrong_file_is_not_evidence() {
    let result = crate::agent::types::AgentToolResult {
        content: reply(
            "<path>other.py</path>\n<type>file</type>\n<content>\n1: def price(x): return x+1\n\n(End of file - total 1 lines)\n</content>",
        ),
        details: serde_json::json!({"truncated":false,"startLine":1,"endLine":1,"totalLines":1}),
        terminate: None,
        metadata: Default::default(),
    };
    assert_eq!(plan(REQUEST).check_read(&result), None);
}
#[test]
fn unrelated_negation_preserves_arithmetic() {
    let p = plan("Python code. Compute a sum. Do not use shell.");
    assert!(p.arithmetic_hint);
}
#[test]
fn avoid_irrelevant_calculator_guidance() {
    let p = plan("Python code. Explain a class.");
    assert!(!p.guidance.contains("calculator"));
}

fn read_result(expr: &str) -> crate::agent::types::AgentToolResult {
    crate::agent::types::AgentToolResult {
        content: reply(&format!(
            "<path>fn.py</path>\n<type>file</type>\n<content>\n1: def price(x): return {expr}\n\n(End of file - total 1 lines)\n</content>"
        )),
        details: serde_json::json!({"totalLines":1,"startLine":1,"endLine":1,"truncated":false}),
        terminate: None,
        metadata: Default::default(),
    }
}
#[test]
fn repeated_reads_pin_one_source_and_reject_changes() {
    let p = plan(REQUEST);
    let mut a = activity::AdaptiveActivity::default();
    let mut args = crate::agent::types::Fields::new();
    args.insert("path".into(), "other.py".into());
    a.observe_read(&p, "first", &args, &read_result("x+1"));
    assert!(a.check_source(&p).is_err());
    args.insert("path".into(), "fn.py".into());
    let mut partial = read_result("x+1");
    partial.details["truncated"] = true.into();
    a.observe_read(&p, "partial", &args, &partial);
    assert!(a.check_source(&p).is_err());
    for id in ["one", "two"] {
        a.observe_read(&p, id, &args, &read_result("x+1"));
        assert_eq!(a.read_value, Some(5));
        assert!(a.check_source(&p).is_ok());
    }
    a.observe_read(&p, "three", &args, &read_result("x/2"));
    assert!(a.check_source(&p).is_err());
    assert_eq!(a.read_value, None);
}

#[test]
fn unsupported_expression_does_not_claim_verified_evidence() {
    let p = plan(REQUEST);
    let mut a = activity::AdaptiveActivity::default();
    let mut args = crate::agent::types::Fields::new();
    args.insert("path".into(), "fn.py".into());
    a.observe_read(&p, "one", &args, &read_result("x**2"));
    assert!(a.check_source(&p).is_ok());
    assert_eq!(a.read_value, None);
    a.record_validation(&p, None);
    assert_eq!(a.evidence_verified, None);
}

#[test]
fn ordered_steps_survive_errors_and_repeats_in_a_batch() {
    let mut a = activity::AdaptiveActivity::default();
    let steps = ["read".into(), "read".into(), "write".into()];
    assert_eq!(a.advance(&steps, "write", false), None);
    assert_eq!(a.advance(&steps, "read", false), Some(1));
    assert_eq!(a.advance(&steps, "read", true), None);
    assert_eq!(a.advance(&steps, "read", false), Some(2));
    assert_eq!(a.advance(&steps, "write", false), Some(3));
    assert_eq!(a.advance(&steps, "write", false), None);
}

#[test]
fn validation_metrics_distinguish_format_and_value() {
    let p = plan(REQUEST);
    let mut a = activity::AdaptiveActivity::default();
    a.read_value = Some(5);
    let failure = p.check(&reply(r#"{"answer":6}"#), a.read_value).err();
    assert!(failure.is_some());
    a.record_validation(&p, failure);
    assert_eq!(a.format_passed, Some(true));
    assert_eq!(a.evidence_verified, Some(false));
    a.record_validation(&p, None);
    assert_eq!(a.evidence_verified, Some(true));
    let m = serde_json::to_value(a.metrics("completed", true, false, std::time::Instant::now()))
        .unwrap();
    assert_eq!(m["formatPassed"], true);
    assert_eq!(m["evidenceVerified"], true);
    assert!(m.get("readValue").is_none());
}

#[test]
fn explicit_catalog_contract_works_without_prompt_keywords() {
    let registry = ToolRegistry::coding(
        WorkspaceRoot::new(".", true).unwrap(),
        &["read".into()],
        false,
    )
    .unwrap();
    let raw = r#"{"legal":{"signals":["contract"],"workflow":"Review.","tools":["read"],"lessons":[],"response":"integer_answer"}}"#;
    let p = Adaptive::parse("legal", raw)
        .unwrap()
        .select("Notice period?", "mock", 8000, &registry)
        .unwrap();
    assert!(p.check(&reply("{}"), None).is_err());
    assert!(p.check(&reply(r#"{"answer":7}"#), None).is_ok());
    assert!(Adaptive::parse("legal", &raw.replace("integer_answer", "arbitrary")).is_err());
}

#[test]
fn compact_mode_does_not_repeat_empty_input_or_output_lists() {
    let registry = ToolRegistry::coding(
        WorkspaceRoot::new(".", true).unwrap(),
        &["read".into()],
        false,
    )
    .unwrap();
    let cfg = Adaptive::new("auto").unwrap();
    let select = |window| {
        cfg.select("Explain Python code", "mock", window, &registry)
            .unwrap()
    };
    let compact = select(8000);
    assert!(!compact.guidance.contains("[]"));
    assert!(compact.guidance.len() < select(32000).guidance.len());
    assert_eq!(compact.analysis, select(32000).analysis);
}

#[test]
fn benchmark_instruction_binds_the_named_source() {
    let p = plan(
        r#"Python code. Compute the integer returned by f(3). Use read on input.txt. Reply only with {"answer": N} where N is the integer."#,
    );
    let mut result = read_result("482 * x - 373");
    let Block::Text { ref mut text, .. } = result.content[0] else {
        unreachable!()
    };
    *text = text
        .replace("fn.py", "input.txt")
        .replace("price(x)", "f(x)");
    let verified = p.check_read(&result).unwrap().value;
    assert_eq!(verified, Some(1073));
    for bad in [
        r#"{"answer":1074}"#,
        r#"{"answer":1074,"extra":true}"#,
        "{}",
    ] {
        assert!(p.check(&reply(bad), verified).is_err(), "{bad}");
    }
    assert!(p.check(&reply(r#"{"answer":1073}"#), verified).is_ok());
}

#[test]
fn hybrid_composition_adds_only_selected_secondary_tools() {
    let mut cfg = Adaptive::new("legal").unwrap();
    cfg.options.hybrid = true;
    let registry = ToolRegistry::coding(
        WorkspaceRoot::new(".", true).unwrap(),
        &["read".into(), "html_extract".into()],
        false,
    )
    .unwrap();
    let mut analysis = cfg.analyze("Legal review");
    analysis.secondary = vec!["web".into()];
    analysis.capabilities = vec!["html_extract".into(), "web_fetch".into()];
    let plan = cfg
        .compose("Legal review", "mock", 32000, &registry, analysis, vec![])
        .unwrap();
    assert!(plan.steps.contains(&"inspect".to_string()));
    assert!(!plan.defer.contains(&"html_extract".to_string()));
    assert!(
        !registry
            .for_task(&plan.defer)
            .selected_names()
            .contains(&"web_fetch".to_string())
    );
    assert!(
        !plan
            .spec
            .unwrap()
            .required_capabilities
            .contains(&"web_fetch".to_string())
    );
}

#[test]
fn profile_can_only_reduce_explicit_candidate_budget() {
    let raw = r#"{"schema":1,"revision":"test","profiles":{"mock":{"maxCandidates":2}},"workflows":{"legal":{"signals":["legal"],"workflow":"review","tools":["read"],"lessons":[]}}}"#;
    let mut adaptive = Adaptive::parse("auto", raw).unwrap();
    let registry = ToolRegistry::coding(
        WorkspaceRoot::new(".", true).unwrap(),
        &["read".into()],
        false,
    )
    .unwrap();
    for (requested, expected) in [(1, 1), (3, 2)] {
        adaptive.options.candidates = requested;
        assert_eq!(
            adaptive
                .select("legal", "mock", 32000, &registry)
                .unwrap()
                .options
                .candidates,
            expected
        );
    }
}
#[test]
fn telemetry_separates_failure_category_and_repair_effort() {
    let mut stats = semantic::Metrics {
        semantic_verified: Some(true),
        supported: 1,
        total_claims: 1,
        candidates: 2,
        ..Default::default()
    };
    stats.code("NUMERIC_CONTRADICTION");
    stats.finish("completed");
    let data = serde_json::to_value(stats).unwrap();
    assert_eq!(data["failureCategories"], serde_json::json!(["numeric"]));
    assert!(
        data["qualityScore"]
            .as_u64()
            .is_some_and(|v| v < 100 && v >= 90)
    );
}
