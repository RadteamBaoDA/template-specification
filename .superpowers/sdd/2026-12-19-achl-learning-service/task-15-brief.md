### Task 15: Real contract driver passing the Rust suites

**Files:**
- Create:
  - `scripts/achl-contract-driver.mjs`
  - `app/achl/contract/lifecycle.ts`, `app/achl/contract/study.ts`, `app/achl/contract/qualification.ts`, `app/achl/contract/rollout.ts`, `app/achl/contract/routes.ts`, `app/achl/contract/index.ts`
  - `learner/achl_learner/contract_driver.py`, `learner/achl_learner/study_arms.py`
  - `tests/achl/contract.test.ts`

**Interfaces:**
- `scripts/achl-contract-driver.mjs`:
  - It is a regular file run by `node`. It reads every stdin line, then writes one reply line per request and exits 0.
  - It starts `tsx` through `import { register } from "tsx/esm/api"` and then imports `../app/achl/contract/index.ts`, so no build step is needed.
  - It uses a fresh `openAchlDb(":memory:")` per case.
  - `DRIVER_REVISION = "achlsvc-0.3.0"`.
  - It spawns Python once per batch with `py -3.12` (Windows) or `python3`, `-m achl_learner.contract_driver`, and env `{PATH, SYSTEMROOT, PYTHONPATH: <sample-code>/learner, PYTHONIOENCODING: "utf-8"}`. That process carries every `qualification_case` and every admitted `study_case` that has learner fields.
  - The route registry is `profiles`, `editorVersion` and `judgeVersion` from `../../rust-lightweight-agent/benchmarks/achl/route-cases.json`, resolved from the driver's own path. Only those top-level keys are read, never `cases`.
  - Every reply has `{schema: 1, caseId, driverRevision, reasonCodes: [non-empty], …}`. A malformed line gets `MALFORMED_JSONL`.
- Per-operation adapters. They translate field names and stage scenarios on the real modules; none reads `expected`.
  - `lifecycle_case`:
    - Build a `Lease` and `EventLedger` from `input.lease` and `input.events`.
    - Stage the scenario flags as real module calls:
      - `alreadyCommitted` → commit, then replay.
      - `projectionExpired` → `expireProjections`.
      - `crashAfterCommit && durableReceiptExists` → commit without the wake, then `rescanCommitted`.
      - `wakeupDropped && outboxPending` → `sweepOutbox`.
      - `killBeforeFinalUpload` → `killedBeforeUpload`.
      - `unprocessedAfterExpiry` → expire, then commit.
    - The reply is `ReceiptResult` plus `rescanRecovered`, `sweeperRecovered`, `deletionReconciled` (from `deletionConfirmed`), `grantRevoked: true`, `capacityReservedUntilAbsence: true`, `stateArchived: false`, `userCompletionBlocked: false` and `doubleCount` (receipt count > 1 for the run).
    - The run teardown in `oneshot` guarantees the last four fields. The adapter reads them from a teardown record written by `OneShot.finalizeForContract(lease)`. Add that method in this task as a thin wrapper over the real teardown, with a fake sandbox.
  - `study_case`:
    - `retentionCheck` → `retention.ts`.
    - Otherwise:
      - Seed buckets per tenant as scopes from `tenants[].buckets` (code from the bucket, else `input.code`; cancelled and infraFailed as excluded).
      - Set the budget from `budget` and charges.
      - Mark canary and active study state.
      - Run `findTriggers` + `admitStudy`.
    - If the study is admitted and the case has `reproduction`, `editAttempts` or `workbookCounterexample`, hand off to Python `study_arms.run(input)`:
      - `armOrder = ["visible_vs_deferred","single_workflow","repair_arm","recursive_k1"]`.
      - Reproduction stop: `BASELINE_DID_NOT_REPRODUCE`.
      - Invalid-edit retry: at most 1.
      - The k=2 budget includes `["editor","judge","teacher"]`.
      - The counterexample: a blind-sum candidate passes only if it claims no duplicate or derived sheet, misses no source sheet, and its total equals the sum of the non-derived amounts.
    - Merge the replies.
  - `qualification_case`:
    - Python `decide_evidence` (with `paired_bootstrap` for `internal.L2Bootstrap`), then TS `classifyRisk(effectiveDiff)`, then `finalDecision`.
    - The reply adds `evaluationId` and `policyVersion`.
  - `rollout_case`:
    - Seed a deployment from `liveState`.
    - Apply the present inputs through `admitCandidate`, `applySafety`, `resolveRelease` (from `resolutionContext`), `renderUserResult(userResult)`, `authorize(rbac)`, `casDeployment` per promotion, `cohortBucket` with a recheck of the live revision, monitoring, `checkLedger` and `evaluateStage`, in that order. The first terminal disposition wins.
    - `renderUserResult` is the UI-02 view model exported from `routes.ts`: `{userStatus, findingsCount, hasLimitations, claimsLegalValidity: false}`.
    - `stagesPct: [5,20,50,100]`. `rawUserContentExposed` is always false. `privilegesSeparated` comes from `ROLE_ACTIONS`.
  - `qualify_cell` / `negative_route`:
    - `qualifyCell` with a `StaticProbe` (`live: false`) or `judgeRoute(fault)`.
    - The adapter echoes `solverVersion`, `editorVersion` and `judgeVersion` from the registry.

- [ ] **Step 1: Write the failing test** `tests/achl/contract.test.ts`. It spawns the driver like `contract-driver-lib.mjs` does (scrubbed env, 15 s), feeds every case from the five case files, and asserts the reply count and `driverRevision`.
- [ ] **Step 2: Run** `npx vitest run tests/achl/contract.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement** the adapters and `contract_driver.py` (stdlib; it imports only `qualify` and `study_arms`).
- [ ] **Step 4: Run the Rust contract suites** from `rust-lightweight-agent/`, read-only, with no file changes there:

  ```powershell
  $env:ACHL_CONTRACT_DRIVER = (Resolve-Path ..\sample-code\scripts\achl-contract-driver.mjs)
  $env:ACHL_REQUIRE_REAL_DRIVER = "1"; $env:ACHL_EXPECTED_DRIVER_REVISION = "achlsvc-0.3.0"
  node --test benchmarks/achl/study.test.mjs benchmarks/achl/qualification.test.mjs benchmarks/achl/rollout.test.mjs benchmarks/achl/routes.test.mjs benchmarks/achl/checks.test.mjs
  cargo test --locked --test achl_lifecycle
  ```

  Expected: every Node test passes, and `achl_lifecycle` passes 16 of 16. The route suite reports 0 `live-qualified`, because no live probe exists here. If a case fails, fix the owning module, not the adapter ([D] §10).
- [ ] **Step 5: Record** the counts and the command in `docs/achl-ac-map.md` (created in Task 18; for now, a stub with this section).
- [ ] **Step 6: Commit** `feat(achl): real contract driver backed by BE and learner modules`.

