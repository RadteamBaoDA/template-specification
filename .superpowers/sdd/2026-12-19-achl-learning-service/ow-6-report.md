# OW6 report: N-1, N-2, N-3 (branch achl/ow6, commit 176648f)

## Changes
- **N-1 (fixed)** `sample-code/app/achl/rollout.ts` tick: `candidateOpRate` and `stableOpRate` now divide by `assigned - absent` (zero-guarded). Absent (in-flight) runs are excluded from both arms; the candidate's in-flight runs still freeze via `missingCheckDelta`.
  - New test `N-1: a stable in-flight (absent) run does not lower stable's operational rate` (rollout.test.ts). Written first: failed on the unfixed code (`expected 20 to be 5`), passes after the fix.
- **N-2 (fixed)** `I-2` tick test: seeding wrapped in `tx(db, ...)` (imported from app/achl/db.ts); interrupted runs reduced 400 -> 100 and the test renamed to match; `30_000` timeout override removed. Still holds: candidate op 100/200 = 0.5 vs stable 1.0.
  - Reason for the reduction: with the `tx` wrap alone, the test still took ~5.2 s in the full parallel suite and hit vitest's default 5 s timeout. The 1000 stable-arm seed inserts were the remaining cost, so the whole seeding now runs in one `tx`.
- **N-3 (fixed)** comments on `LedgerCounts.interrupted` (now covers receipted infra failures and timeouts) and `receipted` (tick reads it as `?? 0`).

## Test counts
- `npx vitest run tests/achl/rollout.test.ts`: 89 passed (89).
- `npx vitest run` (full): 34 files, 706 passed (706).
- `npx tsc --noEmit`: exit 0.
- Isolated `I-2 ... 100 interrupted` test: ~0.8 s (was ~3.5 s for 400 runs).
