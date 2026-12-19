# Rust Lightweight Agent and Automatic Continuous Harness Learning Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship an opt-in disposable Rust execution profile that improves task completion across local, small and frontier primary solvers through scoped tools, bounded context, checked outputs and offline Harness² learning under D-5.

**Architecture:** A trusted bridge launches one private JSONL child per attempt. The BE pins policy, checks leases, meters usage and accepts immutable outputs. Separate workers aggregate bounded counters, reproduce failures on approved fixtures and qualify immutable releases. A release decision cannot be made by the child.

**Tech Stack:** Rust 2024, Tokio, serde, serde_json, sha2, existing MCP client and test harness, Node for local mock drivers, Linux Python 3.12 for the separate Harness² experiment fork. PostgreSQL and object storage remain platform services.

**Spec:** [SPEC-ACHL-001 v1.2](../../../specification/lightweight-agent/2026-12-19-automatic-continuous-harness-learning-design.en.md) including D-5, D-6 and AC-01..28. Read with [the Harness² comparison](../../../specification/lightweight-agent/2026-12-19-harness2-comparison.en.md) and [SPEC-AGSBX-001](../../../specification/source-code-understanding/2026-12-07-agentic-sandbox-design.en.md).

## Global Constraints

- Baseline workspace `fa77ce7`, Rust sources tracked under `rust-lightweight-agent/`. All client paths and shell commands below are relative to that directory. Run PowerShell `git.exe status -sb` and `git.exe rev-parse --show-toplevel` before editing. Preserve unrelated changes. No changes to reference clones.
- One fresh sandbox per run and per replacement attempt. One optional repair inside the run. No persisted session, user credentials, remote writes, arbitrary plugins, automatic permission escalation or learning DB inside the child.
- Keep existing chat, run, WSS and Code Wiki wire contracts unchanged without opt-in. The strict `src/wire.rs::Init` is a separate protocol. Never add an ACHL variant to its Wiki, Document or Patch enum.
- One immutable workflow and at most one compatible lesson initially. Essential tools visible. Default delegation zero. One bounded overflow recompaction. BE ceilings span replacement attempts, workers, retries and children.
- Only trusted counters and fixed error codes enter learning. No production material or derived content hashes. No real task in the synthetic fixture tree. No hidden answer or score in editing inputs.
- R0/R1 only for automatic release. Missing proof holds. Known failure rejects. No budget means no paid work. Keep rollout disabled until platform sign-off.
- Implement tasks in dependency order. During execution record each failing and passing command, revision and unresolved gate in the implementation ledger. Commit separately only with owner approval. Each checkpoint below is a suggested commit boundary, never blanket approval.

- D-6 treats local inference, OpenAI GPT, Anthropic Claude, Z.ai GLM and DeepSeek as independent primary solver targets. Host policy selects one authorized, revision-bound route. Never send vendor credentials to the sandbox or change model on a retry. Do not assume compatibility from a brand or endpoint name.
- Use the existing BE Chat Completions contract for the private child. Upstream Messages, Responses or other dialects need separately verified gateway handling. A mock route is not live qualification.

## Review Focus

1. A valid manifest followed by a switched symlink or duplicate key must not select different bytes (T2).
2. A project slash command or a second prompt queued while MCP connects must not bypass the private command set (T3).
3. An MCP refresh that reuses a permitted name with a changed schema must stop before invocation (T5).
4. Vietnamese text and large tool declarations may exceed a byte-based token estimate after activation (T6).
5. A lost completion event or stale repair snapshot must never publish an earlier output as the repaired one (T8).

---

## Work breakdown and ownership

| Deliverable | Dependency | Owner and files |
|---|---|---|
| T1 local baseline | None | Client benchmarks and test fixtures. Freeze unmodified behavior. |
| T2–T4 trusted launch | T1 | New `src/achl.rs` owns typed launch data. Extend `src/lib.rs`, `src/cli.rs`, `src/harness.rs` and `src/agent/prompt.rs`. |
| T3a provider binding | T3, before T4 | Client profile validation and proxy fixtures. Confirm provider route without direct vendor access. |
| T5–T7 profile-aware execution | T4 | Existing `src/tools/mod.rs`, `src/harness.rs`, `src/agent/turn.rs` and provider boundaries. No second loop or tool registry. |
| T8–T9 checked run and counters | T7 | Rust private RPC plus a fake host in integration tests. The platform owns storage, public checks, final verdict and learning projection. |
| T10–T11 five-family evaluation | T8–T9 | Approved local fixture catalog and a separate writable experiment fork pinned at Harness² `6868817518876de8fd170c6a8354daca273b6191`. |
| T11a route qualification | T3a, T9, T11 | Test driver and separate per-model evidence. Required before T14. |
| T12–T15 platform acceptance | Contract work can start after T2. Integration requires T9 and T11a. | Contract tests in the client repository. Production BE, worker and UI live in a separate product checkout. Resolve their real module paths before implementation there. |
| T16 release rehearsal | All preceding gates | Client README, architecture and evidence ledger. Production deployment stays a separate approval. |

**Proposed interfaces (author's call).** Reuse the §4 manifest field names exactly. The launcher supplies a trusted read-only assignment file outside the package. It contains schema, opaque binding, expiry, image, profile, policy, contract, allowed catalog entries and expected package digest. Each catalog entry pins relative path, byte length and digest. The package manifest cannot set its own trust anchor. Names below are proposed Rust additions unless explicitly identified as existing. Platform contracts below define test obligations, not claims that the product repository is available here.

### Execution preflight

- [ ] Verify `git.exe ls-files src/cli.rs src/harness.rs src/wire.rs Cargo.lock` returns all four paths. Record the current SHA and any deviations from the comparison.
- [ ] Run `cargo test --locked --test hooks --test interactions_permissions --test plan --test session_store --test skills_instructions --test tool_execution --test trace_manifest`. Compare to the prior 86-test snapshot and record actual totals.
- [ ] Run `cargo test --locked --test code_tools deferred_tools_activation_and_mcp_http_roundtrip` and `cargo test --locked --test harness_e2e harness_level_b_context_breakdown_delegate_agent_and_llm_compaction`. Treat existing failures as a baseline issue before attributing them to ACHL.
- [ ] Start with no live provider or credentials. Use `tests/cli_wss_e2e.rs::spawn_mock_sse_server` as the local pattern. Record mocked results separately from live measurements on each approved model.

## Reference contracts for task handoff

**Test driver.** Launch the operator-provided ACHL_CONTRACT_DRIVER executable directly with no shell. Exchange one UTF-8 JSON object per line. Input has schema 1, unique caseId, operation and synthetic input. Reply has the same schema and caseId, actual disposition, observed counters and reason codes. Keep expected results only in the test runner. Reject duplicate or unknown case IDs, malformed lines, timeouts and unmatched outputs. Never ship this driver in the release image.

**Execution ledger.** The local Superpowers progress.md tracks review and task state. The product implementation ledger at docs/plans/achl-implement-state.md records reproducible evidence by revision. Keep the original spec in scope for each dispatched task. Respect the owner's approval requirement before commits.

## Milestone A — One bounded Rust run

