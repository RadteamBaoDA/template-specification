# SDD ledger — plan: specification/lightweight-agent/2026-12-19-lightweight-agent-achl-plan.md

[SDD](SDD.md) · [Workspace plan](plan.md) · [Shared context](plan-head.md) · [Approved D-5 in the draft spec](../../../specification/lightweight-agent/2026-12-19-automatic-continuous-harness-learning-design.en.md)

Status: Executing Milestone A (T1–T9 including T3a) inline on branch `feat/lightweight-agent-achl` (from `fa77ce7`). Reference Harness² `6868817` remains read-only.

## Pre-flight & Execution Setup

- Branch: `feat/lightweight-agent-achl` (baseline `fa77ce7`, created in-place to preserve untracked `.superpowers/` and `specification/lightweight-agent/`).
- Scope: Milestone A (T1–T9 including T3a) in `rust-lightweight-agent/`. Auto-commit per completed task on `feat/lightweight-agent-achl`.
- Baseline preflight (verified before T1):
  - `git.exe ls-files src/cli.rs src/harness.rs src/wire.rs Cargo.lock` → all 4 tracked.
  - `hooks` 8/8, `interactions_permissions` 23/23 (`abort_cancels_pending_interaction_cleanly` timed out once under concurrent build load, passed cleanly on isolated rerun in 0.11s), `plan` 6/6, `session_store` 11/11, `skills_instructions` 31/31, `tool_execution` 6/6, `trace_manifest` 1/1 (total 86/86).
  - `code_tools::deferred_tools_activation_and_mcp_http_roundtrip` 1/1.
  - `harness_e2e::harness_level_b_context_breakdown_delegate_agent_and_llm_compaction` 1/1.

### Pre-flight Interface Conflict Scan

| Tasks | Produces vs Consumes | Finding |
|---|---|---|
| T1 → T3, T3a, T8 | `tests/support/achl.rs` (`spawn_agent_fixture`, `RpcFixture`, mock SSE server) | Shared via `#[path = "support/achl.rs"] mod achl_support;` with `#[allow(dead_code)]`. No conflict. |
| T2 → T3..T9 | Closed `#[serde(deny_unknown_fields)]` schema-1 `AssignmentRecord` and `PackageManifest` in `src/achl.rs` | Optional typed sub-fields (`route`, `contract`, `mcpToolSchemas`, `checkEntrypoints`, `contextBudget`) included from T2 so T3a–T9 consume `VerifiedLaunch` monotonically without breaking T2 fixtures. |
| T3 → T5 | ACHL uses `PermissionMode::Ask`, `non_interactive = true`, `lock_permissions = true` | Combined with ACHL capability allowlist checks in `ToolRegistry` & `authorize_tool_call` so approved tools execute without interactive prompts while forbidden/undiscovered/drifted tools are denied. |

Resume at the Superpowers preflight conflict scan before T1. Compare this snapshot against the canonical plan-path entry. Regenerate the local plan and briefs if it changed. Record the scan, rulings, independent reviews, test evidence, exact commits and blocked dependencies here during execution. Use the task brief together with plan-head.md, the decision matrix and the binding SRS. Keep the transcript out of agent training and benchmark inputs.

D-6 update · SPEC-ACHL-001 v1.2 · T3a and T11a add primary local and frontier solver qualification. All 18 tasks remain planned.

## Tasks

- [x] [T1 · Freeze the existing RPC and tool-discovery baseline](task-1-brief.md) — complete (tests: `cargo test --locked --test achl_baseline baseline_visibility -- --nocapture` → exit 0, 1 passed; `default_bytes=9680 default_tool_tokens=1164 scoped_bytes=1387 scoped_tool_tokens=166 defer_bytes_req0=1416 defer_tool_tokens_after=224 miss_deferred=1`)
- [ ] [T2 · Verify a pinned package before startup](task-2-brief.md) — planned
- [ ] [T3 · Restrict launch and command dispatch](task-3-brief.md) — planned
- [ ] [T3a · Bind the selected solver and enforce the provider boundary](task-3a-brief.md) — planned
- [ ] [T4 · Bind the task contract and reviewed workflow](task-4-brief.md) — planned
- [ ] [T5 · Keep tool access stable during MCP refresh](task-5-brief.md) — planned
- [ ] [T6 · Reserve model-specific context before every request](task-6-brief.md) — planned
- [ ] [T7 · Enforce budgets and stop repeated failures](task-7-brief.md) — planned
- [ ] [T8 · Separate terminal state from checked output](task-8-brief.md) — planned
- [ ] [T9 · Expose bounded measurements without exporting state](task-9-brief.md) — planned
- [ ] [T10 · Build five positive and negative fixture pairs](task-10-brief.md) — planned
- [ ] [T11 · Bind the Rust solver to Harness² in a separate fork](task-11-brief.md) — planned
- [ ] [T11a · Qualify primary solvers independently across the five workloads](task-11a-brief.md) — planned
- [ ] [T12 · Verify BE receipt, fencing and lifecycle](task-12-brief.md) — planned
- [ ] [T13 · Reproduce frequent failures offline](task-13-brief.md) — planned
- [ ] [T14 · Qualify an enterprise candidate under D-5](task-14-brief.md) — planned
- [ ] [T15 · Exercise canary, audit and rollback](task-15-brief.md) — planned
- [ ] [T16 · Rehearse and document the isolated release](task-16-brief.md) — planned

## Execution evidence

No product test or benchmark was run in the planning pass.
