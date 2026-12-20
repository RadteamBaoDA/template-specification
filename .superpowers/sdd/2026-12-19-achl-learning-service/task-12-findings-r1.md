# Task 12 — findings for fix round 1
Full review with file:line: task-12-review-r1.md (this dir). Fix all items below.

1. **I-1 + automated (A) (Important, security): candidates must be bound to what the BE itself evaluated.**
   - Accept `lesson` inside `packageDraft` so a lesson-bearing package is what runs on holdout.
   - Record every BE-run rollout server-side (study, fixture, split, package digest, check code, verdicts, charge) from `runFixture` results — never from learner input.
   - `POST /evaluations`: the BE builds/validates the evaluation from its own rollout records for that study and digest; learner-sent verdicts/costs/parentDigest are ignored or must match the server record (mismatch → 409). Parent pin comes from the study row.
   - `POST /candidates`: the candidate's digest must equal a digest with BE-recorded holdout rollouts (baseline and candidate) in this study; otherwise hold with `EVIDENCE_INCOMPLETE`.
   - Tests: candidate citing another digest's evaluation → held; learner-forged verdicts ignored/rejected; lesson candidate evaluated as such.
   - Update learner client (learner/achl_learner/) minimally if the evaluation/candidate body changes; keep learner pytest green (PYTHONPATH incl. D:/Project/AIProject/template-specification/harness2; test_h2_demo container-only).
2. **I-2:** L0, L1 and L2 must each be `PASS`; anything missing or not PASS → held `EVIDENCE_INCOMPLETE` (spec §4.3). Test `suiteResults: {}` → held.
3. **I-3:** release creation + decision status in one `tx`; audit EVERY decision (eligible, review, held, rejected) with the threshold profile name and fixed reason enums. Test rollback on a thrown error leaves no canary-ready release.
4. **I-4:** remove the boot-time raw `UPDATE achl_deployment SET threshold_profile` from main.ts. Seed `threshold_profile` from settings only when a deployment row is first created (seedBaselineReleases / releases.ts deployment creation). Test: existing deployment's profile unchanged across boots.
5. **I-5 (controller ruling):** study solver = the single qualified `achl_route` provider when exactly one exists; otherwise 412 `solver_unpinned`. Test both.
6. **Automated (B) budget TOCTOU:** re-check the study budget inside the serialized slot section immediately before solve/editor run (pass a guard into the queued fn) and cap queued requests per study (e.g. 2; excess → 429 `study_queue_full`). Test concurrent requests at the budget edge → at most one runs.
7. **M-3:** evaluations and candidates require study status `reproduced` (409 otherwise).
8. **M-4 (AR-1):** learner reason codes and `scoreStatus` must be validated against fixed enums before reaching `achl_audit` or release reasons; unknown → 400.
9. **M-5:** GENERAL_CELL check compares `ident.family` with the cell constant; compare the cell (or refuse general drafts correctly). Test.
10. **M-7:** clear a stale `learning_slot` holder at startup.
11. **M-13:** holdout rollouts return to the learner only `{code, verdicts (checkId+verdict), metrics numbers, chargeUsd}` — no trajectory or deliverables. Dev rollouts unchanged. Ensure the learner handles holdout replies without those fields (worker step 8 / adapter). Test both sides.

Deferred (do NOT do): M-1, M-2, M-6, M-8, M-9, M-10, M-11, M-12, M-15.
