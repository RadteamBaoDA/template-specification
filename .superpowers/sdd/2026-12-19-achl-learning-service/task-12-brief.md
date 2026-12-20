### Task 12: Internal API and learning slot

**Files:**
- Create: `app/achl/internal-api.ts`, `app/achl/learning-slot.ts`, `tests/achl/internal-api.test.ts`
- Modify: `app/main.ts`. `startServers` listens on `127.0.0.1:settings.learnerPort` only when `achlEnabled && learnerToken`.

**Interfaces:**
- Consumes: `OneShot.runFixture` / `runEditor` (Task 10), `findTriggers` / `admitStudy` / `charge` (Task 11), `createRelease` / `diffReleases` / `classifyRisk` / `finalDecision` (Task 4), `buildPackage` (Task 3), `listFixtures` (Task 2).
- `learning-slot.ts`:
  - `acquire(db, holder: string, leaseMs): boolean` and `release(db, holder)`.
  - `queue<T>(fn): Promise<T>` runs one at a time in FIFO order.
  - `cancelHolder()` is called by the emergency switch.
- `createInternalApi(deps): Express`:
  - Every route requires `Authorization: Bearer <learnerToken>`, compared with `timingSafeEqual`.
  - Every request writes `achl_audit(actor: "learner", action, ids)`.
  - The JSON limit is 8 MB.
  - Routes:
    - `GET /internal/achl/triggers` → `[{studyKey, cellRef, code, fixtureIds}]`.
    - `POST /internal/achl/studies {studyKey}` → `{studyId, family, profile, devFixtureIds, holdoutFixtureIds, parentRelease: {digest, items}, budgetUsd}` or 409/402.
    - `PATCH /internal/achl/studies/:id {status: "reproduced"|"unreproduced"|"failed"|"done", heartbeat?}`.
    - `POST /internal/achl/rollouts {studyId, fixtureId, packageDraft?: {items, manifest}, releaseDigest?}` → `RolloutResult`. It runs on the learning slot with an `eval` grant.
    - `POST /internal/achl/editor-sessions {studyId, mission, contextTarB64}` → `{treeTarB64, text, chargeUsd}`. It runs on the learning slot with an `editor` grant on `roleProvider("editor")`. It returns 412 `editor_role_unset` when no editor role is set.
    - `GET /internal/achl/fixtures?split=dev|holdout&family=…` → metadata. Holdout entries have no `checkTemplate` and no reference snapshot.
    - `POST /internal/achl/evaluations {…pinned identities, verdicts, costs, scoreStatus}`.
    - `POST /internal/achl/candidates {studyId, items, lesson?, evaluationId, evidence: EvidenceDecision, suiteResults}`. The BE computes the diff vs the parent, runs `classifyRisk`, rechecks evidence integrity (parent digest live, policy version, evaluation exists, no failed gate) and applies `finalDecision`. It creates a release with status `canary`-ready (R0/R1 eligible), `review` (R2) or `rejected`/`held`, and returns `{digest, status, riskClass}`.
  - Responses never contain scope, run IDs, receipts or user data.

- [ ] **Step 1: Write the failing tests**:
  - `rejects missing or wrong token`.
  - `holdout fixtures hide expected properties`.
  - `candidate with novel text → R2 review`.
  - `candidate switching approved skill → R1 eligible`.
  - `candidate with scripts/ → rejected R3`.
  - `stale parent → held`.
  - `user run while editor session holds learning slot`: the user `POST /api/achl/runs` returns 202 while the learning slot is held.
  - `no response contains scope or runId` (deep key scan).
  - `listener is loopback only`.
- [ ] **Step 2: Run** `npx vitest run tests/achl/internal-api.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): learner internal API and learning slot`.

