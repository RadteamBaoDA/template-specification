# dbg-agent-test report

Status: fixed (symptom 2); symptom 1 not reproducible. Branch achl/dbg-agent-test, worktree achl-dbg.

## Symptom 2 root cause (test race, not product code)
Test "denies an unanswered request at the deadline..." sent frames, then slept a fixed 60ms and asserted the deny was sent
(deadline 20ms). RunService.drive() consumes frames asynchronously (async generator), so scheduleExpiry's 20ms timer is created
after the test's 60ms timer started. Instrumented failing full run (file log):
`TEST recv-done t=3879.3` -> `DBG sched ... 20 t=3922.2` (43ms late, CPU contention from 28 parallel files) -> `TEST waited t=3949.3`
-> `DBG expire t=4106.9`. 20ms timer set at 3922 fires >3942 vs test wake 3939: test loses. The "database is not open"
unhandled error is the late expire firing after fx.close() — a consequence. Passing runs: expire fired within the test.
app/runs.ts and app/agent.ts deadline handling is correct; no regression from T15/T17 merges.

## Fix
tests/agent.test.ts: replace fixed sleep with `vi.waitFor(() => response sent)`. A condition wait, not a looser timeout.

## Symptom 1 (collection TypeError 'config')
Not reproducible in a fresh worktree after `npm ci` (alone x3+ pass, also in the original achl worktree, 38/38). No second vitest copy
exists (no web/node_modules, no parent node_modules; one vitest 5.1.2). The error pattern (describe called with no runner) is
typical of the file being run while a concurrent vitest/stale install state exists in the feat worktree; environmental, unconfirmed.

## Runs
- agent.test.ts alone: 38/38 x3
- full `npx vitest run`: 656/656 x3 (before fix, 2 of 5 failed with instrumentation)
- `npm run typecheck`: clean
