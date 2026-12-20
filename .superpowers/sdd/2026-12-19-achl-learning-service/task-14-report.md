# Task 14 report: qualify.py (D-5 evidence decision and paired cluster bootstrap)

**Status:** DONE

**Commit:** `9681c38` on branch `achl/t14` (worktree `D:/Project/AIProject/template-specification/.worktrees/achl-t14`)
Message: `feat(achl): D-5 evidence decision and paired cluster bootstrap`, trailer `Co-Authored-By: Claude Haiku 5.5 <noreply@anthropic.com>`.
Commit contains 3 files only (`__init__.py`, `qualify.py`, `tests/test_qualify.py`). A first commit accidentally included `__pycache__/*.pyc`; amended before reporting, and the pycache dirs were deleted from the worktree.

## Files
- `sample-code/learner/achl_learner/__init__.py` (empty)
- `sample-code/learner/achl_learner/qualify.py`: `mulberry32`, `paired_bootstrap`, `decide_evidence`, `new_evaluation_id`. Stdlib only (`math`, `uuid`). No `harness2` import.
- `sample-code/learner/tests/test_qualify.py`: 32 tests. Uses a `sys.path` insert of `sample-code/learner`, so it runs without installing the package.

## TDD evidence
Node reference (seed 42, JS formula from the brief), hardcoded in `test_mulberry32_matches_js`:
```
[0.6011037519201636, 0.44829055899754167, 0.8524657934904099, 0.6697340414393693, 0.17481389874592423]
```
Reference `bootstrapExample` ciLower, computed by running the JS `evaluatePairedBootstrap` from `qualification.test.mjs` under node. The fixture has no recorded expected ciLower: `ciLower = 0.38125`, `ciUpper = 0.42777…`, `candCoverage = baseCoverage = 1`, `conservativeSensitivity = 0.4055…`, decision eligible.

RED (before implementation):
```
py -3.12 -m unittest discover -s sample-code/learner/tests -p "test_qualify.py" -v
ModuleNotFoundError: No module named 'achl_learner.qualify'
Ran 1 test ... FAILED (errors=1)
```
GREEN (after implementation):
```
Ran 32 tests in 0.201s
OK
```

## Implementation notes
- `paired_bootstrap` uses explicit left-to-right float accumulation, not `sum()`. Python 3.12's `sum()` uses compensated summation for floats, which would diverge from the JS reference bit-for-bit.
- Draw order matches JS: domains in registered order, groups in first-appearance order, `gs[int(rng()*ng)]`. Alpha, floor and clamp indices match the spec.
- Null/non-finite seeds make a task ungraded (`None`). Zero is a valid score, verified by a test.
- `decide_evidence` follows the precedence in the brief. The output never contains `review`, and risk class is never read.
- `reject` and `hold` results force `evidenceSource: "none"`.

## Self-review against the brief
- `policyValid` is False only for the policy-missing/conflicting/unversioned case, true otherwise.
- INFRA_ERROR: missing `retryCount` counts as 0. `retryScheduled` is set only for the below-limit hold.
- BLOCKED_LICENSE: `fetchedRestrictedAssets: False` is set only on the legally-mandatory hold.
- FAIL: `preservedOriginalVerdict`, `suspendActiveCanary` and `fallbackToPreviousRelease` are set on every FAIL reject. The latter two follow `activeCanary`.

## Concerns / deliberate choices
1. **Bootstrap gate when `internal.L2Bootstrap` is absent:** the gate is skipped, as in the JS mock. The brief's wording "Bootstrap not passing → hold" can also be read as requiring it. If the owner wants it required, that is a one-line change; `test_passing_bootstrap_is_eligible` and the absent case would need updating.
2. **Failure reason string:** `paired_bootstrap` reports `reason: "BOOTSTRAP_NOT_PASSING"` when the CI does not pass. The brief doesn't name one, so this is my choice. `"OK"` on pass.
3. **Test depends on a read-only fixture:** `test_bootstrap_example` reads `rust-lightweight-agent/benchmarks/achl/qualification-cases.json` from the worktree root. The file is only read, never edited.
4. **Branch/commit policy:** the brief said work on `achl/t14` in the worktree. The global constraints say `feat/achl-learning-service`. I followed the brief's explicit rule. The commit was made as the brief's Step 5 asks; no owner approval was requested in this run.
5. **Line endings:** git warned that LF will become CRLF on checkout. This is a normal `core.autocrlf` notice and nothing was changed about it.

## Test summary
32 tests, all pass with `py -3.12 -m unittest discover -s sample-code/learner/tests -p "test_qualify.py" -v`, run from the worktree root.

## Fix round 1
- qualify.py: stale-parent hold now fires when parent/live missing or different; negative controls must be `True`; missing L0/L1/L2 -> hold `INTERNAL_SUITE_MISSING` (after FAIL reject check); external status not matching `^[A-Z_]{1,32}$` -> `EXTERNAL_UNKNOWN`, None/missing -> `MISSING_EXTERNAL_STATE` (AR-1).
- Tests added: `test_missing_evidence_holds` (6 subtests: parentDigest, liveParentDigest, negativeControlsPresent, L0/L1/L2), `test_external_status_is_enum_only`.
- Command: `py -3.12 -m unittest discover -s sample-code/learner/tests -p "test_qualify.py" -v` -> `Ran 34 tests ... OK`.
- Fixture check (one-off): 20 cases; 3 decision mismatches (q-new-prompt-or-route-r2, q-transitive-exec-r3-ac23, q-unknown-diff-hold) are the riskClass/effectiveDiff-dependent ones, identical to pre-fix behaviour; other 17 match decision/evidenceSource.
- Note: initial red run was not captured (first invocation had a path error); tests were written before the fix.
