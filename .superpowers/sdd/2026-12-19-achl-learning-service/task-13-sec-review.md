# Task 13 SEC review — a171fa2..e017348 (achl/t13-sec)

Reviewer: analyst (read-only). Scope: approve/reactivate bypass of `restorable()` checks (MEDIUM finding).

## Spec compliance

| Constraint | Status | Evidence |
|---|---|---|
| Revoked item never served again, on any path into canary/stable | ✅ | Every writer of a canary/stable status or of candidate/stable digests checked: admin approve (admin.ts:184, re-check inside the CAS tx), reactivation (releases.ts:377, inside tx), automatic admission (rollout.ts:308-312), promotion (rollout.ts:270-273), admin rollback / isolation fallback / erasure fallback (unchanged `restorable()` = retired && `servableContent`), seed baseline (releases.ts:679, only `candidate -> stable` on first seed; a revoked seed release is already `suspended` and the deployment row exists). `resolve.ts` serves by status only, which `revokeItem`/`erase` change atomically. |
| Checks inside the committing tx, or residual justified | ✅ | Approve and reactivate: inside tx. Admission and promotion: outside tx, but (a) node:sqlite is synchronous and the BE is the only writer, so nothing interleaves; (b) revocation and erasure always suspend the release, and `setReleaseStatus` inside the tx rejects `suspended -> canary/stable` (TRANSITIONS), rolling the CAS back. |
| Every status transition audited | ✅ | New transitions go through `setReleaseStatus` (`CONTENT_NOT_SERVABLE`); the deployment clear in `promote` is audited by `clearCandidate`. Refusals (409) change no status. |
| AR-1: errors carry ids/enums only | ✅ | `release_not_restorable` (409); reason `CONTENT_NOT_SERVABLE`. |
| No regression to existing behaviour | ❌ | See I-1: a revoked item that lives only in a retired ancestor now blocks all future releases in the cell. |

## Findings

### Critical
None.

### Important

**I-1 — Suspended-ancestor check now blocks clean descendants of the served stable release (liveness regression).**
`releases.ts:399-404`: `servableContent` fails when any ancestor is `suspended`. Before this commit only `restorable()` (rollback/fallback to a retired release) applied that rule. Now admission, approval and promotion apply it too. But `revokeItem` suspends only releases that *reference* the item (spec: "Revoking an item suspends every release that references it"). It does not touch their descendants. Reproduced with a tsx probe against the real modules:
- A (baseline, `workbook-enumerate@1`) stable → B (`workbook-reconcile@1`, parent A) promoted, A retired. This is the spec's live-loop scenario (cheap arm switches skill).
- `revokeItem("workbook-enumerate@1")` → A `suspended`, B stays `stable` and keeps serving (correct per spec).
- New R1 candidate C (parent B, items base prompt + reconcile, all approved) → `tick` suspends C with `CONTENT_NOT_SERVABLE`. `servableContent(B)` is also false.

Every later candidate in that cell fails the same way: auto-admitted ones are suspended, R2 approvals return 409 `release_not_restorable`, and a canary already running on B is suspended at its 100 % promotion. A cannot be reactivated because its item is revoked, so the cell's learning is blocked for good, while the 409/reason wrongly tells the operator that the candidate's own content is unservable.
The ancestor check adds nothing on the new paths. `erase` already suspends descendants with `ERASE_PARENT_LINEAGE`, which the status/TRANSITIONS guard blocks. Erased-study items are `suspended` (caught by the item check), and erased evaluation/study rows are caught by the evidence check. Approval and admission also require `parent === stable_digest`, and that release is live.
**Fix:** keep the parent-chain loop in `restorable()` only, so rollback/fallback keeps its rule. Limit `servableContent` to the release's own content: items approved, and study/evaluation rows present. Add a regression test for the case above: retired ancestor suspended by revocation, clean R1 descendant of the stable release is admitted to canary.

### Minor

**M-1 — Promotion/admission checks sit outside their tx.** `rollout.ts:270-273` and `rollout.ts:308-312`. These are safe today for the reasons in the table. For uniformity with admin approve (admin.ts:184), move `servableContent` inside the `tx` in `promote` and `admitCandidates` and return early. This costs nothing and keeps the invariant if a second writer ever appears. Optional.

**M-2 — Test gaps/weak assertions** (`tests/achl/rollout.test.ts`):
- No test covers the `promote()` `CONTENT_NOT_SERVABLE` path (rollout.ts:270), the only new branch with no test.
- `:1033` asserts `not.toBe("canary")` and a null candidate. Assert `toBe("suspended")` and one `CONTENT_NOT_SERVABLE` audit row, so the test pins the intended disposition and not just "something other than canary". (The test does run: the helper yields R1 releases that existing tests admit at :748, and the implementer reports it was RED.)
- `:1011` and `:1033` revoke by raw `UPDATE`, bypassing `revokeItem`. That state cannot occur in one process because `revokeItem` suspends the release first. It is acceptable as defence in depth, but say so in a comment. Item 1 above covers the reachable variant (evidence erased).

## What was verified
- Read admin.ts (approve, rollback, safety), releases.ts (TRANSITIONS, setReleaseStatus, reactivateRelease, restorable, servableContent, revokeItem, casDeployment, liveRelease, seed), rollout.ts (applySafety, promote, admitCandidates, tick, revertDeployments), resolve.ts, and retention.ts `erase`.
- Grepped every writer of `canary`/`stable` status and of `stable_digest`/`candidate_digest`. No unguarded path remains.
- Regression (3): an intact suspended release still reactivates (test :1003). Rollback and erasure fallback are unchanged (`restorable` keeps the same semantics).
- `npx vitest run tests/achl/rollout.test.ts`: 72/72 pass.
- I-1 was reproduced with a scratch tsx script, nothing written to the repo.

## Verdict
**CHANGES REQUIRED.** Fix I-1. M-1 and M-2 are recommended.

## Re-review r1 (e017348..7086301)

**Verdict: APPROVED** (Critical 0, Important 0, Minor 0)

- I-1 fixed: `servableContent` (releases.ts) now checks own items + study/evaluation rows only. The suspended-ancestor loop moved into `restorable()`, which still requires `retired` and `servableContent`, then refuses on any suspended ancestor (rollback/fallback callers admin.ts:233, rollout.ts:243/443 unchanged). Regression test (retired ancestor suspended, clean R1 descendant of stable admitted to canary) added.
- M-1 fixed: promote and admitCandidates check inside the tx. The early return commits suspend + `clearCandidate` + audit together (no half-written state; `tx` commits on a normal return, and nested tx calls join the outer one).
- M-2 fixed: the admission test asserts `suspended` + one `CONTENT_NOT_SERVABLE` audit row, a promote-path test was added, and the raw-UPDATE tests carry defence-in-depth comments.
- `npx vitest run tests/achl/rollout.test.ts`: 74/74 pass.

