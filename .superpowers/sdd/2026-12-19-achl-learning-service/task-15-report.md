# Task 15 report (continuation)
Status: DONE_WITH_CONCERNS. Prior implementer's adapters reviewed and kept; no rework needed.

Implemented: app/achl/contract/{index,lifecycle,study,qualification,rollout,routes,stage}.ts; scripts/achl-contract-driver.mjs; learner/achl_learner/{contract_driver,study_arms}.py; OneShot.finalizeForContract (oneshot.ts); worker hook renamed to study_arms.run_arm (getattr, skipped when absent; live drafting deferred to T18); tests/achl/contract.test.ts; docs/achl-ac-map.md stub.
TDD: contract.test.ts written first (failed with no driver), 2/2 now pass.

Rust suites (real driver, ACHL_REQUIRE_REAL_DRIVER=1, revision achlsvc-0.3.0), Node per file: study 2/2, qualification 3/3, rollout 2/2, routes 3/3, checks 10/10. live-qualified: 0.
achl_lifecycle: 2/2 tests, 16/16 cases in lifecycle_contract. CAVEAT: in the achl-t15 worktree, `cargo test` fails to compile the lib (src/adaptive.rs:189 Plan initializer missing 7 fields; breakage from base commit 3beae1f, outside sample-code, not touched). I ran the identical, unchanged tests/achl_lifecycle.rs + fixtures from `git archive 3beae1f~1` extracted to scratchpad/rust-old, CARGO_TARGET_DIR=C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/t15-target. Passes there.

Module fixes: releases.ts finalDecision only: rejected/held decisions now carry evidenceSource "none" (qualification contract cases; exact case id not recorded by the prior run). Touched function: finalDecision only (not servableContent/restorable/reactivateRelease/rollout). oneshot.ts: added finalizeForContract + TeardownRecord (lifecycle teardown record).
Verification: full vitest 644/645 under load; only failure tests/agent.test.ts "denies an unanswered request at the deadline" (timing flake, repeatable under full run, unrelated); alone 38/38. typecheck clean. pytest learner 65 passed (13 subtests).
Concerns: Rust base compile break above; agent.test.ts flake; no CRLF handling changes.

## Round 1 (fix round, review findings I1-I3, M1-M6)

Step 0: merged `feat/achl-learning-service` (c43639a, `servableContent`) into achl/t15, no conflicts; contract suites stayed green.

- **I1** `admin.authorize` now returns `conflict` = revision staleness even for `RBAC_DENIED`. Adapter uses `authz.conflict`, the approver probe is gone. RED: new case `authorize("viewer","approve",1,2)` got `conflict:false`. GREEN after the fix (rollout.test.ts 74/74).
- **I2** `parseEvidence`, `LEARNER_REASONS`, `SOURCES`, `knownReason` exported from `internal-api.ts` (module scope). The qualification adapter calls `parseEvidence` and fails closed to `hold`/`none`/`EVIDENCE_UNAVAILABLE`. RED: the contract test with an unknown reason code returned the raw evidence. GREEN after. All 20 qualification and study node cases still pass: no parity bug found.
- **I3a** `evidenceSource === "none"` asserted in the R3 and UNKNOWN releases tests. The assertions passed at once (the `finalDecision` fix pre-existed), so they are regression guards. **I3b** contract.test.ts spawns `node --test` over the five `benchmarks/achl/*.test.mjs` with cwd = `../rust-lightweight-agent` (resolved by URL), driver abs path, `ACHL_REQUIRE_REAL_DRIVER=1`, revision `achlsvc-0.3.0`; asserts exit 0. Read-only (git status clean in rust-lightweight-agent).
- **M1** `finalizeForContract` calls `confirmCleanup` on a failed cleanup; the slot is sampled right after the first cleanup and again after confirm. The lifecycle adapter injects `retryMs: 1`. Ponytail note on the structural `stateArchived` / `userCompletionBlocked`.
- **M2** `chargesIncluded = sorted(K2_CHARGES)`. k=2 budget uses `budgetUsd` (= `remaining(db, studyId) ?? 0`, as production passes it) and `> 0`, so equality is exhausted like `admitStudy`. Ponytail note: `run_arm` (Task 18) must consume `MAX_EDIT_RETRIES` and `K2_CHARGES`.
- **M3** safety `disposition` and `reasonCodes` now come from the last audit reason `applySafety` wrote (ISOLATION_VIOLATION / SCOPE_REVOKED / EMERGENCY_ROLLBACK). Ponytail notes on the structural fields (`queue/cacheRequiredForRollback`, `cohortConsistentAcrossRetries`, `privilegesSeparated`).
- **M4** unscoped UPDATE deleted. A learner failure returns `disposition: "arms_unavailable"` with `ARMS_UNAVAILABLE` and the admitted base, not `denied`.
- **M5** caveat added to `docs/achl-ac-map.md` (cargo run from `3beae1f~1`; owner open point `src/adaptive.rs:189`).
- **M6** `cellInCanary(db, scope, cell)` exported from `triggers.ts`; used by `internal-api.ts` and the study adapter.

Counts: vitest 28 files / 654 tests pass; typecheck clean; learner pytest 65 passed; node contract suites 20/20 (real driver). `achl_lifecycle` not re-run in-tree (owner compile break, see M5).

## Round 2

- R1-I1: `contract/lifecycle.ts` holds a ref'd `setInterval` keep-alive around `finalizeForContract` (cleared in `finally`). New `contract.test.ts` case sends `lifecycle_case` with `deletionConfirmed:false`; it failed first (driver exit 13, no reply), now passes (one reply, `deletionReconciled:false`, exit 0).
- R1-M1: `oneshot.ts` ponytail note now lists `capacityReservedUntilAbsence` as structural (`serial()` holds the slot, releases in `finally`).
- R1-M2: `admitStudy` doc comment moved back above `export function admitStudy`.
- Full `npx vitest run` and `npm run typecheck` green.
