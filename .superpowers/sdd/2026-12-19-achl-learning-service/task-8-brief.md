### Task 8: Receipt, event ledger, projection and outbox (lifecycle semantics)

**Files:**
- Create: `app/achl/receipt.ts`, `tests/achl/receipt.test.ts`

**Interfaces:**
- Consumes: `tx` (Task 1).
- Produces:
  - `interface Lease {runId; attempt; allocation; generation; epoch; policyRev; deploymentRev; templateId: string | null}`.
  - `interface LedgerEvent {seq; generation; epoch; policyRev?; deploymentRev?; allocation?; digest}`.
  - `class EventLedger(lease)`:
    - `accept(e: LedgerEvent): {ok: true; duplicate: boolean; reordered: boolean} | {ok: false; code: "STALE_GENERATION"|"INVALID_GENERATION"|"STALE_EPOCH"|"INVALID_EPOCH"|"STALE_BINDING"|"INVALID_SEQ"|"CONFLICTING_DUPLICATE"}`.
    - `contiguousAckSeq: number`.
  - `validateProjection(raw: unknown): {ok: true; value: Projection} | {ok: false}`. It accepts only `{schema: 1, turns, toolCalls, inputTokens, outputTokens, usageKnown}` (plus the BE-only fields `outcome`, `code`, `firstCode`, `invalidCalls`, `repairs`, `durationMs` when called from `oneshot`). Integers must be ≥ 0 and ≤ 10⁹. Any extra key fails.
  - `commitReceipt(db, input: {lease; ledger: EventLedger; outcome: Outcome; code; firstCode: string | null; projection: unknown; deletionConfirmed: boolean; killedBeforeUpload?: boolean}): ReceiptResult`.
    - `ReceiptResult = {disposition: "accepted"|"deduplicated"|"rejected"|"unverified"|"incomplete"; receiptAccepted; projectionAccepted; acceptedCount: 0|1; contiguousAckSeq; collectionGapPersisted; reasonCodes: string[]}`.
    - One transaction writes the receipt, the projection and the outbox row. It is idempotent on `(runId)`: a replay returns `deduplicated` and `REPLAY_IDEMPOTENT`, and is never counted twice.
    - An invalid projection keeps the receipt and writes an `achl_gap(reason_code)` with no payload.
    - No `templateId` gives `unverified`, with reason `NO_TEMPLATE_NO_AUTO_VERIFY`.
    - `killedBeforeUpload` gives `incomplete`.
    - The order of checks follows the lifecycle case expectations (`rust-lightweight-agent/tests/fixtures/achl/lifecycle.json`).
  - `expireProjections(db, nowMs)`, `rescanCommitted(db): number` and `sweepOutbox(db): number`. These are the recovery entry points; the latter two report the recovered count.

- [ ] **Step 1: Write the failing tests.** One test per lifecycle scenario, by its case name, building inputs directly:
  - `happy receipt`, `reordered events buffered`, `seq gap 1-3 acks 1`, `duplicate contiguous`, `conflicting duplicate rejected`.
  - `stale generation after retry`: a generation 1 event arrives after the lease moved to generation 2. Expect rejected, `acceptedCount 0`, and the generation 2 receipt intact.
  - `stale epoch`, `replay before expiry deduplicated`, `replay after expiry rejected`, `unprocessed after expiry persists gap`.
  - `no template → unverified`, `invalid projection keeps receipt`, `crash after commit recovered by rescan`, `lost wakeup recovered by sweeper`.
  - `gap row carries no payload`: scan every column of `achl_gap` for the planted marker `ZZ-PRIVATE-7781`.
- [ ] **Step 2: Run** `npx vitest run tests/achl/receipt.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): fenced receipt, event ledger and numeric projection`.

