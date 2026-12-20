### Finding Verdicts (ADDRESSED | NOT ADDRESSED, file:line)

1. **scope_revoked → baseline (FR-SCP-02)** — **ADDRESSED.** `app/achl/rollout.ts:101` `dropStable` is true for any `scopeRevoked` when a stable exists, with or without a digest. Line 104 `dropCand` is true for any `scopeRevoked` when a canary exists. The `!s.scopeRevoked` guard at :119 means no `ISOLATION_FALLBACK_RESTORED` happens, and `previous_stable_digest` is cleared at :127. The disposition is `"suspended"` whenever a stable is dropped (:140). Both run sets are fenced (:108-110, :132, :135-138). Tests are at `tests/achl/rollout.test.ts:928-953`.
   - Test weakness (Minor, non-blocking): the stable-only test at `rollout.test.ts:929` sets the previous release back to `'stable'`. `restorable()` (`releases.ts:386`) accepts only `'retired'`, so the previous release would not be restored even without the guard, and the test cannot fail if the `!s.scopeRevoked` guard is removed. The stable+canary test has `previous_stable_digest = NULL`, so no test exercises the guard. Fix: drop the UPDATE at :929 and keep the previous release `retired`. The code itself is correct.

2. **Stale-parent canary after stable suspension** — **ADDRESSED.**
   - On the stable path, `rollout.ts:103-104` drops a canary whose parent is the suspended stable. Its suspension is audited through `setReleaseStatus` with `STALE_PARENT_RELEASE` (:107, :115), and its runs are fenced (:110).
   - `promote()` refuses a canary whose parent is not the stable (:145-150). `tick` reverts one with an audit (:172-176 in the diff, `rollout.ts:350-354`).
   - The fixture canary now has parent = stable (`rollout.test.ts:230`). The old :869 test now expects both releases dropped and one `STALE_PARENT_RELEASE` (:275-279). There is a new tick test at :965.
   - Note: the `promote()` guard cannot be reached today. Both callers (`rollout.ts:342`, which handles status `stable` and so skips the guard, and :382, which runs after the parent check) are covered by the tick check. It is harmless defence in depth.

3. **Fence run set** — **ADDRESSED.** `activeRuns` now requires `u.lease_expires_at > nowMs()` (`rollout.ts:199`). The default fence in `app/main.ts:186` calls `oneshot.stop` only when `oneshot.isLive(id)` (`oneshot.ts:209`, which already existed). `newCtx` (`oneshot.ts:526`) puts the run in `active` before `solve` inserts the assignment and lease row (`oneshot.ts:746-749`). So every run with a live lease row is in `active`, and the guard never skips a real in-flight run. Dead ids never reach `stopBeforeStart`. The test at `rollout.test.ts:902-914` uses the production shape: a row, terminal NULL, an expired lease and no receipt. It is not stopped; only `run-live` is.

4. **Candidate-path consistency** — **ADDRESSED.** The raw UPDATE is replaced by the audited `setReleaseStatus` (`rollout.ts:115`). `scope_revoked` on the candidate path now fences runs; only the emergency rollback keeps attempts pinned (:110). The test is at `rollout.test.ts:956-963`, with 2 audit rows: the status change and the deployment row. That count of 2 is expected.

### New Breakage in the Fix Diff (severity + file:line, or None)

None at Critical or Important.

- **Minor: the implementer note is inaccurate.** The tick and `promote` stale-parent revert (`rollout.ts:350-354` → `suspendCandidate` :322-325) does **no** fencing at all: no epoch bump, no `fenceRuns`, no grant revoke and no stop. `casDeployment` only moves the deployment revision. In-flight runs of that canary stay pinned, keep their grants until they end, and can commit receipts. Verdict on the question asked: **acceptable, and tick does not need the default fence.**
  - This is the same behaviour as the existing gate revert (`suspendCandidate` at :375) and the emergency rollback.
  - FR-REL-06 only asks that "a rollback changes the next assignment atomically".
  - The only stale-parent case that carries violating content (the parent stable suspended for isolation or revocation) is already handled and fenced in `applySafety` (:103-110). The tick check is a backstop for states that `applySafety` does not produce.
  - Late receipts for a suspended release are not evaluated again by tick, which only reads canary rows.
  - The report or code comment should say "not fenced (pinned, like a gate revert)" rather than "DB fence (epoch bump)".
- **Minor: the deployment audit row names only the stable.** When both releases are dropped, the deployment audit row (`rollout.ts:131`) names only the stable digest. The canary's suspension is recorded only in its `setReleaseStatus` row. The trace is complete but split across two rows.
- **Minor: an edge where the emergency flag is ignored.** If `isolationViolation` and `emergencyRollbackRequested` arrive together, the stable is dropped, and the canary's parent is not that stable, then `dropCand` takes the isolation branch and ignores the emergency flag (:104). This combination cannot be reached through the current routes (`admin.ts:219` and :261 send one signal each).

### Out-of-Scope Observations (or None)

- The comment at `rollout.ts:191` says "RELEASE_MOVED and crashed runs keep their row but their lease lapses". The lease lapses only at `started + totalMs`. Until then such ids still pass `activeRuns` and get a DB `fenced` mark (harmless). The `isLive` guard in main.ts is what keeps them out of `stopBeforeStart` in that window. `grants.revoke` is still called for them, which is a no-op.

### Verdict — **Fix round:** All findings addressed, no new Critical/Important breakage

Non-blocking follow-ups:
- (a) Keep the previous release `retired` in `rollout.test.ts:929` so that the no-restore guard is actually tested.
- (b) Correct the "DB fence" wording for the tick stale-parent revert.
