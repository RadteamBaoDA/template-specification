# Task 13 review, round 1 (5c445d5..dcc9d58)

## Spec compliance: ❌ Changes required

The brief's literal interfaces are all there and correct: `STAGES`, `STAGE_MIN` (production 24 h/100, local 1/6 h/10), the `evaluateStage` order and thresholds (`> 0.03 + 1e-9`, `≥ 168` with short counts, `> 1.1` ratios, `missingCheckDelta > 0`), `checkLedger` (`v/a`, sum check, absent freezes), the `authorize` order (RBAC, then revision), the operator token as `approver` with a header that can only lower it, 409 `stale_revision`, every admin route gated, `cancelHolder` on the emergency switch, and the `TRANSITIONS` guard with `reactivateRelease`. Tests cover all 14 brief cases plus the carried notes. Good work on the gate math and on placing the admin router before the user router.

The gaps below are where the brief's prose and the carried notes are not met.

### Important

1. **`retired → stable` lets an operator serve a revoked item (FR-REL-04, trust).** See `app/achl/releases.ts:355` and `app/achl/admin.ts:184-210`.
   - `revokeItem` leaves `retired` releases out of `SUSPENDABLE` (`releases.ts:384`).
   - `liveRelease` and `oneshot` never check catalog item status (`releases.ts:508-513`, `oneshot.ts:604`).
   - So: stable A, then B is promoted and A becomes `retired`. Revoke an item in A. An **operator** calls `POST /cells/:cell/rollback`, A goes back to `stable` and the revoked item is served.
   - `revertDeployments` (`rollout.ts:329`) does the same with raw SQL during erasure. Its `badItems` holds only `suspended` items, not `revoked` ones.
   - The table also allows `suspended → retired → stable` (`releases.ts:355-356`). That is a reactivation path that skips `reactivateRelease`. No code uses it today, but the guard does not enforce FR-REL-04.
   - Fix: remove `suspended → retired`. Restrict `retired → stable` to a rollback helper that first checks that every item is `approved` and the lineage is not suspended. Alternatively, make `revokeItem` suspend `retired` releases too.
2. **Isolation fencing does not fence in the database, and nothing calls it (carried note 4).** See `rollout.ts:180-204`.
   - The receipt DB fence compares `generation`/`epoch` (`receipt.ts:238-245`).
   - `applySafety` sets `achl_run.terminal_state='fenced'` and `lease_owner=NULL`, but no code reads `terminal_state` (grep: only the schema has it). A late receipt from the fenced attempt is still accepted.
   - Grant revocation and stopping rely on optional `fence` callbacks, which nothing wires in production. There is no production caller of `applySafety({isolationViolation})` or `scopeRevoked` at all.
   - An isolation violation on a cell with no candidate (a violating **stable**) returns `"none"` (`rollout.ts:185-186`). The spec says "Isolation or capability violations suspend immediately" (design §4.3, line 254).
   - Fix: bump `epoch` (and/or `generation`) on the fenced runs inside the transaction. Handle the stable digest. Wire a default fence that uses the app's `GrantStore.revoke` and `oneshot.stop`, or document which caller owns this.
3. **Missing monitoring neither freezes reliably nor ever reverts.** The brief says "Missing monitoring freezes expansion and reverts after a full window". The design says `Canary --> Suspended: … missing monitoring`.
   - With no bucket rows (projector down), `bucketSignals` returns `p95Ratio=1`, `tokenRatio=1`, `missing=0` (`rollout.ts:137-139`). The guardrails pass silently, and the stage can advance on ledger data alone.
   - Absent receipts do hold (`rollout.ts:265`). But when completed counts already meet the minimum, the 168 h revert never fires (it needs `countsShort`), so the canary is held forever and never reverted.
   - Fix: treat "no bucket rows for an arm that has completed runs" as missing monitoring (hold). Revert when monitoring has been missing for a full window. Add a test.
4. **`missingCheckDelta` compares absolute counts across arms of unequal size.** See `rollout.ts:139`.
   - At a 5 % stage the stable arm has about 19× the runs. A candidate at 5/100 `CHECK_UNAVAILABLE` against a stable at 10/1900 gives −5, so it passes despite a 10× worse rate.
   - Fix: compare rates (`c.missing/c.runs − s.missing/s.runs > 0`), or normalise by arm size.
5. **The p95/token metrics are not a faithful same-window comparison.** See `rollout.ts:96-139`.
   - **(a) p95 is quantised to bins.** The bins are `TOKEN_EDGES` at 1k/4k/16k/64k plus 128k, so they are 2–4× apart. `p95Ratio` is either 1 or ≥ 2. Any edge crossing holds, and anything up to 4× inside a bin is invisible. The 1.1 gate is not evaluable at this granularity. This part is **plan-mandated** by the bucket design; flag it to the owner.
   - **(b) Origins are mixed.** The query does not filter `origin`. Stable-arm `eval`/`sweep` buckets (the catalog sweep runs the stable release, design line 539) are mixed with user traffic, so the comparison is not "contemporaneous stable".
   - **(c) The window is a whole day.** Day granularity pulls in runs from before the stage. This is documented and acceptable as an approximation, but should be noted in the decision log.
   - Fix (b) now: filter `origin IN ('user','synthetic_traffic')`. Raise (a) as an open point. A finer histogram, or "p95 bin index increased → hold" stated explicitly as the rule, would do.
6. **Raw assignments of the stable arm are kept indefinitely (retention: raw 7 d).** See `retention.ts:41-43`.
   - The keep rule covers every assignment whose digest is the live `stable_digest`. A release that stays stable for months keeps all its raw assignments.
   - Carried note 3 asked for "ledger reads only the needed window".
   - Fix: keep only rows with `assigned_at >= d.stage_started_at` for cells with `candidate_digest IS NOT NULL`, for both arms.
7. **The emergency switch still lets a writer run.** The design (line 539) says "no adaptive assignments, no studies, **no writers**".
   - `startRollout`/`tick` keep running while `settings.achlEnabled=false` or `emergency_off` is set (`rollout.ts:230`, `main.ts`). They can still advance a stage or promote to stable on data already in the window.
   - Fix: skip `tick` (or allow reverts only) while disabled.
8. **With `ACHL_ENABLED=0` set in the environment, audit is unreadable.** See `main.ts:167-169` and `main.ts:130`.
   - With the env var off, `achlDb` is never opened, so the admin router is not mounted. `GET /api/achl/admin/audit` falls through to the user router or a 404.
   - The brief: "`ACHL_ENABLED=0` … receipts and audit stay readable". Only the runtime switch keeps them readable.
   - Fix: when the DB file exists, open it and mount the read-only admin routes (audit, cells, releases) with the env var off. Otherwise the owner must confirm that the runtime switch alone is the emergency switch.
9. **No path takes an R0/R1 `eligible` release to canary.**
   - `internal-api.ts:640-641` leaves eligible releases at `candidate` ("canary-ready").
   - The approve route accepts only `review` (`admin.ts:157`), and `tick` only acts on an existing `candidate_digest`.
   - The design's `Evaluating --> Canary: R0 or R1, L0–L2 pass, D-5 allows` therefore never happens.
   - Confirm ownership. If no later task owns it, Task 13 must admit eligible candidates through `admitCandidate` and `casDeployment`, or let approve accept `candidate`. If a later task owns it, downgrade this to an open point.

### Minor

- `roleOf` uses `v in RANK` (`admin.ts:57`). `toString` and `__proto__` pass the check. The result is still a deny, but use `Object.hasOwn`.
- The approve route returns 404 or 422 before the RBAC gate (`admin.ts:145-151`), so a viewer can probe whether a digest exists. Gate first.
- Rollback sets `prev → stable` before the CAS (`admin.ts:203-208`). On a CAS miss it leaves two `stable` releases. Approve and `promote()` also write the status and the deployment outside one transaction. Wrap each in `tx`, with the CAS first.
- `applySafety` and `revertDeployments` bump the revision unconditionally rather than through `casDeployment`. This is defensible for an emergency path because it always wins and invalidates in-flight CAS. Note it in a comment or decision.
- Admin fixtures use a different digest formula from the seed. `admin.ts:248` hashes the whole task JSON; `fixtures.ts:229` hashes the canonical `{prompt, inputs, checkTemplate, requiredChecks}`.
- `setFixtureStatus` does not require `draft` before approve, so a revoked fixture can be re-approved without the draft step.
- `checkTemplate` is stored unvalidated.
- `rolloutStats.tickErrors` is never exposed or logged (`rollout.ts:295`), so a tick that keeps failing is silent.
- `feedback_down_high` leaves out the spec's "while the checker passes" condition (author's call, documented).
- Test gaps:
  - The "concurrent promote" test exercises only the `casDeployment` primitive, not tick vs admin.
  - No tests for stable rollback, missing-bucket monitoring, or the fixtures, roles, budget and file-release routes (including the `FILE_RELEASED` audit).
- RED was captured only at import level (process).

### Points checked and found fine

- 3 pp boundary with epsilon, the 168 h order and the stage minimums per profile are exact.
- `checkLedger` keeps cancelled and failed runs in the denominator.
- A rejected digest cannot re-enter: `achl_release` INSERT has no upsert. `admitCandidate` also refuses it, though nothing in production calls it yet.
- Stale revision gives 409.
- Every admin route has a role gate behind the operator-token middleware (`main.ts:110-122`).
- AR-1: audit rows carry enums, digests and IDs only.
- File release is audited with the file ID.
- Emergency: `cancelHolder`, live studies set to `failed`, `/api/achl/runs` 503, learner API 503, flag persisted across restart.
- `"database is not open"` unhandled error: **not from this diff.** `startRollout` wraps `tick` in try/catch, so an error after close would be swallowed and never unhandled. `stopRollout()` runs before `achlDb.close()`. Admin handlers are synchronous, so a throw goes to Express's error handler. The source is elsewhere, probably the pre-existing async oneshot/grant-usage paths in `tests/agent.test.ts`.

## Code quality: Changes required

Fix Important items 1–8. Get a decision on item 9 and on 5(a).
