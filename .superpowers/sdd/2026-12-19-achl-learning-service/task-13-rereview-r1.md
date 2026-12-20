### Finding Verdicts (ADDRESSED | NOT ADDRESSED, file:line) — items 1-10 and A/B/C

1. **I1 + A/C — ADDRESSED.**
   - `revokeItem` now suspends `retired` releases (`app/achl/releases.ts:405`, `SUSPENDABLE`). `suspended → retired` is removed (`releases.ts:357`).
   - New `restorable()` (`releases.ts:384-399`) requires: status retired, every item present and not revoked/suspended, study and evaluation rows present, no suspended ancestor.
   - Every `retired → stable` caller checks it first:
     - admin rollback returns 409 `release_not_restorable` (`admin.ts:222`);
     - `revertDeployments` calls `setReleaseStatus` (audited) or sets stable to null (`rollout.ts:412-418`);
     - the new `applySafety` stable path (`rollout.ts:227`).
   - Tests: `tests/achl/rollout.test.ts:460-531`.
2. **I2 — ADDRESSED.**
   - `fenceRuns` bumps `epoch` in the same transaction (`rollout.ts:200-204`), so `commitReceipt` returns STALE_EPOCH (`receipt.ts:244`). Test: `rollout.test.ts:540-553`.
   - A violating stable (no candidate, or named by `s.digest`) is suspended and falls back to a restorable previous release or to null (`rollout.ts:219-238`).
   - Production caller: `POST /cells/:cell/safety` (`admin.ts:241-249`). It is approver-only (`emergency`), the gate comes before the 404/422, and the signal is an enum (AR-1 clean).
   - The default fence is wired in `main.ts` (grant revoke plus `oneshot.stop(id,"killed")`).
   - Caveat: a run with no `achl_run` row cannot be fenced in the DB. This is acceptable: `recordAssignment` has one caller, `oneshot.ts:747`, and it inserts the `achl_run` row in the same transaction. Such a run cannot arise today.
3. **I3 — ADDRESSED.** `monitoringMissing` holds with `MONITORING_MISSING` and reverts with `MONITORING_MISSING_7D` at 168 h (`rollout.ts:41-43`, `rollout.ts:148`). Tests: `rollout.test.ts:596-614`.
4. **I4 — ADDRESSED.** The check compares rates per arm, with epsilon (`rollout.ts:145-147`). Tests at a 5 % split: `rollout.test.ts:616-637`.
5. **I5 — ADDRESSED.**
   - (b) The bucket query filters `origin IN ('user','synthetic_traffic')` (`rollout.ts:117`). Test: `rollout.test.ts:639-649`.
   - (a) `tokenRatio` was already a mean from sums, so it is unchanged. p95 stays on bins; the code comment says so and the owner open point is recorded.
   - (c) The day window is documented (`rollout.ts:105-110`).
6. **I6 — ADDRESSED.** Raw assignments are kept only for a live candidate, and only rows with `assigned_at >= stage_started_at` (`retention.ts:41-46`). Test: `rollout.test.ts:653-670`.
7. **I7 + B — ADDRESSED.**
   - `tick` returns early while `emergency_off` is set (`rollout.ts:311`).
   - The emergency route calls `grants.revokeAchl()` (`admin.ts:124`, `proxy.ts:153-156`), which leaves legacy grants alone.
   - `cancelHolder` → the `onCancel` handler stops the OneShot slot run (`oneshot.ts:203-205`).
   - `achlPolicy` reads `settings.achlEnabled` on every call (`routes-policy.ts:116-117`, wired at `main.ts:229`).
   - Tests: `rollout.test.ts:674-709`.
8. **I8 — ADDRESSED.**
   - `hasAchlSchema` is a read-only probe (`db.ts:205-216`).
   - With the env flag off, the existing DB is opened and the admin router is mounted with `readOnly` (non-GET returns 503, `admin.ts:97-102`).
   - Seed, rollout, oneshot and learner API start only when `envEnabled` (`main.ts:173`). `/api/achl/runs` returns 503 (`routes.ts:56`).
   - Real `startServers` test: `rollout.test.ts:723-734`.
9. **I9 — ADDRESSED as ruled, with a new Important issue (see below).** `admitCandidates` (`rollout.ts:275-296`) moves R0/R1 `candidate` releases into the 5 % stage. It uses CAS plus `CANARY_ADMITTED` in one transaction, allows one canary per cell, skips GENERAL, and leaves R2 alone. Tests: `rollout.test.ts:738-771`.
10. **Minors — ADDRESSED.**
    - The RBAC gate now comes first in approve, pause and rollback (`admin.ts:158`, `admin.ts:187`, `admin.ts:203`), and in the new safety route.
    - `roleOf` uses `Object.hasOwn` (`admin.ts:61`).
    - Approve, rollback and promote each run in one transaction with the CAS first (`admin.ts:174-178`, `admin.ts:225-231`, `rollout.ts:260-269`).
    - Route tests cover: stable rollback, two approvals at one revision through the route (`rollout.test.ts:792`), and fixtures, roles, budget and file release including the `FILE_RELEASED` audit (`rollout.test.ts:812`).

- **A — ADDRESSED** (see 1: `admin.ts:222`, `releases.ts:384`, `releases.ts:405`).
- **B — ADDRESSED** (see 7).
- **C — ADDRESSED.** `revertDeployments` (`rollout.ts:412-418`) checks `restorable`, then calls `setReleaseStatus` (audited `ERASE_FALLBACK_RESTORED`) or sets stable to null. The deployment change is audited (`rollout.ts:423`).

**Nestable `tx` (`db.ts:186-203`): no regression.**
- Before this change, a nested `tx` threw at `BEGIN IMMEDIATE`. So no earlier caller nested and relied on that.
- The existing callers still open their own outermost transaction and keep their commit boundaries:
  - receipt commit fence (`receipt.ts:218`), plus the post-commit `try { tx(processOutbox) } catch` outside it (`receipt.ts:362-367`). Its only caller, `oneshot.ts:867`, is not inside a transaction;
  - projector `drain`, with a per-row transaction, catch and `PROJECTION_FAILED_GAP` (`projector.ts:111-136`). It is reached only from `startProjector`;
  - internal-api decision transaction (`internal-api.ts:725`). Its catch sits outside the transaction, and `createRelease` has no transaction of its own;
  - `seedBaselineReleases`, `createRelease` and `casDeployment`, which are not nested.
- The new nested sites never catch an inner throw and go on. The sites are: admin approve and rollback, `promote`, `admitCandidates`, the `applySafety` stable path, and `revertDeployments` inside `erase`. An inner throw rolls back the whole outer transaction.
- `finally` clears the flag on every path. `store.ts` uses a separate connection object, so the WeakSet does not affect it.

### New Breakage in the Fix Diff (severity + file:line, or None)

1. **Important — `admitCandidates` auto-admits a release whose parent is no longer the stable release** (`app/achl/rollout.ts:275-296`).
   - The rule: risk class R0/R1 is computed against `release.parent`. Qualification refuses a stale parent (`STALE_PARENT_RELEASE`, `internal-api.ts:681`).
   - What the new admission does: it checks only status and risk class. With one canary per cell, a second eligible release C waits as `candidate`. Once canary B promotes, C (parent A) is admitted against the new stable B, with no approval.
   - Two sources feed this:
     - the window between B becoming eligible and the next tick, during which `startable` sees no canary;
     - any eligible releases that piled up before this fix.
   - Effect: auto-canary of a change whose R0/R1 label does not describe the diff from what is being served, and B's changes are silently reverted if C promotes.
   - The test `rollout.test.ts:751-763` builds exactly this queue.
   - Fix: in `admitCandidates`, skip any release whose `parent !== d.stable_digest`. Optionally move it to `held` with an audited `STALE_PARENT_RELEASE`.
2. **Minor — stale run IDs leak memory** (`rollout.ts:191-198` with `oneshot.ts:214-218`). `activeRuns` returns every assignment without a receipt, including `RELEASE_MOVED` runs, which never get one, and dead runs. With the fence now wired, `oneshot.stop` puts each unknown ID into `stopBeforeStart`, where it stays. Fix: limit `activeRuns` to `achl_run` rows with a live lease, or have the fence ignore IDs that are not active.
3. **Minor — no way to name a violating stable while a canary is live** (`admin.ts:247`). The safety route never passes `digest`. So when a canary is live, an isolation violation by the stable cannot be signalled; the candidate is suspended instead. Fix: accept an optional `digest` in the body, validated against the cell's stable or candidate.
4. **Minor — origin mismatch in `monitoringMissing`** (`rollout.ts:148`, `rollout.ts:336`). It compares ledger completed counts, which cover all origins (`ledgerFor` has no origin filter), with user-origin buckets. An arm whose window holds only eval or sweep runs reads as "monitoring missing" and reverts at 168 h. Edge case.
5. **Minor — thin audit on the safety path** (`rollout.ts:219-238`). The safety route's actions are audited with actor `system`, not `admin`. The stable path also writes no deployment-revision audit row (the candidate path and `revertDeployments` do).

### Out-of-Scope Observations (or None)

- The admin approve route (`admin.ts:157-183`) does not check that the release's parent is the current stable either. This predates the fix; the same fix as New-1 applies.
- `revokeItem` still leaves `held` releases alone (`releases.ts:405`). A held release has a path back through `evaluating` to `canary`.
- `tx` nesting is now silent. If a future caller runs `projector.drain` or `commitReceipt` inside an outer transaction, their per-row catch blocks would keep partial writes. A cheap guard would be an exported `inTx` check that throws in those functions.

### Verdict — **Fix round:** Findings remain open (list)

All 10 items and A/B/C are addressed. One new Important issue in the fix diff needs fixing before sign-off: **New-1**, `admitCandidates` admits releases with a stale parent (`rollout.ts:275-296`). New-2 to New-5 are Minor.
