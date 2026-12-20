# Task 11 report: projector, buckets, triggers, budget and retention

Status: DONE_WITH_CONCERNS
Commit: `06cb809` on branch `achl/t11` (base `331cd64`), message `feat(achl): projector, scoped triggers, study budget and retention`, trailer `Co-Authored-By: Claude Haiku 5.5 <noreply@anthropic.com>`.

## Commands and results

Setup: `npm.cmd ci` in `sample-code/` (exit 0; node_modules was missing).

RED (before any implementation):

```
npx vitest run tests/achl/triggers.test.ts tests/achl/projector.test.ts
 FAIL  tests/achl/projector.test.ts [ tests/achl/projector.test.ts ]
Error: Cannot find module '../../app/achl/projector.js'
 FAIL  tests/achl/triggers.test.ts [ tests/achl/triggers.test.ts ]
Error: Cannot find module '../../app/achl/budget.js'
 Test Files  2 failed (2)   Tests  no tests
```

Intermediate GREEN, with three test-side mistakes fixed along the way (see "Test fixes" below): 

```
npx vitest run tests/achl/triggers.test.ts tests/achl/projector.test.ts
 Test Files  2 passed (2)   Tests  30 passed (30)
```

Full suite and typecheck on the final tree:

```
npx vitest run          -> Test Files 18 passed (18), Tests 323 passed (323)
npm.cmd run typecheck   -> tsc --noEmit, exit 0 (covers app/**, tests/**)
```

## Files

- `app/achl/projector.ts` (new): `classify`, `projectOutboxRow`, `drain(db, limit=200)`, `startProjector` (5 s timer).
- `app/achl/triggers.ts` (new): `THRESHOLDS`, `findTriggers`, `needsFixture`, `admitStudy`, `utcDay`.
- `app/achl/budget.ts` (new): `setBudget`, `setRoutePrice`, `charge`, `remaining`, `wireGrantUsage`.
- `app/achl/retention.ts` (new): `RETENTION_DAYS`, `enforce`, `erase`.
- `app/achl/receipt.ts` (edited): post-commit `processOutbox` now calls `projectOutboxRow`; the inline call in `commitReceipt` is wrapped in `tx`.
- `app/achl/db.ts` (edited, additive only): two new tables, `achl_charge_unknown` and `achl_route_price`. No existing table or column changed.
- `tests/achl/triggers.test.ts`, `tests/achl/projector.test.ts` (new): 30 tests covering every scenario in the brief's list.

## Deviations and interpretation

1. **Schema additions.** `achl_route` has no price column, so prices live in a new table `achl_route_price (scope, provider_id, route_revision, input_usd_per_mtok, output_usd_per_mtok)`. Null-cost charges need a home without changing `achl_charge` (amount NOT NULL), so they go to `achl_charge_unknown`.
2. **Trigger grouping.** Brief says "per (scope, cell, code)" but the key includes `parent`. I grouped by (scope, cell, release_digest, code); the release digest is the parent. Eligible is therefore per release, not per code.
3. **Eligible and failure definitions.** Eligible = `verified` + `failed` runs; a failure is a `failed` run whose code is in `CHECK_CODES`. The infra set and any unrecognised code go to `excluded`, which is not in the denominator.
4. **Bucket enums.** `outcome` ∈ {verified, failed, excluded}. Verified runs get `code = 'NONE'`. Non-enum codes become `UNKNOWN`. `outcome` and `origin` are lowercase enums, so they do not match the brief's `^[A-Z0-9_:.\-]*$` regex. The free-text test checks them against their enums, `cell`/`release_digest` against opaque-id patterns, and `code`/`day` against the regex.
5. **Budget scope.** One ceiling per scope (`achl_budget` kind `study`). `remaining(db, studyId)` returns the scope's remaining budget, not a per-study slice. `BUDGET_EXCEEDED` compares total scope spend against the ceiling.
6. **Extra admit reason.** `STUDY_ALREADY_RECORDED` (suppressed) is returned when the natural key already exists. It is not in the brief's list.
7. **Threshold floor in `admitStudy`.** `Trigger` has no profile field, so `admitStudy` takes an optional `ctx.profile` (default `production`) and re-checks the floor. `BELOW_SCOPED_THRESHOLD` is returned as `no_study`.
8. **Disposition mapping.** CELL_IN_CANARY and ACTIVE_STUDY_EXISTS → `suppressed`; NO_BUDGET_NO_PAID_WORK, INVALID_BUDGET_VALUES and BUDGET_EXCEEDED → `denied`; BELOW_SCOPED_THRESHOLD → `no_study`. The brief names the dispositions but not the mapping.
9. **Charge kinds.** Grant purpose maps run → `solver`, editor → `editor`, eval → `judge`. `teacher` exists in the type but nothing produces it.
10. **Receipt wiring.** Before this task `processOutbox` only marked rows processed. It now projects into `achl_bucket`, so the projector and the inline path do the same work. Without this change the inline path would have marked rows processed and the projector would never have seen them.
11. **Retention.** `enforce` calls `expireProjections` (own transaction) and then, in one transaction: nulls receipt projections older than 7 d, deletes processed outbox rows and raw assignments older than 7 d (assignments with unprocessed outbox rows are kept), deletes buckets older than 30 d, and deletes audit rows older than 90 d. Studies, evaluations, releases and catalog items are not touched.
12. **Erasure.** `erase(study)` suspends releases and catalog items with that lineage, then deletes its evaluations and the study row. `erase(fixture)` suspends the lineage of studies that evaluated the fixture and deletes the fixture and its evaluations, but keeps those studies. Charges are kept (numbers only). No audit row is written for erasure, and `achl_lesson.fixture_refs` is not scrubbed. Both are gaps.
13. **Timer not started.** `startProjector` is exported but nothing calls it at server boot. Wiring it into the app start is outside this task's files.
14. **Ranking test.** The ranking test uses one shared verified baseline (100) plus per-code failures, so the eligible denominator is not double counted.

## Test fixes (test-side mistakes, not implementation)

- Free-text test used a receipt code with spaces; `commitReceipt` correctly rejects it as an invalid token. Changed to `USER_CANCELLED`.
- Grant-usage arithmetic: 1 M input at $1/Mtok + 0.5 M output at $2/Mtok = $2, so remaining is 10 − 2 = 8, not 7.
- Ranking helper re-inserted the same verified bucket per code, colliding on the primary key. Rewritten with one shared verified row.

## Concerns

- **Line endings.** The repo's working copy uses CRLF (`git` warns that LF will be replaced on commit). `db.ts` and `receipt.ts` are CRLF. The six new files are LF. I tried to normalise them to CRLF; that step was blocked by the auto-mode classifier, and I did not retry it by another route. Git normalises on commit, so the committed content is unaffected, but the working-tree endings are mixed for the new files.
- **Projector not started.** See deviation 13. The projector runs only when `drain` is called (tests) or when the inline path processes a receipt. The 5 s timer needs wiring at app start.
- **Scope-level budget.** The brief's wording could also mean per-study budgets. I chose one ceiling per scope; confirm before the admission logic is relied on.
- **Erasure gaps.** See deviation 12.
- **`node_modules`** was installed with `npm.cmd ci`; it is gitignored and not part of the commit.

## Fix round 1

RED first: new tests were added before the fixes (import errors + 15 failures in projector/triggers). After fixes: `npx vitest run tests/achl/projector.test.ts tests/achl/triggers.test.ts tests/achl/receipt.test.ts` → 73 pass; full `npx vitest run` → 18 files / 338 tests pass; `npm run typecheck` clean.

- C-1 `projector.ts classify`: quality code on `incomplete`/`failed` → failed (code kept); other outcomes with a quality code → excluded keeping the code (never UNKNOWN). Tests: classify, "incomplete + quality-code receipt as a failure".
- M-5 verified code is `OK`. (classify test)
- I-2 `budget.ts`: `reconcileUnknown(db, studyId, usd|null)` (new additive table `achl_charge_reconcile`), `unreconciledUnknowns`; `admitStudy` and `remaining` count only unreconciled rows; `erase(study)` deletes its unknown + reconcile rows. Tests: "unreconciled unknown blocks admission; reconcile lets it proceed", "reconcileUnknown clears…", "erasing a study removes its unknown-charge rows".
- I-3 `wireGrantUsage`: charge failure falls back to an unknown charge; if that fails `budgetFailures()` counter increments. Tests: fallback + counter.
- M-3 eval grants → `solver`. Test "eval grants are solver spend".
- I-4 `retention.erase`: study releases + items suspended, then fixed-point suspension of releases referencing suspended items or with suspended parent; one `achl_audit` row per suspension (enum reason + opaque ref); `erase(fixture)` scrubs `achl_lesson.fixture_refs`. Test: fixture erase lineage (3 releases, 4 audit rows, scrubbed refs).
- I-5 `projector.drain`: per-row catch, `projectorStats()` counters (failedRows/gapRows/timerErrors); after 3 failed attempts the row is marked processed with `PROJECTION_FAILED_GAP`; timer counts errors instead of swallowing. Test: throwing row does not stall the queue.
- M-1 `receipt.ts`: post-commit projection errors caught; receipt result returned. Test: trigger-forced projection failure, then drain recovers. Receipt semantics untouched (receipt tests pass).
- M-6 `retention.enforce`: unprocessed outbox rows past 7 d with a still-present projection are marked processed + `RAW_EXPIRED_UNPROJECTED_GAP` before nulling. Test included.
- M-7 natural-key unique violation → `STUDY_ALREADY_RECORDED` (race simulated via proxy).
- M-9 tests: needsFixture asserted; scope covered by the no-free-text test; retention test asserts raw projection nulled + assignment expired.
- P-1 `admitStudy` reads `achl_deployment.threshold_profile`, caller/default is the fallback. Test.
- P-2 trigger candidates exclude origin `eval`. Test.
