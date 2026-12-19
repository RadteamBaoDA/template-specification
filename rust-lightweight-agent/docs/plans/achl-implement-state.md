# ACHL Implementation State Ledger

Tracking reproducible execution evidence by revision for `SPEC-ACHL-001 v1.2` Milestone A (T1–T9 including T3a).
Baseline branch commit: `fa77ce75849728dc0d04408957a44635466a08cf8a5a9f3a85e9d698bb75d470` (`feat/lightweight-agent-achl`).

| UTC | Revision | Task | Target | Status | Policy / Profile | Command | Exit | Pass/Fail/Skip | Evidence / Notes | Reviewer | Rollback Target |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 2026-12-19T07:35Z | `fa77ce7` | Preflight | `rust-lightweight-agent` | green-local | baseline / mock | `cargo test --locked --test hooks --test interactions_permissions --test plan --test session_store --test skills_instructions --test tool_execution --test trace_manifest` | 0 (after isolated rerun) | 86/0/0 | `abort_cancels_pending_interaction_cleanly` timed out once under concurrent build load, passed cleanly on isolated rerun (0.11s). Also `deferred_tools_activation_and_mcp_http_roundtrip` 1/0/0 and `harness_level_b_context_breakdown_delegate_agent_and_llm_compaction` 1/0/0. | self | `fa77ce7` |
| 2026-12-19T07:45Z | `fa77ce7` | T1 | `rust-lightweight-agent` | green-local | baseline / mock-baseline | `cargo test --locked --test achl_baseline baseline_visibility -- --nocapture` | 0 | 1/0/0 | Scripted mock SSE only (no model accuracy claim). Arm1 default: `9680` schema B, `1164` est tool tok, 0 errors. Arm2 `--tools read,ls`: `1387` schema B, `166` est tool tok, 0 errors. Arm3 `--tools read,ls --defer-tools ls`: req0 `1416` schema B (`ls` hidden), after discovery `224` est tool tok, 0 errors. Arm4 miss discovery: `miss_deferred=1`. | self | `fa77ce7` |
