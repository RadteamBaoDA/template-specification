### Task 14: Qualify an enterprise candidate under D-5

**Files:** Create benchmarks/achl/qualification-cases.json and benchmarks/achl/qualification.test.mjs. Implement the authoritative evaluator in the product worker.

**Interfaces:** Consume a frozen release, effective diff, predeclared suite registry and verdicts. Produce reject, hold, review or eligible with evidence source and immutable evaluation ID.

- [ ] **1. Red** Cover AC-19..23 and the decision matrix below. Include stale parent, overlapping fixture group, missing controls, novel transitive executable and a later official failure after internal canary.
- [ ] **2. Confirm failure** Run `node --test benchmarks/achl/qualification.test.mjs`. Demonstrate the naive policy that treats missing and failed scores alike fails the fixture suite.
- [ ] **3. Implement** Freeze splits, policy, allowed blockers and paid limits before evaluation. Implement L0–L3, risk classification and precedence below. Preserve separate internal and official metrics. Persist the evaluation identity and the exact policy version.
- [ ] **4. Verify** Repeat `node --test benchmarks/achl/qualification.test.mjs`. Compute paired task means, coverage and worst-case missing-score sensitivity. Run 10,000 cluster bootstrap replicates stratified by domain at confidence 1 − 0.05/m. Check sample-size and guardrail holds. Re-run against the actual evaluator in staging.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(eval): enforce enterprise evidence precedence and scoped release`.

