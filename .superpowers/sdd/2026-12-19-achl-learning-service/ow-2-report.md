# OW2 report (branch achl/ow2, worktree .worktrees/achl-ow2)

Status: DONE_WITH_CONCERNS. Tests: vitest 690/690 (34 files), tsc clean, learner pytest 83 passed.

| Item | Result |
|---|---|
| N-1 / O-1 / O-3 (rollout.ts) | FIXED. `interrupted` added to LedgerCounts (lapsed/ended receipt-less runs); checkLedger sums it. Quality rate and "enough runs" = verified/(verified+failed). Decline gate only when both arms have >= min.runs eligible runs. monitoringMissing when receipt-bearing ledger runs (verified+cancelled+failed) exceed bucket runs for an arm. Tests: 10 verified + 1 lapsed vs 10/10 not reverted; 0 candidate runs vs 1 stable not reverted; bucket shortfall holds. |
| 4a reproduced | FIXED. PATCH reproduced needs a BE-recorded parent-arm achl_evaluation row on a fixture whose codes include study.code with code == study.code, else 409 reproduction_unverified. Test helper `reproduce` now runs a parent failure rollout. |
| 4b holdout | FIXED. holdoutVerdicts aggregates all attempts per fixture: baseline passes if any attempt OK, candidate only if all attempts OK. POST /candidates with decision eligible and any served baseline-pass/candidate-fail pair -> 409 server_regression. Two tests. |
| N-2 | FIXED. `closing` flag; serial() throws shutting_down, newCtx halts at once, shutdown loops stop() until active is empty or deadline. |
| N-3 | FIXED. utimesSync on package reuse. |
| N-4 | FIXED. fs unlinks after commit in try/catch; pruneDraftPackages outside tx. Test: non-empty dir as blob does not roll back. |
| N-6 | FIXED. Admin ITEM_REVOKED audit row with item id inside the route tx. |
| N-7 | FIXED. reconcile + audit in one tx; usd <= 10000 else 422. |
| O-2 | FIXED. Router middleware: non-GET under isEmergencyOff(db) -> 423 emergency_off except POST /emergency, /cells/:cell/rollback, /items/:id/revoke. Middleware only; PUT /routes handler untouched. |
| N-8 | FIXED. Transient = URLError, TimeoutError, ConnectionError; other OSError -> failed. |
| N-10 | FIXED. convert.lesson_from_item_text parses multi-line values exactly; adapter uses it. Round-trip test. |

Rulings
- Ruling: holdout aggregation = baseline any-pass, candidate all-pass — conservative against promotion, symmetric with learner's single-attempt reality — cost if wrong: a retried candidate attempt makes learner-reported verdicts differ from served ones (409 evaluation_mismatch, study fails safe).
- Ruling: O-2 check uses persisted isEmergencyOff(db) (covers runtime and persisted); boot ACHL_ENABLED=0 stays on the existing 503 read-only router — cost if wrong: none.
- Ruling: monitoringMissing counts verified+cancelled+failed (receipt-bearing) as "completed" since interrupted runs have no receipt/bucket — cost if wrong: false hold if cancelled receipts are not bucketed (projector classifies them as excluded, so they are).

Other
- Fixed a pre-existing time bomb in rollout.test.ts (applySafety isolation test used fixed NOW+HOUR for lease and grant expiry; failed once wall clock passed 2026-12-20).
- Learner: a dev fixture not tagged with the study code makes the BE answer 409 reproduction_unverified; the learner then marks the study failed (fail-safe).
- No docker run; no files outside scope touched (admin.ts: only N-6, N-7, O-2 plus router middleware).

## Fix round 1 (branch achl/ow2)

| Finding | Status | Covering test |
|---|---|---|
| I-1 | FIXED. `ledgerFor` classifies receipts with the projector's `classify`: CAPACITY / PROVIDER_ERROR / TIMEOUT-expired / other excluded codes count as `interrupted`; only quality-coded failures are `failed`. New `receipted` count (all receipt-bearing runs) feeds the O-3 monitoring-missing check, since excluded runs are still bucketed. | rollout.test.ts "I-1" x3 (CAPACITY, expired TIMEOUT, quality-coded incomplete still reverts) |
| I-2 | FIXED. `StageInput.candidateOpRate/stableOpRate` (verified / assigned, interrupted+cancelled stay in assigned). `evaluateStage`: op rate below stable (1e-9 tolerance only) → hold `OPERATIONAL_RATE_BELOW_STABLE` before data sufficiency; at 168 h with op shortfall → revert `STAGE_HOLD_TIMEOUT_7D`. Interrupted stay out of quality rate and min.runs. No early revert added. | "I-2" unit (hold, 168 h revert, equal passes) and tick-level 100 verified + 400 interrupted stays at 5 % |
| M-1 | FIXED. `shutting_down` → 503 in `failure()`; learner already treats 503 as transient. | internal-api "M-1" |
| M-2 | FIXED. Learner keeps a reproduction only when the dev fixture's `codes` include the study code (same rule as BE) → `unreproduced`. Learner test fixtures now carry `codes`. | test_h2_demo `test_worker_untagged_reproduction_is_unreproduced_not_failed` |
| M-3 | FIXED. `holdoutVerdicts` drops attempts whose code is non-OK and not a quality code; null if none left. | internal-api "M-3" |
| M-4 | FIXED. Three negatives (candidate-arm failure, untagged fixture, different code) → 409 reproduction_unverified; stale comment removed. | internal-api "4a negatives (M-4)" |
| M-5 | Deferred. |

Existing tests adjusted (consequence of the strict gates, not weakened intent): "reverts a canary that declines more than 3 points" now tags its failures with a quality code; "A-I1 cancelled canary-arm run does not freeze" gives stable an equal dead run so the operational rates match.

Commands (in sample-code): `npx vitest run` → 34 files, 700 passed; `npx tsc --noEmit` → clean; learner `pytest learner/tests --ignore=test_h2_demo.py` → 83 passed; `test_h2_demo.py -k untagged` → 1 passed. The new M-1/M-3 tests were seen failing on the unfixed internal-api.ts.

Concern: the strict operational gate holds a canary on a single interrupted run vs a perfect stable (spec text, no tolerance; threshold call for the owner).
