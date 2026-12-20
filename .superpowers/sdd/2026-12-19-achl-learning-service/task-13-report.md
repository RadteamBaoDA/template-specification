# Task 13 report: canary rollout, rollback, emergency switch and admin API

Branch `achl/t13` (worktree `.worktrees/achl-t13/sample-code`), base `5c445d5`.
Commit `dcc9d58` feat(achl): canary gates, rollback, emergency switch and admin API.

## What was implemented

- **`app/achl/rollout.ts`**
  - `STAGES = [5,20,50,100]`, `STAGE_MIN` (production 24 h / 100 runs; local 1/6 h / 10 runs).
  - `evaluateStage` with the brief's gate order: quality (>3 pp, epsilon 1e-9) → 168 h timeout with short counts → ratio/missing-check guardrails → insufficient stage data → advance.
  - `checkLedger` (exact denominator, `v/a`, absent → frozen, sum mismatch → `ok:false`).
  - `ledgerFor` reads only assignments with `assigned_at >= stageStart`.
  - `applySafety`: one SQLite transaction, no queue, no cache. Isolation violation suspends the candidate, clears the pointer, marks active attempts `achl_run.terminal_state='fenced'`, then calls `fence.revoke` / `fence.stop` per run.
  - `tick(db, now)` and `startRollout(db)` (60 s, unref'd). Moves the deployment only through `casDeployment`.
  - `admitCandidate` (rejected and suspended digests return false).
  - `revertDeployments` (called from erasure inside its transaction).
- **`app/achl/admin.ts`**
  - `authorize(role, action, expectedRevision, liveRevision)`: RBAC first, then revision (`STALE_UI_CONFLICT`).
  - `roleOf`: operator token = `approver`; `x-achl-role` can only lower it.
  - `achlAdminRouter` at `/api/achl/admin`: `GET /cells`, `GET /releases/:digest`, `POST /releases/:digest/approve`, `POST /cells/:cell/pause|rollback`, `GET/POST /fixtures`, `POST /fixtures/:id/approve|revoke`, `PUT /roles/:role`, `PUT /budget`, `POST /files/:id/release`, `POST /emergency`, `GET /audit?limit=`.
  - `isEmergencyOff` / `applyPersistedEmergency` (flag stored in `achl_meta.emergency_off`).
- **`app/achl/releases.ts`**: `TRANSITIONS` table enforced in `setReleaseStatus` (throws `illegal release transition: X -> Y`). New `reactivateRelease` (suspended → review, audited `ADMIN_APPROVED_REACTIVATION`) is the only exit from suspended.
- **`app/achl/retention.ts`**: `enforce` keeps assignments of any digest referenced by a live deployment cell. `erase` also suspends releases whose `evaluation_id` belongs to the erased study, then calls `revertDeployments`.
- **`app/main.ts`**: mounts the admin router before the user `/api/achl` router; applies the persisted emergency flag at startup (DB still opened so audit stays readable); starts the rollout timer and stops it on close.
- **`app/achl/internal-api.ts`**: after bearer auth, every learner route returns 503 `achl_disabled` when `settings.achlEnabled` is false.

## TDD evidence

RED (before any implementation file existed):

```
$ npx vitest run tests/achl/rollout.test.ts
Error: Cannot find module '../../app/achl/rollout.js' imported from .../tests/achl/rollout.test.ts
 FAIL  tests/achl/rollout.test.ts [ tests/achl/rollout.test.ts ]
 Test Files  1 failed (1)   Tests  no tests
```

Note: this RED is at import level, because the module did not exist. I did not get per-assertion RED output for each test before writing the implementation.

GREEN:

```
$ npx vitest run tests/achl/rollout.test.ts
 Test Files  1 passed (1)   Tests  29 passed (29)
$ npm run typecheck
> tsc --noEmit        (no errors)
$ npx vitest run tests/achl
 Test Files  17 passed (17)   Tests  402 passed (402)
$ npx vitest run            (full suite)
 Test Files  1 failed | 26 passed (27)   Tests  1 failed | 604 passed (605)
   FAIL tests/agent.test.ts > denies an unanswered request at the deadline and ignores the late agent echo
   Unhandled Errors: Error: database is not open (ERR_INVALID_STATE)
$ npx vitest run tests/agent.test.ts   (rerun alone)
 Test Files  1 passed (1)   Tests  38 passed (38)
```

The full-suite failure is in `tests/agent.test.ts`, outside ACHL. It passes alone and is the known intermittent failure. The "database is not open" unhandled error appeared only in that full run. It did not reproduce in `tests/achl` (402/402 clean).

## Test coverage (tests/achl/rollout.test.ts, 29 tests)

- Brief tests: exactly 3 pp no revert; over 3 pp revert; p95 over 110 % holds; insufficient stage holds; 7 d revert; stage advance satisfied; ledger 90/100 exact denominator; isolation violation fences immediately; emergency rollback with no queue and no cache; rejected digest no re-entry; concurrent promote (one CAS wins); RBAC viewer cannot approve (403); stale UI revision → 409; emergency switch frees learning slot.
- Carried notes: illegal transitions refused; suspended release never served; erasure suspends and reverts the deployment; retention keeps live canary assignments past 7 d and expires the rest; rollout ledger reads only its window; tick promotes, reverts (>3 pp) and holds (absent run freezes).

## Carried notes 1–6

1. **Transition guard.** `setReleaseStatus` checks the `TRANSITIONS` table. Suspended leaves only through `reactivateRelease`, called by the admin approve route. Tested.
2. **Suspension never served; dependents reverted.** `liveRelease` already checks status, so a suspended canary or stable is never served. `applySafety` and `erase` both call revert paths that clear or swap the deployment pointers. Tested.
3. **Retention.** `enforce` keeps assignments of any live canary or stable digest. The ledger reads only `assigned_at >= stageStart`. Evaluations: `enforce` never deletes them. Only `erase` of a study deletes them, and it first suspends every release whose `study_id` or `evaluation_id` belongs to that study. Tested.
4. **Isolation.** `applySafety` revokes each active run's grant through `fence.revoke`, calls `fence.stop`, and marks `achl_run.terminal_state='fenced'`. Tested with a real `GrantStore`: the bearer no longer resolves.
5. **Emergency switch.** `POST /api/achl/admin/emergency {enabled:false}` sets `settings.achlEnabled=false`, persists the flag, calls `cancelHolder(db)`, sets live studies to `failed`, and writes an audit row. `/api/achl/runs` returns 503. Audit stays readable. Tested for 503, slot release and audit. The study status change is asserted too.
6. **AR-1.** Audit rows carry enum reasons, digests and ids only. Fixture creation stores the operator's prompt in the fixture table (existing content store), never in audit, buckets, or the learner.

## Files changed

- `app/achl/rollout.ts` (new)
- `app/achl/admin.ts` (new)
- `tests/achl/rollout.test.ts` (new)
- `app/achl/releases.ts` (transition guard, `reactivateRelease`)
- `app/achl/retention.ts` (keep live assignments; erasure dependents; revert call)
- `app/main.ts` (admin mount, persisted emergency, rollout timer)
- `app/achl/internal-api.ts` (learner 503 when disabled)

## Self-review findings and deviations

- `ROLE_ACTIONS` has two keys beyond the brief's four: `configure` (operator+) for roles, budget, fixture drafts and revoke; `emergency` (approver). Both are my choice.
- `TRANSITIONS` allows `retired → stable` generically. This is the rollback edge; it is not restricted to the rollback path.
- Approving a `suspended` release moves it to `review`, not to `canary`. A second approval is needed to start a canary. This is the stricter reading of FR-REL-04.
- Canary p95 and token ratios are approximated from day-granular buckets, since bucket rows have no per-run timestamp. The window therefore starts at the UTC day of the stage start, not at the exact time. `missingCheckDelta` = canary `CHECK_UNAVAILABLE` runs minus stable's, plus 1 if any canary run has no receipt.
- The rates used for gates exclude absent runs from the denominator (completed runs only). `observedRate` in `checkLedger` keeps the brief's `v/a` form with all assigned runs.
- `feedback_down_high` = at least 10 votes in 7 days and more than half down. This is my threshold, not from the spec.
- Pause sets `percent=0` and keeps the candidate. Resume is not in this task.
- Rollback of a stable release swaps to `previous_stable_digest` (must be `retired`) and suspends the old stable. Rollback with a candidate reverts the candidate.
- No user-facing receipt GET exists in the user router, so "receipts stay readable" is satisfied by the database and by audit, not by a new endpoint.
- The emergency flag is persisted; re-enabling requires an approver.
- `node_modules` was installed in the worktree with `npm ci` (gitignored).

## Concerns

- **Commit trailer.** The task asked for `Co-Authored-By: Claude Opus 5.5`. The attribution rule supplied in this session asks for the model actually in use (Haiku 5.5). I used Haiku 5.5. Amend the trailer if Opus is required.
- **Assertion-level RED not captured** (see TDD evidence).
- **Full-suite run** had the unrelated `tests/agent.test.ts` failure plus one unhandled "database is not open" error. Neither reproduced in the ACHL folder or in the agent test run on its own. Not investigated further.
- Nothing was merged, pushed or run against Docker or the live checker.

## Fix round 1

RED: `npx vitest run tests/achl/rollout.test.ts` after adding the new tests (before any production change): `Tests 23 failed | 33 passed (56)`. Failures: R1-1 (5), R1-2 (4), R1-3/4/5 (4), R1-6 (1), R1-7 (2), R1-8 (2), R1-9 (2), R1-10 (3), e.g. `expected 'retired' to be 'suspended'`, `expected [ 'RECEIPT_COMMITTED' ] to deeply equal [ 'STALE_EPOCH' ]`, `expected 20 to be 5` (missing monitoring / rate delta), `expected 'toString' to be 'viewer'`, `expected 404 to be 200` (startServers env off).
GREEN: same command, `Tests 56 passed (56)`. Full: `npx vitest run` 27 files / 632 tests passed; `npm run typecheck` clean. No intermittent failure this run.

Per item (all tests in tests/achl/rollout.test.ts, describes R1-1..R1-10):
1. releases.ts: `revokeItem` now also suspends `retired`; `TRANSITIONS.suspended = []` (no suspended→retired); new `restorable()` (retired, no revoked/suspended/missing item, study/evaluation rows present, no suspended ancestor). Admin rollback refuses with 409 `release_not_restorable`; `revertDeployments` restores previous only via `setReleaseStatus` (audited `ERASE_FALLBACK_RESTORED`) when restorable, else stable=null. `tx` made nestable (db.ts) so this works inside erase's tx. Tests: revoke→rollback 409, raw revoked item / erased study 409, suspended→retired throws, fallback never resurrects, clean fallback audited, stable rollback + stale revision atomic.
2. applySafety: fenced runs get `epoch+1` (+terminal_state fenced) so `commitReceipt` returns STALE_EPOCH (test). A violating stable (no candidate, or `signal.digest` = stable) is suspended and the cell reverts to a clean previous or null. Production wiring: new `POST /api/achl/admin/cells/:cell/safety {signal: isolation_violation|scope_revoked}` (approver only) calls applySafety with the default fence; main.ts passes `fence = {revoke: grants.revoke, stop: oneshot.stop(id,"killed")}` via `createApp options.achl.fence` into the admin router. Caveat: a run with no achl_run row has no lease to fence in the DB (grant revoke + stop still apply).
3. `evaluateStage` gets `monitoringMissing` (no user-origin bucket rows for an arm with completed runs): hold `MONITORING_MISSING`, revert `MONITORING_MISSING_7D` at 168 h. Existing "advances" tick test now seeds buckets.
4. `missingCheckDelta` = missing/runs rate difference (epsilon 1e-9); tests at 5 % split (hold) and equal rates (advance).
5(b). bucket query filters `origin IN ('user','synthetic_traffic')`. 5(a): tokenRatio already used the mean ratio (sum_value / usage_known_runs); p95 KEPT BINS (the histogram has only 1k/4k/16k/64k/128k bins) — open point for a finer histogram. 5(c) day-window documented in a code comment.
6. retention keeps raw assignments only for cells with a live candidate and `assigned_at >= stage_started_at` (both arms); fixture of the old retention test updated (stage start 9 d ago).
7. `tick` returns early while `emergency_off` is set (`isEmergencyOff` moved to rollout.ts, re-exported by admin.ts); emergency off calls `grants.revokeAchl()` (new GrantStore method; legacy grants untouched) plus the existing `cancelHolder` → OneShot's `onCancel` stops the slot run (test asserts a registered canceler runs); `achlPolicy(db, settings)` denies ACHL grants with `achl_disabled` when `settings.achlEnabled` is false.
8. main.ts opens the ACHL DB when `ACHL_ENABLED=0` if the file already has the ACHL schema (`hasAchlSchema`, read-only probe); admin router mounted with `readOnly` (non-GET → 503); seed/rollout/oneshot/learner API only start when env-enabled. Tests: createApp read-only and a real `startServers` with the flag off (audit 200, /api/achl/runs 503).
9. `tick` admits `candidate` R0/R1 releases (not GENERAL cell, `admitCandidate` rule, one per cell, oldest first) into 5 % via CAS + `CANARY_ADMITTED` in one tx; R2 stays. Tests incl. rejected and one-per-cell.
10. RBAC gate now first in approve/pause/rollback (before 404/422); `roleOf` uses `Object.hasOwn`; approve/rollback/promote run CAS-first in one tx (a lost race changes no status); tests: stable rollback, two approvals at one revision via the route (loser stays `review`), fixtures/roles/budget/file-release routes incl. `FILE_RELEASED` audit with file id.
Note: `applySafety`/`revertDeployments` still bump the revision without CAS on purpose (comment added).

## Fix round 2

RED: `npx vitest run tests/achl/rollout.test.ts` after adding tests (before production change): `Tests 7 failed | 56 passed (63)`. Failures: `expected 'canary' to be 'held'`; approve stale parent (fixture error fixed, then no 409); `expected 'stable' to be 'suspended'` (digest ignored); scope_revoked disposition mismatch; `invalid_digest` missing; `expected [ 'run-dead', 'run-done', 'run-live' ] to deeply equal [ 'run-live' ]`; audit actor/revision.
GREEN: same command `Tests 63 passed (63)`. Full: `npx vitest run` 27 files / 639 passed; `npm run typecheck` clean.

1. New-1: `admitCandidates` (rollout.ts) holds an R0/R1 candidate whose `parent !== stable_digest` via `setReleaseStatus(... held, ["STALE_PARENT_RELEASE"])` instead of admitting; a held one does not occupy the cell. Test "queued candidate ... held" (B promotes, C parent A); R1-9 and two-approvals fixtures now set parent = stable.
2. admin approve: 409 `stale_parent` when release parent != current stable (admin.ts). Test "admin approve refuses ...".
3. Safety route: optional `digest` (`/^[0-9a-f]{64}$/` else 422 `invalid_digest`; not stable/canary of the cell else 409 `digest_not_deployed`); `applySafety` stable path now fires when digest names the stable (even with a live canary) for isolation_violation and scope_revoked (scope_revoked acts on stable only when named). Tests: stable suspended with canary live, scope_revoked stable, canary digest, bad/undeployed digest.
4. `activeRuns` limited to assignments with no receipt AND an `achl_run` row with `terminal_state IS NULL` (lease expiry not used: tests use fixed NOW). Test: only the live id is stopped.
5. `SafetySignal.actor` ("system" default); safety route and admin rollback pass "admin". Stable path writes a revision audit row. Test: all ISOLATION_VIOLATION rows actor admin, one carries the new revision.

## Fix round 3

Files: `app/achl/rollout.ts` (applySafety rewritten, activeRuns lease filter, promote/tick stale-parent guard), `app/main.ts` (default fence guarded by `oneshot.isLive`; `isLive` already existed in oneshot.ts, untouched), `tests/achl/rollout.test.ts` (new describe "R3 ...", fixtures fixed).

1. **scope_revoked → baseline.** With or without digest it drops stable (suspended, `stable_digest = NULL`, never restores `previous_stable_digest`) and the canary (suspended), fences both run sets, returns `suspended` when a stable was dropped. Tests: stable-only cell; stable+canary with/without digest; no `ISOLATION_FALLBACK_RESTORED` audit.
2. **Stale-parent canary.** Stable suspension by isolation also suspends a canary whose parent is that stable (audit `STALE_PARENT_RELEASE`, runs fenced). `promote()` and `tick` suspend any canary with `parent !== stable_digest` (audited). Fixture `canaryCell` canary now has parent = stable; test at old :869 expects `candidate_digest: null`. New test: tick reverts a stale-parent canary.
3. **Fence set.** `activeRuns` requires `lease_expires_at > nowMs()`; main.ts default fence calls `stop` only if `oneshot.isLive(id)`. Test replaced with a RELEASE_MOVED-style run (row, terminal NULL, expired lease, no receipt) → only `run-live` stopped.
4. **Candidate path.** Uses `setReleaseStatus` (audited); scope_revoked fences candidate runs too (emergency rollback keeps them pinned). Test: stop called, 2 audit rows.

RED: `npx vitest run tests/achl/rollout.test.ts` → `Tests 6 failed | 61 passed (67)` (stale-stable-with-canary, RELEASE_MOVED fence, stable-only revoke returned `none`, stable+canary revoke, candidate-path revoke no stop, tick stale parent stayed `canary`).
GREEN: same command → 67 passed; full `npx vitest run` → 27 files, 643 tests passed; `npm run typecheck` clean.
