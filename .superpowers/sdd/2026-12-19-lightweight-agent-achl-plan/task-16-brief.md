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
