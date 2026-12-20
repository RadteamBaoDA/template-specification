### Task 11: Projector, buckets, triggers, budget and retention

**Files:**
- Create: `app/achl/projector.ts`, `app/achl/triggers.ts`, `app/achl/budget.ts`, `app/achl/retention.ts`, `tests/achl/triggers.test.ts`, `tests/achl/projector.test.ts`

**Interfaces:**
- `projector.ts`:
  - `drain(db, limit = 200): number`. In one transaction per outbox row, it upserts `achl_bucket(scope, cell, release, cohort, origin, day, code, outcome)` and marks the row processed. It is idempotent.
  - Histograms use fixed edges, the builder's call.
  - Only quality codes (from `CHECK_CODES`) count as failures. `CAPACITY`, `INVALID_TOOL`, `TIMEOUT`, `POLICY_DENIED`, `PROVIDER_ERROR`, `CHECK_UNAVAILABLE` and `UNKNOWN` go to `excluded`.
- `triggers.ts`:
  - `THRESHOLDS = {production: {days: 7, eligible: 100, failures: 10}, local: {days: 7, eligible: 10, failures: 3}}`. The rate rule is 5 % in both profiles (`failures*20 ≥ eligible`).
  - `findTriggers(db, profile, nowMs): Trigger[]`, with `Trigger = {studyKey; scope; cell; cellRef; parent; code; window; fixtureRev; eligible; failures; excluded}`.
    - Per (scope, cell, code), it sums buckets with `1 ≤ daysAgo ≤ 7`.
    - It qualifies if `eligible ≥ e && failures ≥ f && failures*20 ≥ eligible`.
    - Ranking is by failures descending, then code ascending. Scopes are never pooled.
    - `studyKey = scope:cell:parent:code:window:fixtureRev`.
    - `cellRef` is opaque (an HMAC of the cell with a server secret).
    - Cells with no approved fixture for the code are flagged `needs_fixture` and not returned.
  - `admitStudy(db, t: Trigger, {inCanary, activeStudy}): {admitted: true; studyId} | {admitted: false; disposition: "suppressed"|"denied"|"no_study"; reason}`.
    - Reasons: `CELL_IN_CANARY`, `ACTIVE_STUDY_EXISTS`, `NO_BUDGET_NO_PAID_WORK`, `INVALID_BUDGET_VALUES`, `BUDGET_EXCEEDED`, `BELOW_SCOPED_THRESHOLD`.
    - There is one live study per cell (unique index).
- `budget.ts`:
  - `setBudget(db, scope, limitUsd)`.
  - `charge(db, studyId, kind: "solver"|"editor"|"teacher"|"judge", usd: number | null)`. A null cost is recorded as `unknown`. A study with any unknown charge cannot start new paid work.
  - `remaining(db, studyId): number | null`.
  - `GrantStore.onUsage` is wired to `charge` with prices from `achl_route`.
- `retention.ts`:
  - `RETENTION_DAYS = {raw: 7, aggregate: 30, decisionAudit: 90}`.
  - `enforce(db, nowMs)`.
  - `erase(db, studyId | fixtureId)`. Explicit erasure invalidates lineage: dependent releases are suspended. Normal expiry keeps qualified evidence.

- [ ] **Step 1: Write the failing tests**, one per study scenario:
  - `99 eligible no study`, `100 eligible 9 failures no study`, `4.9 % no study`.
  - `day 0 excluded`, `expired bucket excluded`.
  - `200/10 exactly 5 % admitted`.
  - `ranking by count then code`, `two tenants never pooled`.
  - `canary blocks`, `active study blocks`, `missing budget denied`, `over budget denied`.
  - `retention and erasure`.
  - `projector replay is idempotent`.
  - `infra codes excluded from denominator`.
  - `bucket has no free text`: all TEXT columns match `^[A-Z0-9_:.\-]*$` or are opaque IDs.
- [ ] **Step 2: Run** `npx vitest run tests/achl/triggers.test.ts tests/achl/projector.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** The projector runs on a 5 s timer, plus an immediate wake after each receipt.
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): projector, scoped triggers, study budget and retention`.

