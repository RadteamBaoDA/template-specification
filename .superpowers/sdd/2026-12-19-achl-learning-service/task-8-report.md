# Task 8 report: fenced receipt, event ledger, numeric projection

Status: DONE. Commit `f4b6930` on branch `achl/t8` (worktree `.worktrees/achl-t8/sample-code`).

## Files
- `app/achl/receipt.ts` (new): `Lease`, `LedgerEvent`, `EventLedger`, `validateProjection`, `commitReceipt`, `expireProjections`, `rescanCommitted`, `sweepOutbox`.
- `tests/achl/receipt.test.ts` (new): 20 tests, one per lifecycle scenario named in the brief, plus fencing-code, expiry-gap, payload-scan and projection-schema tests.
- `app/achl/db.ts` (additive): new table `achl_projection_expiry(scope, run_id, expired_at, PK(scope, run_id))` in `ACHL_SCHEMA`. No existing column changed.

## TDD evidence
- RED: `npx vitest run tests/achl/receipt.test.ts` failed at import (module missing), 0 tests run.
- GREEN: receipt tests 20/20 pass.
- Full `npx vitest run`: 12 files, 232 tests pass.
- `npm.cmd run typecheck`: clean.

## Semantics, mapped to lifecycle.json
- Fencing runs first, in the ledger. The first rejection poisons the ledger: disposition `rejected`, ack 0, nothing written. This covers STALE_GENERATION, INVALID_GENERATION, STALE_EPOCH, INVALID_EPOCH, STALE_BINDING, INVALID_SEQ, CONFLICTING_DUPLICATE.
- Then replay: an existing receipt gives `deduplicated` + REPLAY_IDEMPOTENT, or `rejected` + DUPLICATE_POST_EXPIRY if the run's projection is expired. No second receipt or outbox row is written.
- No receipt but projection expired gives `rejected` + UNPROCESSED_POST_EXPIRY_GAP and one gap row.
- No templateId gives `unverified`. killedBeforeUpload gives `incomplete`. Neither writes anything.
- Projection invalid: the receipt and outbox row are kept, projection stored as NULL, gap PROJECTION_REJECTED_GAP written, `projectionAccepted` false.
- Disposition follows the fixture: `deduplicated` if a duplicate was seen, the projection is valid and there was no reorder; otherwise `accepted`.
- Receipt, projection and outbox row are written in one `tx`. Inline post-commit processing then marks the outbox row. `rescanCommitted` and `sweepOutbox` recover unprocessed rows and return counts.

## Interface choices beyond the brief (decide whether to keep)
1. `ReceiptResult` gains `deletionReconciled` (= `deletionConfirmed`). The fixture's happy-case expectations include it.
2. `CommitInput` gains optional `cell` (default `"default"`, required by `achl_gap.cell`), `oneshot` (admits BE-only projection fields), and `failPostCommit` (test hook to simulate crash or dropped wakeup).
3. `expireProjections(db, now)` takes an explicit `now` and expires every run known from `achl_run` or `achl_receipt`. There is no per-run cutoff yet.
4. Scope is a module constant `"default"`.
5. `outcome` and `code`/`firstCode` must match `^[A-Za-z][A-Za-z0-9_]{0,63}$`, otherwise commitReceipt throws `achl_invalid_reason_token`. This keeps free text out of `achl_receipt`.
6. A missing `projection` (undefined) counts as accepted and stores NULL, matching fixture cases that give no projection.

## Concerns
- Fencing trusts the `Lease` snapshot passed in by the caller. It does not re-read `achl_run` generation/epoch inside the transaction. A DB row-level fence is a follow-up.
- "Unprocessed after expiry" is modelled as "no receipt and projection expired". The brief's wording ("outbox row not processed") can also mean a receipt whose outbox row is still pending. That case currently gives DUPLICATE_POST_EXPIRY, following the fixture's `alreadyCommitted` flag.
- Processing only marks outbox rows. No numeric bucket aggregation happens here.
- `achl_projection_expiry` is a new table, not in the brief. It is additive, and db.test.ts only checks `toContain`, so it still passes.
- Commit trailer: Co-Authored-By Claude Haiku 5.5 as instructed.
