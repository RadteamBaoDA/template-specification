# Rust Lightweight Agent Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port the selected Pi TypeScript sources into a Rust batch agent that plans and generates grounded wiki, document and patch candidates under isolated, revocable job grants.

**Architecture:** One executable connects outbound to the BE. The translated Pi loop produces effects, Tokio performs I/O, and one allocation serves sequential units in the same scope. The BE owns scheduling, model access, storage and validation.

**Tech Stack:** Rust stable edition 2024, Cargo.lock, serde, serde_json, tokio, tokio-util, tokio-tungstenite with rustls, futures-util, sha2, base64 and tracing. Use rcgen and Tokio test-util for local fixtures. Use a test-only HTTPS client for staging.

**Contract** — [SPEC-CWIKI-001-AG v1.2](2026-12-14-code-wiki-agentic-pipeline.en.md) and [implementation ledger](2026-12-14-rust-lightweight-agent-status.md).

## Approval boundary and implementation order

**Revision 1.2 · 2026-12-14 · Execution authorized 2026-12-14.** Replaces the independent implementation strategy with a source port. Local coding and trace capture approved. Remote writes and publication remain out of scope. Local clone and source inspection are complete. No remote write is required.

**Source** — [earendil-works/pi](https://github.com/earendil-works/pi/tree/87b058778aeab63f9a21e2419f2758cb829127d2) in `D:/Project/AIProject/pi-agent-source`, pinned to `87b058778aeab63f9a21e2419f2758cb829127d2`. Preserve upstream history. Use a local `codex/rust-agent-port` branch in this clone after approval for the TypeScript test driver. Product crate paths below are relative to the sibling `rust-lightweight-agent/`. Its existing Cargo scaffold has no ported logic. Keep the Pi TypeScript files unchanged and auditable. Carry the complete pinned MIT notice into the Rust source distribution and image.

**Order** — P0 → P1 → P2 → P3 → RA-01..RA-10 → G1..G4. The RA numbers are stable. P1–P3 own the translated core. RA steps extend it through adapters. A new loop written from the test descriptions alone fails review. The first owner checkpoint after approval is the P3 trace comparison, before product integration.

## Source translation checklist

For each PORT row translate the actual function bodies and their order of decisions. Record source SHA, file, symbols, upstream line interval, target symbols, test IDs and every intentional divergence in `PORTING.md`. Add the original notice at `third_party/pi/LICENSE`. Keep the Pi driver out of the shipping image.

| Slice | Pi source at the pin | Rust target | Review requirement |
|---|---|---|---|
| P1 PORT | packages/agent/src/types.ts, AgentContext, AgentMessage, AgentToolResult and AgentEvent, lines 374–end | src/pi/types.rs | Typed event discriminants, role and outcome fields, terminal reasons and tool correlation |
| P1 PORT | packages/ai/src/utils/event-stream.ts, EventStream, lines 26–96 | src/pi/events.rs | FIFO delivery, terminal result, pending receiver wakeup and no post-end delivery. Bound capacity in transport |
| P2 PORT | packages/agent/src/agent-loop.ts, runAgentLoop, runAgentLoopContinue and runLoop, lines 111–341 | src/pi/turn.rs | Initial and resumed turns, request preparation, error and abort exits, finishTurn precedence and event order |
| P2 PORT | Same file, streamAssistantResponse and failToolCallsFromTruncatedMessage, lines 390–517 | src/pi/stream.rs | Transform before conversion, deltas, terminal message, zero tool execution on length stop |
| P3 PORT | Same file, executeToolCallsSequential lines 540–591 and preparation, execution and finalization lines 684–end | src/pi/tools.rs | Ordered calls, hooks and error outcomes. Revalidate changed arguments in the product adapter |
| RA-04 PORT | packages/coding-agent/src/core/usage-totals.ts, createUsageTotals, addUsageToTotals, combineUsage | src/pi/usage.rs | Preserve optional counters and cost provenance. BE is the billing authority |
| RA-07 PORT | packages/coding-agent/src/core/tools/truncate.ts, truncateHead, truncateTail, sliceHead, sliceTail and tools/edit-diff.ts, normalizeToLF, applyReplacementsToOriginal | src/pi/text.rs | UTF-16 offsets mapped to valid UTF-8 boundaries, mixed line endings and unchanged bytes. Only exact edits on approved text |
| RA adapters NEW | No Pi equivalent required | wire, policy, plan, context, replay, engine, artifact, allocation, bridge and image | RPC, authorization, budget, checked evidence and host lifecycle remain product-owned |

Exclude parallel tool execution, TUI, shell, extensions, arbitrary file access, provider authentication and provider-specific transport. No automatic upstream updates. Re-pin through a scoped diff, regenerated traces and owner review of changed behavior.

### P0 — Establish the executable baseline

- [x] Verify `git rev-parse HEAD` equals the pin in the direct clone. Record `git status --short`, Node version and lockfile SHA-256. Create the local branch and retain the original license.
- [x] Install the locked dependencies with `npm ci` in the Pi clone. From packages/agent run `npm exec -- vitest run test/agent-loop.test.ts`. Record baseline failures separately. No live model credentials.
- [x] Add `packages/agent/test/rust-port-traces.test.ts` in that branch using the pinned tests' fake streaming provider and deterministic tools. Feed the real upstream loop, never a reimplementation. Emit input and expected JSONL into the Rust checkout under tests/fixtures/pi. Repeat twice and compare hashes after normalizing timestamps, durations and generated IDs by first appearance. Preserve event order, IDs shared across events, content, errors, usage and stop reasons.
- [x] Check in fixture provenance only after review. A missing or empty trace, skipped case or mismatched pin fails the suite. Never derive expected output from Rust.

### P1 — Translate types and event delivery

- [x] Add tests/pi_events.rs for start, two deltas, end, an awaiting consumer and a late write. Assert exactly one terminal result and the P0 event order. Run `cargo test --locked --test pi_events` and capture failure.
- [x] Translate P1 rows into src/pi/mod.rs, types.rs and events.rs with a typed event sink and a fallible terminal result. Register the module in src/lib.rs. Run the same test to green and record source mapping.

### P2 — Translate the real turn loop

- [x] In tests/pi_turn.rs assert exact trace equality against message events, transform-before-convert, aborted response, finishTurn end and single continuation. Use pinned agent-loop.test.ts lines 167, 306, 1231, 1340 and 1396 as fixture anchors. Run `cargo test --locked --test pi_turn` and retain the failing diff.
- [x] Translate P2 rows. Inject a deterministic stream source for the tests. Preserve Pi callback order. Keep state in memory for the current unit only. Re-run the target and reject a diff in any ordered event or extra model request.

### P3 — Translate sequential tools and prove parity

- [x] In tests/pi_tools.rs test success, malformed input, truncated call, sequential abort, hook rejection and termination using upstream tests at lines 358, 509, 642, 920, 1003, 1855 and 1906. Assert no effects after termination. Run `cargo test --locked --test pi_tools` to red.
- [x] Translate P3 rows. Run `cargo test --locked --test pi_events --test pi_turn --test pi_tools` and record case counts and normalized SHA pairs. Fail on unexplained divergence.
- [x] Require review of the Pi-to-Rust diff, notice, manifests and traces. Compare product-specific denial of mutated arguments with upstream line 581 in a separate policy test. Do not rewrite the baseline to hide the difference.


**Acceptance** — P0–P3 and the later usage and text ports supply AC-20 evidence. RA-10 gates AC-01..19.

## Review focus

1. A well-formed result from a prior job arrives on the same WSS connection after reset (RA-02, RA-08).
2. A billed request loses its acknowledgement while the client reconnects (RA-05, RA-06, RA-09).
3. A logical chunk fits but exceeds the encoded frame cap, or cancellation arrives with a full queue (RA-05, RA-09).
4. Valid-looking edits cross protected spans or escape the declared paths (RA-07).
5. A partitioned host returns after replacement. Only one generation can publish or bill (RA-10, G2).

## Execution conventions and file map

Each task owns the listed module and matching integration test. Export new modules from src/lib.rs. The wire module defines shared binding, task, action, frame and fault types. Other modules own their named types. Dependencies follow task order. Keep the engine free of network and filesystem I/O. RA-01 through RA-08 can run offline once dependencies are available. RA-09 uses loopback TLS. RA-10 requires the product integration gates below.

Record each step in the ledger when its state changes. Reuse the empty scaffold. Refresh Cargo.lock with `cargo generate-lockfile` after adding dependencies, before locked checks. Import the named APIs in each integration test. Test fragments below are assertions inside the named test, using #[tokio::test] for RA-09 and #[ignore] for RA-10. A missing module is acceptable for the first red run only. Once a signature exists, demonstrate the intended assertion failure before completing its body. A missing service or broken toolchain is blocked, never a passing test.

After each green result run `cargo test --locked` and `cargo fmt --check`. For each approved checkpoint stage only the task files and shared exports or lockfile changed by that task, inspect `git diff --cached --stat` and use the message shown. Where commits are not authorized, record the reviewed working diff instead. Never commit this spec checkout as part of a product task.

## File responsibilities

- RA-01 — src/wire.rs — Wire contract and task identity.
- RA-02 — src/policy.rs — Task grants and authorized actions.
- RA-03 — src/plan.rs — Plan dependency validation.
- RA-04 — src/context.rs — Context and model budget guard.
- RA-05 — src/replay.rs — Replay and bounded transfer.
- RA-06 — src/engine.rs — Product adapter for the translated Pi loop.
- RA-07 — src/artifact.rs — Document and patch proposals.
- RA-08 — src/allocation.rs — Reset and reuse across page jobs.
- RA-09 — src/bridge.rs — WSS bridge and cancellation.
- RA-10 — tests/support/pilot.rs — Agent image and end-to-end proof.

## Tasks

### Task 1 — RA-01 Wire contract and task identity

**Files** — src/wire.rs, tests/wire.rs, Cargo.toml, Cargo.lock, src/lib.rs, tests/fixtures/init.json.

**Interfaces** — `decode(bytes: &[u8]) -> Result<Frame, Fault>`. Types used or introduced here include Frame, Binding, Task, Action, Fault. Covers FR-BRG-01..02, FR-BRG-05.

- [x] **1. Write `wire_limits`** in tests/wire.rs with the following assertions.

```rust
assert!(decode(&vec![b' '; 65537]).is_err());
assert!(decode(br#"{"v":2,"type":"hello"}"#).is_err());
```

- [x] **2. Confirm red** with `cargo test --test wire`. Expect wire_limits to fail before implementation.
- [x] **3. Implement the interface** above. Create Cargo.toml, src/lib.rs, Cargo.lock and tests/fixtures/init.json. Define Frame as a tagged control or job enum per §6.2, Binding as the immutable run, allocation, generation, job and epoch tuple. Use nonempty opaque string IDs and positive u64 counters. Require v=1 and deny unknown fields. Use the §6.2 init fixture with a fixed clock before its deadline and round-trip it. Reject duplicate keys, truncated input and unsupported task names.
- [x] **4. Confirm green** with `cargo test --test wire`. Expect wire_limits and all companion cases in that target to pass with zero failures.
- [x] **5. Record the checkpoint** in the ledger and apply the commit convention above with `feat(agent): wire contract and task identity`.

### Task 2 — RA-02 Task grants and authorized actions

**Files** — src/policy.rs, tests/policy.rs.

**Interfaces** — `permit(task: Task, action: &Action) -> Result<(), Fault>`. Types used or introduced here include Task, Action, Binding. Covers FR-AGT-03, FR-ISO-01..03.

- [x] **1. Write `task_allowlist`** in tests/policy.rs with the following assertions.

```rust
assert!(permit(Task::Wiki, &Action::SearchKb("q".into())).is_err());
assert!(permit(Task::Document, &Action::SearchKb("q".into())).is_ok());
```

- [x] **2. Confirm red** with `cargo test --locked --test policy`. Expect task_allowlist to fail before implementation.
- [x] **3. Implement the interface** above. Represent all seven actions as typed variants. Intersect the static matrix with the grant at dispatch. Require live binding and deadline before every send. Reject empty queries, unissued evidence IDs and arbitrary tool strings. Test a valid tool with the preceding epoch and a changed allocation generation.
- [x] **4. Confirm green** with `cargo test --locked --test policy`. Expect task_allowlist and all companion cases in that target to pass with zero failures.
- [x] **5. Record the checkpoint** in the ledger and apply the commit convention above with `feat(agent): task grants and authorized actions`.

### Task 3 — RA-03 Plan dependency validation

**Files** — src/plan.rs, tests/plan.rs.

**Interfaces** — `validate(items: &[Item]) -> Result<(), Fault>`. Types used or introduced here include Item { id, title, dependencies, state, result_id }. Covers FR-AGT-02.

- [x] **1. Write `plan_boundaries`** in tests/plan.rs with the following assertions.

```rust
assert!(validate(&chain(20)).is_ok());
assert!(validate(&chain(21)).is_err());
assert!(validate(&cycle()).is_err());
```

- [x] **2. Confirm red** with `cargo test --locked --test plan`. Expect plan_boundaries to fail before implementation.
- [x] **3. Implement the interface** above. Create local chain and cycle fixtures with pending states. Use a topological walk over distinct IDs. Reject missing dependencies, duplicate IDs, two active items, done without checked result and activation before dependencies complete. Accept only increasing plan revisions for the current unit.
- [x] **4. Confirm green** with `cargo test --locked --test plan`. Expect plan_boundaries and all companion cases in that target to pass with zero failures.
- [x] **5. Record the checkpoint** in the ledger and apply the commit convention above with `feat(agent): plan dependency validation`.

### Task 4 — RA-04 Context and model budget guard

**Files** — src/context.rs, tests/context.rs.

**Interfaces** — `input_cap(window: u32, role_in: u32, role_out: u32) -> Result<u32, Fault>`. Types used or introduced here include Budget, PackedContext, Fault. Covers FR-AGT-04..06.

- [x] **1. Write `context_cap`** in tests/context.rs including the pinned usage-totals.test.ts cases for missing versus zero fields, and with the following assertions.

```rust
assert_eq!(input_cap(16384, 20000, 4096).unwrap(), 10649);
assert!(input_cap(16383, 20000, 4096).is_err());
```

- [x] **2. Confirm red** with `cargo test --locked --test context`. Expect context_cap to fail before implementation.
- [x] **3. Implement the interface** above. Use u64 intermediates for floor(9 × window / 10) minus min(role_out, window / 4), capped by role_in. Validate BE-reported packed tokens and frozen role, reject overflow and request a split. Never truncate mandatory evidence locally. Test exact fit, one token over, changed locality and missing price. The BE owns tokenization, prompt construction and billing.
- [x] **4. Confirm green** with `cargo test --locked --test context`. Expect context_cap and all companion cases in that target to pass with zero failures.
- [x] **5. Record the checkpoint** in the ledger and apply the commit convention above with `feat(agent): context and model budget guard`.

### Task 5 — RA-05 Replay and bounded transfer

**Files** — src/replay.rs, tests/replay.rs.

**Interfaces** — `Replay::accept(&mut self, seq: u64, digest: [u8; 32]) -> Result<Disposition, Fault>`. Types used or introduced here include Replay, Disposition, Frame. Covers FR-BRG-02..03, FR-BRG-06..07, FR-PIPE-04.

- [x] **1. Write `replay_gap`** in tests/replay.rs with the following assertions.

```rust
let mut r = Replay::default();
assert_eq!(r.accept(1, [1;32]).unwrap(), Disposition::New);
assert_eq!(r.accept(1, [1;32]).unwrap(), Disposition::Duplicate);
assert!(r.accept(1, [2;32]).is_err());
assert!(r.accept(3, [3;32]).is_err());
```

- [x] **2. Confirm red** with `cargo test --locked --test replay`. Expect replay_gap to fail before implementation.
- [x] **3. Implement the interface** above. Scope replay state to one binding. Track contiguous ack, require matching digests on replay and pause producers before 2 MiB of unacknowledged encoded bytes. Chunk at 32 KiB raw with base64 payload, contiguous offset, total and SHA-256. Check encoded frame size. Test 4 MiB and one byte over, a missing chunk, altered digest and ack beyond last sent. Retain receipt references in the BE.
- [x] **4. Confirm green** with `cargo test --locked --test replay`. Expect replay_gap and all companion cases in that target to pass with zero failures.
- [x] **5. Record the checkpoint** in the ledger and apply the commit convention above with `feat(agent): replay and bounded transfer`.

### Task 6 — RA-06 Product adapter for the translated Pi loop

**Files** — src/engine.rs, tests/engine.rs.

**Interfaces** — `Engine::step(&mut self, input: Input) -> Result<Effect, Fault>`. Types used or introduced here include Input, Effect, Engine, Binding, Replay, Budget. Covers FR-AGT-02..06, FR-PIPE-01.

- [x] **1. Write `stop_repetition`** in tests/engine.rs with the following assertions.

```rust
let mut e = wiki_engine();
assert!(e.step(search("orders")).is_ok());
e.step(unchanged_evidence()).unwrap();
assert!(matches!(e.step(search("orders")), Err(Fault::Repeated)));
```

- [x] **2. Confirm red** with `cargo test --locked --test engine`. Expect stop_repetition to fail before implementation.
- [x] **3. Implement the interface** above. Create test helpers for an initialized wiki job, search action and checked unchanged result. Drive the translated P2/P3 code through the following adapter states. Never duplicate its loop. Drive Ready → Exploring → AwaitingResult → Exploring → Generating → Submitting → Settled. Permit one pending action. Fingerprint normalized action plus selected evidence hashes. Charge failed attempts. Reject exploration call 13 or tool 25. On submit request worker context, then bounded output using role and schema from §6.1. Test cancellation in every state including ambiguous provider result. Never reissue that call.
- [x] **4. Confirm green** with `cargo test --locked --test engine`. Expect stop_repetition and all companion cases in that target to pass with zero failures.
- [x] **5. Record the checkpoint** in the ledger and apply the commit convention above with `feat(agent): bounded pi-style loop`.

### Task 7 — RA-07 Document and patch proposals

**Files** — src/artifact.rs, tests/artifact.rs.

**Interfaces** — `check_path(path: &str, allowed: &[String]) -> Result<(), Fault>`. Types used or introduced here include Edit, Section, Candidate, Fault. Covers FR-PIPE-02..04.

- [x] **1. Write `reject_paths`** in tests/artifact.rs including upstream truncate-surrogates.test.ts and mixed CRLF replacements, and with the following assertions.

```rust
let paths = vec!["src/a.rs".to_owned()];
assert!(check_path("src/a.rs", &paths).is_ok());
assert!(check_path("../src/a.rs", &paths).is_err());
assert!(check_path("C:/src/a.rs", &paths).is_err());
```

- [x] **2. Confirm red** with `cargo test --locked --test artifact`. Expect reject_paths to fail before implementation.
- [x] **3. Implement the interface** above. Emit typed in-memory edits with base hash, line range and replacement. Allow only exact canonical source paths, UTF-8 and declared text entries. Reject links, collisions, redacted overlaps and more than 20 files. Limit proposals to 1 MiB and require trusted diff-size validation too. Emit document sections with ordinal and evidence handles. Test 21 sections, unbound citations and a valid two-section document. No shell or direct export.
- [x] **4. Confirm green** with `cargo test --locked --test artifact`. Expect reject_paths and all companion cases in that target to pass with zero failures.
- [x] **5. Record the checkpoint** in the ledger and apply the commit convention above with `feat(agent): document and patch proposals`.

### Task 8 — RA-08 Reset and reuse across page jobs

**Files** — src/allocation.rs, tests/allocation.rs.

**Interfaces** — `Allocation::reset(&mut self, binding: &Binding) -> Result<(), Fault>`. Types used or introduced here include Allocation, Binding, Engine. Covers FR-ISO-04..06, FR-HOST-05.

- [x] **1. Write `reject_stale`** in tests/allocation.rs with the following assertions.

```rust
let mut a = settled_page();
let old = a.binding().unwrap().clone();
a.reset(&old).unwrap();
assert!(a.binding().is_none());
assert!(a.reset(&old).is_err());
```

- [x] **2. Confirm red** with `cargo test --locked --test allocation`. Expect reject_stale to fail before implementation.
- [x] **3. Implement the interface** above. Build settled_page using the engine fixture. Keep connection state separate from optional unit state. Drop unit futures, clear grants and scratch, clear replay and emit reset_done before accepting init. The wire dispatcher caches the last resetId and reply outside unit state. Replay an identical reset_done without invoking reset twice. Test a duplicate after the next init. A failed cleanup exits the process. Test three units on one allocation, old result after reset, changed scope, timeout at 5 s and 30 s idle expiry using paused Tokio time.
- [x] **4. Confirm green** with `cargo test --locked --test allocation`. Expect reject_stale and all companion cases in that target to pass with zero failures.
- [x] **5. Record the checkpoint** in the ledger and apply the commit convention above with `feat(agent): reset and reuse across page jobs`.

### Task 9 — RA-09 WSS bridge and cancellation

**Files** — src/bridge.rs, tests/bridge.rs, src/main.rs, tests/support/mod.rs.

**Interfaces** — `run(config: Config, cancel: CancellationToken) -> Result<(), Fault> (async)`. Types used or introduced here include Config, Allocation, Frame. Covers FR-BRG-01..06, FR-MET-01.

- [x] **1. Write `bridge_reconnect`** in tests/bridge.rs with the following assertions.

```rust
let trace = run_fixture("disconnect_after_submit").await;
assert_eq!(trace.accepted_candidates, 1);
assert_eq!(trace.duplicate_charges, 0);
```

- [x] **2. Confirm red** with `cargo test --locked --test bridge`. Expect bridge_reconnect to fail before implementation.
- [x] **3. Implement the interface** above. Create src/main.rs and tests/support/mod.rs with run_fixture using an in-process TLS server and ephemeral CA. Read the one-use bootstrap grant from a protected mounted file. Verify private WSS origin, certificate and cw.batch.v1. Rotate the scoped token on reconnect. Use 15 s heartbeat, 1/2/4/8/16/30 s capped reconnect and 45 s loss deadline. Prioritize abort over I/O, reject invalid certificates and test disconnect, cancellation under backpressure and missing ack. Record only allowed progress fields. Fixture counts simulated receipts only.
- [x] **4. Confirm green** with `cargo test --locked --test bridge`. Expect bridge_reconnect and all companion cases in that target to pass with zero failures.
- [x] **5. Record the checkpoint** in the ledger and apply the commit convention above with `feat(agent): wss bridge and cancellation`.

### Task 10 — RA-10 Agent image and end-to-end proof

**Files** — tests/support/pilot.rs, tests/pilot.rs, tests/support/mod.rs, Dockerfile, .dockerignore.

**Interfaces** — `pilot(scenario: &str) -> Result<Report, Fault> (test harness only)`. Types used or introduced here include Report, real BE and host inventory. Covers FR-AGT-01, NFR-01..04, AC-01..19.

- [x] **1. Write `isolated_pilot`** in tests/pilot.rs with the following assertions.

```rust
let report = pilot("two_hosts_three_pages").unwrap();
assert_eq!(report.pages_accepted, 3);
assert_eq!(report.stale_writes, 0);
assert_eq!(report.orphans_after_reconciliation, 0);
```

- [x] **2. Confirm red** with `cargo test --locked --test pilot -- --ignored --nocapture`. Expect isolated_pilot to fail before implementation.
- [x] **3. Implement the interface** above. Create Dockerfile, .dockerignore and tests/support/pilot.rs. Use a locked multi-stage build, approved digest-pinned builder and minimal runtime, numeric non-root user, CA roots and executable only. Generate SBOM and sign release digest through product CI. Make the ignored live test call the staging BE via authenticated HTTPS and collect actual job, usage and host reports. Fail on missing evidence. Run each external gate below. Do not simulate pilot success.
- [x] **4. Build and validate the image** with `cargo build --release --locked` and `docker build -t rust-lightweight-agent:pilot .`. Deploy the signed digest to approved staging only. Require all G1–G4 evidence before release.
- [ ] **5. Confirm green** with `cargo test --locked --test pilot -- --ignored --nocapture`. Expect isolated_pilot and all companion cases in that target to pass with zero failures.
- [ ] **6. Record the checkpoint** in the ledger and apply the commit convention above with `feat(agent): agent image and end-to-end proof`.

## Product integration gates

These are cross-repository dependencies. The Rust binary cannot establish them in isolation. Product owners attach actual product paths, revisions, commands and redacted results in the ledger. No product repository has been selected here.

| Gate | Dependency and required evidence | Acceptance |
|---|---|---|
| G1 | BE and worker, §§3–6. Replay the same POST, simulate model disconnect, exercise ACL revocation, validate canonical prompts, one charge, scan and pointer rollback. Run the same wire fixtures against both implementations | AC-01, 03–09, 12, 18 |
| G2 | Platform and BE, §§3.1–3.2. Exercise concurrent claims, three-page reuse, failed reset, draining, stale capacity, dual-host loss and recovery. Record quota snapshots and allocation generations. Use batch caps of two for the parallel scenario | AC-02, 10, 13–17, 19 |
| G3 | FE, sync and telemetry, §§6–7. Reconnect two tabs across a replay gap, cancel while publishing, verify historical links, artifact ownership and usage reconciliation | AC-05, 07, 08, 11, 12 |
| G4 | Operations and evaluation, §8. Compare fresh and reused allocations, classic and agentic quality, replay and live models. Capture 30 runs per task and configuration, protected RAG traffic, p95, cost per accepted page and cleanup evidence | NFR-01..04, AC-10, 11, 14 |

**Exit** — P0–P3 accepted with trace parity, all ten tasks verified, G1–G4 passed on recorded revisions and no unresolved authority, billing or cleanup failures. Enable wiki first. Document and patch each need their own passing evidence. On a failed release gate follow §9 rollback and reopen affected ledger rows.
