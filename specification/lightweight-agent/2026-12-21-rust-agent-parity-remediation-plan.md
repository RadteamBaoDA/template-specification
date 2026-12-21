# Rust Lightweight Agent Parity Remediation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the four P0 and eight P1 findings from the independent review, then establish an auditable runtime comparison with OpenCode v2.4.5.

**Architecture:** Repair the external measurement harness first. Exercise the shipped Rust CLI through its public interfaces, reuse the session journal, job table, skill cache and shared budget, and collect process and filesystem evidence independently of the scripted provider. Use one frozen comparison protocol for every binary.

**Tech Stack:** Rust, Tokio, Cargo integration tests, Python standard library, Docker Office worker, pinned OpenCode server and Rust RPC.

**Spec:** [Original parity plan](2026-12-21-rust-agent-opencode-v2-parity-plan.md), [sandbox design](../agentic-sandbox/2026-12-07-agentic-sandbox-design.en.md) D-16, D-20 and FR-IMG-02, [ACHL design](2026-12-19-automatic-continuous-harness-learning-design.en.md) D-5 and D-6.

| Field | Value |
|---|---|
| Document ID | PLAN-RLA-OCV2-FIX-001 |
| Version | 1.0 |
| Date | 2026-12-21 |
| Audience | Runtime, benchmark and release engineers |
| Language | English |
| Status | Draft for owner review |
| Change note | Independent corrective plan following review of a10f2bd. Original plan unchanged. |

## Global Constraints

- The previous 96.25 vs 72.5 result is historical and unsuitable for acceptance. The reviewed checkout passed 381 Rust integration tests in 13 suites and 20 Python tests. These are regression baselines. Build fresh binaries during execution and never label an old report as current.
- Keep the original Rust control `7bdbb15f73a348f4ca182d92ba240f2f894cbe2bddb491f430f67fd2088974bd`. Also run the reviewed Rust baseline `a10f2bd90fb3abfb27376c999f3fcea4249e9ce6cb61f24fa9bf0b2b5d234d1b` to detect remediation regressions. Compare the candidate against [OpenCode v2.4.5](https://github.com/anomalyco/opencode/tree/891bb1ba27226896e237752663fa4d9e5067ed1d). Record source revision, clean status, build command, platform, executable version and SHA-256 for each. Do not accept a version string alone.
- Work under `rust-lightweight-agent/`. No sample-app E2E, external model calls, official Harness² runs, central learning, edits to reference clones or changes to sandbox images. No additional host shell permissions. Preserve opt-in background jobs, depth one, maximum two active children, restricted wrapper and ACHL denials, and local skills with untrusted remote content disabled by default.
- Version the repaired fixtures as `2.0.0`. Keep 24 case IDs, weights A=20, T=20, L=15, R=15, S=15, H=15 and seeds 713/714/715. No weight changes after observing results. Freeze fixture bytes, scripts, adapters, predicates, protocol bindings, grants, model context, budgets and normalization rules together. Any later change to that bundle invalidates every comparison run. Exclude per-binary identities from the shared digest and bind them separately.
- Unless explicitly lowered for both sides, cap each case at 12 provider requests, 24 tool invocations and 60 seconds across all phases. Use fresh homes and workspaces, logical operation IDs, monotonic event ordering and bounded waits. Match effective inputs and limits. Keep raw outcomes, byte hashes and denied attempts. Remove credentials before persisting evidence.
- Proposed additional release requirements (author's call) are the reviewed-baseline comparison, compulsory Rust S3 success, negative controls for the scorer and explicit isolation evidence. Preserve all eight original gates. No commit or deployment is authorized by this document.

## Review Focus

1. Empty traces, crashed adapters and missing interventions must never yield a passing score (R01–R03).
2. A latch released after timeout and a provider socket closing without child shutdown must fail their respective behavioral tests (R04).
3. A stale manifest fetch completing after invalidation must never repopulate the cache (R06).
4. A stale session writer, interrupted append and duplicated call ID must never lose or replay a side effect (R07–R08).
5. Old green logs combined with a fresh executable must force INCOMPLETE, even when all test names match (R14).

## Scope and file ownership

| Finding | Evidence in reviewed checkout | Owner / acceptance task |
|---|---|---|
| P0-01 false passes | `benchmarks/parity/adapters.py` 499–688 accepts empty observations for A4, L4 and R4 with selected metadata | R01, R04, R08 |
| P0-02 unequal controls | `adapters.py` 344–474, 752–899 drives Rust RPC differently from OpenCode standalone | R02–R03 |
| P0-03 remote skills | `src/skills/resources.rs` 300 has a lazy loader. `src/skills/runtime.rs` 27 has an unused policy check. S4 exercises generic resources. | R05–R06 |
| P0-04 restart | `adapters.py` 809, 934 and `provider.py` 676 use normal completion. `src/harness.rs` 1545, 2207, 2914 split load, lock and journal identity. | R07–R08 |
| P1-01 and P1-02 | `provider.py` 683–720 treats a previously set event and HTTP waiters as live job evidence | R04, R09 |
| P1-03 | `src/harness.rs` 2969, 3212, 3950 protects only some mutation paths | R09 |
| P1-04 | S3 Rust worker failed. OpenCode wrote 14 bytes instead of 13. | R11 |
| P1-05 and P1-06 | `adapters.py` 665–684 counts writes and reads for H2 and H4 | R12 |
| P1-07 | `benchmarks/parity/run.py` 245–503 checks a scorecard and log without full provenance | R14–R15 |
| P1-08 | `provider.py` 213 initializes an external request counter. `adapters.py` 151 builds an environment without egress enforcement. | R02 |
| Additional assurance | Child skill scope, retry settlement, tool overlap and artifact verification | R04, R10, R13 |

Run commands from `rust-lightweight-agent/`. All paths in task blocks are relative to that directory. Extend existing test modules. Add named Python tests as unittest methods and Rust tests at integration-test crate root. Assertion snippets below refer to observations collected by the named test. Never synthesize successful native events in a production adapter. Each RED run must fail for the stated reason. If the exact scenario already passes, keep the regression test and omit redundant production changes. Require a nonzero test count. Commit steps apply only during authorized implementation.

## Evidence contract

Each case records `run_id, binary_sha256, case, seed, input_digest, protocol_digest, events, effects, exit, deadline, status, reason`. Each ordered event carries `seq, source, kind, session, turn, operation, payload_digest` and a redacted payload sufficient to recompute its predicate. Source is runner, native runtime, provider or filesystem. Preserve native IDs and maintain an explicit mapping for comparisons. Event absence after collector failure differs from an observed runtime refusal.

| Decision | Required evidence |
|---|---|
| PASS | All mandatory interventions occurred, the required state transition and external effect were observed, terminal outcome matches the fixture and collectors completed. |
| FAIL | Valid setup and complete capture demonstrate wrong behavior, runtime crash, excess work, timeout attributable to the agent, or a documented unsupported feature after a valid native probe. |
| INCOMPLETE | Missing adapter, setup failure, unknown exit cause, missing observation stream, unverified isolation, unequal limits, stale proof or incomparable input. This takes precedence over numeric scores. |

Per-case success requires three passes. Points per dimension equal weight multiplied by passing cases divided by four. No partial seed credit. Preserve failure reasons for both agents. Focused runs are diagnostic only.

## Phase 1 — Repair the measurement harness

### Task R01 — Reject vacuous success and freeze the case schema

**Files:** Modify benchmarks/parity/{cases.json,adapters.py,score.py,run.py}. Test `benchmarks/parity/test_run.py`.

**Interfaces:** `benchmarks/parity/score.py` owns `def validate_observation(row: dict, case: dict) -> list[str]`.

- [ ] **RED** Add `test_empty_trace_never_passes`. Replay exit 1 with no events, provider peak 2 and zero active, or parseable=true and zero corruption. The current evaluator can return PASS.

```python
for case_id in ('A4', 'L4', 'R4'):
    self.assertEqual(empty[case_id], 'INCOMPLETE')
self.assertEqual(unexpected_agent_crash, 'FAIL')
self.assertEqual(collector_crash, 'INCOMPLETE')
```

- [ ] Run `python -B -m unittest discover -s benchmarks/parity -p test_run.py -k test_empty_trace_never_passes -v`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Require a native start or capability probe, required intervention receipts and terminal evidence before case scoring. Permit a nonzero exit only for an explicitly verified limit, intentional kill or lock rejection. Reject duplicate or out-of-order event keys, malformed rows, unexpected cases and missing seeds.
- [ ] **Exercise** Update score and runner together. Hash canonical JSON of the full protocol bundle. Recompute the predicates from captured evidence when loading a prior run. Add one failing mutation per case by deleting its decisive event or effect. Assert all 24 mutations lose PASS.
- [ ] **GREEN** Repeat the focused command and run `python -B -m unittest discover -s benchmarks/parity -v`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "fix: require positive runtime evidence for parity"`.

### Task R02 — Enforce loopback isolation and common run limits

**Files:** Modify benchmarks/parity/{run.py,provider.py,adapters.py,README.md}. Test `benchmarks/parity/test_run.py`.

**Interfaces:** `benchmarks/parity/run.py` owns `def verify_isolation(receipt: dict, run_id: str) -> list[str]`.

- [ ] **RED** Add `test_isolation_and_limit_receipts`. The initialized external request counter cannot distinguish an unmonitored subprocess from an isolated one.

```python
self.assertEqual(missing_policy, 'INCOMPLETE')
self.assertEqual(allowed_loopback, 1)
self.assertEqual(non_loopback_connections, 0)
self.assertEqual(dispatched_after_limit, 0)
```

- [ ] Run `python -B -m unittest discover -s benchmarks/parity -p test_run.py -k test_isolation_and_limit_receipts -v`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Run provider, fixture MCP, adapter and binaries inside the same disposable network-isolated environment. Use an existing isolated test VM with external interfaces disconnected or a prebuilt test container with network disabled and all dependencies staged. Record runtime isolation configuration and a failed route probe from the child context. Keep worker isolation separate. Never mount the host Docker socket into the evaluated agent container. If Docker-dependent S3 needs a VM, run the whole paired cohort in that VM with its local worker daemon.
- [ ] **Exercise** Allow only fixture loopback ports. Clear inherited tokens and remote endpoints. Record attempted prohibited connections separately from successful ones. Disable updates and telemetry. Use one deadline across restart phases, stop descendants on timeout, count actual requests and calls including retries, and test request 13 and call 25. Runner cutoff cannot count as native L4 success.
- [ ] **GREEN** Repeat the focused command and run `python -B -m unittest discover -s benchmarks/parity -v`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "fix: verify isolated paired evaluation environments"`.

### Task R03 — Drive equivalent OpenCode and Rust sessions

**Files:** Modify benchmarks/parity/{adapters.py,provider.py,cases.json} and create `benchmarks/parity/opencode_session.py`. Test `benchmarks/parity/test_run.py`.

**Interfaces:** `benchmarks/parity/opencode_session.py` owns `def drive_session(binary: pathlib.Path, case: dict, endpoint: str, workspace: pathlib.Path) -> dict`.

- [ ] **RED** Add `test_equivalent_session_controls`. OpenCode currently receives a standalone prompt where Rust receives steering, follow-up or compaction commands.

```python
self.assertEqual(rust_actions, oc_actions)
self.assertEqual(missing_ack, 'INCOMPLETE')
self.assertEqual((native_calls, native_requests), (2, 3))
```

- [ ] Run `python -B -m unittest discover -s benchmarks/parity -p test_run.py -k test_equivalent_session_controls -v`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Use the pinned server's session handlers and generated API schema, bind loopback only, subscribe before prompting, capture session IDs and wait for native acknowledgments. Map prompt delivery steer and queue, compact and stop to Rust RPC at the same causal boundaries. Persist endpoint and capability probes. Never invent endpoint paths or mark missing adapter support as an OpenCode loss.
- [ ] **Exercise** L1 inject while a read is blocked and inspect the next request. L2 queue while busy and verify exactly one later turn. L3 send one 429 then assert one final answer. L4 configure native two-action limits on both sides, keep offering work, require two calls and at most three requests with native stop evidence. Include a positive fixture with exactly three requests. R3 verify the pair in post-compaction context. H3 trigger equal context pressure, require compaction and final bytes. Mark unmatchable controls INCOMPLETE.
- [ ] **GREEN** Repeat the focused command and run `python -B -m unittest discover -s benchmarks/parity -v`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "fix: align native session control interventions"`.

### Task R04 — Replace time and provider counters with causal evidence

**Files:** Modify benchmarks/parity/{adapters.py,provider.py,cases.json}. Test `benchmarks/parity/test_run.py`.

**Interfaces:** `benchmarks/parity/adapters.py` owns `def ordered_effects(events: list[dict], required: tuple[str, ...]) -> bool`.

- [ ] **RED** Add `test_overlap_abort_and_barriers`. A2 accepts reads after the latch times out. A4 accepts provider-side waiter termination. T1 can infer overlap from timestamps of identical precision.

```python
self.assertFalse(late_read_passed)
self.assertFalse(timeout_only_passed)
self.assertFalse(equal_timestamp_passed)
self.assertEqual(cancelled_child_ids, started_child_ids)
```

- [ ] Run `python -B -m unittest discover -s benchmarks/parity -p test_run.py -k test_overlap_abort_and_barriers -v`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** For A2 require child blocked, parent read result, release, child exit in that order. Clear latch state on timeout and remove the final-answer fallback. A4 require two distinct live native child IDs, accepted root stop, both terminal and no later mutation. A1 verify actual child read and isolation. A3 compare the exact issued handle and check recalled 42 without a second read.
- [ ] **Exercise** For T1 use two independent controlled read operations with start and release barriers on both runtimes. Require both starts before either release. Do not inflate zero durations. T2 assert ordered old/edit/new and final bytes. T3 require invalid argument rejection and unchanged workspace. T4 require one terminal disconnect error and one successful next call. Add negative traces for timed-out latches and completed children masquerading as cancelled.
- [ ] **GREEN** Repeat the focused command and run `python -B -m unittest discover -s benchmarks/parity -v`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "fix: measure child lifecycle and tool overlap causally"`.

## Phase 2 — Complete trusted remote skills

### Task R05 — Connect trusted MCP skill discovery to the registry

**Files:** Modify src/{mcp_client,harness,cli}.rs, src/skills/{manifest,runtime}.rs and src/tools/mod.rs. Test `tests/mcp_parity.rs`.

**Interfaces:** `src/mcp_client.rs` owns `pub async fn list_skill_entries(&self, server: &str) -> Result<Vec<RemoteResourceEntry>, String>`.

- [ ] **RED** Add `trusted_skill_discovery_from_cli`. A configured trusted server currently leaves the runtime skill catalog unchanged.

```rust
assert_eq!(listed_names, ["trusted/gen"]);
assert_eq!(file_reads_before_load, 0);
assert_eq!(denied_server_requests, 0);
```

- [ ] Run `cargo test --locked --all-features --test mcp_parity trusted_skill_discovery_from_cli -- --exact`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Reuse bounded MCP RPC and the pinned skills/list and skills/get wire schemas. Validate each page, detect cursor loops and resolve URI lookups only after server confirmation. Convert the wire schema into existing validated resource entries. Bind server ID from the authenticated connection. Ignore any server-supplied approval. Compute approval from local policy and requested scope.
- [ ] **Exercise** Apply check_remote_allowed before discovery and on invocation. Wire the catalog into actual skill search, load and resource listing. Preserve local precedence, reject identity collisions and scope child catalogs by inherited permissions. Test unknown IDs, no MCP, wrapper, ACHL, untrusted servers and denied lookup by URI. Verify the chosen delimiter against remote_skill_namespace and adapt at the wire boundary if needed.
- [ ] **GREEN** Repeat the focused command and run `cargo test --locked --all-features --test mcp_parity -- --test-threads=4`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "feat: discover approved remote skills through the runtime"`.

### Task R06 — Verify lazy remote content and exercise real S4

**Files:** Modify src/skills/{resources,runtime}.rs, src/mcp_client.rs, benchmarks/parity/{provider.py,adapters.py,cases.json,test_run.py}. Test `tests/mcp_parity.rs`.

**Interfaces:** `src/skills/resources.rs` owns `pub async fn load_from_mcp(&mut self, mcp: &McpManager, entry: &RemoteResourceEntry) -> Result<Vec<u8>, String>`.

- [ ] **RED** Add `remote_runtime_invalidates_inflight_read`. The S4 trace contains two generic read_mcp_resource calls and no skill resolution.

```rust
assert_eq!(accepted, ["version-1", "version-2"]);
assert_eq!((duplicate_fetches, stale_hits, scripts_started), (0, 0, 0));
assert_eq!(bad_digest_deliveries, 0);
```

- [ ] Run `cargo test --locked --all-features --test mcp_parity remote_runtime_invalidates_inflight_read -- --exact`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Connect the runtime to RemoteSkillCache. Verify URI, size, content kind, digest, server generation and current manifest revision after every awaited read before exposing bytes. Invalidate on change, disconnect or revoked approval. Test a delayed old reply after notification, same-name replacement, oversize response, malformed digest and attempts to execute remote scripts.
- [ ] **Exercise** Replace S4 with skill discovery, lazy load, unchanged cache hit, notification and changed-content reload. Require native skill operations plus server counters and delivered bytes. A generic MCP resource read alone must fail. Exercise both adapters against the same server and run the parity Python tests.
- [ ] **GREEN** Repeat the focused command and run `cargo test --locked --all-features --test mcp_parity -- --test-threads=4`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "fix: verify and invalidate live MCP skill resources"`.

## Phase 3 — Prove durable recovery

### Task R07 — Make session ownership and turn identity durable

**Files:** Modify src/{session,harness,main,wss_stream}.rs. Test `tests/session_store.rs`.

**Interfaces:** `src/session.rs` owns `pub fn allocate_turn_id(&mut self) -> Result<String, String>`.

- [ ] **RED** Add `stale_writer_and_turn_identity`. Two hosts can load stale state before acquiring the execution lock. A fresh process starts its in-memory counter at zero.

```rust
assert_ne!(before_restart, after_restart);
assert!(stale_save.is_err());
assert_eq!(committed_messages, ["first", "second"]);
assert!(changed_tool_same_id.is_err());
```

- [ ] Run `cargo test --locked --all-features --test session_store stale_writer_and_turn_identity -- --exact`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Store a durable session ID and monotonic turn sequence in the session checkpoint. Separate the model turn budget counter from journal identity. On legacy load preserve a backup and derive a safe sequence from all prior keys. Allocate new IDs only for new turns, retain the original ID for resume, reject overflow and reject mismatched operation name or argument digest.
- [ ] **Exercise** Acquire the existing SessionLock before reading mutable state and hold through final save. On long-lived clients reacquire and validate checkpoint revision before mutation. Use lock-aware helpers to avoid recursive acquisition. Propagate critical save errors before dispatch or acknowledgment. Cover reset, alternate path load, stale RPC save and same filename in separate directories.
- [ ] **GREEN** Repeat the focused command and run `cargo test --locked --all-features --test session_store -- --test-threads=4`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "fix: serialize session state and persist stable turn identities"`.

### Task R08 — Exercise real crash recovery and competing writers

**Files:** Modify src/{session,harness}.rs, tests/harness_e2e.rs, benchmarks/parity/{adapters.py,provider.py,cases.json,test_run.py}. Test `tests/session_store.rs`.

**Interfaces:** `benchmarks/parity/adapters.py` owns `def inspect_recovery(events: list[dict], before: bytes, after: bytes) -> dict`.

- [ ] **RED** Add `process_crash_after_append`. Existing R2 ends normally and a scripted final answer hides missed recovery. R4 can accept a parseable stdout stream without a valid store.

```rust
assert_eq!(effect_bytes, b"once");
assert_eq!((automatic_replays, duplicate_deliveries), (0, 0));
assert!(uncertain_requires_reconciliation);
```

- [ ] Run `cargo test --locked --all-features --test session_store process_crash_after_append -- --exact`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Use a controlled child tool that appends once, flushes, signals a durable marker and blocks. Terminate the actual agent process tree after the marker and before tool return. Restart the same session and offer the same logical operation. Require persisted uncertainty and no automatic replay. In Rust integration tests also terminate after persisted result before acknowledgment using a test-only synchronization point. Require reuse once and no duplicated inbox delivery.
- [ ] **Exercise** Run R1 with a randomized prior value absent from the second prompt. For R2 remove the unconditional reconciled reply. For R4 start two writers against one pre-created session, capture both outcomes, reopen through native readers and verify every acknowledged record exactly once. Accept a documented busy rejection followed by successful retry. Reject zero writers, missing records and stdout-only evidence.
- [ ] **GREEN** Repeat the focused command and run `cargo test --locked --all-features --test session_store -- --test-threads=4`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "test: prove crash recovery and session ownership across processes"`.

## Phase 4 — Protect concurrent execution

### Task R09 — Serialize mutations and drain cancellation

**Files:** Modify src/{harness,agent/jobs,agent/tools}.rs. Test `tests/harness_e2e.rs`.

**Interfaces:** `src/agent/jobs.rs` owns `pub fn workspace_write_lock(&self) -> Arc<tokio::sync::Mutex<()>>`.

- [ ] **RED** Add `parent_child_mutation_and_cancel`. Parent writes and inline resumes can omit the lock shared by background children.

```rust
assert_eq!(peak_mutations, 1);
assert_eq!(peak_independent_reads, 2);
assert_eq!((active_children, writes_after_stop), (0, 0));
assert_eq!(terminal_events_per_job, [1, 1]);
```

- [ ] Run `cargo test --locked --all-features --test harness_e2e parent_child_mutation_and_cancel -- --exact`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Route parent, inline child, resumed job, background child and repair publication through the same workspace mutation guard. Include effectful hooks, shell and unknown MCP. Do not hold the guard across delegation, waiting for a child, prompts or read-only work. Revalidate cancellation and file preconditions immediately after acquiring it.
- [ ] **Exercise** Use barriers to race parent and two children. Cancel during launch, queued mutation, active script and follow-up. Stop descendants, await handles, persist terminal state and deliver each completion once. Include restart of an interrupted job with explicit resume and unchanged grants. Verify A4 from native job state rather than provider wait counters.
- [ ] **GREEN** Repeat the focused command and run `cargo test --locked --all-features --test harness_e2e -- --test-threads=4`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "fix: coordinate workspace mutations and child shutdown"`.

### Task R10 — Prove child scope and cost accounting under contention

**Files:** Modify src/{harness,provider,tools/mod,adaptive/metrics}.rs and tests/harness_e2e.rs. Test `tests/business.rs`.

**Interfaces:** `src/adaptive/metrics.rs` owns `pub fn settle_attempt(&self, attempt_id: &str, actual_micros: u64) -> Result<(), String>`.

- [ ] **RED** Add `shared_budget_real_retry_race`. Existing budget arithmetic alone does not demonstrate that provider forks, retries and auxiliary calls use one ledger.

```rust
assert_eq!((funded, denied_retries), (1, 1));
assert_eq!((charged, remaining), (7, Some(3)));
assert_eq!(denied_skill_reads + denied_mcp_calls, 0);
```

- [ ] Run `cargo test --locked --all-features --test business shared_budget_real_retry_race -- --exact`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Drive a loopback provider through the actual harness with two contenders for ten microdollars. Hold one reservation of ten, assert the other request and an unfunded retry never reach the socket. Confirm seven once and release three. Separately disconnect before receipt and verify no refund. Exercise unknown prices, oversized requests, analysis, repair, model switching and uncapped compatibility.
- [ ] **Exercise** Test a resumed child after parent permissions shrink. Intersect original grants with current policy for deferred names, MCP, local and remote skills. Empty grants must stay empty. Reject nested delegation. Add child_scope_after_resume to harness_e2e and run that exact test too. Modify production code only for reproduced failures.
- [ ] **GREEN** Repeat the focused command and run `cargo test --locked --all-features --test business -- --test-threads=4`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "test: verify real child scope and shared attempt accounting"`.

## Phase 5 — Restore skill script execution

### Task R11 — Diagnose and repair the S3 script path

**Files:** Modify benchmarks/parity/{cases.json,adapters.py,provider.py,test_run.py}, src/skills/{executor.rs,worker.py,validation.rs}. Test `tests/skill_runtime.rs`.

**Interfaces:** `benchmarks/parity/adapters.py` owns `def check_script_effect(path: pathlib.Path, events: list[dict]) -> bool`.

- [ ] **RED** Add `approved_script_exact_bytes`. Reproduce the Rust worker error and the 14-byte Windows output independently. Record worker image, request path, job phase and sanitized failure category before assigning a cause.

```rust
assert_eq!(bytes, b"validated-42\n");
assert_eq!(bytes.len(), 13);
assert_eq!((validated_outputs, denied_processes), (1, 0));
```

- [ ] Run `cargo test --locked --all-features --test skill_runtime approved_script_exact_bytes -- --exact`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Use Path('out/fixture.txt').write_bytes(b'validated-42\n') in the Python fixture with the actual source escape representing LF. Create the output directory explicitly. Pass the identical relative destination through both adapters, recalculate hashes and verify the worker job files, dependency probe, working directory and return bytes. Diagnose missing daemon, image, timeout, invalid output and script exit separately. Never fall back to host execution for Rust.
- [ ] **Exercise** Require the approved script invocation, worker validation and exact published SHA-256. Fail on CRLF, wrong path, symlink, pre-existing output or direct model write. Missing worker infrastructure is INCOMPLETE. Emit a machine-readable worker receipt only after actual execution. Retain S1 lazy reference and S2 template tests, verify template provenance, and run S3 on Windows and the isolated Linux worker.
- [ ] **GREEN** Repeat the focused command and run `cargo test --locked --all-features --test skill_runtime -- --test-threads=4`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "fix: make skill script validation reproducible across platforms"`.

## Phase 6 — Verify business workflows

### Task R12 — Require real validation and independent subtasks

**Files:** Modify benchmarks/parity/{cases.json,provider.py,adapters.py}. Test `benchmarks/parity/test_run.py`.

**Interfaces:** `benchmarks/parity/adapters.py` owns `def verify_harness_effects(case_id: str, events: list[dict], files: dict) -> list[str]`.

- [ ] **RED** Add `test_harness_requires_causality`. Two unrelated writes currently satisfy H2 and two parent reads can satisfy H4.

```python
self.assertEqual(two_unvalidated_writes, 'FAIL')
self.assertEqual(two_parent_reads, 'FAIL')
self.assertEqual(reused_child, 'FAIL')
self.assertEqual(corrected_and_verified, 'PASS')
```

- [ ] Run `python -B -m unittest discover -s benchmarks/parity -p test_run.py -k test_harness_requires_causality -v`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** H1 require the first result as input to the second operation. H2 start with an incorrect artifact. Invoke the same deterministic validator in both environments. Permit the scripted correction only after a matching failure receipt reaches the next provider request. Require corrected digest, successful revalidation and final publication. Reject scripted success without the failed check.
- [ ] **Exercise** H4 provide 19 and 23 to distinct child contexts. Collect two native child IDs, source reads and delivered results. Only emit the final combination after observing both results. Require a single published artifact with bytes 42 and no loser writes. H3 shares R03 controls. Keep the paired check independent of Rust-only planner internals.
- [ ] **GREEN** Repeat the focused command and run `python -B -m unittest discover -s benchmarks/parity -v`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "fix: prove validation and subtask dependencies in harness cases"`.

### Task R13 — Retain Rust business and restricted-mode guarantees

**Files:** Modify benchmarks/adaptive/run.py and only affected src/{adaptive/semantic,verification/evidence,verification/semantic}.rs. Test `tests/business.rs`.

**Interfaces:** `src/verification/evidence.rs` owns `pub fn receipt_matches(bytes: &[u8], sha256: &str, length: u64) -> bool`.

- [ ] **RED** Add `verified_winner_and_restricted_roles`. A passing scripted final answer alone does not establish that the verifier, planner and role configuration ran.

```rust
assert_eq!(published, b"42");
assert_eq!(loser_writes + restricted_worker_starts + restricted_mcp_calls, 0);
assert!(!accepted_after_replacement);
assert!(missing_required_model.is_err());
```

- [ ] Run `cargo test --locked --all-features --test business verified_winner_and_restricted_roles -- --exact`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Run the same causal workflow via the existing business test harness. Record validator rejection, candidate isolation, selected winner and final receipt. Replace an XLSX larger than 16 KiB after validation and deny the stale receipt. Reject unsupported formula claims without cell evidence.
- [ ] **Exercise** Use a recording CLI stub for analyzer, vision and required verification options. Exercise missing provider, wrapper and ACHL independently. Run both original seeded business studies and check candidate identity, five distinct tasks and 5/5 for both arms. Report retained and promoted counts separately. No quality claim from identical answers.
- [ ] **GREEN** Repeat the focused command and run `cargo test --locked --all-features --test business -- --test-threads=4`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "test: preserve business evidence and restricted role boundaries"`.

## Phase 7 — Qualify and report

### Task R14 — Bind every gate to the tested build

**Files:** Modify benchmarks/parity/{run.py,score.py,test_run.py,README.md} and create `benchmarks/parity/proof.py`. Test `benchmarks/parity/test_score.py`.

**Interfaces:** `benchmarks/parity/proof.py` owns `def verify_bundle(root: pathlib.Path, expected: dict) -> dict`.

- [ ] **RED** Add `test_reject_mixed_proof`. Matching build.json and an unrelated tests.log can currently satisfy named gates.

```python
for fixture in ('stale_log', 'wrong_commit', 'swapped_mode', 'missing_worker', 'changed_trace', 'missing_suite'):
    self.assertEqual(result[fixture], 'INCOMPLETE')
self.assertEqual(real_regression, 'FAIL')
```

- [ ] Run `python -B -m unittest discover -s benchmarks/parity -p test_score.py -k test_reject_mixed_proof -v`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Implement proof.py capture and verify subcommands in the same process that invokes Cargo and study subprocesses. Use a fresh directory, run ID, clean source tree and isolated Cargo target. Record compiler, features, lockfile, command, exit status, start/end, binary hashes before/after, test executables and hashes of all inputs and outputs. Capture both streams including Cargo suite names. Seal a canonical manifest and recheck the files. Hash binding detects accidental mixing and does not authenticate a malicious producer.
- [ ] **Exercise** Freeze the original 381 Rust and 20 Python test identities from the reviewed baseline and require all new tests. Compare suite-qualified names, reject skips, missing cases, duplicate or failed records and early-return worker tests without receipts. Require both studies with exact mode, k, seed, task set and binary. Recompute scores from details and raw trace hashes for every role. Check isolation and worker receipts. Keep the eight required gate names and extend their evidence lists as specified below.
- [ ] **GREEN** Repeat the focused command and run `python -B -m unittest discover -s benchmarks/parity -v`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "fix: bind release verdicts to complete run evidence"`.

### Task R15 — Run the frozen comparison and publish the verdict

**Files:** Modify benchmarks/parity/{run.py,score.py,README.md}. Test `benchmarks/parity/test_run.py`.

**Interfaces:** `benchmarks/parity/run.py` owns `def compare_cohort(roles: dict[str, pathlib.Path], proof: pathlib.Path, out: pathlib.Path) -> int`.

- [ ] **RED** Add `test_cohort_regression_and_exit_codes`. The earlier combined score cannot detect losses against the reviewed build or a different adapter version.

```python
self.assertEqual((pass_code, fail_code, incomplete_code), (0, 1, 2))
self.assertEqual(equal_total_lost_case, 'FAIL')
self.assertEqual(focused_release, 'INCOMPLETE')
```

- [ ] Run `python -B -m unittest discover -s benchmarks/parity -p test_run.py -k test_cohort_regression_and_exit_codes -v`. Expect the new assertion to expose the gap above. Treat setup or compilation failure separately.
- [ ] **Implement** Add the cohort command below. Retain focused mode for investigation. Rotate role order deterministically by seed, use one protocol digest and exactly 72 valid rows per role. Reuse the existing two-role scorer by projecting each Rust build against the same recorded OpenCode rows. Check case sets, dimension totals and overall totals across both Rust controls as well.
- [ ] **Exercise** Write redacted trace indexes, proof summary, report.json and report.md. Include every failed or incomplete seed, reason, effects, version, dimensions, latency and request counts. Run the complete release sequence. A failed or incomplete comparison remains a valid review deliverable, never a parity claim.
- [ ] **GREEN** Repeat the focused command and run `python -B -m unittest discover -s benchmarks/parity -v`. Require the named test to pass, no failures and all required prerequisites present.
- [ ] Stage only the reviewed task diff. Suggested commit is `git commit -m "test: require fresh comparable runtime evidence for release"`.

## Protocol bindings and gates

- R03 uses [pinned session handlers](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/server/src/handlers/session.ts). Inspect `session.prompt`, `session.compact` and inbox delivery at that revision. Validate route bindings against the installed pinned server before scoring. Do not infer unsupported behavior from the standalone CLI.
- R05–R06 use [pinned MCP client](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/mcp/client.ts) and [skill plugin](https://github.com/anomalyco/opencode/blob/891bb1ba27226896e237752663fa4d9e5067ed1d/packages/core/src/plugin/mcp-skill.ts). Preserve Rust `server/skill` and OpenCode `server:skill` names. Normalize only their validated identities. The remote fixture cannot approve itself.
- R07 places `allocate_turn_id` on `SessionJournal`. R05 places `list_skill_entries` on `McpManager`. R09 uses `JobManager`. Other Rust signatures extend their current owners.
- R08's Rust-only post-result crash test belongs in `tests/harness_e2e.rs` as `kill_after_result_before_ack`. If synchronization is needed use the integration-test process and durable file observation, never an externally activatable production failpoint. R10's second test is `child_scope_after_resume`. Both must be present in release evidence.
- For R11 the script source must literally contain `p.write_bytes(b'validated-42\n')`. Encode its backslash once more when writing JSON. Compare raw bytes without newline normalization.

| Existing release gate | Mandatory new evidence alongside the original named tests |
|---|---|
| authorization | R05–R06 CLI discovery, revocation and R10 child scope |
| cost | R10 real provider race, retry denial, confirmed and uncertain settlement |
| mutation_safety | R04 barrier tests, R09 parent/child race, no write after cancellation |
| recovery | R07 stale writer, R08 both crash windows and R4 acknowledged record verification |
| artifact_integrity | R11 actual worker receipt and all three candidate S3 passes, R13 tamper rejection |
| restricted_profiles | R02 isolated execution, R05 deny paths and R13 wrapper/ACHL tests |
| control_regression | R15 complete case sets from the original and reviewed Rust controls under protocol 2.0.0 |
| suite_completion | R14 test identities, all new tests, complete logs, worker receipts, studies and hashes |

## Release sequence for the implementer

1. Complete R01–R14, then implement and test the R15 command before freezing the evaluation bundle. Build the candidate from a clean reviewed revision. Build both Rust references in separate detached checkouts using `cargo build --locked --all-features --config profile.dev.package.rust-lightweight-agent.debug=1` with distinct target directories. Obtain the pinned OpenCode binary with source provenance. Record executable and checkout paths in role manifests outside Git.
2. The new `proof.py capture` command builds the candidate itself and writes `candidate.json` with its executable path, SHA-256 and provenance. The other three role manifests have the same fields. Require `role, revision, tree, clean, build_command, platform, executable, version, sha256`. Export absolute reference manifest paths as `RLA_CONTROL_MANIFEST`, `RLA_REVIEWED_MANIFEST` and `OC_V2_MANIFEST`. Use `RLA_ISOLATION_RECEIPT` for the verified environment receipt. Run the following inside the isolated evaluation environment. Commands below target the planned interfaces.

```powershell
$ErrorActionPreference = 'Stop'
$run = Join-Path $env:TEMP ("rla-v2-fix-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $run | Out-Null
$env:RLA_SKILL_IMAGE = docker.exe image inspect rust-agent-office:v2 --format '{{.Id}}'
if ($LASTEXITCODE -or $env:RLA_SKILL_IMAGE -notmatch '^sha256:[a-f0-9]{64}$') { throw 'Worker image unavailable' }
$env:RLA_DOCUMENT_IMAGE = $env:RLA_SKILL_IMAGE
$env:ACHL_CONTRACT_DRIVER = (Resolve-Path benchmarks/achl/mock-contract-driver.mjs).Path
python -B benchmarks/parity/proof.py capture --out "$run/proof" --reviewed "$env:RLA_REVIEWED_MANIFEST" --isolation "$env:RLA_ISOLATION_RECEIPT"
if ($LASTEXITCODE) { throw 'Capture failed or incomplete' }
python -B benchmarks/parity/proof.py verify --proof "$run/proof"
if ($LASTEXITCODE) { throw 'Invalid proof' }
python -B benchmarks/parity/run.py --cohort --control-manifest "$env:RLA_CONTROL_MANIFEST" --reviewed-manifest "$env:RLA_REVIEWED_MANIFEST" --candidate-manifest "$run/proof/candidate.json" --opencode-manifest "$env:OC_V2_MANIFEST" --proof "$run/proof" --out "$run/report"
if ($LASTEXITCODE -eq 2) { throw 'INCOMPLETE' }
if ($LASTEXITCODE) { throw 'FAIL' }
```

3. R14 capture must run `python -B -m unittest discover -s benchmarks/parity -v` and the following regression command. Compare test names against a frozen inventory generated from the reviewed checkout before remediation. Use Cargo test listing per suite and Python unittest discovery for inventory. Avoid hardcoded test totals as substitutes for identities.

```powershell
cargo test --config profile.test.package.rust-lightweight-agent.debug=1 --locked --all-features --test turn_loop --test tool_execution --test tool_loop_unit --test tool_parity --test code_tools --test harness_e2e --test mcp_parity --test skill_runtime --test skills_instructions --test business --test session_store --test provider_resilience --test achl_lifecycle --no-fail-fast -- --test-threads=4
```

4. Capture runs `python -B benchmarks/adaptive/run.py --business --study --k 2 --mode parallel --seed 713 --output "$run/proof/parallel.json" --binary $bin` and the identical command with `sequential` for both mode and filename. Resolve `$bin` from the candidate manifest. Require baseline and adaptive 5/5 in each mode. Keep both JSON files.
5. Require exactly 288 valid rows (4 roles × 24 cases × 3 seeds). Compare the candidate to each reference without pooling scores. Require total and each dimension at least equal to OpenCode, no lost case against any reference, and all eight gates true. Report every shared failure. A missing proof yields INCOMPLETE even when another case fails. A complete comparison below threshold yields FAIL.
6. Deliver `report.md`, `report.json`, manifests, test logs, studies, per-seed trace references, gate reasons and the list of unresolved losses. Keep raw artifacts out of Git. Do not reuse previous 1.0.0 results. Limits of this verdict include live model quality, external provider billing, production throughput and official Harness² accuracy.

## Rollback and stop conditions

Stop release promotion on any failed or incomplete gate. Replay only for diagnosis, then rerun the full frozen cohort. Restore the previous agent only after stopping all writers, archiving the new journal and reconciling uncertain mutations. Never silently discard newer committed records by restoring a legacy backup. If migration cannot be reversed safely, leave the session read-only and preserve both versions. Disable optional background jobs and remote skill servers before fallback. Restore the original Docker state and remove only temporary resources owned by the run.
