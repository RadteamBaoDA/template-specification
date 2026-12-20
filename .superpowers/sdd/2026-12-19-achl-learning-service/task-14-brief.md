### Task 14: `qualify.py` (D-5 evidence and paired cluster bootstrap)

**Files:**
- Create: `learner/achl_learner/__init__.py` (empty, no imports), `learner/achl_learner/qualify.py`, `learner/tests/test_qualify.py`

**Interfaces:**
- `qualify.py` uses the stdlib only and never imports `harness2`.
- `mulberry32(seed: int) -> Callable[[], float]` is bit-exact with the JS version:

  ```python
  def mulberry32(seed):
      a = seed & 0xFFFFFFFF
      def nxt():
          nonlocal a
          a = (a + 0x6D2B79F5) & 0xFFFFFFFF
          t = _imul(a ^ (a >> 15), 1 | a)
          t = (t + _imul(t ^ (t >> 7), 61 | t)) & 0xFFFFFFFF ^ t
          return ((t ^ (t >> 14)) & 0xFFFFFFFF) / 4294967296
      return nxt
  ```

  `_imul(x, y)` is `(x * y) & 0xFFFFFFFF`, the 32-bit wraparound of `Math.imul`.
- `paired_bootstrap(p: dict) -> dict`.
  - Inputs: `seed`, `replicates` (≥ 10 000), `comparisonsM` (≥ 1), `minBenefit`, `scoreMin` (default 0), `scoreMax` (default 1), `registeredDomains`, and `tasks[{groupId, domain, baselineSeeds, candidateSeeds}]`.
  - Output: `{ok, ciLower, ciUpper, candCoverage, baseCoverage, conservativeSensitivity, reason}`.
  - Algorithm:
    - A task mean is `None` if its seed list is empty or any entry is null or non-finite.
    - Sensitivity uses `(cMean ?? scoreMin) − (bMean ?? scoreMax)`.
    - Paired deltas are grouped by `(domain, groupId)`. Each domain needs ≥ 2 groups, else reason `INSUFFICIENT_GROUPS`.
    - Each replicate resamples groups per domain, in registered order, as `gs[int(rng()*ng)]`.
    - With `alpha = 0.05/M`: `ciLower = boot[floor(alpha/2*R)]` and `ciUpper = boot[min(R−1, floor((1−alpha/2)*R))]`.
    - Pass iff `ciLower > minBenefit and candCoverage >= baseCoverage and conservativeSensitivity > 0`.
- `decide_evidence(inp: dict) -> dict` returns `EvidenceDecision = {decision: "hold"|"reject"|"eligible"; policyValid: bool; evidenceSource: "none"|"official_and_internal"|"internal_only"; reasonCodes: [str]; preservedOriginalVerdict?: "FAIL"; fetchedRestrictedAssets?: False; retryScheduled?: bool; suspendActiveCanary?: bool; fallbackToPreviousRelease?: bool}`.
  - It never sees the risk class.
  - Precedence:
    1. Policy missing, conflicting or without a version → hold, `policyValid: False`.
    2. `devGroups ∩ holdoutGroups` → reject, `GROUP_LEAKAGE_DETECTED`.
    3. Any external FAIL → reject, with `preservedOriginalVerdict: "FAIL"` and the canary flags.
    4. `parentDigest != liveParentDigest` → hold.
    5. Missing negative controls → hold.
    6. Internal L0/L1/L2 FAIL → reject.
    7. Bootstrap not passing → hold.
    8. The latest external status:
       - PASS → `official_and_internal`.
       - BLOCKED_LICENSE: legally mandatory → hold; not in the allowed fallbacks → hold; otherwise `internal_only`.
       - INFRA_ERROR: agent crash → hold; below the retry limit → hold with `retryScheduled`; verified outage with `BLOCKED_INFRA` allowed → `internal_only`; otherwise hold.
       - UNSUPPORTED_DOMAIN: registered before execution → `internal_only`; otherwise hold.
       - None → hold, `MISSING_EXTERNAL_STATE`.
       - Any other status → hold, `EXTERNAL_<status>`.
    9. Otherwise eligible.
  - A `reject` or `hold` result forces `evidenceSource: "none"`.
- `new_evaluation_id() -> str` returns `"eval-" + uuid4().hex`.

- [ ] **Step 1: Write the failing tests**:
  - `test_mulberry32_matches_js`: the first 5 draws for seed 42 equal the values printed by `node -e` with the JS formula. Hardcode them after running it once.
  - `test_bootstrap_example`: reproduces `bootstrapExample` in `rust-lightweight-agent/benchmarks/achl/qualification-cases.json` (same `ciLower`).
  - `test_missing_grade_lowers_coverage_holds`.
  - `test_zero_score_is_valid_not_missing`.
  - One test per external status branch above.
- [ ] **Step 2: Run** `py -3.12 -m unittest discover -s learner/tests -p test_qualify.py -v`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): D-5 evidence decision and paired cluster bootstrap`.

