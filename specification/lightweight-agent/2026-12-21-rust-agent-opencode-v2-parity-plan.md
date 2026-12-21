# Rust Lightweight Agent and OpenCode v2 Behavioral Parity Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Match or exceed pinned OpenCode v2 on every measured runtime dimension while preserving Rust's authorization boundaries, cost limits and business verification.

**Architecture:** Drive two isolated processes with one deterministic provider and compare observable outcomes against frozen fixtures. Extend the Rust turn loop, registry, session store and skill runtime in place. Keep measurement outside the shipped binary.

**Tech Stack:** Rust, Tokio, Cargo integration tests, Python standard library, Docker, pinned OpenCode CLI/server.

**Spec:** [Agentic sandbox design](../agentic-sandbox/2026-12-07-agentic-sandbox-design.en.md) D-16, D-20 and FR-IMG-02 define the reference and image boundary. [ACHL design](2026-12-19-automatic-continuous-harness-learning-design.en.md) D-5 and D-6 constrain evaluation. The owner's parity request defines this standalone extension. The scoring rules and new opt-ins below are proposed engineering decisions (author's call).

| Field | Value |
|---|---|
| Document ID | PLAN-RLA-OCV2-001 |
| Version / Date | 1.0 / 2026-12-21 |
| Audience / Language | Rust runtime and evaluation engineers / English |
| Status / Change note | Draft for owner review / Initial standalone plan |

## Global Constraints

- Freeze Rust control `7bdbb15f73a348f4ca182d92ba240f2f894cbe2bddb491f430f67fd2088974bd` and [OpenCode v2.4.5](https://github.com/anomalyco/opencode/tree/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src). Verify checkout SHA and built executable version, record binary SHA-256. Reject the local v1.18.27 binary. Work only under `rust-lightweight-agent/` during implementation. Leave reference clones, existing plans, sandbox image and sample app unchanged.
- No sample E2E, external model calls, official benchmark, central learning, new privileged broker or relaxation of restricted modes. Keep inline delegation as default, depth one, no recursive children. Preserve existing session and wire readers. Require explicit opt-in for background jobs and remote skills.
- [Harness²](https://github.com/google-research/harness2/tree/6868817518876de8fd170c6a8354daca273b6191) uses v1.14.18 in `harness2/config.py` and `substrate/opencode.py`. Its task recursion in `core/recursion.py` and Rust answer repair are separate experiments. Never count one as the other or silently substitute v2 into official runs.
- Reuse passing behavior. If a proposed fix already passes its complete regression test on control, retain the test and skip that production change. Commit instructions apply only during authorized implementation.

## Review Focus

1. A child requesting write, deferred MCP or an ungranted skill under a read-only parent receives none of them (T3).
2. Two children compete for the last budget unit while a provider retry is pending (T4).
3. A truncated tool stream or cancellation crosses a mutation boundary (T5).
4. The host dies after a side effect and before persisting the result (T7).
5. A remote skill changes bytes under an unchanged name, or a generated workbook changes after validation (T10, T11).

## Baseline and source map

The control passed 314 tests across the ten suites in T13 with Docker and mock contract driver configured. Seed 713, k=2, five scripted business tasks per mode gave 5/5 for both baseline and adaptive in each mode. All ten selections kept the base. `benchmarks/adaptive/study.py` uses scripted proposals and a fixed selector. These observations supply regression fixtures only. Neither binary has a paired score yet.

| Rust observation at control | Pinned OpenCode source to inspect | Work |
|---|---|---|
| `src/harness.rs` 2889–3055 awaits fresh children and reconstructs their registry. Session totals and adaptive spending take different paths. | [Subagent](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/tool/plugin/subagent.ts), [jobs](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/session/subagent-job.ts) | T3–4, T8 |
| `src/agent/turn.rs` 98–164 waits for the message. `src/agent/tools.rs` 186–266 serializes mixed batches. Repeated failures accumulate in `src/harness.rs`. | [Step](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/session/runner/step.ts), [runner](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/session/runner/llm.ts), [retry](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/session/runner/retry.ts) | T5–6 |
| `src/session.rs` persists checkpoints. Checkpoints alone cannot establish whether a side effect completed. | [Coordinator](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/session/run-coordinator.ts), [restart](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/session/execution/restart.ts), [compaction](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/session/compaction.ts) | T6–8 |
| `src/skills/compatibility.rs` maps aliases. `src/adaptive/skill_selection.rs` supplies hints. The wrapper refuses skill workers. | [Skill permissions](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/tool/plugin/skill.ts), [MCP skills](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/plugin/mcp-skill.ts) | T9–10 |
| `src/harness.rs` 2591 records writes. `src/verification/semantic.rs` 125–146 restricts binary evidence. Parallel candidates at 3995–4006 apply to repair. | [Execution](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/session/execution.ts) for runtime lifecycle only. Rust evidence quality has its own gate. | T11–13 |

## Frozen scorecard

Each semicolon-separated case below is an independent binary oracle, numbered 1–4 from left to right. Freeze the 24 cases, weights, timeouts, normalizer and fixture hashes before observing scores. No credit for emitting a tool name without the required effect.

| Prefix | Weight | Ordered observable pass conditions |
|---|---:|---|
| A agentic execution | 20 | delegated read returns fixture value 42 in isolated history; parent can finish an independent read while child waits; follow-up to same child remembers 42; cancelling root leaves zero running children |
| T tools and MCP | 20 | two independent reads overlap at a latch; read after edit sees new bytes; invalid arguments cause zero side effects; MCP disconnect yields one terminal error and next call succeeds |
| L loop | 15 | steering precedes next model request; queued follow-up runs once after completion; transient 429 then success produces one final answer; exhausted steps stop further tool calls |
| R recovery | 15 | restart restores prior answer; interrupted append never duplicates bytes; compaction retains open call ID and its result; competing writers cannot corrupt a session |
| S skills | 15 | local skill loads its reference on demand; template produces expected bytes; permitted script writes validated fixture; changed remote resource invalidates cached content |
| H task harness | 15 | plan executes two dependent steps in order; failed validation triggers corrected output; context pressure preserves final deliverable; independent subtasks combine into one matching artifact |

For each binary and dimension, points = weight × number of cases passing all three repeats / 4. Run seeds 713, 714, 715 in alternating binary order on fresh workspaces. Use identical input bytes, scripted responses, logical grants, model context, max 12 model requests, 24 calls and 60 seconds per case per process. Special fixtures may lower limits equally. Use event latches for overlap. Preserve causal ordering, arguments, counts, hashes and terminal states. Normalize only IDs, paths, timestamps and equivalent tool names. Disable unsolicited network access and real credentials.

**Pass** requires 72 valid observations per binary, Rust total ≥ v2 total, each dimension ≥ v2 and every case passed by v2 also passed by Rust. Require zero regressions against the frozen Rust control and all local safety gates below. A demonstrated unsupported feature incurs zero with a trace. Missing adapters, invalid setup, lost traces, mismatched inputs or runner faults make the result INCOMPLETE. Never drop cases or rescale weights. Publish failures even when both agents fail. This measures deterministic runtime behavior only. A future claim about model quality requires a separately approved paired live study.

## File ownership and execution

Run commands from `rust-lightweight-agent/`. T1–2 own the external evaluation harness. T3–8 own runtime behavior. T9–11 own skills and artifact trust. T12–13 own compatibility and release evidence. Execute in order, rerunning affected paired cases after each green test. In every Rust task add the named integration test to the listed suite. Use real public entry points with existing scripted providers and temporary directories. The assertions below describe fixture observations, not extra production APIs. A zero-test filter, skipped prerequisite or compilation error is never a passing proof.

Use `python -B benchmarks/parity/run.py --rust "$env:RLA_CONTROL" --opencode "$env:OC_V2" --out "$env:TEMP/parity-control"` for T2. Set both environment variables to absolute paths of the verified binaries. T2 must also support `--cases A1,A2` for focused reruns and `--control <directory>` to include the immutable baseline in the release gate. Use a fresh output directory each time. A completed baseline may be FAIL. INCOMPLETE blocks development claims.

Map failed cases to owners before editing production code. A1 belongs to T3, A2–A4 to T8, T1–T3 in the scorecard to task 5, T4 in the scorecard to task 10, L1–L4 to task 6, R1–R4 to task 7, S1–S3 to task 9, S4 to task 10 and H1–H4 to task 12. Keep tests for already passing cases.

### Task 1 — Freeze the scorer and fixtures

**Files:** Create `benchmarks/parity/{cases.json,score.py,test_score.py}`.

**Interfaces:** `score.py` exports `score(rows: list[dict], cases: list[dict]) -> dict`. Key each row by binary, case and seed, recording status, input digest, trace digest and failure reason. Return status, per-case losses, dimension totals and total.

- [ ] **RED** Add `test_missing_or_swapped` as a unittest method with these assertions.

```python
self.assertEqual(missing['status'], 'INCOMPLETE')
self.assertEqual(swapped['status'], 'FAIL')
self.assertEqual(perfect['total'], 100)
```

- [ ] Run `python -B -m unittest discover -s benchmarks/parity -p test_score.py -v`. Expected failure before the change if missing row and equal-score case swap are accepted.
- [ ] **Implement** Define all 24 cases with setup, exact input, script, expected trace predicates, file hashes and limits. Reject duplicates, unexpected keys and unequal manifests. Compare case sets before totals.
- [ ] **GREEN** Repeat the RED command. Require `test_missing_or_swapped` to execute and pass with zero failures.
- [ ] Stage only this task's files and commit with `git commit -m "test: freeze paired runtime scorecard"`.

### Task 2 — Capture control and reference traces

**Files:** Create `benchmarks/parity/{run.py,provider.py,adapters.py,test_run.py}`.

**Interfaces:** `provider.py` exposes `serve(case: dict, seed: int) -> contextlib.AbstractContextManager[str]`. `adapters.py` exposes `run_case(binary: pathlib.Path, case: dict, endpoint: str) -> dict`. `run.py` consumes T1 and writes JSONL plus a JSON scorecard.

- [ ] **RED** Add `test_replay_integrity` as a unittest method with these assertions.

```python
self.assertEqual(wrong_version['status'], 'INCOMPLETE')
self.assertEqual(no_effect['status'], 'FAIL')
self.assertEqual(replay['external_requests'], 0)
```

- [ ] Run `python -B -m unittest discover -s benchmarks/parity -p test_run.py -v`. Expected failure before the change if wrong binary or an event without its file effect gets credit.
- [ ] **Implement** Launch the pinned v2 server and Rust CLI in separate temporary homes with loopback-only scripted streaming provider and MCP fixture. Translate logical actions to advertised schemas, never synthesize missing capabilities. Record provider requests, native events, process exits and disk effects. Stop process trees on timeout. Redact secrets before persistence. Build control from a detached checkout and capture all three seeds before changing Rust.
- [ ] **GREEN** Repeat the RED command. Require `test_replay_integrity` to execute and pass with zero failures. Run the full control command above and archive both manifests, raw redacted traces and scorecard.
- [ ] Stage only this task's files and commit with `git commit -m "test: record pinned OpenCode and Rust control traces"`.

### Task 3 — Constrain delegated tools and skills

**Files:** Modify `src/harness.rs` and `src/tools/mod.rs`. Test `tests/harness_e2e.rs`.

**Interfaces:** `src/tools/mod.rs` defines `fn child_grants(parent: &std::collections::BTreeSet<String>, requested: &std::collections::BTreeSet<String>) -> std::collections::BTreeSet<String>` over canonical operation IDs.

- [ ] **RED** Add `child_never_expands_grants` as a top-level test with these assertions.

```rust
assert_eq!(allowed, ["read"]);
assert_eq!(denied_effects, 0);
assert_eq!(visible_skills, ["approved"]);
```

- [ ] Run `cargo test --locked --all-features --test harness_e2e child_never_expands_grants -- --exact`. Expected failure before the change if a child with default tools exceeds the parent or loses its approved catalog.
- [ ] **Implement** Intersect effective parent grants, requested profile and host policy before registry construction. Apply the same check on deferred discovery, MCP invocation, aliases and script dispatch. Propagate only approved skill metadata and root scope. Explicit empty grants stay empty. Deny nested delegation.
- [ ] **GREEN** Repeat the RED command. Require `child_never_expands_grants` to execute and pass with zero failures.
- [ ] Stage only this task's files and commit with `git commit -m "fix: enforce inherited delegation grants"`.

### Task 4 — Account for concurrent spend

**Files:** Modify `src/adaptive/metrics.rs`, `src/harness.rs` and `src/provider.rs`. Test `tests/business.rs`.

**Interfaces:** `src/adaptive/metrics.rs` defines `fn reserve(remaining: &mut u64, upper: u64) -> Result<(), String>` using checked subtraction under the existing run synchronization boundary. Use integer microdollars for reservations.

- [ ] **RED** Add `one_budget_across_children` as a top-level test with these assertions.

```rust
assert_eq!(successful_reservations, 1);
assert_eq!(unfunded_retries, 0);
assert_eq!(parent_charged_micros, 7);
```

- [ ] Run `cargo test --locked --all-features --test business one_budget_across_children -- --exact`. Expected failure before the change if two concurrent requests both consume the final ten microdollars.
- [ ] **Implement** Reserve ten for each competing call against a shared ten-unit cap. Settle actual seven once by attempt ID and release three. Include parent, children, analysis, repair and retries. Reserve before dispatch, reject unknown upper bounds under hard caps and retain uncertain spend after disconnect. Keep uncapped behavior compatible.
- [ ] **GREEN** Repeat the RED command. Require `one_budget_across_children` to execute and pass with zero failures.
- [ ] Stage only this task's files and commit with `git commit -m "fix: share run budget across provider attempts"`.

### Task 5 — Schedule safe tool batches

**Files:** Modify `src/agent/tools.rs` and `src/agent/turn.rs`. Test `tests/tool_execution.rs`.

**Interfaces:** `src/agent/tools.rs` defines `fn batch_ranges(parallel_safe: &[bool]) -> Vec<std::ops::Range<usize>>` returning consecutive read groups and singleton barriers.

- [ ] **RED** Add `mixed_batch_barriers` as a top-level test with these assertions.

```rust
assert_eq!(peak_reads, 2);
assert_eq!(observed, ["old", "old", "new"]);
assert_eq!(truncated_writes + cancelled_writes, 0);
```

- [ ] Run `cargo test --locked --all-features --test tool_execution mixed_batch_barriers -- --exact`. Expected failure before the change if a write serializes the preceding independent reads.
- [ ] **Implement** Group two reads, write, read. Bound concurrency using existing limits, preserve result order, treat hooks with effects, shell and unknown MCP calls as barriers. Recheck cancellation before each barrier. Publish start and terminal events once per accepted call. Never execute partial arguments or replay a completed write on stream retry.
- [ ] **GREEN** Repeat the RED command. Require `mixed_batch_barriers` to execute and pass with zero failures.
- [ ] Stage only this task's files and commit with `git commit -m "perf: schedule reads around mutation barriers"`.

### Task 6 — Bound recovery and order turn input

**Files:** Modify `src/harness.rs`, `src/agent/turn.rs` and `src/provider.rs`. Test `tests/turn_loop.rs`.

**Interfaces:** `src/agent/turn.rs` defines `fn failure_streak(previous: Option<(&str, usize)>, current: Option<&str>) -> usize` keyed by canonical tool, normalized arguments and error class.

- [ ] **RED** Add `streak_and_steering_order` as a top-level test with these assertions.

```rust
assert_eq!(streaks, [1, 2, 0, 1, 1]);
assert_eq!(inputs, ["steer", "finish", "followup"]);
assert_eq!(writes_after_retry, 1);
```

- [ ] Run `cargo test --locked --all-features --test turn_loop streak_and_steering_order -- --exact`. Expected failure before the change if unrelated failures consume the same streak.
- [ ] **Implement** Use failure A, A, success, A, B. Keep the configured hard turn cap and retry limits. Stop identical failures at the existing threshold. Exercise one 429, permanent 4xx, compaction with an open tool pair and cancellation during backoff. Drain steering at safe boundaries and follow-ups after the final answer.
- [ ] **GREEN** Repeat the RED command. Require `streak_and_steering_order` to execute and pass with zero failures.
- [ ] Stage only this task's files and commit with `git commit -m "fix: separate failure streaks from hard turn limits"`.

### Task 7 — Recover sessions without replaying side effects

**Files:** Modify `src/session.rs`, `src/harness.rs` and `src/wss_stream.rs`. Test `tests/session_store.rs`.

**Interfaces:** `src/session.rs` defines `enum Recovery { Dispatch, Reuse, Reconcile }` and `fn recovery(intent: bool, result: bool) -> Recovery`. Key entries by session, turn and call ID with argument digest.

- [ ] **RED** Add `restart_after_append` as a top-level test with these assertions.

```rust
assert_eq!(file_bytes, b"once");
assert_eq!(automatic_redispatches, 0);
assert_eq!(concurrent_owners, 1);
```

- [ ] Run `cargo test --locked --all-features --test session_store restart_after_append -- --exact`. Expected failure before the change if the host cannot distinguish a pending append from a new call.
- [ ] **Implement** Acquire a process-safe session lock. Persist intent before dispatch and result before acknowledgment via the atomic store. Reuse recorded results, surface uncertain intents for reconciliation and reject conflicting IDs. Kill process before and after result persistence. Replay unacknowledged inbox IDs once, preserve call pairs during compaction and read legacy checkpoints with empty optional fields. Back up before first new-format write.
- [ ] **GREEN** Repeat the RED command. Require `restart_after_append` to execute and pass with zero failures.
- [ ] Stage only this task's files and commit with `git commit -m "fix: recover durable tool and inbox state"`.

### Task 8 — Support resumable background children

**Files:** Create `src/agent/jobs.rs`. Modify `src/agent/mod.rs`, `src/harness.rs`, `src/cli.rs` and `src/session.rs`. Test `tests/harness_e2e.rs`.

**Interfaces:** `src/agent/jobs.rs` defines `enum JobState { Queued, Running, Completed, Cancelled, Interrupted }` and `fn transition(from: JobState, to: JobState) -> Result<JobState, String>`. Reuse T3, T4 and T7.

- [ ] **RED** Add `child_resume_and_cancel` as a top-level test with these assertions.

```rust
assert_eq!(parent_reads_while_blocked, 1);
assert_eq!(remembered, "42");
assert_eq!((completion_deliveries, active_after_cancel), (1, 0));
```

- [ ] Run `cargo test --locked --all-features --test harness_e2e child_resume_and_cancel -- --exact`. Expected failure before the change if inline delegation blocks independent parent work.
- [ ] **Implement** Add opt-in `--background-agents` outside restricted modes. Return a session-scoped ID immediately, retain private history, allow follow-up by owned ID and deliver one completion per job through the durable inbox. Limit active children to two, serialize mutable workspace access and cancel descendants on root stop. On restart mark running jobs interrupted, require explicit resume and recheck grants. Test foreign IDs and default inline behavior.
- [ ] **GREEN** Repeat the RED command. Require `child_resume_and_cancel` to execute and pass with zero failures.
- [ ] Stage only this task's files and commit with `git commit -m "feat: support bounded resumable child jobs"`.

### Task 9 — Authorize local skills and preflight scripts

**Files:** Modify `src/agent/skills.rs`, `src/skills/{discovery,resolver,dependencies,executor,compatibility}.rs` and `src/adaptive/skill_selection.rs`. Test `tests/skill_runtime.rs`.

**Interfaces:** `src/skills/resolver.rs` defines `fn authorize_resource(root: &std::path::Path, relative: &std::path::Path, approved: bool) -> Result<std::path::PathBuf, String>`.

- [ ] **RED** Add `skill_resource_policy` as a top-level test with these assertions.

```rust
assert_eq!(template_bytes, b"Hello 42");
assert_eq!(denied_reads + denied_processes, 0);
assert_eq!(missing, ["vendor-runtime"]);
```

- [ ] Run `cargo test --locked --all-features --test skill_runtime skill_resource_policy -- --exact`. Expected failure before the change if discovery alone permits a resource or an unsupported dependency is reported ready.
- [ ] **Implement** Recognize approved project `.opencode/skills` alongside current roots. Keep stable precedence and reject ambiguous identities. Separate list, load, file and execute grants. Use existing containment checks at open time. Test traversal, symlinks, stale templates and duplicate names. Resolve references lazily and probe declared runtimes inside the pinned worker without auto-install. Report unsupported proprietary services explicitly. Selection hints cannot grant access.
- [ ] **GREEN** Repeat the RED command. Require `skill_resource_policy` to execute and pass with zero failures.
- [ ] Stage only this task's files and commit with `git commit -m "fix: enforce local skill resource policy"`.

### Task 10 — Load trusted remote skill resources lazily

**Files:** Modify `src/mcp_client.rs`, `src/skills/{manifest,resources,runtime}.rs` and `src/cli.rs`. Test `tests/mcp_parity.rs`.

**Interfaces:** `src/skills/resources.rs` defines `fn verify_resource(bytes: &[u8], expected_size: u64, expected_sha256: &str) -> Result<(), String>`. Apply T9 before reads.

- [ ] **RED** Add `remote_skill_changed_digest` as a top-level test with these assertions.

```rust
assert_eq!(fetches_before_load, 0);
assert_eq!(loaded_versions, ["v1", "v2"]);
assert_eq!(bad_digest_reads + remote_script_runs, 0);
```

- [ ] Run `cargo test --locked --all-features --test mcp_parity remote_skill_changed_digest -- --exact`. Expected failure before the change if cached content survives manifest replacement.
- [ ] **Implement** Add repeatable `--trusted-skill-server <configured-id>` with empty default. Namespace by server and skill. Fetch only selected resources, enforce existing size limits while reading, verify length and SHA-256 before use and invalidate on manifest change or disconnect. Reject malformed entries and collisions. Treat remote content as data. Deny remote script execution and honor MCP-off and restricted modes.
- [ ] Exercise a disconnected server with one in-flight call. Assert `assert_eq!((terminal_errors, successful_next_calls), (1, 1));` in a second top-level test named `mcp_reconnect_once`. Run `cargo test --locked --all-features --test mcp_parity mcp_reconnect_once -- --exact`. If red, clear failed requests before reconnecting and never retry a mutation automatically. Repeat until one test passes.
- [ ] **GREEN** Repeat the RED command. Require `remote_skill_changed_digest` to execute and pass with zero failures.
- [ ] Stage only this task's files and commit with `git commit -m "feat: verify opt-in MCP skill resources"`.

### Task 11 — Bind business verification to generated files

**Files:** Modify `src/skills/validation.rs`, `src/harness.rs`, `src/verification/{evidence,semantic}.rs`. Test `tests/business.rs`.

**Interfaces:** `src/verification/evidence.rs` defines `fn receipt_matches(bytes: &[u8], sha256: &str, length: u64) -> bool` for host-validated artifacts.

- [ ] **RED** Add `office_output_requires_current_evidence` as a top-level test with these assertions.

```rust
assert!(validated_workbook_accepted);
assert!(!tampered_workbook_accepted);
assert!(!unsupported_claim_accepted);
```

- [ ] Run `cargo test --locked --all-features --test business office_output_requires_current_evidence -- --exact`. Expected failure before the change if a valid generated workbook lacks usable provenance.
- [ ] **Implement** Record path, run ID, digest, length, validator and extraction coverage after successful script validation. Reopen through workspace policy and rehash at finalization. Test an XLSX over 16 KiB, replacement under the same name and an uncovered formula claim. Keep text limits and require independent cell or page evidence for conclusions. Missing extraction yields unverified.
- [ ] **GREEN** Repeat the RED command. Require `office_output_requires_current_evidence` to execute and pass with zero failures.
- [ ] Stage only this task's files and commit with `git commit -m "fix: bind office evidence to validated bytes"`.

### Task 12 — Check task orchestration and restricted profiles

**Files:** Modify `benchmarks/adaptive/run.py` and `src/adaptive/options.rs`. Extend `src/harness.rs` only for failing H cases. Test `tests/business.rs`.

**Interfaces:** `benchmarks/adaptive/run.py` defines `def role_args(options: argparse.Namespace) -> list[str]` forwarding only recognized Rust CLI role options. Use T2 traces and T11 receipts.

- [ ] **RED** Add `harness_preserves_restrictions` as a top-level test with these assertions.

```rust
assert_eq!(combined_artifact, b"42");
assert_eq!(loser_writes, 0);
assert_eq!(restricted_worker_starts + restricted_mcp_calls, 0);
```

- [ ] Run `cargo test --locked --all-features --test business harness_preserves_restrictions -- --exact`. Expected failure before the change if an unsupported role silently falls back or a restricted operation starts.
- [ ] **Implement** Wire the existing planner and isolated repair candidates to H1–H4 fixtures. Combine 19 and 23, reject the first invalid output and commit only the verified winner. Assert strict model selection fails closed without a provider. Exercise command-wrapper and ACHL denial separately. Check the adaptive runner forwards options through a recording stub. Keep task recursion and repair budgets separate.
- [ ] **GREEN** Repeat the RED command. Require `harness_preserves_restrictions` to execute and pass with zero failures. Run `python -B benchmarks/adaptive/run.py --help` and verify `--analyzer-model`, `--vision-model` and `--semantic-verification` are present.
- [ ] Stage only this task's files and commit with `git commit -m "test: qualify task harness and restricted execution"`.

### Task 13 — Publish a reproducible verdict

**Files:** Modify `benchmarks/parity/{run.py,score.py,test_score.py}`. Create `benchmarks/parity/README.md`. Keep raw traces and binary-specific reports outside Git.

**Interfaces:** `score.py` exports `release_status(paired: dict, gates: dict[str, bool]) -> str` returning `PASS`, `FAIL` or `INCOMPLETE`. Require explicit evidence for authorization, cost, mutation safety, recovery, artifact integrity, restricted profiles, control regression and suite completion. Missing gate evidence takes precedence.

- [ ] **RED** Add `test_release_gates` to the scorer tests.

```python
self.assertEqual(release_status(perfect, {}), "INCOMPLETE")
self.assertEqual(release_status(perfect, dict(all_green, cost=False)), "FAIL")
self.assertEqual(release_status(perfect, all_green), "PASS")
```

- [ ] Run `python -B -m unittest discover -s benchmarks/parity -v`. Expect the new test to expose a missing release decision.
- [ ] **Implement** Add `--proof <directory>` to T2. Read machine-readable test logs and study results, bind their hashes to the candidate build and reject missing, skipped or stale evidence. Output `report.json` and `report.md` with control, candidate, v2, case deltas, gate failures, run counts, fixture and binary hashes, median latency and call counts. Include trace references for every loss. Return 0 for PASS, 1 for FAIL, 2 for INCOMPLETE.
- [ ] **GREEN** Repeat unittest discovery. Require all tests to pass. With Docker available and the approved Office worker image installed, run the following PowerShell commands. Use a clean candidate checkout. Preserve the original Docker state.

```powershell
$ErrorActionPreference = 'Stop'
$proof = Join-Path $env:TEMP ("rla-proof-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $proof | Out-Null
$env:RLA_SKILL_IMAGE = docker.exe image inspect rust-agent-office:v2 --format '{{.Id}}'
if ($LASTEXITCODE -ne 0 -or $env:RLA_SKILL_IMAGE -notmatch '^sha256:[a-f0-9]{64}$') { throw 'Missing worker image' }
$env:RLA_DOCUMENT_IMAGE = $env:RLA_SKILL_IMAGE
$env:ACHL_CONTRACT_DRIVER = (Resolve-Path benchmarks/achl/mock-contract-driver.mjs).Path
cargo build --locked --all-features --config profile.dev.package.rust-lightweight-agent.debug=1
if ($LASTEXITCODE) { throw 'Build failed' }
$bin = (Resolve-Path target/debug/rust-lightweight-agent.exe).Path
Get-FileHash $bin | ConvertTo-Json | Set-Content "$proof/build.json" -Encoding utf8
cargo test --config profile.test.package.rust-lightweight-agent.debug=1 --locked --all-features --test turn_loop --test tool_execution --test tool_loop_unit --test tool_parity --test code_tools --test harness_e2e --test mcp_parity --test skill_runtime --test skills_instructions --test business --test session_store --test provider_resilience --test achl_lifecycle --no-fail-fast -- --test-threads=4 | Tee-Object -FilePath "$proof/tests.log"
if ($LASTEXITCODE) { throw 'Regression failed' }
foreach ($mode in 'parallel','sequential') {
  python -B benchmarks/adaptive/run.py --business --study --k 2 --mode $mode --seed 713 --output "$proof/$mode.json" --binary $bin
  if ($LASTEXITCODE) { throw 'Study failed' }
}
python -B benchmarks/parity/run.py --rust $bin --opencode "$env:OC_V2" --control "$env:TEMP/parity-control" --proof $proof --out "$proof/paired"
if ($LASTEXITCODE) { throw 'Inspect paired report before release' }
```

- [ ] Confirm every named Rust regression executed, all original ten suites retain their passing cases, the Office worker actually ran, each study used the candidate and both arms retained 5/5 in each mode. Record base retention separately. Verify all 24 paired cases, all six dimensions and every hard gate before claiming parity.
- [ ] Stage the three parity source files and README only. Commit with `git commit -m "test: gate runtime parity on reproducible paired evidence"`.

## Failure handling and handoff

On a lost case, replay that case using its original seed set and the same manifest. Fix the owning task and rerun the complete comparison. A fixture correction requires a new version and fresh runs for all three binaries. Never tune weights after observing failures. On session incompatibility stop owners, preserve the journal and reconcile outstanding writes before restoring the pre-upgrade backup. Disable optional jobs and remote skills before rollback. Never downgrade over an active session.

Deliver the scorecard, failure traces and regression logs for owner review. Report scripted parity separately from live accuracy, provider cost and speed. Official LAB, JobBench and WorkBuddy runs, changes to the sandbox image and centralized learning remain separate owner decisions.
