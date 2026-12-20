# WP-2 review (learning loop) — a8d831b..4839464, branch achl/wp2

Reviewer: analyst (read-only). Sources: code-defects-triage.md §5/§6 WP-2, wp-2-report.md, review-a8d831b..4839464.diff, worktree source at 4839464, SPEC-ACHL-001 FR-REL-03/04/05, AC-17.

## Spec / triage compliance

| Item | Verdict | Note |
|---|---|---|
| B9 | **FAIL (spec)** | Implemented as the triage asked, but the triage fix is fail-open against FR-REL-05 / FR-REL-04 / AC-17. See F-1. |
| B10 | PASS | `/locked\|busy/i` skips the attempt count; test covers busy x2 + 1 real failure → no gap. Interaction with B9 in F-1. |
| B11 | **NOT DONE** | Skipped on a false premise. See F-2. |
| B12 | PASS | `Object.hasOwn`; test with `'constructor'`. |
| B13 | PASS | Lapsed re-lease now 409 `CELL_IN_CANARY`, same code/status `admitStudy` gives a fresh study (409, not 402). Check sits after the 412/`parent_not_live` checks, consistent with the new-study path. |
| B14 | PASS | `touch` before the idempotent return; `touch` itself is guarded by `status IN ('leased','reproduced')`, so a closed study is never extended and the later 409 `study_closed` has no side effect. |
| B15 | PASS | 404/413/400 audited with constant codes and `[]` ids: no path, body or message (AR-1 OK). Bearer middleware is the first `app.use` and runs before `express.json`, so unauthenticated callers only ever produce the pre-existing `auth_failed` row. |
| B16 | PASS | See adjudication below. |
| B17 | PASS | `app.locals.achlInflight` + `vi.waitFor(inflight==2)`; `queued` sets the count synchronously before awaiting, so the wait observes the real state. Default 1 s waitFor budget (F-4). |
| B18 | PASS | UPDATE dropped; report states the guard mutation now fails. |
| rollout.ts:32 | **Partial** | See F-3. |

### B9 adjudication (security review MEDIUM fail-open) — concern is valid

Direction: `bucketSignals` sets `monitoringMissing = completed > bucket runs`, with `completed = receipted`. Before: a receipt whose outbox row is still pending counted in `receipted` but had no bucket run, so `monitoringMissing` → `hold MONITORING_MISSING`, or `reverted MONITORING_MISSING_7D` at ≥168 h. After: pending rows leave `receipted`, so **MONITORING_MISSING becomes strictly less likely** (false at any moment when every missing projection is still pending).

Consequences:
- **Can advance a canary:** yes. With a pending row at tick time and the other gates met, `evaluateStage` now returns `stage_advance_eligible` (or promotes at 100 %), where before it held. The p95/token/missing-check guardrails are then computed on buckets that lack those runs. Quality and op-rate gates are unaffected (they read `achl_receipt`, not buckets).
- **Can avoid a revert:** yes. If rows stay pending (projector not draining; with B10, persistent `busy/locked` errors now retry forever and never become a processed `PROJECTION_FAILED_GAP`), `MONITORING_MISSING_7D` can never fire. In the extreme (all rows pending) the candidate arm has zero bucket runs → `p95Ratio = 1`, `tokenRatio = 1`, delta 0: every bucket guardrail passes vacuously.
- Exposure in practice is narrowed by inline projection in `commitReceipt` + the 5 s projector, so the usual window is a lag of seconds at a 60 s tick; persistent pending needs the projector to be failing without reaching a gap.

What the spec requires: FR-REL-05 "Absent receipts or **unknown monitoring data prevent expansion**"; AC-17 "incomplete monitoring **blocks advancement**"; FR-REL-04 "Missing monitoring **freezes expansion and reverts after one full unavailable window**". A pending projection is unknown monitoring data: it must freeze (hold), but must not by itself trigger the 7-day revert (that part of OW2 M-5(b) was a real defect). The change fixes the revert half and breaks the freeze half.

### B16 adjudication — compliant

§8 state diagram has `Held --> Evaluating` and `Evaluating --> Rejected`; FR-REL-02 "Held studies may resume on new independent evidence"; FR-EVL-06 "Resolve multiple results by rejection before hold before eligibility" and "Failure on any mandatory test prevents promotion". A held release re-posted with a failing L0–L2 gate therefore must become `rejected`; the old "first verdict stands" kept it `held` (re-qualifiable later), which contradicted FR-EVL-06. The decision is still computed server-side (`finalDecision` over BE-recorded holdout verdicts, DB risk class), `rejected`/`suspended`/`review` rows are not touched, and the content-addressed digest cannot auto-re-enter (FR-REL-02). The changed existing test is the correct expectation.

## Findings

| # | Sev | Where | Finding | Fix |
|---|---|---|---|---|
| F-1 | **Important** | `app/achl/rollout.ts:98,111` (+ `tick` :397) | B9 makes pending projections invisible to the monitoring gate: a canary can advance/promote while projections are pending, and a never-draining projector (incl. B10's endless busy retries) can never reach `MONITORING_MISSING_7D`. Violates FR-REL-05 / AC-17 (unknown monitoring data must block expansion). No tick-level test. | Count pending separately (`c.pending`). Pending → hold (e.g. `MONITORING_PENDING`, or reuse the `c.absent` freeze: `missingCheckDelta + (c.absent>0 \|\| c.pending>0 \|\| s.pending>0 ? 1 : 0)`), never revert. Pending older than one full window (FR-REL-04; e.g. outbox `created_at < now - 24h`) counts as missing again. Add a `tick` test: 169 h, gates met, one pending row → `hold`, not `reverted`, not advanced. |
| F-2 | Important (in-scope item not delivered) | `app/achl/receipt.ts:108-109` | B11 skipped with the claim "fence already returns INVALID_GENERATION for non-integer". It does not: `!isInteger(1.5)` enters the branch, then `1.5 < 2 ? "STALE_GENERATION" : …` returns **STALE_GENERATION** — exactly the triage repro. `lifecycle.json` has no fractional generation, so the triage precondition for dropping it does not hold. Same for epoch (:111-112). | `if (!Number.isInteger(e.generation)) return "INVALID_GENERATION";` before the `<` comparison; same for epoch; add the triage test. |
| F-3 | Minor | `app/achl/rollout.ts:32` | Comment now says "absent runs count in assigned", but `tick` computes the op rate as `verified / (assigned − absent)` (absent excluded). The comment is still wrong, in a new way. | "verified / (assigned − absent) per arm; interrupted and cancelled runs stay in the denominator, in-flight (absent) runs are excluded." |
| F-4 | Minor | `tests/achl/internal-api.test.ts:695` | `vi.waitFor` default timeout is 1 s; a slow second request under parallel load can still flake (much less often than 50 ms). | `vi.waitFor(..., { timeout: 4000 })` (test timeout is 5 s). |

## Verdict

**Changes required** — F-1 (spec-violating fail-open in the canary gate) and F-2 (B11 not delivered). F-3/F-4 can ride along.
