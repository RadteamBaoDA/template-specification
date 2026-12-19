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

