# Final fix wave re-review (a44486f..31b6ae6)

Reviewer: Opus 5.5, read-only. Branch `achl/final-fixes` in `.worktrees/achl-final`. Inputs: `final-review-A.md`, `final-review-B.md`, `final-fix-report.md`, the 4-commit diff, and the design spec (with [A] FR-REL-04/05 and FR-MDL-02/03 where the spec defers to them). Code the fix did not touch was read only where it was needed to judge a change.

Runs reproduced here (no files changed; `git status` clean afterwards):
- `npx vitest run` on final-fixes, rollout, files, boot-jobs and routes: 5 files, 117 passed.
- Learner `pytest tests/test_final_fixes.py` with the harness2 clone at `6868817` on PYTHONPATH: 10 passed.
- `deploy/checker/test_scan.py -k unreadable`: 1 passed. The detect-secrets-dependent tests stay skipped on the host.
- A scratch probe of `evaluateStage` (outside the repo) confirmed N-1 and O-1 below.

## Per-finding verdicts

### Part A (backend)

| ID | Verdict | Notes |
|---|---|---|
| A-I1 cancelled/killed run freezes canary | **FIXED, but the fix adds N-1** | `ledgerFor` now counts a receipt-less run whose lease has lapsed or ended as `cancelled`, and only a live lease counts as `absent`. The killed branch in `receipt.ts` sets `terminal_state='killed'`. Both tests pass. The new `cancelled` rows also land in the quality-rate denominator, which breaks FR-REL-05 (see N-1). |
| A-I2 ledger counts non-user origins | FIXED | `origin IN ('user','synthetic_traffic')` now matches `bucketSignals`. This also closes New-4. The optional refusal of learner rollouts on a live canary digest was not done; it is optional. |
| A-I3 loop needs hand-written SQL | FIXED (caveats in N-5) | `GET/PUT /routes/:providerId` takes the configure role, runs in a transaction with an audit row, and requires prices when it qualifies a route. `GET /budget` and `POST /studies/:id/reconcile` are added, and the README documents both. The single-provider rule is still enforced only at study start (412). |
| A-I4 user files never deleted | FIXED (robustness in N-4) | Expired `achl_file` rows are deleted. A blob is removed only when no row in any scope names its sha. Deletion is limited to `data/files/`; catalog blobs live in `data/catalog/` and are not touched. Expired files were already refused for download and as run inputs (`routes.ts:136`), so nothing still in use loses a file. Admin-released files expire like any other, which is correct. |
| A-I5 detect-secrets clean on unread file | FIXED | A read-back probe raises `OSError`, or `Failed` when the file is empty but the text is not. `scan_dir` maps any exception to `scan_failed`, so this fails closed. Together with the existing `utf8_mode` guard, the swallow path in `scan_file` is no longer reachable in practice. This is the reviewer's own "re-read the temp file" option. |
| A-M1 emergency 503s downloads | FIXED | `need(true)` applies to `GET /files/:id` only. Keeping `GET /templates` at 503 is justified: the UI uses that 503 as its "ACHL off" signal, and runs are refused anyway. |
| A-M2 revokeItem no entry point | FIXED (audit gap in N-6) | `POST /items/:id/revoke` takes the emergency role, and `revokeItem` and `revertDeployments` run in one transaction. The ID is checked against a regex and against the DB. The boot-time read-only middleware covers this route. |
| A-M3 pause has no resume | FIXED | `POST /cells/:cell/resume` uses the pause role, an `expectedRevision` CAS and a `CANARY_RESUMED` audit row. It accepts only `candidate != null && percent == 0`. The route does not re-check the candidate's status, but `resolve.ts` serves only a `canary` release and `tick` clears any other candidate even while paused, so this is safe. |
| A-M4 persisted emergency, boot writers | FIXED | Seeds and the slot clear are gated on the post-`applyPersistedEmergency` flag. The rollout and projector timers take an `active()` gate. A stale slot holder left by this is taken over after `SLOT_LEASE_MS`, so it cannot wedge. |
| A-M5 `close()` leaves runs | **PARTIAL** | Live runs are halted and awaited for up to 5 s. Learning work queued behind the slot still starts during that wait and is never halted (N-2). |
| A-M6 unbounded growth | PARTIAL | Draft-package pruning was added but has a reuse hazard (N-3). The GrantStore item is covered under "Declined items" below. |
| Triage T9 (must fix) | FIXED | = A-I5 |
| Triage New-4 (must fix) | FIXED | = A-I2 |

### Part B (learner, web, infra)

| ID | Verdict | Notes |
|---|---|---|
| B-I1 LONG_TIMEOUT | FIXED | 2400 s ≥ 2 × (15 min + cleanup). The ac-map's "single-threaded" claim is corrected. |
| B-I2 package shape | FIXED | `validate_tree` now enforces exactly one `systemprompt.md` and one `skills/*/SKILL.md`. At the pin, Harness² `recursion._accept_tree:134` calls it on the full tree and feeds the `ValueError` back to the editor. The worker's diff-only check uses `validate_paths`, which is correct. The surface text gained the rule. |
| B-I3 trigger starvation | FIXED | `run_cycle` tries every trigger in order until one is not `skipped`. Both tests pass. |
| B-I4 README / no route or price | FIXED (merged into A-I3) | README step 2 has the curl. The live-loop precondition still does not check for a price (N-9); a route qualified through the API always has one. |
| B-M1 lesson normalisation | FIXED | `_lesson` is applied to adopted and arm lessons. |
| B-M2 any exception fails study | FIXED (scope in N-8) | A 402 patches `done`. 429, 503 and `OSError` do not patch. The `OSError` catch is too wide. |
| B-M3 substring tool match | FIXED | Exact names from `^\[ACTION\] (\S+)`, which matches `oneshot.ts:1031`. |
| B-M4 parent lesson dropped | FIXED | The adapter defaults to the parent's lesson, and `experience_to_lesson` enforces the required keys. One nit is listed in N-10. |
| B-M5 selector no-op | FIXED | |
| B-M6 drift | FIXED | |
| B-M7 README/compose nits | FIXED | |
| B-M8 hardening | FIXED, unverified live | `cap_drop`, `no-new-privileges`, `read_only` plus tmpfs, and `pipefail` in the src stage. No Docker was available here. |
| B-M9 learner volume | FIXED | The study dir is removed on a normal return. The 402 `budget` return path skips the removal (trivial). |
| B-M10 Admin digests | FIXED | |
| B-M11 cost lost on error | Declined, **legitimate** | The BE error body has no cost to recover, and the BE's 402 stays the authority. |
| Triage T16 M-4 | FIXED | = B-I3 |
| Triage T12 M-10 | FIXED | = B-M1 |
| Triage lease heartbeat (if I-1 fixed) | FIXED | I-1 fixed and the ac-map sentence corrected. |

### Declined items and OWNER items

| Item | Ruling |
|---|---|
| GrantStore totals pruning (A-M6, declined) | **A code fix, not an owner decision.** The rationale holds for deleting at revoke, because `usage(runId)` is read after revoke (`oneshot.ts:529, 915`). Deleting after that final read, or with a short delayed delete inside `revoke`, is one line and loses nothing. Acceptable to carry as a Minor, but it should not be listed as an owner item. |
| B-M11 (declined) | Legitimate (see above). |
| Learner can claim `reproduced` | Acceptable carry; reviewer A ruled "Carry". The suggested hardening (require a BE-recorded parent-arm evaluation with `code == study.code`) is code, not product. Track it as tech debt rather than an owner decision. |
| Latest-attempt-wins holdout | Legitimate owner item: spec §10 places holdout gating in the learner, and it must be decided before auto-canary. |
| T7 `checks.mjs` forged pass / `vm` escape | Legitimate owner item (pinned owner file). |
| Thresholds / p95 bins / unpinned solver in the cell identity | Legitimate owner open points. N-5(a) makes the unpinned-solver state easy to reach from the new API. |
| 3beae1f compile / `pdf_extract` | Out of scope, legitimate. |

## New findings introduced by the fix

### Important

**N-1. Interrupted runs now count as quality failures, and a single user Cancel can revert or suspend a canary.**
`app/achl/rollout.ts:99-102` (`rateOf`) and `app/achl/rollout.ts:42` (decline gate), fed by the new `ledgerFor` branch at `rollout.ts:93-96`.
- **Before the fix:** a cancelled, killed or lost-lease run had no receipt. It was `absent`: it was excluded from the rate (and froze the stage, which was I-1).
- **After the fix:** it counts as `cancelled`. `rateOf` = verified / (assigned − absent), so these runs now enter the quality denominator as non-verified.
- **Spec:** [A] FR-REL-05 says interruptions count in `assigned` "for operational monitoring, with their own counts … Do not count interruptions as task-quality failures".
- **Probe:** local profile, candidate 9 verified + 1 interrupted, stable 10/10 → `evaluateStage` returns `reverted / QUALITY_DECLINE_GT_3PP`. `suspendCandidate` then needs an explicit review before reactivation. At a 5 % stage the candidate arm sees few runs, so one Cancel decides the canary. `countsShort` also counts interruptions toward "enough runs".
- **Fix:**
  - Give interruptions their own count: add `interrupted` to `LedgerCounts` for lapsed or ended receipt-less runs (killed, fenced, lost lease), as FR-REL-05 asks. `checkLedger` keeps the operational sum.
  - Compute the quality rate and the stage counts as `verified / (verified + failed)`, which excludes `cancelled`, `interrupted` and `absent`.
  - Add one test: candidate 10 verified + 1 lapsed and stable 10/10 must not revert.

### Minor

**N-2. Shutdown does not halt queued learning work.** `app/achl/oneshot.ts:225-229`.
- `shutdown()` stops a snapshot of `active` and then waits up to 5 s.
- The learner keeps up to two requests per study in flight (`QUEUE_CAP=2`). When the killed run releases the learning slot, `queue()` starts the waiting `runFixture` or editor session. `serial()` at `:549` re-checks only `settings.achlEnabled`.
- That run is never stopped. The DB then closes under it and its sandbox leaks until TTL, which is the original M-5 symptom.
- Fix: set a `closing` flag in `shutdown()`. `serial()` and `startUserRun` refuse while it is set, and `newCtx` halts at once. Loop `stop()` over `active` until it is empty or the deadline passes.

**N-3. Draft-package pruning can delete a draft that a running study has just reused.** `app/achl/retention.ts:71-82` with `app/achl/packages.ts:174`.
- `buildPackage` returns an existing `packages/<digest>` directory without refreshing its mtime.
- The cheap arms are deterministic, so a later study on the same parent rebuilds the same digest. When the earlier draft never became a release, its dir is older than a day.
- The hourly prune can then remove it between the holdout rollouts and the candidate submission, so `verifyPackage` fails with "package manifest missing". It can also remove it under a running `loadPackage`.
- This heals itself (the next build recreates the dir), but the paid rollouts are wasted.
- Fix: `utimesSync(dir, now, now)` on the reuse path, or skip digests that a live (`leased`/`reproduced`) study has rolled out.

**N-4. File system deletes run inside the retention transaction and are unguarded.** `app/achl/retention.ts:57-64`.
- `rmSync` on a blob is not wrapped. On Windows, an EBUSY or EPERM (a scanner, or a download reading the blob) throws out of `tx()`.
- That rolls back the whole retention pass: projections, assignments, buckets, audit and file rows. The pass retries hourly and can stay stuck for as long as the blob is locked.
- Fix: collect the shas inside the transaction, then unlink after commit inside try/catch, as `pruneDraftPackages` already does. Move `pruneDraftPackages` out of the transaction too.

**N-5. The `PUT /routes/:providerId` semantics are loose.** `app/achl/admin.ts:405-436`.
- (a) A second provider can be qualified without any error. Studies then answer 412, and user runs from two solvers pool into the same cell's canary ledger (the owner open point). Refuse with `409 solver_already_qualified` while another latest-revision route is qualified, since the README already tells operators to un-qualify first.
- (b) Omitted `capabilities`, `region` and `localOnly` reset to `[]`, `"local"` and `0`, so a price-only update silently drops a `localOnly`/`region` restriction or a `json_object` capability (`:415-418`). Merge with the stored row, or document full-replace semantics.
- (c) Capabilities, region, local-only and price are rewritten in place on the same `route_revision` (`:426`, plus `setRoutePrice` upsert). [A] FR-MDL-02 binds the route, capability and pricing revisions, and FR-MDL-03 requires fresh eligibility for a different route. Bump `route_revision` when any of these terms change. Keep the in-place edit only for a pure qualification toggle (author's call).
- (d) Nits: when `qualified:false`, invalid prices are silently ignored rather than answered with 422. The `capabilities` array length is uncapped.

**N-6. A revocation's audit row does not record the admin or the item.** `app/achl/admin.ts:464-475`. `revokeItem` writes `actor:"system"` with only the suspended release digests (an empty list when no release used the item). `revertDeployments` labels the reverts `ERASE_*`. Fix: inside the route's transaction, add `audit(db, { actor: "admin", reasons: ["ITEM_REVOKED"], digests: [id] })`.

**N-7. Reconcile writes its audit row outside the reconcile transaction, and `usd` has no upper bound.** `app/achl/admin.ts:446-462`. Wrap the `reconcileUnknown` call and the audit in one `tx()` (nesting is flattened). Cap `usd`, for example at ≤ 10 000 like the prices; a huge value turns into a REAL `amount_micro` and zeroes the budget.

**N-8. The B-M2 transient catch covers every `OSError`.** `learner/achl_learner/worker.py:58`. Local file system errors are `OSError` too: EROFS now that the rootfs is `read_only`, ENOSPC, EACCES. They now leave the study unpatched, so it is re-leased on every lease lapse until the trigger window moves, and may repeat paid reproduction runs each time. Fix: catch only `urllib.error.URLError`, `TimeoutError` and `ConnectionError` as transient. Other `OSError`s fall through to `failed`.

**N-9. Docs and preconditions lag the fix.**
- `docs/achl-ac-map.md:52,95,99` still report 33 files / 668 tests and learner 41/71. The fix report has 34/678 and 81.
- `scripts/achl-live-loop.ts:181` does not check that the sole qualified route has a price. B-I4 asked for "a priced route" as a precondition.

**N-10 (nit). The parent lesson's round trip is lossy for multi-line values.** `learner/achl_learner/adapter.py:64-66` parses with `convert._FIELD`, which reads one line per field. The BE accepts and renders multi-line values (`internal-api.ts:309`), so a multi-line learned lesson comes back as different text with a new id. That makes it R2. It fails safe, but it would hold an otherwise R0/R1 cheap-arm candidate for review.

## Out-of-scope observations (code the fix did not change)

- **O-1 (Important, pre-existing). The quality-decline gate runs before any minimum count.** `app/achl/rollout.ts:40-42` with `rateOf` at `:99-102`.
  - With zero completed candidate runs, `rateOf` is 0. As soon as the stable arm has one verified run in the stage window, `evaluateStage` returns `QUALITY_DECLINE_GT_3PP`. The probe confirms this: candidate 0 runs, stable 1 verified → reverted.
  - At a 5 % stage the stable arm almost always finishes a run first, so real canaries are suspended on their first ticks. The tests miss this because they seed 100 runs on both arms.
  - [A] FR-REL-04 limits the decline revert to "a qualified window".
  - Fix: evaluate the decline only once both arms reach `min.runs` completed (quality-eligible) runs. This belongs in the same change as N-1.
- **O-2. The runtime emergency switch leaves admin writes enabled.** Only a boot with `ACHL_ENABLED=0` makes the admin router read-only. Under a runtime or persisted emergency, `approve`, `pause`, `resume`, `PUT /routes`, `reconcile` and `budget` still write. This matches the existing behaviour and has no runtime effect while the timers and runs are idle. The owner may still want to refuse everything except re-enable, rollback and revoke under the switch, per "no writers".
- **O-3. `monitoringMissing` fires only when an arm has no bucket rows at all.** `rollout.ts:165`. It does not fire on a shortfall between completed ledger runs and bucket runs, so AC-17's "two missing projections" go undetected while other buckets exist.

## Counts

- Findings verified: 31. A: 5 Important, 6 Minor, 2 must-fix triage. B: 4 Important, 11 Minor, 3 triage items.
- FIXED 28 (B-I4 through A-I3), PARTIAL 2 (A-M5; A-M6, whose declined GrantStore half is really a code fix), NOT FIXED 0, declined legitimately 1 (B-M11). The 5 OWNER items: 4 legitimate, and "learner claims reproduced" is an acceptable carry but is code debt.
- New findings: Critical 0, Important 1 (N-1), Minor 9 (N-2..N-10).
- Out of scope: 3 (O-1 Important, pre-existing).

**Verdict: CHANGES REQUIRED.** Fix N-1, and O-1 in the same `rollout.ts` change. N-2 to N-8 are cheap and can go in the same wave.
