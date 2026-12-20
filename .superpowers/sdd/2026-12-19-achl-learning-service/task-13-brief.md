### Task 13: Canary rollout, rollback, emergency switch and admin API

**Files:**
- Create: `app/achl/rollout.ts`, `app/achl/admin.ts`, `tests/achl/rollout.test.ts`

**Interfaces:**
- `rollout.ts`:
  - `STAGES = [5, 20, 50, 100]`.
  - `STAGE_MIN = {production: {hours: 24, runs: 100}, local: {hours: 1/6, runs: 10}}`.
  - `evaluateStage(live: {hoursAtStage; completedCandidate; completedStable; stableRate; candidateRate; p95Ratio; tokenRatio; missingCheckDelta}, profile): {disposition: "reverted"|"hold"|"stage_advance_eligible"; reason}`. It checks in this order:
    1. `stableRate − candidateRate > 0.03 + 1e-9` → reverted, `QUALITY_DECLINE_GT_3PP`.
    2. `hoursAtStage ≥ 168` with either count short → reverted, `STAGE_HOLD_TIMEOUT_7D`.
    3. Ratios > 1.1 or `missingCheckDelta > 0` → hold, `RESOURCE_OR_MISSING_GUARDRAIL`.
    4. A short stage → hold, `INSUFFICIENT_STAGE_DATA`.
    5. Otherwise advance.
  - `checkLedger(l: {assigned; verified; cancelled; failed; absent}): {ok; observedRate: "v/a"; frozen}`. Cancelled and failed runs stay in the denominator. A sum mismatch is rejected.
  - `applySafety(db, cell, s: {scopeRevoked?; isolationViolation?; emergencyRollbackRequested?; pendingPromotion?}): Disposition`. An isolation violation suspends, reverts and revokes grants, immediately fencing active attempts. Emergency rollback needs no queue and no cache.
  - `tick(db, nowMs)`. Every 60 s it computes the live metrics per canary cell from buckets of the same window vs the contemporaneous stable, then advances, holds or reverts through `casDeployment`. Missing monitoring freezes expansion and reverts after a full window.
  - `admitCandidate(db, digest): boolean`. A rejected digest never re-enters automatically.
- `admin.ts`, mounted at `/api/achl/admin`:
  - `authorize(role, action, expectedRevision, liveRevision): {ok: true} | {ok: false; reason: "RBAC_DENIED" | "STALE_UI_CONFLICT"; conflict: boolean}`.
  - `ROLE_ACTIONS = {view: ["viewer","operator","approver"], pause: ["operator","approver"], approve: ["approver"], rollback: ["operator","approver"]}`. In the sample the operator token maps to role `approver`, and the role header `x-achl-role` can only lower it, for testing.
  - Routes:
    - `GET /cells` → deployment, active profile, stage, rates, flags `needs_fixture` and `feedback_down_high`.
    - `GET /releases/:digest`.
    - `POST /releases/:digest/approve {expectedRevision}`.
    - `POST /cells/:cell/pause|rollback {expectedRevision}`. A stale revision gets 409 `stale_revision`.
    - `GET/POST /fixtures`. An operator-added fixture starts as `draft`; `POST /fixtures/:id/approve|revoke`.
    - `PUT /roles/:role {providerId}`, `PUT /budget {limitUsd}`.
    - `POST /files/:id/release`, audited.
    - `GET /audit?limit=`.
  - `ACHL_ENABLED=0` makes `/api/achl/runs` return 503 and stops studies. It calls `learningSlot.cancelHolder()`, while receipts and audit stay readable.

- [ ] **Step 1: Write the failing tests**:
  - `exactly 3pp no revert`, `over 3pp revert`, `p95 over 110 % holds`, `insufficient stage holds`, `7 d revert`, `stage advance satisfied`.
  - `ledger 90/100 exact denominator`, `isolation violation fences immediately`, `emergency rollback no queue no cache`, `rejected digest no re-entry`.
  - `concurrent promote: one wins`.
  - `rbac viewer cannot approve`, `stale UI revision → 409`.
  - `emergency switch frees learning slot`.
- [ ] **Step 2: Run** `npx vitest run tests/achl/rollout.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): canary gates, rollback, emergency switch and admin API`.

