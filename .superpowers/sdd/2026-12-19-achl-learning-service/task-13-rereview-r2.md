### Finding Verdicts (ADDRESSED | NOT ADDRESSED, file:line)

1. **New-1, stale-parent admission: ADDRESSED.** `app/achl/rollout.ts:290-305`
   - `admitCandidates` now reads `parent`. A cell that already has a canary is marked busy and skipped; its queued releases are not held, which is correct because the stable has not moved yet.
   - A release whose `parent !== stable_digest` goes to `held` through `setReleaseStatus(..., "system", ["STALE_PARENT_RELEASE"])` (`:303`), so the change is audited. A held release does not occupy the cell.
   - New test `tests/achl/rollout.test.ts:837`: B promotes, and the queued C (parent A) becomes `held` with exactly one audit row. The R1-9 fixtures now set `parent = stable`.
   - The "one canary per cell" test (`:751`) has no stable release, so a parent of null is still correct there.

2. **Stale parent on admin approve: ADDRESSED.** `app/achl/admin.ts:176`
   - The route returns 409 `stale_parent` when `r.parent !== stable_digest`. It checks this before the transaction.
   - This is safe because the code is synchronous: the deployment read is at the current revision, and the CAS on `expected` (`:178`) rejects any older revision.
   - The suspended → review path (`:166-170`) comes before the check, which is fine.
   - Test `:849`.

3. **Safety-route `digest` and scope_revoked on the stable: NOT ADDRESSED (partly).**
   - **Done:**
     - Format check returns 422 `invalid_digest` (`admin.ts:252`).
     - A digest that is neither the cell's stable nor its candidate returns 409 `digest_not_deployed`, and nothing is contained (`admin.ts:254-258`).
     - The digest is passed into `applySafety` (`admin.ts:261`).
     - When the digest names the stable, the stable is suspended and its runs fenced even while a canary is live, for both signals (`rollout.ts:227-249`).
     - Tests `:869`, `:879`, `:887`.
   - **Open: the finding asked to "apply scope_revoked to the stable too"; the fix does so only when the request names the stable digest.** Without a digest, `stableHit` (`rollout.ts:227`) is false for `scopeRevoked`:
     - With a live canary, only the canary is reverted, and the stable learned release keeps being served.
     - With no canary (the normal steady state), `applySafety` returns `"none"` (`rollout.ts:252`). The route answers 200 `{disposition:"none"}` and nothing is contained.
   - **This conflicts with the spec.** FR-SCP-02 (`specification/lightweight-agent/...-design.en.md:62`): "A disabled scope stops collection, cancels its pending studies, removes cache entries and **reverts to its eligible baseline**." FR-REL-06 (`:310`): "Reject revoked … versions first." A revoked scope should not keep serving its stable release.
   - **Restoring the previous release is also wrong for a revoked scope.** When `scope_revoked` does reach the stable path, it restores `previous_stable_digest` (`rollout.ts:235-238`), which is a learned release from the same revoked scope and cell. The audit reason is still `ISOLATION_FALLBACK_RESTORED`. A revoked scope should fall back to the baseline: `stable_digest = NULL`, then resolve takes the general or pinned release.
   - **Fix:**
     - When `scopeRevoked` has no digest, act on both the candidate and the stable.
     - On scope revocation, never restore the previous release.
     - Return a disposition other than `"none"` when a stable release was dropped.
     - Add a test for a cell with only a stable release.

4. **New-2, fence run set: NOT ADDRESSED.** `app/achl/rollout.ts:191-203`
   - `activeRuns` now requires an `achl_run` row with `terminal_state IS NULL`. But nothing except `fenceRuns` itself (`rollout.ts:211`) ever writes `terminal_state`. A grep of `app/` finds only the schema (`db.ts:47`) and `rollout.ts`.
   - **Who is still caught:**
     - **RELEASE_MOVED runs:** the assignment and the `achl_run` row are inserted in one transaction before dispatch (`oneshot.ts:746-749`). The retry deletes both rows only on the first attempt (`oneshot.ts:320-321`). The last attempt (`attempt === 1`, `:310`) and the branch where cleanup fails (`:311-317`) keep a live-looking row and write no receipt (`:865-867`). The code comment at `rollout.ts:192` ("RELEASE_MOVED … without a lease") is false.
     - Crashed processes.
     - A `commitReceipt` failure that is swallowed (`oneshot.ts:868-875`).
   - **In production, the only ids the new filter drops are runs already fenced.** "An assignment with no `achl_run` row" does not happen in production.
   - **Test does not match production.** Test `:899` models `run-dead` as an assignment with no run row, which production never produces. So the test passes, but the case the finding named (RELEASE_MOVED and dead runs) is not covered.
   - **Is growth bounded?**
     - Per id, yes: `fenceRuns` marks each returned row `fenced`, so a dead id is returned at most once.
     - In total, no: `oneshot.stop` puts each unknown id into `stopBeforeStart` (`oneshot.ts:217`). An entry is removed only when that id starts (`:527-529`), which never happens for a dead id. So one entry per dead id of every fenced release stays for good.
     - This is the same growth as before the fix.
   - **Fix:** either filter on a live lease (`lease_expires_at > nowMs()`; the tests can insert `Date.now() + HOUR`), or guard the production fence: `stop: (id) => { if (oneshot?.isLive(id)) oneshot.stop(id, "killed") }` (`main.ts:186`). The guard is safe because the assignment is recorded inside `solve`, after `newCtx` has registered the run as active.
   - Severity is still Minor (memory only), but the item is open.

5. **New-5, audit actor and revision: ADDRESSED.**
   - `SafetySignal.actor` defaults to `"system"` (`rollout.ts:219`). It is passed to `setReleaseStatus` and `audit` on both paths (`:234`, `:237`, `:242`, `:258`).
   - The stable path now writes an audit row carrying the new deployment revision (`:241-242`).
   - The safety route passes `"admin"` (`admin.ts:261`).
   - **Implementer note, admin rollback:** a rollback that reverts a canary is now audited as `admin` (`admin.ts:219`). That is correct: it matches the other admin actions (pause at `:202`, the emergency switch at `:119`), and the canary was reverted by an operator request.
   - Test `:910`.

### New Breakage in the Fix Diff (severity + file:line, or None)

1. **Important: suspending the stable while a canary is live leaves a stale-parent canary live, and it can promote.** (`app/achl/rollout.ts:227-249`, `promote` at `:271-282`; reachable through `admin.ts:261`)
   - Before this diff, the route could not suspend the stable while a canary was live.
   - Now the stable path changes only `stable_digest` (to the previous release, or null). `candidate_digest` stays, and that canary's `parent` is the release just suspended, because admission now requires `parent === stable`.
   - Two problems follow:
     - The canary carries the violating parent's content plus its own diff, and keeps being served. FR-REL-04 says: suspend immediately, stop new dispatch, and require explicit review before a suspended version is reactivated.
     - The canary is exactly the stale-parent case that items 1 and 2 now refuse, yet `promote()` does not check the parent. At 100 % it becomes stable without any review.
   - Test `:869` locks this in by expecting `candidate_digest: cand` (its fixture canary has parent null, so it hides the problem).
   - **Fix:** in the stable path, also revert a live candidate whose `parent` is the suspended stable (audited `STALE_PARENT_RELEASE` or `ISOLATION_VIOLATION`, with its runs fenced). Alternatively, have `tick`/`promote` revert any canary whose `parent !== stable_digest`.

### Out-of-Scope Observations (or None)

- The candidate path still sets `status = 'suspended'` with a raw UPDATE, not through `setReleaseStatus` (`rollout.ts:256`). This predates the fix; the audit row is written separately.
- The candidate path fences runs only for an isolation violation (`:254`), while the stable path fences them for `scope_revoked` too (`:229`). FR-REL-04 allows either ("keep running attempts pinned unless revoked"), but the two paths are inconsistent.

### Verdict — **Fix round:** Findings remain open (list)

- **Item 3, scope_revoked on the stable:** without a digest, a revoked scope keeps serving its stable release (`"none"` when there is no canary). When the stable path does run, it restores a learned release from the same revoked scope instead of the baseline. See FR-SCP-02.
- **Item 4, New-2:** `terminal_state` is set only by the fence. RELEASE_MOVED, crashed and receipt-failed runs are still fenced, and their ids stay in `stopBeforeStart`. The test models a case production does not produce. (Minor.)
- **New, Important:** suspending the stable while a canary is live leaves a canary whose parent is the suspended release, still served and able to auto-promote (`rollout.ts:227-249`, `:271-282`).

Items 1, 2 and 5 are addressed.
