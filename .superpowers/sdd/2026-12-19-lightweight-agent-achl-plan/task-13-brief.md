### Task 13: Reproduce frequent failures offline

**Files:** Create benchmarks/achl/study-cases.json and benchmarks/achl/study.test.mjs. Bind the product aggregator, study lease and experiment scheduler to the same cases.

**Interfaces:** Consume scoped daily histograms and fixed first-failure codes. Produce a unique study per cell, parent, failure, window and fixture revision.

- [ ] **1. Red** Test counts 99/100 eligible, 9/10 failures and rates below/at 5% across seven completed UTC days. Split two tenants, expire a bucket, deny budget and test unreproducible errors.
- [ ] **2. Confirm failure** Run `node --test benchmarks/achl/study.test.mjs`. Assert a pooled cross-tenant trigger fails the expected study selection.
- [ ] **3. Implement** Aggregate once per receipt. Apply FR-LRN-01 ranking and one active study per cell. Reproduce using only the catalog fixture. Run visible versus deferred tools, one workflow and one repair arm before k=1 recursive search. Stop on no useful difference.
- [ ] **4. Verify** Repeat `node --test benchmarks/achl/study.test.mjs`. Exercise retry of invalid edits once and k=2 breadth/depth on independent budgets. Include editor, teacher and judge charges. Enforce 7/30/90-day ceilings and verify explicit erasure invalidates lineage while normal trigger expiry preserves independently qualified evidence.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(learning): verify scoped triggers and study budgets`.

