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

### Task 1: Freeze the existing RPC and tool-discovery baseline

**Files:** Create tests/achl_baseline.rs and tests/support/achl.rs. Modify benchmarks/BENCHMARK.md and README.md only for the repeatable invocation. Create docs/plans/achl-implement-state.md to track execution evidence from this first task.

**Interfaces:** Existing run --rpc, get_state, get_context_breakdown and tool_search. Produce spawn_agent_fixture(args: &[&str]) -> RpcFixture in test support.

- [ ] **1. Red** A synthetic task requires ls. Compare default, --tools read,ls and --tools read,ls --defer-tools ls. Assert the deferred arm hides ls before search, activates it on discovery and produces the same expected file listing. Capture an unsuccessful discovery separately.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_baseline baseline_visibility`. Reference the missing spawn_agent_fixture helper first.
- [ ] **3. Implement** Drive the existing binary through piped JSONL in a temporary directory. Stub the provider, isolate HOME and disable MCP, skills and instructions. Leave stdin open through agent_end.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_baseline baseline_visibility`. Record declared schema bytes, reported token estimates, tool errors and terminal outcome by arm. No claim about model accuracy from this scripted trace.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(agent): freeze rpc visibility and discovery baseline`.

### Task 2: Verify a pinned package before startup

**Files:** Create src/achl.rs and tests/achl_package.rs. Modify src/lib.rs.

**Interfaces:** Consume §4 schema 1 and the independent launcher record. Produce load_launch(assignment: &Path, package: &Path) -> Result<VerifiedLaunch, LaunchError> with private fields and read-only accessors.

- [ ] **1. Red** Accept a valid package. Reject duplicate keys, unknown fields, mismatched digest, changed profile, oversized entry, invalid UTF-8, symlink or junction, traversal, duplicate normalized path and undeclared executable. Change a path after load and assert only the verified in-memory bytes can be used.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_package package_identity`. Call load_launch before the module exists.
- [ ] **3. Implement** Deserialize closed structs with serde and reject duplicate dynamic keys. Hash exact manifest bytes with existing sha2. Check every referenced byte sequence against the independent allowlist, enforce host size limits before allocation and read only from immutable staged storage.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_package package_identity`. Validate disjoint active/deferred names, required checks, catalog references, schema, image, profile, policy, deadline and repair/delegate caps. Return fixed LaunchError codes. No provider call on error.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): validate immutable ACHL launch packages`.

### Task 3: Restrict launch and command dispatch

**Files:** Modify src/cli.rs (parse_run, execute, run_stdin_rpc), src/harness.rs (HarnessConfig, Harness::new, prompt). Create tests/achl_rpc.rs.

**Interfaces:** Consume VerifiedLaunch. Add HarnessConfig.achl: Option<Arc<VerifiedLaunch>> default None and run --rpc --achl-assignment <FILE> --achl-package <DIR>. Reuse existing RpcCommand and parse_rpc_command from src/wss_stream.rs.

- [ ] **1. Red** Require both flags only on run --rpc. Assert set_model, permission edits, load_session, steering, continuation, untrusted slash expansion, duplicate prompt IDs and queued prompts during pending MCP are denied. Abort and state inspection still work. Test vanilla RPC unchanged.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_rpc restricted_commands`. The valid launch initially reports unknown options.
- [ ] **3. Implement** Parse only in parse_run. Bind before provider initialization. Reject conflicting flags and environment overrides. Select the fixed host route and an isolated agent directory. Disable session persistence, ambient hooks, implicit trust, bypass, project instructions and unapproved MCP discovery.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_rpc restricted_commands`. Before enqueue, allow only prompt, get_state, get_context_breakdown and abort. Enforce one outstanding prompt through terminal delivery, including parked MCP requests. Treat user task strings as literal data. End through controlled EOF after terminal receipt.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): restrict disposable stdio launch and commands`.

### Task 3a: Bind the selected solver and enforce the provider boundary

**Files:** Modify src/achl.rs, src/cli.rs and tests/support/achl.rs. Create tests/achl_provider.rs and tests/fixtures/achl/routes.json. Inspect src/provider.rs::ApiProtocol and ModelSpec. Map the actual BE proxy adapter and policy owners in the product checkout.

**Interfaces:** Consume VerifiedLaunch and the authorized route binding from T3. Produce validate_profile(launch: &VerifiedLaunch, model: &ModelSpec) -> Result<(), LaunchError> and a synthetic route matrix. Pin provider, model ID, reported revision, gateway deployment, protocol adapter, language, policy and required capabilities. Keep upstream endpoint secrets out of client configuration.

- [ ] **1. Red** Make local, GPT, Claude, GLM and DeepSeek fixture profiles run as primary solvers. Attempt to override the profile via environment, alternate base URL or RPC. Include a local-only job with an unavailable local route. Assert no vendor request or fallback.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_provider profile_binding`. The new validator is missing before this step.
- [ ] **3. Implement** Validate the assignment against the authenticated BE route before startup. Expose only the fixed proxy URL, scoped grant and approved model handle. Reject unsupported required features before calling the provider. Keep optional decoding parameters only when supported. Bind provider-managed fields to an explicit deployment revision and conservative token limits.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_provider profile_binding` and run `cargo test --locked --test provider_resilience`. Check AC-24..26 with mock SSE, including tool ID continuity, fragmented arguments, cancel and throttling. No private reasoning or provider key appears in measurements. Ordinary standalone clients retain both native protocols.
- [ ] **5. Checkpoint** Record supported and blocked capabilities per fixture. After approval commit with `feat(agent): bind approved primary solver profiles`.

### Task 4: Bind the task contract and reviewed workflow

**Files:** Modify src/agent/prompt.rs, src/achl.rs and src/harness.rs. Create tests/achl_prompt.rs.

**Interfaces:** Consume VerifiedLaunch and existing build_system_prompt_sections. Produce trusted_sections(launch: &VerifiedLaunch) -> Result<Vec<String>, LaunchError> using verified bytes.

- [ ] **1. Red** Assert one copy of the task constraints, output contract, required check IDs and source handles survives. Reject extra workflow or lesson, absent trigger, foreign model profile and stale language. A hostile workspace AGENTS.md and skill model override have no effect.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_prompt contract_precedence`. Run with a valid fixture and assert its contract marker is present in the first mock request.
- [ ] **3. Implement** Construct sections in order of host guardrails, mandatory template, selected workflow, optional approved lesson. Keep raw user text in the user role. Resolve skill references without executing scripts or accepting a skill-selected model.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_prompt contract_precedence`. Check a second fresh process has no inherited lesson or plan. Keep all ambient discovery behavior unchanged in the non-ACHL branch.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): assemble immutable workflow and task requirements`.

### Task 5: Keep tool access stable during MCP refresh

**Files:** Modify src/tools/mod.rs (with_mcp_allowlist, sync_mcp_tools, activate_tools, execute_tool_search), src/harness.rs (attach_mcp and authorization), tests/code_tools.rs.

**Interfaces:** Consume the approved catalog and current permission policy. Produce a capability intersection used for schema display, search, activation and dispatch.

- [ ] **1. Red** Offer a new tool, remove a required tool and replace an approved schema under the same name on a mock MCP refresh. Confirm no stale call reaches the server. Include shell aliases, wildcard grants, resources, hidden delegate_agent and direct invocation of an undiscovered tool.
- [ ] **2. Confirm failure** Run `cargo test --locked --test code_tools achl_capability_ceiling`. Assert a newly discovered forbidden tool remains absent even after a refresh.
- [ ] **3. Implement** Use canonical names and pinned schema identity, deny by default and filter before registration and immediately before execution. Allow tool_search only for approved deferred names. Expose required tools immediately. Fail unsupported_capability on missing required helpers.
- [ ] **4. Verify** Repeat `cargo test --locked --test code_tools achl_capability_ceiling`. Bind permission checks to the actual invocation. Reject unrestricted shell and child execution. Allow approved check/build entrypoints only by host ID. Run the existing deferred MCP test unchanged.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): enforce pinned tool visibility and dispatch`.

### Task 6: Reserve model-specific context before every request

**Files:** Modify src/harness.rs (context_breakdown, prepare_next_turn, stream), src/agent/prompt.rs and tests/harness_e2e.rs.

**Interfaces:** Consume model profile, active schemas and pending messages. Produce fit_request against the final provider-bound request, with bounded capacity_exceeded failure.

- [ ] **1. Red** Use Vietnamese multibyte inputs, an enlarged schema after deferred activation, an exactly fitting request and a mandatory contract one token over capacity. Assert mandatory text and unresolved findings survive. Simulate two provider overflow errors.
- [ ] **2. Confirm failure** Run `cargo test --locked --test harness_e2e achl_context_reserve`. Assert the oversized request never reaches the mock provider.
- [ ] **3. Implement** Subtract response, observation and safety reserves using checked arithmetic. Count the final serialized declarations and context, using the profile tokenizer or conservative calibrated bound. Remove optional lessons, examples and unused declarations before compressing old observations.
- [ ] **4. Verify** Repeat `cargo test --locked --test harness_e2e achl_context_reserve`. Recompute after each transformation. Permit one bounded overflow retry. Refuse when mandatory content still cannot fit. Keep existing context inspection fields calibrated for the actual request.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): reserve context for profile-specific tool turns`.

### Task 7: Enforce budgets and stop repeated failures

**Files:** Modify src/harness.rs (run_with_loop, follow_up, prepare_next_turn), src/agent/tools.rs, tests/tool_execution.rs and tests/harness_e2e.rs.

**Interfaces:** Consume the immutable remaining grant. Produce per-attempt counts for turns, tools, usage and stop reason. The BE metering proxy remains authoritative across attempts.

- [ ] **1. Red** Race two parallel calls with one tool credit left. Test provider retry at expiry, cancellation during a tool, repeated unchanged invalid actions and a repair after exhausting the original turn budget. No extra side effect or Stop hook continuation is allowed.
- [ ] **2. Confirm failure** Run `cargo test --locked --test harness_e2e --test tool_execution achl_budget_stop`. Observe that a second prompt previously acquired a new per-prompt allowance.
- [ ] **3. Implement** Reserve each tool credit before spawning and a model turn before each call. Share the remaining allowance with retries and repairs. Propagate CancellationToken on deadline. Disable independent Stop continuations for this profile only.
- [ ] **4. Verify** Repeat `cargo test --locked --test harness_e2e --test tool_execution achl_budget_stop`. Stop an exact repeated failed action on unchanged inputs after the second identical failure in this pilot. Keep comparison data only in volatile run memory. Assert changed inputs can proceed under budget.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): bound disposable attempts and repairs`.

### Task 8: Separate terminal state from checked output

**Files:** Modify src/cli.rs, src/wss_stream.rs at the terminal forwarding boundary if needed, tests/achl_rpc.rs and tests/support/achl.rs.

**Interfaces:** Consume the existing prompt response and agent_end stream. Produce one primary and at most one authorized repair request using distinct host IDs. The bridge owns snapshot references and the worker owns verdicts.

- [ ] **1. Red** Simulate ack without completion, length stop, max turns, late event from attempt one, interrupted upload and failed scan. A proposed repair fixes one file and breaks another. Assert no verified result and preserve the original.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_rpc checked_terminal`. Assert the test bridge refuses to finalize on acknowledgement alone.
- [ ] **3. Implement** Track the primary until terminal status and matching snapshot receipt. Only the trusted bridge may submit the next prompt with permitted findings. Preserve the original version outside sandbox writes and supply a writable copy. Never replay uncertain external actions.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_rpc checked_terminal`. Recheck all mandatory IDs through the fake worker. Reject missing, repeated or unknown verdicts. Verify successful repair only against the exact second snapshot. Close the child after receipt and ensure no process survives cancellation.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(agent): pin terminal and repair handling across failures`.

### Task 9: Expose bounded measurements without exporting state

**Files:** Modify src/harness.rs and tests/achl_rpc.rs. Create tests/fixtures/achl/measurements.json and tests/achl_projection.rs.

**Interfaces:** Consume HarnessStateSnapshot, UsageTotals and existing tool events at the trusted bridge. Produce a schema-1 projection fixture with exactly the §5 fields. Production projection stays at the BE.

- [ ] **1. Red** Plant a unique marker in paths, state error, tool arguments, stdout and result text. Reject unexpected strings, negative counts, oversized totals and non-finite values. Assert missing usage cannot become a zero-cost win.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_projection projection_boundary`. Assert serializing the raw get_state payload fails the closed schema.
- [ ] **3. Implement** Implement a test-only strict projection oracle. Compare required numeric observables against the mock provider meter. Add a bounded aggregate field to the private profile only if the existing event stream lacks a required count.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_projection projection_boundary`. Check first failure followed by successful repair yields terminal OK and a distinct first-code counter. Keep scope and user routing outside the learning body. Never write raw payloads to test logs.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(agent): enforce numeric-only learning boundary`.

## Milestone B — Independent evaluation adapters

The benchmark files below are test drivers. Reuse the existing Node harness conventions. Each proposed Node test uses node:test, strict assertions and a checked-in expected-result fixture. For platform gates, run the cases against the supplied product test adapter via a subprocess using JSONL on stdin/stdout. Set ACHL_CONTRACT_DRIVER to the absolute path of the locally built test executable. Refuse missing adapters, zero tests or fixture echoes as green evidence. Pin the executable revision. Do not implement a second production decision engine in JavaScript.

### Task 10: Build five positive and negative fixture pairs

**Files:** Create benchmarks/achl/fixtures.json, benchmarks/achl/checks.mjs and benchmarks/achl/checks.test.mjs.

**Interfaces:** Consume a frozen template, authorized snapshot and required check IDs. Produce one pass, fail or unavailable per ID. Local fixtures exercise contracts, not full official scoring.

- [ ] **1. Red** Pair missing attachment with complete professional report, invalid legal pinpoint with exact source text, hidden refunds plus summary sheet with reconciled workbook, dead web interaction with working page, failing public test with minimal patch.
- [ ] **2. Confirm failure** Run `node --test benchmarks/achl/checks.test.mjs`. Run the fixture test against missing check handlers and verify it fails.
- [ ] **3. Implement** Generate synthetic materials deterministically. Implement the §7 public checks through host-approved parsers, renderers, browser and isolated test runners. No macros or outside traffic. Keep official graders and private fixtures unavailable to the child.
- [ ] **4. Verify** Repeat `node --test benchmarks/achl/checks.test.mjs`. Assert hostile documents, missing renderers and unavailable services cannot become passes. Check all ten outputs and separately record any blocked format or environment.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(eval): cover five families with independent artifact checks`.

### Task 11: Bind the Rust solver to Harness² in a separate fork

**Files:** In the experiment fork create harness2/substrate/rust_agent.py and tests/test_rust_agent.py. Modify harness2/cli/_common.py, harness2/config.py and harness2/benchmarks/{jobbench,lab,workbuddy}.py in that fork only.

**Interfaces:** Consume verified package and task inputs. Produce the existing BenchmarkAdapter execution outputs and score-free RunView. Reuse reference recursion, selection, report and judge.

- [ ] **1. Red** Test one known fixture for each family, stale profile and file identity, missing verdict versus numeric zero and hidden rubric markers. Assert k=1 finals-only selection differs from product rollback.
- [ ] **2. Confirm failure** Run `python -m unittest discover -s tests -p test_rust_agent.py` in the writable fork. Run the fork test on Linux before registering the rust_agent binding.
- [ ] **3. Implement** Map the CLI selection and namespace to the Rust launcher. Stage authorized files in distinct workspaces, translate JSONL events into bounded evaluation trajectories and route outputs to upstream paths. Build a separately pinned WorkBuddy runner image. Preserve judge routes and scoring.
- [ ] **4. Verify** Repeat `python -m unittest discover -s tests -p test_rust_agent.py`. Run the scripted demo in a fresh Linux directory with both modes at k=2. Require 2 tasks and 28 executions. Run the five family fixtures with a fake provider before any licensed or paid evaluation. Record unsupported upstream surfaces.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(eval): bind Rust solver to isolated Harness² trials`.

### Task 11a: Qualify primary solvers independently across the five workloads

**Files:** Create benchmarks/achl/routes.test.mjs and benchmarks/achl/route-cases.json. Modify benchmarks/BENCHMARK.md. Use the product contract driver and writable experiment fork from T11. Locate the BE gateway, authorization, usage and accounting modules before integration.

**Interfaces:** Consume T3a route identities, T9 counters and T11 run views. Produce a matrix keyed by exact profile, workload, language, release and policy with status mocked, blocked, failed or live-qualified. Record separate solver, editor and judge versions. Preserve model-specific qualification even if the same harness bytes are reused.

- [ ] **1. Red** Cross local, GPT, Claude, GLM and DeepSeek with JobBench, LAB and WorkBuddy office, web and code. Emit all 25 minimum cases, including explicit blockers. Test route drift, unauthorized region, interrupted tool stream, quota error, unsupported format, provider-managed memory and overlapping cached or reasoning usage.
- [ ] **2. Confirm failure** Run `node --test benchmarks/achl/routes.test.mjs` with ACHL_CONTRACT_DRIVER. Reject missing cases, stale evidence or a driver that treats proxy compatibility alone as live qualification.
- [ ] **3. Implement** Pin real adapter revisions and policy mappings in the BE. Verify streaming, tool continuation, finish reasons, mode-specific limits, cancellation and cost reconciliation. Keep upstream credentials server-side. Exercise Responses or Messages translation only where needed. Mark unsupported routes blocked. Never switch to a different model to complete a failed case.
- [ ] **4. Verify** Repeat `node --test benchmarks/achl/routes.test.mjs`. With separate budget and route authorization run synthetic live smoke tasks, then the registered evaluation for each enabled cell. Compare each candidate to the same solver's baseline. Report TTFT, p95, token breakdown, billed cost and available memory. Missing spend holds promotion. A separate cross-model ranking cannot prove harness lift. Exercise AC-24..28.
- [ ] **5. Checkpoint** Store permitted evidence references and limitations per target. After approval commit with `test(eval): isolate provider qualification and cost evidence`.

## Milestone C — Product integration contracts

The product repository is a separate delivery target. Before each platform change locate the real endpoint, job consumer, database transaction, UI component and integration test by tracing one existing workflow. Record repository, revision, affected paths, migration order and exact native test command in the ledger. Do not add invented product paths to the Rust workspace. Fixtures in this checkout prove contract shape only. Each step marked staging requires evidence from the actual owners before release. Keep separate per-repository change sets.

### Task 12: Verify BE receipt, fencing and lifecycle

**Files:** Create tests/fixtures/achl/lifecycle.json and tests/achl_lifecycle.rs. Modify the product launcher, receipt transaction and cleanup worker after locating those owners.

**Interfaces:** Consume run, attempt, allocation, generation, epoch, seq, policy and deployment revisions. Produce one accepted receipt, numeric projection and outbox entry under the same transaction.

- [ ] **1. Red** Reorder and duplicate events, race kill against final upload, crash after commit, lose queue wakeup, submit an old generation and replay before and after projection expiry. Assert one accepted outcome and no double count.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_lifecycle lifecycle_contract`. Run against the product test driver. Missing adapter or acceptance of a stale frame must fail this test.
- [ ] **3. Implement** Implement row-locked fencing, contiguous acknowledgement, server-side template authorization, scanner and final sweep. No template means no automatic verification. Add nullable links and independent tables, never backfill historical content. Persist collection gaps on rejected projections.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_lifecycle lifecycle_contract`. Crash the real staging worker after receipt. Verify durable rescan, grant revocation and deletion reconciliation. No state archive. Keep capacity reserved until absence is confirmed. User completion never waits for learning.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(platform): pin disposable lease and receipt contract`.

### Task 13: Reproduce frequent failures offline

**Files:** Create benchmarks/achl/study-cases.json and benchmarks/achl/study.test.mjs. Bind the product aggregator, study lease and experiment scheduler to the same cases.

**Interfaces:** Consume scoped daily histograms and fixed first-failure codes. Produce a unique study per cell, parent, failure, window and fixture revision.

- [ ] **1. Red** Test counts 99/100 eligible, 9/10 failures and rates below/at 5% across seven completed UTC days. Split two tenants, expire a bucket, deny budget and test unreproducible errors.
- [ ] **2. Confirm failure** Run `node --test benchmarks/achl/study.test.mjs`. Assert a pooled cross-tenant trigger fails the expected study selection.
- [ ] **3. Implement** Aggregate once per receipt. Apply FR-LRN-01 ranking and one active study per cell. Reproduce using only the catalog fixture. Run visible versus deferred tools, one workflow and one repair arm before k=1 recursive search. Stop on no useful difference.
- [ ] **4. Verify** Repeat `node --test benchmarks/achl/study.test.mjs`. Exercise retry of invalid edits once and k=2 breadth/depth on independent budgets. Include editor, teacher and judge charges. Enforce 7/30/90-day ceilings and verify explicit erasure invalidates lineage while normal trigger expiry preserves independently qualified evidence.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(learning): verify scoped triggers and study budgets`.

### Task 14: Qualify an enterprise candidate under D-5

**Files:** Create benchmarks/achl/qualification-cases.json and benchmarks/achl/qualification.test.mjs. Implement the authoritative evaluator in the product worker.

**Interfaces:** Consume a frozen release, effective diff, predeclared suite registry and verdicts. Produce reject, hold, review or eligible with evidence source and immutable evaluation ID.

- [ ] **1. Red** Cover AC-19..23 and the decision matrix below. Include stale parent, overlapping fixture group, missing controls, novel transitive executable and a later official failure after internal canary.
- [ ] **2. Confirm failure** Run `node --test benchmarks/achl/qualification.test.mjs`. Demonstrate the naive policy that treats missing and failed scores alike fails the fixture suite.
- [ ] **3. Implement** Freeze splits, policy, allowed blockers and paid limits before evaluation. Implement L0–L3, risk classification and precedence below. Preserve separate internal and official metrics. Persist the evaluation identity and the exact policy version.
- [ ] **4. Verify** Repeat `node --test benchmarks/achl/qualification.test.mjs`. Compute paired task means, coverage and worst-case missing-score sensitivity. Run 10,000 cluster bootstrap replicates stratified by domain at confidence 1 − 0.05/m. Check sample-size and guardrail holds. Re-run against the actual evaluator in staging.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(eval): enforce enterprise evidence precedence and scoped release`.

### Task 15: Exercise canary, audit and rollback

**Files:** Create benchmarks/achl/rollout-cases.json and benchmarks/achl/rollout.test.mjs. Connect the BE deployment transaction and existing product admin and result views.

**Interfaces:** Consume qualified release, exact cell, cohort salt, revision and immutable assignment ledger. Produce an audited transition, explicit conflict or fallback.

- [ ] **1. Red** Race promotions with one parent, revoke one scope during dispatch and inject monitoring loss. Check 90 verified, five cancelled, three failed and two absent among 100 assignments yields 90/100 and freezes expansion.
- [ ] **2. Confirm failure** Run `node --test benchmarks/achl/rollout.test.mjs`. Observe double promotion or incorrect denominator in an intentionally incomplete fixture adapter.
- [ ] **3. Implement** Use transactional revision comparison and pinned cohorts across retries. Exercise 5→20→50→100%, at least 24 h and 100 completions per arm per stage. Implement every FR-REL-03..06 threshold, seven-day hold timeout, immediate isolation fencing and compatible fallback.
- [ ] **4. Verify** Repeat `node --test benchmarks/achl/rollout.test.mjs`. Verify view/pause/approve/rollback separation, conflict refresh, evidence labels, user-visible incomplete state and no raw user content. Recheck live revision before dispatch. Demonstrate rollback with queue and cache unavailable.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(platform): cover rollout races and emergency fallback`.

## Milestone D — Release evidence

### Task 16: Rehearse and document the isolated release

**Files:** Modify README.md, ARCHITECTURE.md and benchmarks/BENCHMARK.md. Finalize docs/plans/achl-implement-state.md created in T1.

**Interfaces:** Consume all prior evidence. Produce a signed-off readiness record per cell with blockers, test counts and rollback revision.

- [ ] **1. Red** Use the matrix below as a failing readiness test before recording the first production-eligible cell. Assert a mocked run cannot set official coverage or production readiness.
- [ ] **2. Confirm failure** Run `cargo test --locked` and compare the evidence ledger with the release matrix. Observe missing live checker, model or policy evidence leaves readiness blocked.
- [ ] **3. Implement** Run full regression and negative isolation cases, then one approved pilot per available family. Preserve pinned solver, seed, public checks and private grading. Keep local, adapted, official and internal-only results distinct.
- [ ] **4. Verify** Repeat `cargo test --locked` and the ledger check. Confirm the emergency switch stops adaptive assignments and writers, preserves approved baseline and reads existing receipts. Record actual limitations. Require separate authorization before deploying.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `docs(agent): record ACHL readiness and recovery evidence`.

## Decision fixtures for T14 and T15

Pin each fixture to the policy and the exact tenant partition, workflow template revision, language, model, runtime, family and parent release. Never aggregate evidence across cells. A known matched failure wins over any hold or approval.

| Inputs | Expected action |
|---|---|
| Enterprise suite fails, external passes | Reject |
| Official failure followed by verified outage | Reject and preserve the original verdict |
| Missing grade, unknown outage, skipped cost or exhausted quota on required suite | Hold |
| Blocked license and official pass legally mandatory | Hold without fetching restricted material |
| Registered license exception, valid independent controls, R1 | Eligible for scoped canary, internal_only |
| Infrastructure error before retry limit | Retry within budget. Hold while unresolved |
| Confirmed unavailable after bounded retries, permitted exception and R0 | Eligible for scoped canary, internal_only |
| Unsupported domain registered before execution and L0–L2 pass | Apply D-5 within that domain only |
| New prompt or model route | R2, require appropriate review before canary |
| Executable dependency or authority expansion | R3, no ACHL package. Separate review and requalification |
| Matched adverse official result after an internal rollout | Suspend and switch assignments to the compatible previous release |

**Counterexample for T13.** A fixture contains sales, hidden refunds and a derived total. Require source coverage exactly once. A solution that reads every sheet and sums the derived total a second time must fail even though its sheet count is correct.

## Release matrix and self-review

| Specification obligations | Tasks | Minimum evidence |
|---|---|---|
| D-1, AR-1..3, FR-SCP-01..04, FR-RUN-01..05 | T2–T5, T8–T9, T12 | AC-01, 02, 05, 06, 07, 08, 16. Stale receipt, secret sentinel, isolated helpers, separate session defaults |
| FR-MDL-01..05, D-6 | T3a, T6, T11a, T14–T16 | AC-24..28. Local and hosted solver fixtures, approved proxy, drift, spend and deployment separation |
| FR-RST-01..08 | T1–T9 | AC-01..05 and 16. Normal CLI, restricted RPC, tool search, context overflow, interrupted repair |
| FR-DAT-01..05 | T9, T12–T13 | AC-06..08 and 18. Projection allowlist, expiry, idempotency and revocation |
| FR-LRN-01..06, D-2..4 | T10–T13 | AC-09, 10, 15, 18. Independent fixtures, budget refusal and baseline preservation |
| FR-EVL-01..08, D-5 | T10–T11, T14 | AC-10, 11, 19..23. Paired evidence and distinct reporting for each family |
| FR-REL-01..07, UI-01..02 | T14–T15 | AC-12..14, 17, 19..23. Screens, role denials, deployment audit and observed rollback |
| NFR-01..04, Q-1..2 | T12–T16 | Measure cached resolution and current policy validation p95 under 100 ms in one region. Record approvals, recovery timings, license, budget, sample size and blocked dependencies |

### Final commands and gates

- [ ] Run `cargo fmt --all -- --check`, `cargo test --locked` and `cargo build --release --locked` separately. Record exact failures and ignored cases. Never count ignored staging tests as passes.
- [ ] Run `node --test benchmarks/achl/checks.test.mjs benchmarks/achl/routes.test.mjs benchmarks/achl/study.test.mjs benchmarks/achl/qualification.test.mjs benchmarks/achl/rollout.test.mjs` with the pinned product driver. Inspect each TAP count and negative case.
- [ ] On supported Linux in the experiment fork run `harness2-demo --output runs/achl-smoke --k 2` with a fresh output root, then `python -m unittest discover -s tests`. Keep compatibility fixes out of the pinned reference. Resolve earlier Windows proposer failures on supported Linux.
- [ ] For each registered primary solver and each of JobBench, LAB, WorkBuddy office, web and code record assigned, attempted, delivered, graded, ungraded, paired delta, confidence interval, token usage, p95 latency, peak memory and regression count. Cover every registered task or report exclusions. An unavailable suite has no official score.
- [ ] Rehearse baseline → scoped canary → rollback with a disposable staging deployment. Require sign-off on actual authorization, monitoring, release evidence and feature disable. No package or code rollout from this document alone.

### Evidence ledger format

One row per task and target repository. Use status planned, red, green-local, blocked, verified-staging or released. Include UTC, revision, task, target, policy version, model profile, command, exit status, passed/failed/skipped counts, permitted evidence reference, reviewer and rollback target. Never paste credentials, raw production payloads or unredacted logs. A local-only success leaves external gates open.
