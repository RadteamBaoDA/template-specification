# SDD ledger — plan: specification/lightweight-agent/2026-12-19-lightweight-agent-achl-plan.md

[SDD](SDD.md) · [Workspace plan](plan.md) · [Shared context](plan-head.md) · [Approved D-5 in the draft spec](../../../specification/lightweight-agent/2026-12-19-automatic-continuous-harness-learning-design.en.md)

Status: Milestones A–D (T1–T16 including T3a and T11a) completed locally on branch `feat/lightweight-agent-achl` (`5f08d74`, cut from `fa77ce7`). Writable fork `.worktrees/harness2-achl-fork` is at `6a489e4` (base `6868817518876de8fd170c6a8354daca273b6191`). Reference Harness² `harness2/` remains read-only and untouched. External Linux/BE/staging release gates remain `blocked` (`0/25` production-eligible cells).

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
- [x] [T2 · Verify a pinned package before startup](task-2-brief.md) — complete (tests: `cargo test --locked --test achl_package package_identity` → exit 0, 1 passed; NTFS junction created & rejected via reparse point check)
- [x] [T3 · Restrict launch and command dispatch](task-3-brief.md) — complete (tests: `cargo test --locked --test achl_rpc restricted_commands` → exit 0, 1 passed; `interactions_permissions` → exit 0, 23 passed)
- [x] [T3a · Bind the selected solver and enforce the provider boundary](task-3a-brief.md) — complete (tests: `cargo test --locked --test achl_provider profile_binding` → exit 0, 1 passed; `provider_resilience` → exit 0, 41 passed; mocked-only, BE proxy mapping deferred to Milestone C)
- [x] [T4 · Bind the task contract and reviewed workflow](task-4-brief.md) — complete (tests: `cargo test --locked --test achl_prompt contract_precedence` → exit 0, 1 passed; `skills_instructions` → exit 0, 31 passed)
- [x] [T5 · Keep tool access stable during MCP refresh](task-5-brief.md) — complete (tests: `cargo test --locked --test code_tools achl_capability_ceiling` → exit 0, 1 passed; `deferred_tools_activation_and_mcp_http_roundtrip` → exit 0, 1 passed)
- [x] [T6 · Reserve model-specific context before every request](task-6-brief.md) — complete (tests: `cargo test --locked --test harness_e2e achl_context_reserve` → exit 0, 1 passed; `harness_level_b_context_breakdown_delegate_agent_and_llm_compaction` → exit 0, 1 passed)
- [x] [T7 · Enforce budgets and stop repeated failures](task-7-brief.md) — complete (tests: `cargo test --locked --test tool_execution achl_budget_stop` → exit 0, 1 passed; `harness_e2e achl_budget_stop` → exit 0, 1 passed; `hooks` → exit 0, 8 passed)
- [x] [T8 · Separate terminal state from checked output](task-8-brief.md) — complete (tests: `cargo test --locked --test achl_rpc checked_terminal` → exit 0, 1 passed; `restricted_commands` → exit 0, 1 passed)
- [x] [T9 · Expose bounded measurements without exporting state](task-9-brief.md) — complete (tests: `cargo test --locked --test achl_projection projection_boundary` → exit 0, 1 passed; `achl_rpc` → exit 0, 2 passed)
- [x] [T10 · Build five positive and negative fixture pairs](task-10-brief.md) — complete (`d18182a`, hardened `2873115`/`6e3b44e`; `node --test benchmarks/achl/checks.test.mjs` → exit 0, 10/0/0)
- [x] [T11 · Bind the Rust solver to Harness² in a separate fork](task-11-brief.md) — complete locally, Linux/Docker gate open (fork `e9b19f2` → `9592dba` → `6a489e4`; `python -m unittest discover -s tests -p test_rust_agent.py -v` → exit 0, 9/0/0; open: Linux `harness2-demo --k 2` & Docker WorkBuddy)
- [x] [T11a · Qualify primary solvers independently across the five workloads](task-11a-brief.md) — complete locally, live BE gate open (`9856935`, hardened `2873115`; `routes.test.mjs` → exit 0, 3/0/0, 32 cases mock-only)
- [x] [T12 · Verify BE receipt, fencing and lifecycle](task-12-brief.md) — complete locally, staging BE/worker gate open (`7334747`, raw-input `13597e3`/`2a28d18`; `achl_lifecycle` → exit 0, 2/0/0, 16 raw-input cases)
- [x] [T13 · Reproduce frequent failures offline](task-13-brief.md) — complete locally, staging scheduler gate open (`a3cef5c`, raw-input `13597e3`/`2a28d18`; `study.test.mjs` → exit 0, 2/0/0, 16 raw-input cases)
- [x] [T14 · Qualify an enterprise candidate under D-5](task-14-brief.md) — complete locally, staging evaluator gate open (`174996b`, raw-input `13597e3`/`2a28d18`; `qualification.test.mjs` → exit 0, 3/0/0, 20 raw-input cases + 10k cluster bootstrap)
- [x] [T15 · Exercise canary, audit and rollback](task-15-brief.md) — complete locally, staging FE/BE canary & rollback gate open (`5dee2ea`, raw-input `13597e3`/`2a28d18`; `rollout.test.mjs` → exit 0, 2/0/0, 17 raw-input cases)
- [x] [T16 · Rehearse and document the isolated release](task-16-brief.md) — complete locally, external release gates `blocked` (`28e235f` + local test fix `5f08d74`; `cargo fmt --all -- --check` exit 0, `cargo build --release --locked` exit 0, `cargo test --locked` exit 0 **492/0/1** incl. `pilot::isolated_pilot` staging-ignored, 5 Node suites **20/0/0**, fork Python **9/0/0**; `0/25` production-eligible cells)

## Execution evidence

- Milestone A (T1–T9 including T3a) completed on branch `feat/lightweight-agent-achl` (cut from `fa77ce7`).
- Commits: `b3a9032` (T1), `3968e3c` (T2; `tests/achl_package.rs` swept in user commit `f3bc3bf`), `67f5bfe` (T3), `13a25d5` (T3a), `036badb` (T4), `f5aed29` (T5), `ecf8c11` (T6), `851b641` (T7), `6101601` (T8), `a45ec75` (T9), `3db92e6` (rustfmt), plus review fix pass commit.
- `cargo fmt --all -- --check`: exit 0.
- `cargo test --locked --lib`: 31/31 passed.
- ACHL suites: `achl_baseline` 1/1, `achl_package` 1/1, `achl_projection` 1/1, `achl_prompt` 1/1, `achl_provider` 1/1, `achl_rpc` 2/2, `achl_review_fixes` 11/11 (18/18 passed).
- Core regression suites: `code_tools` 24/24, `event_stream` 7/7, `harness_e2e` 45/45, `hooks` 8/8, `interactions_permissions` 23/23, `plan` 6/6, `provider_resilience` 41/41, `session_store` 11/11, `skills_instructions` 31/31, `tool_execution` 7/7, `tool_parity` 60/60, `trace_manifest` 1/1, `turn_loop` 11/11, `web_fetch` 7/7, `wire` 6/6, `background_shell` 6/6 (plus `mcp_parity`, `message_types`, `net_proxy_keepalive`, `pilot`, `tool_loop_unit` all exit 0 before fix pass).
- `cli_wss_e2e`: 57/59 passed — 2 Windows `bash`/`env` environment failures unrelated to ACHL (`wss_does_not_spawn_mcp_before_auth`, `wss_client_workspaces_and_wrapper_apply_per_client`).
- Fresh-context code review (`3f8f540a`, `Model: "pro"`): initial verdict **Blocked** (2 Critical, 9 Important, 14 Minor).
- Milestone A round-2 fix pass (`8801e51`, `9bbf90d`), final review (`197f2127` — **Ready to proceed**), and I6 regression test (`df2ef75`, `achl_review_fixes` 16/16).
- Milestone B commits: `d18182a` (T10), fork `e9b19f2` (T11), `9856935` (T11a), ledger `a807d99`; review `6bb9bfe8` + fix pass `2873115` / fork `9592dba` (`19621f7`); re-review `bec92178` + fix pass `6e3b44e` / fork `6a489e4` (`1dea017`).
- Milestone C commits: `7334747` (T12), `a3cef5c` (T13), `174996b` (T14), `5dee2ea` (T15), ledger `8a4e44f`; review `c963a337` + raw-input overhaul `13597e3` (`90d2df1`); re-review `c9fba75a` + edge-case fix pass `2a28d18` (`aee90b3`).
- Milestone D & local test fixes: `28e235f` (T16 docs, readiness matrix, emergency switch & recovery rehearsal in `rust-lightweight-agent/docs/plans/achl-implement-state.md`) and `5f08d74` (fixed `tests/achl_review_fixes.rs` `i8` `+1s`→`+2s` TTL rollover flake and Windows `tests/cli_wss_e2e.rs` helpers; fresh `cargo test --locked` exit 0, **492/0/1**, 5 Node suites **20/0/0**, fork Python **9/0/0**).

## Rulings

- Ruling (initial round 1, superseded below): Kept `canonical_schema_sha256` hashing `input_schema` only (not `description`) per T5 catalog contract, plus live `force_refresh_tools` before ACHL MCP dispatch — why: matches existing T5 test fixtures and stops silent schema drift without `tools/list_changed`.
- Ruling (owner decision Q-I9 Option A, implemented in `8801e51`): `canonical_mcp_tool_sha256` hashes both `description` and `inputSchema`, superseding the round-1 input-schema-only ruling so description-only tampering also fails closed.

## Review Fix Pass

- Final: fixed C1 (`fit_achl_request` syncs `metadata["sections"]`, `estimate_achl_request_tokens` counts wire-rendered system message without double-counting) — `c1_fit_achl_request_syncs_metadata_sections_and_no_double_count` RED→GREEN, suite 162+/162+.
- Final: fixed C2 (`attach_mcp` probes before commit, `check_achl_required_capabilities` runs unconditionally in `Harness::prompt`/`stream`/RPC `Prompt`, `attach_ready` propagates error) — `c2_missing_required_mcp_fails_before_provider_call` RED→GREEN.
- Final: fixed I1 (`VerifiedLaunch::effective_tool_call_limit` takes min of manifest and assignment limits) — `i1_i2_assignment_max_tool_calls_and_repairs_cap_enforced` RED→GREEN.
- Final: fixed I2 (`max_prompts = 1 + min(repairs, 1)` enforced in `Harness::prompt`) — `i2_repairs_zero_blocks_second_prompt` RED→GREEN.
- Final: fixed I3 (ACHL `promptId` stamped on `agent_end`/`turn_error`, panic emits `turn_error`, `FakeTrustedBridge` tightened) — `i3_achl_agent_end_carries_prompt_id` RED→GREEN.
- Final: fixed I4 (`MAX_JSON_DEPTH=128` in `DupKeyScanner`, `O_NOFOLLOW` on Unix + open-handle metadata check in `read_regular_bounded`) — `i4_dup_key_scanner_rejects_deep_nesting_without_stack_overflow` RED→GREEN.
- Final: fixed I5 (`usageIncomplete` flag in `normalize_openai_usage`, error marks `usage_known=false`) — `i5_missing_token_fields_mark_usage_unknown` RED→GREEN.
- Final: fixed I6 (reject unpinned `mcp__*` in `AchlToolPolicy::new`, live `force_refresh_tools` before MCP dispatch) — `i6_unpinned_mcp_tool_rejected_in_policy` RED→GREEN.
- Final: fixed I7 (default `ContextBudgetConfig`, calibrated `context_breakdown`, skip overflow resend when unchanged) — `i7_overflow_does_not_resend_unchanged_body` RED→GREEN.
- Final: fixed I8 (TTL deadline sleep canceler task, `achl_terminate_triggered` ends loop across parallel batches) — `i8_deadline_cancels_in_flight_and_parallel_terminate_stops_loop` RED→GREEN.
- Final: fixed I9 (strict flag allowlist, proxy/key env bans, disabled `ProxyConfig::default()`, `clear_builtin_tools()` for MCP-only packages) — `i9_strict_flag_allowlist_and_proxy_env_blocked` RED→GREEN.

## Deferred Minors

- Final: minor (deferred): M1 — `route.optional_params`, `reported_revision`, `gateway_deployment`, `region`, `provider_managed_fields` unused after validation; `route.proxy_url` not validated for scheme/host.
- Final: minor (deferred): M2 — `load_launch` does not verify `assignment.contract.family == assignment.family`.
- Final: minor (deferred): M3 — `trusted_named_sections` appends `CatalogKind::Reference` entries without checking optional `profile`/`language`.
- Final: minor (deferred): M4 — `validate_relative_path` does not reject NTFS ADS colons, trailing dots/spaces, or Windows reserved names (`CON`, `NUL`).
- Final: minor (deferred): M5 — `FORBIDDEN_ACHL_TOOLS` omits `web_fetch`.
- Final: minor (deferred): M6 — Defense-in-depth for direct library callers constructing `HarnessConfig` with `achl = Some(...)` (still reads `~/.agent` unless caller clears flags; `steering()` not short-circuited; `shell_output_dir` still created; `before_tool_call` decrements credit before `!allowed || is_shell`).
- Final: minor (deferred): M7 — `force_refresh_tools` sits inside `refresh_changed_tools`'s doc comment in `src/mcp_client.rs`.
- Final: minor (deferred): M8 — `strip_frontmatter_body` strips from leading `---\n` to any later `\n---`, even a horizontal rule.
- Final: minor (deferred): M9 — `wait_mcp_ready` returns `McpWait::Aborted` without dropping/aborting `pending`.
- Final: minor (deferred): M10 — `verify_no_undeclared_or_links` skips empty undeclared subdirectories.
- Final: minor (deferred): M11 — `estimate_achl_text_tokens` weights non-ASCII char at 2 tokens; Step B `<examples>` is unreachable from `trusted_named_sections`.
- Final: minor (deferred): M12 — `invalid_calls_count` conflates policy denials, budget exhaustion, deadline cancellation, and I/O errors with invalid tool calls.
- Final: minor (deferred): M13 — `AchlToolPolicy::resolve_check_entrypoint` has no runtime caller in `src/`.
- Final: minor (deferred): M14 — Overflow retry does not reserve a second turn credit or track retry count separately in `AchlRunMetrics`.
