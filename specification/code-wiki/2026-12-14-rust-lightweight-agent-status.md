# Rust lightweight agent — implementation status

[Spec v1.2](2026-12-14-code-wiki-agentic-pipeline.en.md) · [Superpowers plan](2026-12-14-rust-lightweight-agent-plan.md)

**2026-12-14 · RA-10 blocked · 4/4 Pi stages verified locally · 9/10 implementation tasks verified · 0/4 integration gates passed**

Pi source at D:/Project/AIProject/pi-agent-source on codex/rust-agent-port, pinned to 87b058778aeab63f9a21e2419f2758cb829127d2. Product working diff in D:/Project/AIProject/rust-lightweight-agent on codex/rust-agent. All times Asia/Saigon. Local verification excludes deployment and owner acceptance.

## Update protocol

- The executing engineer updates this file and the matching plan checkbox at start, red test, green test, review, blocker, resume and completion. Report changes to the owner during execution. Do not wait until the end of a phase.
- Use pending → active → red → green → verified. Use blocked with a reason and next action, or reopened on regression. Green requires the named tests. Verified also requires the task checkpoint and regression checks. No credit for skipped, ignored or unexecuted tests.
- In one edit update the row, totals, next action and append the dated log entry. Record Asia/Saigon time, component revision or working diff, exact command, result count, redacted evidence path and next action. Retain failure history. Never paste secrets or source excerpts.
- On resume compare the recorded revision with the current checkout, rerun the last relevant check if changed and reopen affected rows. Keep integration status independent from local test status. This file is maintained during execution, with no background poller.

## Pi port before integration

| ID | State | Remaining evidence |
|---|---|---|
| P0 | verified | Use the 14 source-derived full ordered traces in P1-P3 tests. Owner commit approval pending. |
| P1 | verified | Scope reviewed in PORTING.md |
| P2 | verified | Use the port in the product adapter |
| P3 | verified | RA-01 |

## Implementation

| ID | Deliverable | State | Evidence | Next action |
|---|---|---|---|---|
| RA-01 | Wire contract and task identity | verified | cargo test --locked --test wire (6/6), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| RA-02 | Task grants and authorized actions | verified | cargo test --locked --test policy (6/6), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| RA-03 | Plan dependency validation | verified | cargo test --locked --test plan (4/4), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| RA-04 | Context and model budget guard | verified | cargo test --locked --test context (6/6), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| RA-05 | Replay and bounded transfer | verified | cargo test --locked --test replay (3/3), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| RA-06 | Product adapter for the translated Pi loop | verified | cargo test --locked --test engine (7/7), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| RA-07 | Document and patch proposals | verified | cargo test --locked --test artifact (13/13), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| RA-08 | Reset and reuse across page jobs | verified | cargo test --locked --test allocation (3/3), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| RA-09 | WSS bridge and cancellation | verified | cargo test --locked --test transport (6/6) --test bridge (3/3), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| RA-10 | Agent image and end-to-end proof | blocked | cargo build --release --locked, cargo fmt --check, cargo test --locked (96 passed, 1 ignored), and docker build -t rust-lightweight-agent:pilot . (user 65532:65532, id sha256:2fdb082c5c96da60f87edaf537184f85a740e680ba5effbfa677ae3cb818aab8) passed; isolated_pilot fails closed (Denied) without staging BE | Deploy signed image to approved staging BE and execute G1-G4 integration gates |

## Integration

| Gate | Scope | State | Required evidence |
|---|---|---|---|
| G1 | BE and worker | pending | Real contract, permission and billing tests |
| G2 | Docker and gVisor | pending | Multi-host placement, reset, failure and recovery |
| G3 | FE and sync | pending | SSE replay, cancel and publication traces |
| G4 | Performance and quality | pending | Paired benchmark and rollout decision |

## Change log

| Date | Scope | Change | Evidence | Next |
|---|---|---|---|---|
| 2026-12-14 | Design | Drafted allocation and placement rules, plan and ledger | Linked EN draft and plan above | Superseded by the source port review |
| 2026-12-14 | Owner correction | Stop coding and port the actual selected Pi sources | Direct clone checked, no source changes in selected paths between a5089a6 and 87b0587 | Review revised plan |
| 2026-12-14 18:20:29 | P0 | active · step 1/4 | git switch -c codex/rust-agent-port, Node 24.14.0, package-lock SHA256 DE470530C8F156EF957BE9B9C668A6F1729ED1B5148FF64E617865E56B414B53, third_party/pi/LICENSE copied | npm ci and baseline |
| 2026-12-14 18:20:50 | P0 | active · step 2/4 | npm ci --no-audit --no-fund (428 packages), npm exec -- vitest run test/agent-loop.test.ts 40/40 passed. Node engine warnings for unrelated workspaces. | Generate paired deterministic fixtures |
| 2026-12-14 18:21:58 | P1 | red · step 1/2 | cargo test --locked --test pi_types failed E0425, E0433 for missing AgentEvent, Message, StopReason | Translate packages/agent/src/types.ts while P0 fixtures run |
| 2026-12-14 18:22:26 | P1 | active · step 1/2 | cargo test --locked --test pi_types 2/2 passed, src/pi/types.rs | Verify stream and Pi event records |
| 2026-12-14 18:22:33 | P1 | red · step 1/2 | cargo test --locked --test pi_events exits 101 with E0432 for missing event stream exports | Run behavioral red with public signatures, then port EventStream bodies |
| 2026-12-14 18:23:14 | P1 | red · step 1/2 | cargo test --locked --test pi_events exits 101 with seven expected assertion failures against signature-only stubs | Translate EventStream FIFO and terminal resolution |
| 2026-12-14 18:23:53 | P1 | active · step 1/2 | cargo test --locked --test pi_events passed all 7; cargo test --locked passed all 9; event files formatted | Check typed traces and resolve scaffold-wide cargo fmt --check diffs |
| 2026-12-14 18:23:59 | P2 | red · step 1/2 | cargo test --locked --test pi_turn missing run_agent_loop_continue E0432 | Translate runAgentLoop and streamAssistantResponse |
| 2026-12-14 18:24:37 | P3 | red · step 1/3 | cargo test --locked --test pi_tools missing trace harness E0425 | Port sequential tool path and compare actual outputs |
| 2026-12-14 18:25:28 | P0 | active · step 3/4 | Pinned Pi runAgentLoop and runAgentLoopContinue produced 13/13 JSONL traces using deterministic provider and tools. First capture passed. | Re-capture in an independent directory, compare SHA-256, validate fixture completeness and source pin. |
| 2026-12-14 18:25:38 | P3 | red · step 1/3 | cargo test --locked --test pi_tool_unit E0432 missing Tools and execute_sequential | Exercise sequential abort and hook order |
| 2026-12-14 18:26:40 | P2 | red · step 1/2 | cargo test --locked --test pi_turn captured finish-end divergence while tool port was a stub | Recheck after sequential execution |
| 2026-12-14 18:26:40 | P3 | red · step 1/3 | cargo test --locked --test pi_tool_unit 10 expected failures. pi_tools mismatch on tool-success, .superpowers/pi-tools-red.log | Compare real hook execution and trace order |
| 2026-12-14 18:27:26 | P1 | green · step 2/2 | cargo test --locked --test pi_types --test pi_events, 9 passed and actual events reproduced in 13 cases | Review typed sink |
| 2026-12-14 18:27:26 | P2 | green · step 2/2 | cargo test --locked --test pi_turn 8/8 including 7 normal and exceptional Pi trajectories | Review stream and turn translation |
| 2026-12-14 18:27:26 | P3 | green · step 1/3 | cargo test --locked --test pi_tools --test pi_tool_unit 16/16 passed. All 13 upstream traces match. | Save hash pairs and review mapping |
| 2026-12-14 18:28:03 | P0 | verified · step 4/4 | 13/13 independent SHA-256 pairs matched; SHA256SUMS digest 3c6f40e8895655a267f01f588c72e05530491ce44bf4c76cc36167ce43f5430c. 53/53 focused Pi tests passed. Missing, empty, and wrong fixture pin were rejected. Biome passed. Full npm check stopped on upstream model catalog TypeScript errors with no capture-test diagnostic. | Reviewed fixture provenance, full event schema and pinned producer ready for P1-P3 parity. Owner commit approval pending. |
| 2026-12-14 18:28:46 | P0 | active · step 4/4 | Review added one source-derived queued follow-up and prepareRequest trace plus a source worktree integrity check. | Re-capture and reverify 14 fixtures. |
| 2026-12-14 18:28:54 | P1 | reopened · step 2/2 | 3 regressions reproduced .superpowers/states-red.log on pending, deferred and system blocks | Extend typed roles |
| 2026-12-14 18:28:54 | P2 | reopened · step 2/2 | System message dropped explicit empty deltas. P3 owner authorized subsequent RA tasks after review. | Normalize tool declarations like transcript.ts |
| 2026-12-14 18:29:04 | P1 | green · step 2/2 | pi_types 3/3 after review, pending partial and deferred roundtrip supported | Manifest sweep |
| 2026-12-14 18:29:04 | P2 | active · step 2/2 | pi_turn 10/11, original and regression tests pass. Waiting for new queued-prepare trace. | Verify 14th case |
| 2026-12-14 18:30:04 | P0 | verified · step 4/4 | 14 paired captures match SHA256SUMS. npm run check has unrelated upstream model catalog errors. | Baseline pinned |
| 2026-12-14 18:30:04 | P1 | verified · step 2/2 | cargo test --locked 38 passed, cargo fmt --check passed. 7 FIFO and 3 type tests. | Scope reviewed in PORTING.md |
| 2026-12-14 18:30:04 | P2 | verified · step 2/2 | cargo test --locked --test pi_turn 11 passed after review fixes including queued-prepare | Use the port in the product adapter |
| 2026-12-14 18:30:04 | P3 | green · step 2/3 | cargo test --locked --test pi_manifest -- --nocapture, 14 SHA pairs match tests/fixtures/pi/parity.txt | Review gate |
| 2026-12-14 18:30:04 | P3 | verified · step 3/3 | P0-P3 mapping, MIT notice and review findings checked. Owner authorized RA steps. 38 Rust tests passed. | RA-01 |
| 2026-12-14 18:30:17 | P0 | verified · step 4/4 | Added queued-prepare coverage and tracked source pin integrity check. 14/14 independent SHA-256 pairs matched; SHA256SUMS digest 58c38425eaa69cef5647a0e0b1e1541feef77f4b8b2e2bf318715e6ec50a1cd6. 54/54 focused Pi tests passed. | Use the 14 source-derived full ordered traces in P1-P3 tests. Owner commit approval pending. |
| 2026-12-14 18:30:58 | RA-01 | active · step 0/5 | Wire and independent plan guard work started after Pi review | Add contract tests |
| 2026-12-14 18:31:15 | RA-05 | active · step 0/5 | Replay transport contract review | Write replay tests |
| 2026-12-14 18:32:14 | RA-01 | active · step 1/5 | Wire tests drafted for cap, pilot init, identities, malformed envelopes and reset | Run wire target for RED |
| 2026-12-14 18:32:19 | RA-01 | red · step 2/5 | cargo test --test wire RED: wire module lacks types and decoder | Implement typed wire boundary and verify expected assertion RED then GREEN |
| 2026-12-14 18:32:20 | RA-03 | active · step 1/5 | Added plan_boundaries and dependency, result and revision tests | Run cargo test --locked --test plan for red |
| 2026-12-14 18:32:24 | RA-05 | active · step 1/5 | tests/replay.rs covers ordering, replay, ack and 4 MiB boundary | Run red |
| 2026-12-14 18:32:31 | RA-05 | red · step 2/5 | cargo test --locked --test replay failed E0433/E0425 missing Replay, Outbox and chunks | Implement bounded transfer |
| 2026-12-14 18:32:41 | RA-01 | red · step 2/5 | wire_limits compiled and failed at the valid 65536-byte boundary | Implement frame validation and the pinned init fixture |
| 2026-12-14 18:32:56 | RA-04 | active · step 1/5 | Added context_cap and packed-role, Pi usage parity and arithmetic tests | Run cargo test --locked --test context for red |
| 2026-12-14 18:33:21 | RA-05 | active · step 3/5 | Added bounded digest replay, encoded byte accounting, lazy 32 KiB chunks and checked reassembly | Run replay suite |
| 2026-12-14 18:33:29 | RA-05 | green · step 4/5 | cargo test --locked --test replay 3/3 passed including 4 MiB boundary | Review with bridge |
| 2026-12-14 18:33:31 | RA-03 | red · step 2/5 | plan_boundaries rejected 21 items only after implementation, and all four assertions-based tests failed against stubs; ra03-plan-red.log | Implement dependency validation and unit revision CAS |
| 2026-12-14 18:33:31 | RA-04 | red · step 2/5 | context_cap observed 0 rather than 10649, and all six assertions-based tests failed against stubs; ra04-context-red.log | Implement checked budget cap, frozen-role guard and pinned Pi usage functions |
| 2026-12-14 18:34:00 | RA-01 | active · step 3/5 | Implemented bounded decode, typed IDs, duplicate-key rejection and the pinned init fixture | Run wire target for GREEN |
| 2026-12-14 18:34:04 | RA-03 | active · step 3/5 | Implemented stable topological traversal, dependency and state checks, unit-scoped revision CAS and checked result preservation | Run cargo test --locked --test plan and full verification |
| 2026-12-14 18:34:07 | RA-01 | green · step 4/5 | cargo test --locked --test wire: 6 passed | Review the working diff and run full locked tests and format check |
| 2026-12-14 18:34:19 | RA-03 | green · step 4/5 | cargo test --locked --test plan passed 4 tests; ra03-plan-green.log | Review working diff, run full verification and record checkpoint |
| 2026-12-14 18:34:34 | RA-07 | active · step 1/5 | Wrote proposal guardrail, surrogate-slicing, and mixed-line-ending tests against pinned Pi behavior | Run cargo test --locked --test artifact and verify red |
| 2026-12-14 18:34:37 | RA-08 | active · step 1/5 | tests/allocation.rs covers stale bindings, duplicate reset and deadlines | Run red |
| 2026-12-14 18:34:37 | RA-08 | red · step 2/5 | cargo test --locked --test allocation missing module | Implement allocation lifecycle |
| 2026-12-14 18:34:52 | RA-04 | active · step 3/5 | Implemented FR-LLM-03 caps, price and frozen-role checks, and three pinned Pi usage functions with checked arithmetic | Run cargo test --locked --test context and full verification |
| 2026-12-14 18:35:05 | RA-04 | green · step 4/5 | cargo test --locked --test context passed 6 tests; ra04-context-green.log | Review working diff, run full verification and record checkpoint |
| 2026-12-14 18:35:05 | RA-08 | active · step 3/5 | Added generation and scope guards plus duplicate receipt handling | Verify paused clock deadlines |
| 2026-12-14 18:35:19 | RA-02 | active · step 1/5 | Policy tests drafted for allowlist, live binding, deadlines and issued evidence | Run policy target for RED |
| 2026-12-14 18:35:24 | RA-02 | red · step 2/5 | Policy target RED: missing Task grant, ActionKind and permit APIs | Verify expected assertion RED then implement policy |
| 2026-12-14 18:35:39 | RA-07 | red · step 2/5 | cargo.exe test --locked --test artifact ran 13 tests and failed as expected against interface-only stubs | Translate the pinned Pi algorithms and implement artifact validation |
| 2026-12-14 18:35:48 | RA-08 | green · step 4/5 | cargo test --locked --test allocation passed 3/3 stale, reuse and timeout tests | Exercise with bridge |
| 2026-12-14 18:35:54 | RA-02 | red · step 2/5 | task_allowlist compiled and failed because the stub allowed SearchKb on wiki | Implement task and grant intersection |
| 2026-12-14 18:36:15 | RA-06 | active · step 0/5 | Verified branch names with git status -sb. Created implement-state.md. | Implement engine adapter |
| 2026-12-14 18:36:21 | RA-02 | active · step 3/5 | Implemented typed capability intersection, exact binding and time checks, and grant-local evidence | Run policy target for GREEN |
| 2026-12-14 18:36:32 | RA-02 | green · step 4/5 | cargo test --locked --test policy --test wire: 12 passed | Review working diff and run the full locked tests and format check |
| 2026-12-14 18:36:34 | RA-06 | active · step 1/5 | tests/engine.rs repetition, single flight, cancellation, 12/24 limits and uncertain billing | Check failures |
| 2026-12-14 18:36:35 | RA-06 | red · step 2/5 | cargo test --locked --test engine missing Engine and Input | Bind pure state transition guard to Pi runtime |
| 2026-12-14 18:37:38 | RA-09 | active · step 1/5 | Added real TLS WebSocket tests for reconnect and rotation, authentication, frame bounds and cancellation under backpressure | Run cargo test --locked --test transport for red |
| 2026-12-14 18:37:41 | RA-10 | active · step 1/6 | Ignored live staging pilot test drafted for three accepted pages with zero stale writes and orphans | Confirm pilot target RED before implementation |
| 2026-12-14 18:37:42 | RA-10 | red · step 2/6 | cargo test --locked --test pilot RED: staging harness module does not yet exist | Implement authenticated HTTPS pilot and pinned agent image |
| 2026-12-14 18:42:54 | RA-07 | green · step 4/5 | cargo test --locked --test artifact: 13 passed (Pi truncate/edit-diff + path/patch/document guards) | Run full locked suite and format check for checkpoint |
| 2026-12-14 18:44:03 | RA-06 | green · step 4/5 | cargo test --locked --test engine: 7 passed (state machine + Pi runtime adapter) | Run full locked suite and format check for checkpoint |
| 2026-12-14 18:44:10 | RA-09 | red · step 2/5 | cargo test --locked --test transport failed E0432 missing Config, Inbound, run in src/transport.rs (ra09-transport-red.log) | Implement WSS transport, bridge supervisor, CLI entrypoint and bridge reconnect tests |
| 2026-12-14 18:47:30 | RA-09 | green · step 4/5 | cargo test --locked --test transport --test bridge: 9 passed (TLS reconnect, token rotation, stale result, duplicate reset, chunked submit, cancellation) | Run full locked suite and format check for checkpoint |
| 2026-12-14 18:48:28 | RA-01 | verified · step 5/5 | cargo test --locked --test wire (6/6), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| 2026-12-14 18:48:28 | RA-02 | verified · step 5/5 | cargo test --locked --test policy (6/6), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| 2026-12-14 18:48:28 | RA-03 | verified · step 5/5 | cargo test --locked --test plan (4/4), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| 2026-12-14 18:48:28 | RA-04 | verified · step 5/5 | cargo test --locked --test context (6/6), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| 2026-12-14 18:48:28 | RA-05 | verified · step 5/5 | cargo test --locked --test replay (3/3), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| 2026-12-14 18:48:28 | RA-06 | verified · step 5/5 | cargo test --locked --test engine (7/7), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| 2026-12-14 18:48:28 | RA-07 | verified · step 5/5 | cargo test --locked --test artifact (13/13), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| 2026-12-14 18:48:28 | RA-08 | verified · step 5/5 | cargo test --locked --test allocation (3/3), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| 2026-12-14 18:48:28 | RA-09 | verified · step 5/5 | cargo test --locked --test transport (6/6) --test bridge (3/3), full RA-01..09 suite (95/95), clippy -D warnings, rustfmt --check passed; working diff reviewed | Awaiting owner commit approval |
| 2026-12-14 18:50:02 | RA-10 | blocked · step 4/6 | cargo build --release --locked, cargo fmt --check, cargo test --locked (96 passed, 1 ignored), and docker build -t rust-lightweight-agent:pilot . (user 65532:65532, id sha256:2fdb082c5c96da60f87edaf537184f85a740e680ba5effbfa677ae3cb818aab8) passed; isolated_pilot fails closed (Denied) without staging BE | Deploy signed image to approved staging BE and execute G1-G4 integration gates |
