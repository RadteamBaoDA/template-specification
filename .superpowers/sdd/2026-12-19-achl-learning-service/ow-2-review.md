# OW2 review (bcdfc41..a5251de, branch `achl/ow2`)

Reviewer: Opus 5.5, read-only. Inputs: ow-common.md, ow-2-brief.md, final-rereview.md (N-1..N-10, O-1..O-3), ow-2-report.md,
the review diff package, the code in `.worktrees/achl-ow2`, and SPEC-ACHL-001 FR-REL-03/04/05 and AC-17. I did not re-run the full suites, as
instructed. Neither defect below needed a probe run: both follow directly from the SQL and the branch structure cited.

## Verdicts

- **Spec compliance: ❌.** Two Important gaps remain in the N-1 rollout change:
  - Launch and infrastructure failures still count as quality failures (FR-REL-05).
  - Interruptions now have no effect on any gate, so there is no operational `verified / assigned ≥ stable` check for advancement (FR-REL-03, AC-17).

  Every other item (4a, 4b, N-2..N-4, N-6..N-8, N-10, O-1..O-3) meets its brief.
- **Quality: ✅ with fixes.**
  - The diffs are small and targeted, and every item has a test that fails before the fix.
  - There are no AR-1 leaks: the audit rows carry item and study IDs only, and the reproduction and holdout checks read only BE-recorded codes.
  - The Minors below are robustness items.

## Findings

### Critical: none

### Important

**I-1. Launch and infrastructure failures still count as task-quality failures** (FR-REL-05). Location: `sample-code/app/achl/rollout.ts:85` (the SELECT reads only `r.outcome`) and `:100` (`else c.failed++`).
- **How the code counts them:** `ledgerFor` puts every receipt whose outcome is not `verified` or `cancelled` into `failed`. That includes:
  - `failed` with code `CAPACITY`, written when sandbox create, provision or bridge launch fails (`oneshot.ts:713-733`);
  - `PROVIDER_ERROR` and `UNKNOWN` (`oneshot.ts:867`);
  - `expired` with code `TIMEOUT` (`oneshot.ts:594-595`), and `INVALID_TOOL`, `POLICY_DENIED` and `CHECK_UNAVAILABLE`.
- **Where they land:** `eligible()` and `rateOf()` (`:106-107`) use these counts, so they go into the decline gate's denominator.
- **What the spec says:** FR-REL-05 names "launch failures, cancellation, kill, lost lease" as interruptions with their own counts that are "not task-quality failures".
- **Inconsistency:** the projector already excludes exactly these codes from the quality denominator (`projector.ts:7-29`, `classify`). `docs/achl-ac-map.md:33` also maps AC-17 to "infra codes are excluded from the denominator".
- **Effect:** in the local profile with 10 runs per arm, one candidate provider blip (10 verified + 1 `CAPACITY`, against stable 10/10) gives a 9.1 pp decline and the candidate is reverted. This is the N-1 symptom through another door.
- **Fix:** reuse the projector's classification. Add `r.code AS code` to the SELECT, import `classify` from `./projector.js`, and change the else branch:
  ```ts
  else if (r.outcome === "cancelled") c.cancelled++;
  else if (classify(r.outcome, r.code).outcome === "failed") c.failed++;
  else c.interrupted++; // launch/infra failure or timeout: operational, not quality (FR-REL-05)
  ```
  `checkLedger`'s sum is unchanged.
- **Tests:**
  - candidate 10 verified + 1 `failed/CAPACITY` against stable 10/10: not reverted;
  - candidate 10 verified + 1 `incomplete` with a quality code: still reverted.

**I-2. There is no operational gate for advancement** (this is automated finding #1, and I agree with it; see the adjudication below). Location: `sample-code/app/achl/rollout.ts:41-55` and `:383-392`.
- **What the spec requires:** FR-REL-03 requires "observed verified / assigned at least stable" before every increase. AC-17 calls 90/100 the operational rate.
- **Before the diff:** the decline gate's denominator was `assigned − absent`, so crashes and cancels at least took part in the >3 pp revert.
- **After the diff:** interrupted and cancelled runs feed no gate at all. `checkLedger().observedRate` is only shown in the admin view (`admin.ts:150`).
- **The hole:** a production candidate with 100 verified + 400 interrupted runs at 5 % reaches `min.runs` eligible runs, has quality rate 1.0, and advances to 20 %. Once I-1 is fixed, receipt-bearing launch failures fall into this hole as well, so fix I-1 and I-2 together.
- **Fix (hold, not revert):** interruptions are not quality, so they must not trigger the FR-REL-04 quality revert.
  - Add `candidateOpRate` and `stableOpRate` to `StageInput`. In `tick`, compute each as `assigned > 0 ? verified / assigned : 0`. `absent` already freezes the stage through `missingCheckDelta`.
  - In `evaluateStage`, just before `INSUFFICIENT_STAGE_DATA`, add:
    `if (live.candidateOpRate + 1e-9 < live.stableOpRate) return { disposition: "hold", reason: "OPERATIONAL_RATE_BELOW_STABLE" };`
  - Make the 7-day revert cover it as well: `hoursAtStage >= MAX_STAGE_HOURS && (countsShort || opShort)`.
- **Tests:**
  - production profile: candidate 100 verified + 400 interrupted, stable 1000/1000, 25 h → hold at 5 %;
  - the same at 168 h → reverted.

  The existing N-1 test still passes, because it asserts `canary` and the candidate would now be held there.
- **Note:** a strict "at least stable" can hold a canary on a single excess cancel. That is what the spec says ("operational guard, not statistical proof"). Any tolerance is a threshold call for the owner (thresholds are already an open point), not something this slice should decide.

### Minor

**M-1. A rollout refused during shutdown fails the study.** `oneshot.ts:559` throws `shutting_down`, which `failure()` in `internal-api.ts:480` maps to 502 `run_failed`. The learner treats any BeError other than 402/429/503 as fatal and PATCHes the study to `failed` (`worker.py:53-55`). Fix: add `shutting_down: [503, "shutting_down"]` to the `known` map, so the learner treats it as transient and the lease lapses.

**M-2. The learner's reproduction test is weaker than the BE's**, so a real but untagged reproduction ends the study as `failed` instead of `unreproduced`.
- **The two predicates:**
  - `worker.py:141` counts any dev fixture whose single returned code equals the trigger code.
  - The BE (`internal-api.ts:437-442`) also requires that the fixture's `codes` include the study code.
- **Effect:** when the code reproduces only on untagged dev fixtures, PATCH returns 409 `reproduction_unverified`. The learner then patches the study `failed`, and the paid reproduction runs are wasted.
- **Fix:** in `_work`, keep only fixtures whose dev-fixture record (the adapter already loads `codes` from GET `/fixtures?split=dev`) includes `code`. With none left, the study goes to `unreproduced`, which is the correct deferral.

**M-3. Holdout aggregation counts infrastructure attempts as candidate failures.** `internal-api.ts:532` treats any attempt with `code !== "OK"` as a fail.
- **Effect:** a candidate attempt that hit `CAPACITY`, `PROVIDER_ERROR` or `TIMEOUT` and then passed on retry still counts as failed under "candidate only if all attempts passed". That becomes `evaluation_mismatch` (the learner saw the passing retry) or `server_regression`. It fails safe, but it burns a paid study on an infrastructure blip.
- **Fix:** before aggregating, drop attempts whose `classify("failed", code).outcome === "excluded"` (any non-OK code outside QUALITY_CODES), and return `null` for the fixture when no quality attempt remains. That keeps the conservative rule for real quality outcomes, and it also makes the BE and learner verdicts agree in the retry case.

**M-4. The 4a test does not cover what its comment claims.** `tests/achl/internal-api.test.ts:833` says "nor is a failure on a holdout fixture that carries the code but ran a candidate arm", but no candidate-arm failure is posted. Add these negative cases:
- a candidate-arm (`packageDraft`) failure that returns the study code;
- a parent failure on a fixture not tagged with the code;
- a parent failure that returns a different code.

Each must answer 409 `reproduction_unverified`.

**M-5. The O-3 shortfall check is approximate in both directions.** `rollout.ts:171` with `:382`.
- **(a) It can miss a real shortfall.** Buckets are summed from the UTC day of `stage_started_at`, but the ledger counts from the start instant. On a stage's first day, runs earlier that day (the stable digest all morning, or the candidate's previous stage) inflate the bucket counts and hide a real shortfall.
- **(b) It can revert on projector lag.** A receipt whose outbox row is not yet projected shows up as missing. That only holds expansion for one tick, but at `hoursAtStage ≥ 168` it turns into an immediate `MONITORING_MISSING_7D` revert.
- **Fix:**
  - For (b), leave receipts with an unprocessed outbox row out of `completed`: they are pending, not missing.
  - For (a), document it next to the existing "accepted approximation" comment. A per-run check (`receipt ⨝ outbox.processed_at`, with assignment-time filtering) would remove it.

## Adjudication of the automated security review

1. **HIGH: interrupted runs are dropped from release accounting with no separate guard. AGREE on the gate, DISAGREE on the run-minimum half.**
   - **The gate:** the finding is correct and is a spec gap. See I-2: FR-REL-03 requires an operational `verified / assigned ≥ stable` for every increase, and after N-1 nothing enforces it.
   - **The fix:** the separate operational gate in I-2. It holds while the candidate's operational rate is below stable's, and reverts at the 7-day stage limit. It does not revert at once, because FR-REL-05 forbids treating interruptions as a quality decline.
   - **The run minimum:** the suggestion to "count interrupted runs toward `min.runs`" would loosen the gate, not tighten it. A crash-heavy candidate would reach the run minimum sooner. Keep `min.runs` on quality-eligible runs (verified + failed). That makes a crash-heavy candidate need more traffic, and with the operational gate it cannot advance on its few successes.
   - **Severity:** Important rather than High. The exposure stays at the current stage's traffic share, and it ends at the 7-day revert or with an operator rollback, which stays allowed under the emergency switch.
2. **MEDIUM: the decline revert waits for `min.runs` on both arms. DISAGREE, no code change.**
   - **The spec:** FR-REL-04 limits the ordinary quality-decline revert to "a qualified window".
   - **The bug it would bring back:** an early revert at low n is exactly bug O-1. It was confirmed by a probe: 0 candidate runs against 1 stable run gave a revert, and real canaries were suspended on their first ticks.
   - **Severe incidents are already covered** by paths that do not wait for `min.runs`:
     - immediate suspend on isolation or capability violation (`applySafety`);
     - item revoke;
     - the emergency switch;
     - operator rollback, which O-2 keeps allowed under the switch.
   - **Exposure:** it is bounded by the 5 % first stage until `min.runs` (10 local, 100 production) quality runs exist.
   - **For the owner:** a "severe decline at low n" early revert (for example, k quality failures with zero verified) would be a new threshold, so add it to the owner's threshold open point instead of deciding it here.

## The implementer's concerns

- **Holdout rule (baseline passes if any attempt passed, candidate only if all passed): AGREE.** It is conservative against promotion, it closes the "retry until green" hole, and its failure mode is a failed study, never a wrong promotion. Refine it with M-3, so that infrastructure attempts are not quality verdicts.
- **409 `evaluation_mismatch` as the fail-safe: AGREE.**
  - **When it fires:** only when the learner re-runs a fixture whose first BE-recorded attempt it never saw, such as a lost response. The learner reuses cached runs otherwise.
  - **Cost:** one failed study.
  - **Why accept it:** it beats the alternative of trusting the learner's verdict.
- **`reproduction_unverified` when the dev fixture lacks the study-code tag: AGREE with the BE rule**, which the brief mandates and which is correct: a reproduction is only evidence on a fixture labelled for that code. The learner should apply the same predicate, so this case ends as `unreproduced` and not `failed` (M-2).
- **Test time-bomb fix: AGREE.**
  - **Root cause:** `applySafety` fences live leases against the wall clock (`rollout.ts:215`, `nowMs()`), and `GrantStore.lookup` also uses `Date.now()`. A lease set to the fixed `NOW + HOUR` stopped being live after 2026-12-20.
  - **The fix:** moving both to `Date.now() + HOUR` is correct and minimal.
  - **Possible follow-up:** pass `now` into `applySafety`. It is out of scope.

## ⚠️ Cannot verify

- I did not re-run the full suites (vitest 690/690, tsc, pytest 83 come from the report). I-1 and I-2 follow from reading the code, with no probe run.
- Whether any non-OneShot path (Rust session receipts) writes receipts with outcome `cancelled` or `killed`. This decides whether the `completed = verified + cancelled + failed` count in O-3 matches what gets bucketed. The projector buckets every receipt that has an assignment, so the count is consistent as written.
- The order of steps in process `close()`: whether the HTTP listeners close before `OneShot.shutdown`. That sets how often M-1 fires in practice.
- Pre-existing, outside this slice:
  - FR-REL-04 says to revert on exceeded resource ceilings in a qualified window, but `evaluateStage` holds (`RESOURCE_OR_MISSING_GUARDRAIL`).
  - A receipt with an absent or invalid projection still produces a bucket run, so AC-17's "missing projection" is not flagged as missing monitoring in that case.
- No Docker or e2e run.

## Counts

Critical 0, Important 2 (I-1, I-2), Minor 5 (M-1..M-5). Automated findings: #1 agreed (as I-2; the run-minimum half disagreed), #2 disagreed.
