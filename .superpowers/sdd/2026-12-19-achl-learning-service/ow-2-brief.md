# OW2 — rollout gates + study integrity + backend minors. Worktree `.worktrees/achl-ow2`, branch `achl/ow2`.

File scope: `sample-code/app/achl/{rollout,internal-api,oneshot,retention,packages,receipt,admin}.ts` (admin.ts ONLY for
N-6, N-7, O-2 — OW3 edits the `PUT /routes` handler in the same file, do not touch it), `sample-code/learner/achl_learner/*`
(N-8, N-10), their tests. Read each item's full text in final-rereview.md.

1. N-1 + O-1 + O-3 (rollout.ts): add `interrupted` to `LedgerCounts` (lapsed/ended receipt-less runs: killed, fenced,
   lost lease); `checkLedger` keeps the operational sum. Quality rate and stage "enough runs" counts =
   `verified / (verified + failed)`, excluding cancelled/interrupted/absent. Evaluate the quality-decline gate only once
   BOTH arms reach `min.runs` quality-eligible runs. `monitoringMissing` also fires when completed ledger runs exceed
   bucket runs for an arm (AC-17 "two missing projections"). Tests: candidate 10 verified + 1 lapsed vs stable 10/10 →
   not reverted; candidate 0 runs vs stable 1 verified → not reverted; ledger/bucket shortfall → monitoring missing.
2. Owner point 4a (security): learner PATCH may set study `reproduced` only when a BE-recorded parent-arm
   `achl_evaluation` row on a study-code-tagged fixture returned that study code; else 409 `reproduction_unverified`.
3. Owner point 4b: holdout verdicts aggregate ALL attempts per fixture pair (not latest-attempt-wins); BE refuses
   `eligible` (409 `server_regression`) when any server-recorded pair is baseline-pass / candidate-fail.
4. N-2 (shutdown `closing` flag), N-3 (`utimesSync` on package reuse), N-4 (fs unlinks after commit, try/catch;
   `pruneDraftPackages` out of tx), N-6 (revocation audit row actor admin + item id), N-7 (reconcile + audit in one tx;
   `usd` ≤ 10000 else 422), O-2 (under runtime/persisted emergency switch, admin writes refused 423 except re-enable,
   rollback, revoke), N-8 (learner transient catch = `URLError`, `TimeoutError`, `ConnectionError` only), N-10 (parent
   lesson round trip keeps multi-line values; test with a multi-line field → same id).
Each item gets a test. Run vitest + tsc + learner pytest.
