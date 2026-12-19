### Task 12: Verify BE receipt, fencing and lifecycle

**Files:** Create tests/fixtures/achl/lifecycle.json and tests/achl_lifecycle.rs. Modify the product launcher, receipt transaction and cleanup worker after locating those owners.

**Interfaces:** Consume run, attempt, allocation, generation, epoch, seq, policy and deployment revisions. Produce one accepted receipt, numeric projection and outbox entry under the same transaction.

- [ ] **1. Red** Reorder and duplicate events, race kill against final upload, crash after commit, lose queue wakeup, submit an old generation and replay before and after projection expiry. Assert one accepted outcome and no double count.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_lifecycle lifecycle_contract`. Run against the product test driver. Missing adapter or acceptance of a stale frame must fail this test.
- [ ] **3. Implement** Implement row-locked fencing, contiguous acknowledgement, server-side template authorization, scanner and final sweep. No template means no automatic verification. Add nullable links and independent tables, never backfill historical content. Persist collection gaps on rejected projections.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_lifecycle lifecycle_contract`. Crash the real staging worker after receipt. Verify durable rescan, grant revocation and deletion reconciliation. No state archive. Keep capacity reserved until absence is confirmed. User completion never waits for learning.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(platform): pin disposable lease and receipt contract`.

