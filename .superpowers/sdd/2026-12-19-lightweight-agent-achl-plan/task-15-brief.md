### Task 15: Exercise canary, audit and rollback

**Files:** Create benchmarks/achl/rollout-cases.json and benchmarks/achl/rollout.test.mjs. Connect the BE deployment transaction and existing product admin and result views.

**Interfaces:** Consume qualified release, exact cell, cohort salt, revision and immutable assignment ledger. Produce an audited transition, explicit conflict or fallback.

- [ ] **1. Red** Race promotions with one parent, revoke one scope during dispatch and inject monitoring loss. Check 90 verified, five cancelled, three failed and two absent among 100 assignments yields 90/100 and freezes expansion.
- [ ] **2. Confirm failure** Run `node --test benchmarks/achl/rollout.test.mjs`. Observe double promotion or incorrect denominator in an intentionally incomplete fixture adapter.
- [ ] **3. Implement** Use transactional revision comparison and pinned cohorts across retries. Exercise 5→20→50→100%, at least 24 h and 100 completions per arm per stage. Implement every FR-REL-03..06 threshold, seven-day hold timeout, immediate isolation fencing and compatible fallback.
- [ ] **4. Verify** Repeat `node --test benchmarks/achl/rollout.test.mjs`. Verify view/pause/approve/rollback separation, conflict refresh, evidence labels, user-visible incomplete state and no raw user content. Recheck live revision before dispatch. Demonstrate rollback with queue and cache unavailable.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(platform): cover rollout races and emergency fallback`.

## Milestone D — Release evidence

