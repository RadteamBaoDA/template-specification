# Task 13 SEC fix report
Commit: see `git log` on achl/t13-sec ("fix(achl): refuse reactivation and approval of releases with revoked content").

## Changed
- releases.ts: new `servableContent(db, release)` (items approved, study/evaluation evidence present, no suspended ancestor), extracted from `restorable()`; `restorable()` = retired && servableContent. `reactivateRelease` throws `release_not_restorable` when it fails.
- admin.ts: approve maps that error to 409 `release_not_restorable`; review->canary re-checks the predicate inside the CAS transaction (release stays review, deployment untouched).
- rollout.ts: `admitCandidates` suspends a candidate with `CONTENT_NOT_SERVABLE` before admission; `promote` (canary->stable) suspends+clears the candidate with `CONTENT_NOT_SERVABLE`.

## Paths audited
Callers of setReleaseStatus into canary/stable: admin approve (fixed), admitCandidates (fixed), promote (fixed), admin rollback and rollout isolation/erase fallback (already use restorable -> now servableContent). No other callers move a release to canary/stable (TRANSITIONS also allows candidate->stable but nothing calls it).

## TDD
RED: 4 of 5 new tests failed (SEC describe in tests/achl/rollout.test.ts: revoked-suspended approve, revoked-after-reactivation approve, missing evaluation, automatic admission); the intact-items test passed (existing behaviour).
GREEN: all pass. Full `npx vitest run`: 27 files, 648 tests passed. `npm run typecheck` clean.

## Concerns
- promote()'s check runs outside its tx (same as existing stale-parent check); revokeItem would still suspend a canary in the same tick path, so window is tiny.
- Erasure of a study/evaluation row after reactivation is covered only by the approve re-check.

## Round 1

- I-1: `servableContent` now checks only own content (items approved, study/evaluation rows present); the suspended-ancestor loop moved into `restorable()` only.
- M-1: `promote` and `admitCandidates` run `servableContent` inside their `tx` with early return (admin approve already did).
- M-2: new promote `CONTENT_NOT_SERVABLE` test; admission test asserts `suspended` + exactly one `CONTENT_NOT_SERVABLE` audit row; defence-in-depth comments on raw-UPDATE revocation tests.
- RED (e017348 logic): new regression test "a revoked item in a retired ancestor does not block a clean descendant..." failed: expected 'suspended' to be 'canary'. (Promote test passed already on old code — it pins the branch.)
- GREEN: `npx vitest run` 27 files / 650 tests pass; `npm run typecheck` clean. No flaky reruns needed.
