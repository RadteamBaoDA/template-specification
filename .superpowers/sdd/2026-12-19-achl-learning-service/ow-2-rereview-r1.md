# OW2 re-review r1 (a5251de..339ab4f, branch `achl/ow2`)

Reviewer: Opus 5.5, read-only, scoped to I-1, I-2, M-1..M-4 (M-5 deferred by ruling) and the fix diff.

## Finding Verdicts

- **I-1: launch and infrastructure failures counted as quality failures — ADDRESSED.**
  - `rollout.ts:176,198-199`: the SELECT now reads `r.code`. Any receipt that is not `verified` or `cancelled` is a quality failure only when `classify(outcome, code).outcome === "failed"`, that is, a QUALITY_CODE on `incomplete` or `failed`. Every other receipt goes to `interrupted`. This is the same classifier the projector uses (`projector.ts:24-30`), so the ledger and the buckets agree.
  - **Production paths checked:**
    - real check failures are written as `incomplete` with the checker's `errorCode`, which is a CHECK_CODE (`oneshot.ts:905-907`, `checker.ts:133`);
    - CHECK_UNAVAILABLE, CAPACITY, PROVIDER_ERROR and UNKNOWN are written as `failed` (`oneshot.ts:916-918`);
    - TIMEOUT is written as `expired` (`:594-595`);
    - Rust sessions write KILLED as `killed` (`contract/lifecycle.ts:66`).

    All of these become `interrupted` except the check failures.
  - **Tests:** rollout.test.ts "I-1" ×3. The CAPACITY test discriminates: unfixed, the candidate would be failed=1 at 10/11 against 1.0 and get the 9.1 pp revert.
- **I-2: no operational verified/assigned gate before advancement — ADDRESSED.**
  - `rollout.ts:133-134,141`: `opShort` holds with `OPERATIONAL_RATE_BELOW_STABLE`, and it reverts as `STAGE_HOLD_TIMEOUT_7D` at 168 h. There is no early revert, which matches FR-REL-04 and the controller ruling.
  - `rollout.ts:234-235`: both rates are `verified / assigned`, taken from the same `ledgerFor` call over the same `since` window, so both arms use the same ledger rules.
  - Interrupted runs stay out of `eligible()` and `min.runs`.
  - **Tests:**
    - the unit test "I-2" covers hold, the 168 h revert, and equal rates passing;
    - the tick-level test (100 verified + 400 interrupted, stable 1000/1000, 25 h) discriminates: unfixed, it advances to 20 %.
- **M-1: `shutting_down` mapped to 502 — ADDRESSED.**
  - `internal-api.ts:487` maps it to 503 `shutting_down`.
  - `worker.py:56` already treats 503 as transient, so the study is not patched `failed`.
  - **Test:** internal-api "M-1". `oneshot` is created per test in `beforeEach` (`internal-api.test.ts:64-92`), so the shutdown does not leak into other tests.
- **M-2: the learner's reproduction predicate is weaker than the BE's — ADDRESSED.**
  - `worker.py:262-266` now requires `code in index[fid]["codes"]`. The `codes` field comes from GET `/fixtures?split=dev`, which returns it (`internal-api.ts:468`). This is the same rule as the BE PATCH check (`internal-api.ts:440-442`). Untagged fixtures now end as `unreproduced`.
  - **Test:** `test_worker_untagged_reproduction_is_unreproduced_not_failed`. Note that `test_h2_demo.py` is excluded from the standard pytest command. The report shows it run separately with `-k untagged`.
- **M-3: holdout aggregation counts infrastructure attempts as candidate failures — ADDRESSED.**
  - `internal-api.ts:69-71` drops attempts whose code is neither OK nor a quality code, and returns null when none remain. Null fails safe: 409 `evidence_incomplete` at `:650` and `EVIDENCE_INCOMPLETE` at `:730`. It is never treated as "skip verification".
  - **Test:** internal-api "M-3" (a CAPACITY candidate attempt next to a passing one, then evaluation 200).
- **M-4: the 4a test's comment claims coverage that does not exist — ADDRESSED.**
  - The stale comment is removed.
  - Three negatives were added, each expecting 409 `reproduction_unverified`:
    - a candidate-arm failure that returns OFFICE_COVERAGE;
    - a parent failure on a fixture whose `codes` were cleared;
    - a parent failure that returns OFFICE_HOSTILE.

  Each targets exactly one clause of the BE predicate (`CODE = "OFFICE_COVERAGE"`, `internal-api.test.ts:29`).

## Focus checks

- **Same ledger rules for both arms:** yes. It is one function, one window, and one formula. There is one asymmetry in effect, listed below as Minor N-1.
- **The `receipted` count and the AC-17 monitoring-missing check:** correct.
  - Before the fix, `verified + cancelled + failed` covered every receipt, because `failed` was the catch-all. After I-1 that sum would undercount, so `receipted` restores the old total (`rollout.ts:194`, used at `:222`).
  - The projector buckets every assigned receipt whatever its class (`projector.ts:66-90`). So `receipted > bucket runs` is exactly the AC-17 case: a missing projection, or a PROJECTION_FAILED_GAP row marked processed without a bucket.
  - AC-17 "90/100 operationally verified": `candidateOpRate = 90/100`, with cancellations in `assigned` and not in `verified`.
- **Pre-existing test "reverts a canary that declines more than 3 points":** legitimately updated, not weakened.
  - The helper `runs()` writes `code = NULL` (`rollout.test.ts:94`), and `classify("failed", NULL)` gives `excluded`. Production check failures always carry a CHECK_CODE (see I-1).
  - Tagging the 10 failures with `CHECK_CODES[0]` keeps the test on the quality-decline path: eligible 100/100 on each arm, 0.90 against 1.00, then a revert. It still asserts `suspended`.
- **Pre-existing test "A-I1 cancelled canary-arm run does not freeze":** legitimately updated, not weakened.
  - The intent is that a receipt-less run with a lapsed lease is not `absent`.
  - The test still discriminates. If `dead-0` were misclassified as absent, `missingCheckDelta` would hold at 5 % regardless of stable, and the `percent === 20` assertion would fail.
  - Giving stable an equal dead run only neutralises the new strict operational gate. That gate is spec text, and the strict reading is a controller ruling.
- **Flakiness of the 400-run test:**
  - A focused run passed in 3.8 s (`npx vitest run tests/achl/rollout.test.ts -t "400 interrupted"`: 1 passed, 85 skipped, duration 4.22 s).
  - It does about 4,700 autocommit inserts against a file-backed SQLite in tmp (`openDb`, `rollout.test.ts:44-48`), so under the full parallel suite on Windows, fsync contention can push it past the 30 s timeout. The flake is real and confined to the test; it is not a code defect. See Minor N-2.

## New Breakage in the Fix Diff

Critical: none. Important: none.

- **N-1 (Minor). The stable arm's in-flight runs lower the bar.** Location: `rollout.ts:234-235`.
  - **The asymmetry:** both rates divide by `assigned`, which includes `absent` (live-lease, receipt-less) runs. A candidate `absent > 0` already holds the stage (`missingCheckDelta`, `:232`). A stable `absent` freezes nothing and only lowers `stableOpRate`.
  - **Effect:** the candidate can pass the operational gate slightly more easily than it should. Example: stable has 1000 assigned, 10 in flight and 990 verified (0.99), and the candidate has 99 verified + 1 interrupted out of 100 (0.99). The candidate passes, but with stable settled it would hold.
  - **Size:** bounded by run duration divided by the stage window (under 1 % at 24 h).
  - **Fix:** use `verified / (assigned − absent)` for both arms. Absent runs are already handled by the freeze.
- **N-2 (Minor). The 400-run tick test is slow enough to flake.** Location: `rollout.test.ts` "I-2: 100 verified + 400 interrupted", near diff line 528.
  - **Fix:** wrap the seeding loop in `tx(db, () => …)`, or use 100 interrupted runs, which still gives an operational rate of 0.5 against 1.0 and keeps the scenario.
- **N-3 (Nit). Two comments are stale.** Location: `rollout.ts:150` and `:154`.
  - The `interrupted` comment still says "Receipt-less runs …", but the field now also counts receipted infrastructure failures.
  - The `receipted?` comment says it "Defaults to verified + cancelled + failed", but `tick` uses `?? 0`.

## Out-of-Scope Observations

- FR-REL-05 says "use the same rules for stable", but a stable-arm `absent` does not freeze expansion (`rollout.ts:232` adds only `c.absent`). This was already there before the fix; N-1 is its interaction with the new gate.
- The two items carried in ow-2-review.md "Cannot verify" are unchanged by this fix:
  - resource ceilings hold rather than revert;
  - a receipt with an invalid projection still buckets a run.

## Verdict

**Fix round:** all findings are addressed, with no new Critical or Important breakage. There are 2 new Minors (N-1, N-2) and 1 Nit (N-3), all non-blocking. M-5 is deferred by ruling.
