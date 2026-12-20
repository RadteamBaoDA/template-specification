# Task 15 review: real contract driver (a171fa2..74bde0e, branch achl/t15)

Reviewer: Opus 5.5 (read-only). Sources: brief, implementer report, diff package, the code at `achl-t15/sample-code`, the contract under `rust-lightweight-agent/benchmarks/achl/` and `tests/achl_lifecycle.rs`, spec §10/§12.

## What I ran

- From `rust-lightweight-agent/`, with `ACHL_CONTRACT_DRIVER=<abs>\sample-code\scripts\achl-contract-driver.mjs`, `ACHL_REQUIRE_REAL_DRIVER=1` and `ACHL_EXPECTED_DRIVER_REVISION=achlsvc-0.3.0`: `node --test` on study, qualification, rollout, routes and checks gave **20/20 pass** (2+3+2+3+10) in about 1.9 s.
- `cargo test --locked --test achl_lifecycle` from the implementer's scratch archive of `3beae1f~1`, against the achl-t15 driver: **2/2 pass** (`lifecycle_contract`, `naive_lifecycle_driver_is_rejected`). I first checked `tests/achl_lifecycle.rs`, `tests/fixtures/achl/` and `benchmarks/achl/` with `diff` and `git diff 3beae1f~1 HEAD`. All are byte-identical to HEAD.
- I did not re-run full vitest or pytest.

## Spec / brief compliance

| Requirement | Status |
|---|---|
| Files at the brief's paths: driver .mjs, `app/achl/contract/{index,lifecycle,study,qualification,rollout,routes}.ts`, `contract_driver.py`, `study_arms.py`, `tests/achl/contract.test.ts`. Extra shared helper `stage.ts`. | ✅ |
| Driver: tsx `register()` then imports `../app/achl/contract/index.ts`; reads all of stdin, one reply per line, exit 0 | ✅ |
| Fresh `openAchlDb(":memory:")` per case | ✅ (`index.ts` `stage()`) |
| `DRIVER_REVISION = "achlsvc-0.3.0"`, no `mock-` prefix | ✅ |
| One Python process per batch: `py -3.12` / `python3`, `-m achl_learner.contract_driver`, env `{PATH, SYSTEMROOT, PYTHONPATH, PYTHONIOENCODING}`, stderr ignored | ✅ |
| Registry reads only `profiles`, `editorVersion`, `judgeVersion`, path derived from the driver's own location | ✅ |
| Reply envelope `{schema:1, caseId, driverRevision, reasonCodes:[non-empty]}`; `MALFORMED_JSONL`; no error text (AR-1) | ✅ |
| Adapters never read `expected` | ✅ (requests carry no `expected`; nothing in `contract/` references it) |
| lifecycle: Lease + EventLedger, six scenario flags staged as real module calls in the brief's mapping, `doubleCount`, teardown record from `OneShot.finalizeForContract` | ✅ (see M1 on the record's strength) |
| study: retention via `retention.ts`; buckets per tenant, mapped to scopes in the driver only; budget and charges via `budget.ts`; canary and active-study state; `findTriggers` + `admitStudy`; Python hand-off only for admitted cases with learner fields | ✅ |
| `study_arms.run(input)` contract: arm order, `BASELINE_DID_NOT_REPRODUCE`, ≤1 edit retry, k=2 charges editor/judge/teacher, blind-sum rule | ✅ (see M2) |
| Worker hook renamed `study_arms.run_arm`, looked up with `getattr` and skipped when absent; no live drafting | ✅ (`worker.py:121`, `test_worker.py` updated) |
| qualification: Python `decide_evidence` (bootstrap inside), then TS `classifyRisk`, then `finalDecision`; adds `evaluationId` and `policyVersion` | ✅ (see I2 on the evidence hand-off) |
| rollout: operations applied in the brief's order; `renderUserResult` from `routes.ts`; `stagesPct` from `STAGES`; `rawUserContentExposed:false`; `privilegesSeparated` from `ROLE_ACTIONS` | ✅ order / ❌ RBAC conflict decided in the adapter (I1) |
| routes: `qualifyCell` with `StaticProbe` (`live:false`) or `judgeRoute(fault)`; versions echoed from the registry; 0 `live-qualified` | ✅ |
| Single app scope SEED_SCOPE "local"; `tenants[]` do not leak into app code | ✅ (no "tenant" anywhere in `app/` outside `contract/`; `RELEASE_SCOPE = SEED_SCOPE`) |
| TS EvidenceDecision matches Python `decide_evidence` on parity | ❌ not enforced on the contract path (I2) |
| GENERAL_CELL root release riskClass: recomputed, or non-admin general roots refused before `finalDecision` | ✅ N/A. A general release appears only in rollout `resolveContext`. The adapter stages it there with raw SQL, it is never resolved (the cell stable wins), and it never reaches `finalDecision`. No app path is added. |
| Module fixes go in the owning module | ✅ `finalDecision` / ❌ RBAC (I1) |
| No edits under `rust-lightweight-agent/` or `harness2/` | ✅ (none in the diff stat) |
| AR-1 in the driver: no prompt text, file contents or error strings in replies, persisted rows or audit | ✅ |
| Step 4 counts recorded in `docs/achl-ac-map.md` stub | ✅ (see M5: the cargo caveat is missing) |
| Step 1 test: spawned like `contract-driver-lib.mjs` (scrubbed env, 15 s), all five files, count and revision | ✅ (see I3) |

## Adjudication of the implementer's concerns

1. **Rust lib compile break at 3beae1f.** The evidence is **sufficient** for this task's ACHL contract. `tests/achl_lifecycle.rs` imports only `std` and `serde_json` and never touches crate code; it only spawns the driver. The test file and `tests/fixtures/achl/lifecycle.json` are byte-identical between `3beae1f~1` and HEAD. So the library only has to compile, and its contents do not affect the verdict. I reproduced 2/2 against the achl-t15 driver. The owner still has to fix `src/adaptive.rs:189` before the §12 gate can run in-tree. That is an owner open point, not a Task 15 defect, but it must be written down (M5).
2. **`finalDecision` evidenceSource "none".** It is **correct and needed**. `qualification.test.mjs:180-181` checks a cross-field invariant on every case: a decision of `reject` or `hold` must carry `evidenceSource === "none"`. Python `decide_evidence` already returns `"none"` on every hold or reject it produces. The only gap was the BE overrides on eligible evidence. The driving cases are **`q-transitive-exec-r3-ac23`** (R3 reject over eligible `official_and_internal` evidence) and **`q-unknown-diff-hold`** (UNKNOWN hold over eligible evidence). The `policyValid === false` and non-eligible branches were already `"none"`, so the fix there is a harmless restatement. `review` (R2) correctly keeps the evidence source. The fix has no unit test (I3).
3. **`OneShot.finalizeForContract`.** It **is a thin wrapper and adds no production bypass**. It issues a grant, then calls the real `halt` (which revokes the grant), the real `cleanup` inside the real `serial` learning-slot wrapper, and the real `release`. It grants no capability and skips no check. Nothing in `app/` calls it, and no route exposes it. It does not call `confirmCleanup` on failure, unlike the eval and editor teardown, and three of its four guarantees cannot come out false (M1).

## Findings

### Critical

None.

### Important

**I1. The RBAC "denied and conflict" decision is made in the adapter, not in `admin.ts`.** `app/achl/contract/rollout.ts:118`
`authorize()` reports the role failure first, with `conflict: false` (`admin.ts:47`). The contract needs both facts for `ro-rbac-role-separation-and-stale-ui`: `denied_and_conflict` and `conflict: true`. The adapter gets the stale flag by re-calling `authorize("approver", …)` and then combines the two results itself. That is the module-gap workaround that spec §10 forbids ("Any field the modules cannot represent is a design bug to fix in the module, not in the driver"). If `authorize` stopped checking revisions after a role failure, nothing would notice.
*Fix:* in `admin.ts` `authorize`, keep `reason: "RBAC_DENIED"` but set `conflict` to the revision staleness: `conflict: expectedRevision !== undefined && liveRevision !== undefined && expectedRevision !== liveRevision`. The `gate()` at `admin.ts:105` keys only on `reason`, so HTTP behaviour does not change. The adapter then uses `authz.conflict` and drops the approver probe. Add one unit test for viewer + stale revision: `RBAC_DENIED`, `conflict: true`.

**I2. Learner evidence reaches `finalDecision` unchecked, so TS/Python parity is not enforced.** `app/achl/contract/qualification.ts:10-12`
Production never trusts the learner's evidence directly. `internal-api.ts:620` `parseEvidence` checks the decision enum, `SOURCES`, the `LEARNER_REASONS` whitelist and the optional boolean keys, and strips extra keys. This is the "BE … rechecks integrity" step of §10. The adapter casts the raw Python dict (`ev as EvidenceDecision`) and spreads any extra keys into the reply. Suppose `qualify.py` emits a reason code or source that the BE does not know, or the BE whitelist drifts from `decide_evidence`. Production answers 400 `invalid_evidence`, but the contract stays green. That is exactly the parity constraint this task carries.
*Fix:* move `parseEvidence` (with `LEARNER_REASONS`, `SOURCES`, `knownReason`) to module scope and export it, from `internal-api.ts` or `releases.ts`. Call it in the qualification adapter, and on a throw fail closed to the existing `hold`/`none`/`EVIDENCE_UNAVAILABLE` fallback (or `EVIDENCE_INVALID`). All 20 cases should still pass. If one does not, that is a real parity bug to fix in the owning module.

**I3. Nothing in the repo's own suite guards this task's module change or the contract values.** `tests/achl/releases.test.ts:446,457` and `tests/achl/contract.test.ts:47-59`
The only module fix, `finalDecision` forcing `evidenceSource:"none"`, has no unit test. The existing R3 and UNKNOWN tests do not assert `evidenceSource`. `contract.test.ts` checks only reply count, revision and that `reasonCodes` is non-empty. So `npm test` stays green if any module regresses against the contract. The real validators run only by hand from `rust-lightweight-agent/`.
*Fix:* (a) add `expect(out.evidenceSource).toBe("none")` to the R3 and UNKNOWN cases at `releases.test.ts:446/457`. (b) Add one vitest case that spawns `node --test` with `cwd` set to the five `benchmarks/achl/*.test.mjs` files. Set `ACHL_CONTRACT_DRIVER` to the absolute driver path, `ACHL_REQUIRE_REAL_DRIVER=1` and `ACHL_EXPECTED_DRIVER_REVISION=achlsvc-0.3.0`, and assert exit 0. The run is read-only and takes about 2 s. That makes the §12 contract gate part of `npm test`.

### Minor

**M1. Three of the four teardown guarantees cannot come out false.** `app/achl/oneshot.ts:251,255,261`
- `capacityReservedUntilAbsence` is sampled inside `serial()`, which holds `learning_slot` by construction, so it is always true. It says nothing about the slot after a failed cleanup.
- `stateArchived` queries `snapshot_digests`, which nothing on this path writes, so it is always false.
- `userCompletionBlocked` is the literal `false`.
- Only `grantRevoked` is measured.

`finalizeForContract` also skips `confirmCleanup` on failure, unlike `runEval` and `runEditor`. Every lifecycle case has `deletionConfirmed: true`, so the failure path is never exercised. The brief allows this, but the record is weaker than its doc comment says.
*Fix:* call `confirmCleanup` when `!cleaned.ok`, as the real teardowns do, with `retryMs` injected small in the driver. Sample the slot after `cleanup` returns not-ok. Add a ponytail note that `stateArchived`/`userCompletionBlocked` are structural (there is no archive writer, and cleanup runs after delivery).

**M2. `study_arms.run` holds contract-only logic that the worker does not use, and part of it re-derives budget arithmetic from raw case fields.** `learner/achl_learner/study_arms.py:36-67`
- `MAX_EDIT_RETRIES`, `K2_CHARGES` and `_blind_sum_passes` have no caller other than `run()`. The worker could retry edits three times and the contract would still pass. The brief accepts this until Task 18 lands `run_arm`; carry it forward so `run_arm` consumes these constants.
- The k=2 `within` test (`:57`) uses `spent + charges <= limit`. `budget.ts`/`admitStudy` refuse at `spent >= ceiling`, so the two rules disagree at equality.
- `chargesIncluded` (`:54`) echoes the input's keys filtered by `K2_CHARGES`. It does not report what the module sums.

*Fix:* report `sorted(K2_CHARGES)`. Base the k=2 budget on the BE's `remaining()` (passed in the job input, as production's `budgetUsd`) rather than raw `limitUsd`/`spentUsd`.

**M3. Rollout adapter fields derived in the adapter or from case input.** `app/achl/contract/rollout.ts`
- `:79`: the safety `disposition` is picked from the input flag `isolationViolation`, not from `applySafety`'s outcome.
- `:74-75`: `queue`/`cacheRequiredForRollback` are synthesized from `reverted`.
- `:140`: `cohortConsistentAcrossRetries` compares a pure function with itself.
- `:122`: `privilegesSeparated` compares list lengths.

None of these decides a case that the other fields would not also catch. They are still adapter-made claims.
*Fix:* map `disposition` from `outcome` (or from the audit reason `applySafety` writes). For the rest, name them as structural in a comment, or have `applySafety`/`resolve` return them.

**M4. Study adapter: a dead state write, and a learner failure reported as a business denial.** `app/achl/contract/study.ts:95,92`
- `UPDATE achl_study SET status='unreproduced' WHERE id = ?` has no scope filter. It bypasses the owning study transition, and its result is never read.
- A Python failure returns `disposition: "denied"` with `studyAdmitted:false` while the study row stays `leased`.

*Fix:* delete the UPDATE. Return a distinct failure (`ARMS_UNAVAILABLE` with the admitted base) instead of `denied`.

**M5. `docs/achl-ac-map.md:14` reports `achl_lifecycle 2/2` as if it ran in-tree.** It does not mention that it ran from a `3beae1f~1` archive because the lib fails to compile at `3beae1f` (`src/adaptive.rs:189`).
*Fix:* add one line with the caveat and the owner open point.

**M6. The `inCanary` predicate is duplicated.** It appears in `study.ts:79` and `internal-api.ts:359` (`candidate_digest IS NOT NULL`), and `admitStudy` takes it as a caller flag. So the contract checks the adapter's copy, not production's. (author's call)
*Fix:* move the check into `admitStudy`, or a small exported helper in `triggers.ts`, and use it from both places.

## ⚠️ Cannot verify from diff

- Full vitest 644/645 (the `agent.test.ts` timing flake) and pytest 65: not re-run, as instructed.
- In-tree `cargo test --locked --test achl_lifecycle` at HEAD: blocked by the owner's lib compile break. It was verified only from the byte-identical `3beae1f~1` archive (2/2).
- Pre-existing, outside this task: `serial()` releases `learning_slot` in `finally` even when cleanup could not confirm absence (`oneshot.ts:531-542`). This contradicts the "false keeps the slot until reconciled" comment at `oneshot.ts:969`. Also pre-existing: `admin.roleOf` defaults a missing header to `approver` (`admin.ts:56`). Both belong to earlier tasks.
- Behaviour under a Windows host without the `py` launcher: the driver fails closed (evidence `hold`, study `ARMS_UNAVAILABLE`), but I did not exercise it.

## Verdict

**CHANGES REQUIRED.** Critical 0, Important 3, Minor 6.

The driver is real and the suites pass: Node 20/20, lifecycle 2/2 with 16/16 cases. The fixes needed before merge:
- **I1:** move the RBAC conflict into `admin.authorize`.
- **I2:** route learner evidence through the BE's `parseEvidence` so parity is enforced.
- **I3:** add the `finalDecision` unit assertion, and wire the Rust Node suites into `npm test`.

## Re-review r1 (a20c003..356bd64)

Scope: the fix commit `356bd64` only, against I1–I3 and M1–M6. I made no edits.

### What I ran

- Node contract suites from `rust-lightweight-agent/` against the real driver (`ACHL_REQUIRE_REAL_DRIVER=1`, revision `achlsvc-0.3.0`): **20/20 pass**. Afterwards, `find -newer` showed nothing written under `rust-lightweight-agent/`.
- `vitest run` on `contract.test.ts`, `releases.test.ts` and `rollout.test.ts`: **188/188 pass**. That includes the new `node --test` case. Again nothing was written under `rust-lightweight-agent/`.
- Learner pytest on this Windows host (with `PYTHONPATH` set to learner and `harness2`): 66 pass. 3 failures are all in `test_h2_demo.py` (`fcntl` missing, `WinError 2`). They are platform failures. `study_arms.run` is not on their path, and this diff touches no other learner file. The implementer's run gave 65 on their host.
- I sent the driver a lifecycle request by hand: `{"operation":"lifecycle_case", … "lease":{…,"deletionConfirmed":false}}`. It wrote **no reply and exited 13** ("unsettled top-level await"). The same request with `deletionConfirmed:true` replies and exits 0. See R1-I1.

### Per finding

| Finding | Status | Notes |
|---|---|---|
| I1 | ✅ | `admin.ts:47-49`: `conflict` is computed first and returned with `RBAC_DENIED`. `gate()` (`admin.ts:105-107`) still keys only on `reason`, so 403/409 behave as before. It is the only other caller. The adapter's approver probe is gone (`rollout.ts:120-127`). The unit test for viewer + stale revision was added (`rollout.test.ts:337`). |
| I2 | ✅ | `parseEvidence` moved from inside `createInternalApi` to module scope. The body is byte-identical. Its free names (`isObj`, `bad`, `CODE`, `SOURCES`, `knownReason`) were already module-level, and nothing inside `createInternalApi` shadows them. The candidates route still calls it (`internal-api.ts:653`). The adapter fails closed to `hold`/`none`/`EVIDENCE_UNAVAILABLE`, and extra keys are now stripped. The new vitest case tells the two paths apart, because `EVIDENCE_UNAVAILABLE` only comes from the fallback. |
| I3 | ✅ | (a) `evidenceSource:"none"` is asserted for the R3 and UNKNOWN cases. (b) The `node --test` case uses `cwd` = `new URL("../../../rust-lightweight-agent/", import.meta.url)`, so the path is repo-relative. The run is read-only: `checks.test.mjs` writes only under `os.tmpdir()`. It asserts exit 0. |
| M1 | ⚠️ partial | `confirmCleanup` is called on `!ok` inside `serial()`, as `runEval`/`runEditor` do (`oneshot.ts:455,526`), and the driver injects `retryMs: 1`. But this introduces R1-I1. `capacityReservedUntilAbsence` is still structural, and the note does not say so (R1-M1). |
| M2 | ✅ | `chargesIncluded = sorted(K2_CHARGES)`. k=2 now runs on the BE's `remaining()` passed in as `budgetUsd` (`study.ts:260-263`), the same way production does it (`internal-api.ts:393`) and with the worker's `> 0` rule. The equality mismatch is gone. The ponytail note for `run_arm` was added. |
| M3 | ✅ | `disposition` and reason codes now come from the last `achl_audit` row that `applySafety` writes (`rollout.ts:135-136`). `fenceRuns` writes no audit row after it. Each structural field has a ponytail note. |
| M4 | ✅ | The unscoped `UPDATE` was removed. A learner failure now returns `arms_unavailable` / `ARMS_UNAVAILABLE` on the admitted base. |
| M5 | ✅ | The caveat line was added to `docs/achl-ac-map.md`. |
| M6 | ✅ | `triggers.cellInCanary` is used by `study.ts:79` and `internal-api.ts:374`. It is the same SQL that production's `stableOf().candidate !== null` ran (`SEED_SCOPE`, `candidate_digest IS NOT NULL`). See R1-M2 for a misplaced comment. |

### Findings

**Important**

**R1-I1. A failed teardown makes the driver exit 13 with no replies for the whole batch.** `app/achl/oneshot.ts:253-255`, with `oneshot.ts:586-588`. The fix belongs in `app/achl/contract/lifecycle.ts:51-52`.
`confirmCleanup` awaits `this.timer(r, retryMs)`, and that timer is `unref()`'d. In the short-lived driver nothing else keeps the event loop alive. When the fake sandbox's destroy fails (`deletionConfirmed:false`), the loop drains while the top-level await is still pending, and Node exits 13. Every reply in that batch is lost. This breaks the "one reply per line, exit 0" rule. Before the fix, the same input returned `deleted:false` straight away. Production is not affected, because the HTTP server keeps the loop alive. No current fixture sets `deletionConfirmed:false`, so the 20/20 run and `npm test` stay green.
*Fix:* in `contract/lifecycle.ts`, hold a ref'd handle around the teardown: `const keep = setInterval(() => {}, 1_000); try { teardown = await oneshot.finalizeForContract(lease); } finally { clearInterval(keep); }`. Then add one `contract.test.ts` case. It sends a `lifecycle_case` with `deletionConfirmed:false` through `runDriver` and asserts one reply with `deletionReconciled:false`.

**Minor**

**R1-M1. `capacityReservedUntilAbsence` is still always true, and the note does not say so.** `app/achl/oneshot.ts:445-448,459`
Both samples run inside `serial()`, which holds `learning_slot` by construction, so `slotHeld && held()` cannot become false. The new ponytail note lists only `stateArchived` and `userCompletionBlocked`.
*Fix:* add `capacityReservedUntilAbsence` to that note. Mention that `serial()` releases the slot in `finally` whatever the cleanup result (pre-existing; see "Cannot verify").

**R1-M2. `admitStudy`'s doc comment now sits above `cellInCanary`.** `app/achl/triggers.ts:158-159`
*Fix:* move the "Admits one study for a trigger…" line down to just above `export function admitStudy`.

### Verdict

**CHANGES REQUIRED.** Critical 0, Important 1, Minor 2. I1–I3 and M2–M6 are fixed correctly. M1's fix brought in R1-I1. No other regressions found.
