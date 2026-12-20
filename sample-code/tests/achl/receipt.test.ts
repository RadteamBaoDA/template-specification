import type { DatabaseSync } from "node:sqlite";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import {
  EventLedger,
  commitReceipt,
  expireProjections,
  rescanCommitted,
  sweepOutbox,
  validateProjection,
  type Lease,
  type LedgerEvent,
} from "../../app/achl/receipt.js";

const PROJECTION = { schema: 1, turns: 2, toolCalls: 3, inputTokens: 100, outputTokens: 20, usageKnown: true };

function lease(over: Partial<Lease> = {}): Lease {
  return { runId: "r1", attempt: 1, allocation: "a1", generation: 2, epoch: 1, policyRev: "p1", deploymentRev: "d1", templateId: "tpl-1", ...over };
}

function ev(seq: number, digest: string, over: Partial<LedgerEvent> = {}): LedgerEvent {
  return { seq, generation: 2, epoch: 1, digest, ...over };
}

function ledgerFor(l: Lease, events: LedgerEvent[]): EventLedger {
  const ledger = new EventLedger(l);
  for (const e of events) ledger.accept(e);
  return ledger;
}

type CommitOver = Partial<Parameters<typeof commitReceipt>[1]>;

function commit(db: DatabaseSync, l: Lease, events: LedgerEvent[], over: CommitOver = {}) {
  return commitReceipt(db, {
    lease: l,
    ledger: ledgerFor(l, events),
    outcome: "verified",
    code: "OK",
    firstCode: null,
    projection: PROJECTION,
    deletionConfirmed: true,
    ...over,
  });
}

// The lease row exists before any receipt; expiry is recorded against it.
function seedRun(db: DatabaseSync, l: Lease, leaseExpiresAt: number | null = 500): void {
  db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_expires_at) VALUES ('local', ?, ?, ?, ?, ?)").run(
    l.runId,
    l.attempt,
    l.generation,
    l.epoch,
    leaseExpiresAt,
  );
}

function count(db: DatabaseSync, table: string): number {
  return (db.prepare(`SELECT COUNT(*) AS n FROM ${table}`).get() as { n: number }).n;
}

let db: DatabaseSync;
beforeEach(() => {
  db = openAchlDb(":memory:");
});
afterEach(() => {
  db.close();
});

describe("lifecycle: receipts and ledger", () => {
  it("happy receipt", () => {
    const events = [ev(1, "d1"), ev(2, "d2"), ev(3, "d3")];
    const r = commit(db, lease(), events);
    expect(r).toMatchObject({
      disposition: "accepted",
      receiptAccepted: true,
      projectionAccepted: true,
      acceptedCount: 1,
      contiguousAckSeq: 3,
      deletionReconciled: true,
      collectionGapPersisted: false,
    });
    expect(count(db, "achl_receipt")).toBe(1);
    expect(count(db, "achl_outbox")).toBe(1);
    // Inline post-commit processing already marked the outbox row, so recovery finds nothing.
    expect(rescanCommitted(db)).toBe(0);
  });

  it("reordered events buffered", () => {
    const r = commit(db, lease(), [ev(3, "d3"), ev(1, "d1"), ev(2, "d2")]);
    expect(r).toMatchObject({ disposition: "accepted", receiptAccepted: true, projectionAccepted: true, acceptedCount: 1, contiguousAckSeq: 3 });
    expect(r.reasonCodes).toContain("REORDERED_BUFFERED");
  });

  it("seq gap 1-3 acks 1", () => {
    const r = commit(db, lease(), [ev(1, "d1"), ev(3, "d3")]);
    expect(r).toMatchObject({ disposition: "accepted", receiptAccepted: true, acceptedCount: 1, contiguousAckSeq: 1 });
  });

  it("duplicate contiguous", () => {
    const r = commit(db, lease(), [ev(1, "d1"), ev(1, "d1"), ev(2, "d2"), ev(2, "d2")]);
    expect(r).toMatchObject({ disposition: "deduplicated", receiptAccepted: true, projectionAccepted: true, acceptedCount: 1, contiguousAckSeq: 2 });
    expect(r.reasonCodes).toEqual(["DUPLICATE_IGNORED"]);
  });

  it("duplicate missing seq1", () => {
    const r = commit(db, lease(), [ev(2, "d2"), ev(2, "d2")]);
    expect(r).toMatchObject({ disposition: "deduplicated", receiptAccepted: true, acceptedCount: 1, contiguousAckSeq: 0 });
  });

  it("conflicting duplicate rejected", () => {
    const r = commit(db, lease(), [ev(1, "d1-orig"), ev(1, "d1-tampered")]);
    expect(r).toMatchObject({ disposition: "rejected", receiptAccepted: false, projectionAccepted: false, acceptedCount: 0, contiguousAckSeq: 0 });
    expect(r.reasonCodes).toEqual(["CONFLICTING_DUPLICATE"]);
    expect(count(db, "achl_receipt")).toBe(0);
    expect(count(db, "achl_outbox")).toBe(0);
  });

  it("stale generation after retry", () => {
    seedRun(db, lease());
    commit(db, lease(), [ev(1, "d1")], { outcome: "verified" });
    const before = db.prepare("SELECT accepted_attempt, outcome, code, projection FROM achl_receipt").all();

    const r = commit(db, lease(), [ev(1, "d1", { generation: 1 })], { outcome: "failed" });
    expect(r).toMatchObject({ disposition: "rejected", receiptAccepted: false, acceptedCount: 0 });
    expect(r.reasonCodes).toEqual(["STALE_GENERATION"]);
    expect(db.prepare("SELECT accepted_attempt, outcome, code, projection FROM achl_receipt").all()).toEqual(before);
    expect(count(db, "achl_outbox")).toBe(1);
  });

  it("stale epoch", () => {
    const r = commit(db, lease({ epoch: 3, policyRev: "p2", deploymentRev: "d2", allocation: "a2" }), [
      ev(1, "d1", { epoch: 2, policyRev: "p2", deploymentRev: "d2", allocation: "a2" }),
    ]);
    expect(r).toMatchObject({ disposition: "rejected", receiptAccepted: false, acceptedCount: 0, contiguousAckSeq: 0 });
    expect(r.reasonCodes).toEqual(["STALE_EPOCH"]);
  });

  it("fencing codes: binding, seq, future generation", () => {
    const l = lease({ policyRev: "p2" });
    expect(new EventLedger(l).accept(ev(1, "d1", { policyRev: "p1" }))).toEqual({ ok: false, code: "STALE_BINDING" });
    expect(new EventLedger(lease()).accept(ev(0, "d0"))).toEqual({ ok: false, code: "INVALID_SEQ" });
    expect(new EventLedger(lease()).accept(ev(1, "d1", { generation: 3 }))).toEqual({ ok: false, code: "INVALID_GENERATION" });
  });

  it("replay before expiry deduplicated", () => {
    seedRun(db, lease());
    commit(db, lease(), [ev(1, "d1")]);
    const r = commit(db, lease(), [ev(1, "d1")]);
    expect(r).toMatchObject({ disposition: "deduplicated", receiptAccepted: true, projectionAccepted: true, acceptedCount: 1, contiguousAckSeq: 1, collectionGapPersisted: false });
    expect(r.reasonCodes).toEqual(["REPLAY_IDEMPOTENT"]);
    expect(count(db, "achl_receipt")).toBe(1);
    expect(count(db, "achl_outbox")).toBe(1);
  });

  it("replay after expiry rejected", () => {
    seedRun(db, lease());
    commit(db, lease(), [ev(1, "d1")]);
    expireProjections(db, 1000);
    const r = commit(db, lease(), [ev(1, "d1")]);
    expect(r).toMatchObject({ disposition: "rejected", receiptAccepted: false, acceptedCount: 0, collectionGapPersisted: false });
    expect(r.reasonCodes).toEqual(["DUPLICATE_POST_EXPIRY"]);
    expect(count(db, "achl_gap")).toBe(0);
  });

  it("unprocessed after expiry persists gap", () => {
    seedRun(db, lease());
    expireProjections(db, 1000);
    const r = commit(db, lease(), [ev(1, "d1")]);
    expect(r).toMatchObject({ disposition: "rejected", receiptAccepted: false, acceptedCount: 0, collectionGapPersisted: true });
    expect(r.reasonCodes).toEqual(["UNPROCESSED_POST_EXPIRY_GAP"]);
    expect(db.prepare("SELECT reason_code FROM achl_gap").all()).toEqual([{ reason_code: "UNPROCESSED_POST_EXPIRY_GAP" }]);
    expect(count(db, "achl_receipt")).toBe(0);
  });

  it("no template → unverified", () => {
    const r = commit(db, lease({ templateId: null }), [ev(1, "d1")]);
    expect(r).toMatchObject({ disposition: "unverified", receiptAccepted: false, acceptedCount: 0 });
    expect(r.reasonCodes).toEqual(["NO_TEMPLATE_NO_AUTO_VERIFY"]);
    expect(count(db, "achl_receipt")).toBe(0);
  });

  it("killed before upload → incomplete", () => {
    const r = commit(db, lease(), [ev(1, "d1"), ev(2, "d2")], { killedBeforeUpload: true });
    expect(r).toMatchObject({ disposition: "incomplete", receiptAccepted: false, acceptedCount: 0, contiguousAckSeq: 2 });
    expect(r.reasonCodes).toEqual(["KILLED_BEFORE_UPLOAD"]);
    expect(count(db, "achl_receipt")).toBe(0);
  });

  it("invalid projection keeps receipt", () => {
    const r = commit(db, lease(), [ev(1, "d1")], { projection: { schema: 1, turns: -1, extraPrompt: "LEAKED" } });
    expect(r).toMatchObject({ disposition: "accepted", receiptAccepted: true, projectionAccepted: false, acceptedCount: 1, collectionGapPersisted: true });
    expect(r.reasonCodes).toEqual(["PROJECTION_REJECTED_GAP"]);
    expect(db.prepare("SELECT projection FROM achl_receipt").get()).toEqual({ projection: null });
    expect(db.prepare("SELECT reason_code FROM achl_gap").all()).toEqual([{ reason_code: "PROJECTION_REJECTED_GAP" }]);
  });

  it("crash after commit recovered by rescan", () => {
    const r = commit(db, lease(), [ev(1, "d1"), ev(2, "d2")], { deferProcessing: true });
    expect(r).toMatchObject({ disposition: "accepted", receiptAccepted: true, acceptedCount: 1, contiguousAckSeq: 2 });
    expect(rescanCommitted(db)).toBe(1);
    expect(rescanCommitted(db)).toBe(0);
    expect(count(db, "achl_receipt")).toBe(1);
  });

  it("lost wakeup recovered by sweeper", () => {
    const r = commit(db, lease(), [ev(1, "d1")], { deferProcessing: true });
    expect(r).toMatchObject({ disposition: "accepted", receiptAccepted: true, acceptedCount: 1, contiguousAckSeq: 1 });
    expect(sweepOutbox(db)).toBe(1);
    expect(sweepOutbox(db)).toBe(0);
  });

  it("gap row carries no payload", () => {
    const marker = "ZZ-PRIVATE-7781";
    commit(db, lease(), [ev(1, "d1")], { projection: { schema: 1, turns: -1, extraPrompt: marker } });
    const gaps = db.prepare("SELECT * FROM achl_gap").all();
    expect(gaps).toHaveLength(1);
    expect(Object.keys(gaps[0] as object).sort()).toEqual(["cell", "created_at", "id", "reason_code", "scope"]);
    expect(JSON.stringify(gaps)).not.toContain(marker);
    expect(JSON.stringify(db.prepare("SELECT * FROM achl_receipt").all())).not.toContain(marker);
  });
});

describe("fix round 1", () => {
  const g1 = () => lease({ generation: 1 });
  const g1ev = (seq: number, d: string) => ev(seq, d, { generation: 1 });

  it("DB fence A: gen-1 caller after gen-2 receipt is stale, not deduplicated", () => {
    seedRun(db, lease());
    commit(db, lease(), [ev(1, "d1")]);
    const r = commit(db, g1(), [g1ev(1, "d1")]);
    expect(r).toMatchObject({ disposition: "rejected", receiptAccepted: false, acceptedCount: 0 });
    expect(r.reasonCodes).toEqual(["STALE_GENERATION"]);
    expect(count(db, "achl_receipt")).toBe(1);
  });

  it("DB fence B: gen-1 commits first, gen-2 result is still accepted", () => {
    seedRun(db, lease());
    const stale = commit(db, g1(), [g1ev(1, "d1")]);
    expect(stale.reasonCodes).toEqual(["STALE_GENERATION"]);
    expect(count(db, "achl_receipt")).toBe(0);
    expect(commit(db, lease(), [ev(1, "d1")])).toMatchObject({ disposition: "accepted", acceptedCount: 1 });
    expect(db.prepare("SELECT generation, accepted_attempt FROM achl_receipt").get()).toEqual({ generation: 2, accepted_attempt: 1 });
  });

  it("DB fence: epoch behind and generation/epoch ahead", () => {
    seedRun(db, lease({ epoch: 2 }));
    expect(commit(db, lease(), [ev(1, "d1")]).reasonCodes).toEqual(["STALE_EPOCH"]);
    const l3 = lease({ generation: 3, epoch: 2 });
    expect(commit(db, l3, [ev(1, "d1", { generation: 3, epoch: 2 })]).reasonCodes).toEqual(["INVALID_GENERATION"]);
    expect(commit(db, lease({ epoch: 3 }), [ev(1, "d1", { epoch: 3 })]).reasonCodes).toEqual(["INVALID_EPOCH"]);
    expect(count(db, "achl_receipt")).toBe(0);
  });

  it("expireProjections honours its cutoff: fresh run kept, old one expired", () => {
    seedRun(db, lease(), Date.now() + 60_000);
    commit(db, lease(), [ev(1, "d1")]);
    expireProjections(db, Date.now());
    expect(commit(db, lease(), [ev(1, "d1")]).reasonCodes).toEqual(["REPLAY_IDEMPOTENT"]);
    expireProjections(db, Date.now() + 8 * 86_400_000);
    expect(commit(db, lease(), [ev(1, "d1")]).reasonCodes).toEqual(["DUPLICATE_POST_EXPIRY"]);
  });

  it("expireProjections expires a run whose lease expired", () => {
    seedRun(db, lease(), 500);
    expireProjections(db, 1000);
    expect(commit(db, lease(), [ev(1, "d1")]).reasonCodes).toEqual(["UNPROCESSED_POST_EXPIRY_GAP"]);
  });

  it("replay with different outcome, code or attempt is REPLAY_CONFLICT", () => {
    commit(db, lease(), [ev(1, "d1")]);
    for (const over of [{ outcome: "failed" }, { code: "OTHER" }, { firstCode: "FIRST" }] as CommitOver[]) {
      const r = commit(db, lease(), [ev(1, "d1")], over);
      expect(r).toMatchObject({ disposition: "rejected", receiptAccepted: false, acceptedCount: 0 });
      expect(r.reasonCodes).toEqual(["REPLAY_CONFLICT"]);
    }
    const r = commit(db, lease({ attempt: 2 }), [ev(1, "d1")]);
    expect(r.reasonCodes).toEqual(["REPLAY_CONFLICT"]);
    expect(count(db, "achl_receipt")).toBe(1);
  });

  it("replay reports projectionAccepted from the stored projection", () => {
    commit(db, lease(), [ev(1, "d1")], { projection: { schema: 1, turns: -1 } });
    const r = commit(db, lease(), [ev(1, "d1")], { projection: { schema: 1, turns: -1 } });
    expect(r).toMatchObject({ disposition: "deduplicated", projectionAccepted: false });
  });

  it("outcome must be one of the design enum", () => {
    expect(() => commit(db, lease(), [ev(1, "d1")], { outcome: "ok" as never })).toThrow("achl_invalid_reason_token");
    for (const o of ["verified", "incomplete", "failed", "cancelled", "expired", "killed"] as const) {
      expect(() => commit(db, lease({ runId: o }), [ev(1, "d1")], { outcome: o })).not.toThrow();
    }
  });
});

describe("validateProjection", () => {
  it("accepts only the numeric schema", () => {
    expect(validateProjection(PROJECTION).ok).toBe(true);
    expect(validateProjection({ ...PROJECTION, extra: 1 }).ok).toBe(false);
    expect(validateProjection({ ...PROJECTION, schema: 2 }).ok).toBe(false);
    expect(validateProjection({ ...PROJECTION, turns: -1 }).ok).toBe(false);
    expect(validateProjection({ ...PROJECTION, turns: 1e9 + 1 }).ok).toBe(false);
    expect(validateProjection({ ...PROJECTION, turns: 1.5 }).ok).toBe(false);
    expect(validateProjection({ ...PROJECTION, usageKnown: "yes" }).ok).toBe(false);
    expect(validateProjection(null).ok).toBe(false);
  });

  it("admits BE-only fields only in oneshot mode", () => {
    const be = { ...PROJECTION, outcome: "verified", code: "OK", firstCode: null, invalidCalls: 0, repairs: 1, durationMs: 250 };
    expect(validateProjection(be).ok).toBe(false);
    expect(validateProjection(be, { oneshot: true }).ok).toBe(true);
  });
});

describe("B11 fractional fence values are invalid, not stale", () => {
  it("rejects generation 1.5 and epoch 0.5 as INVALID_*", () => {
    expect(new EventLedger(lease()).accept(ev(1, "d", { generation: 1.5 }))).toMatchObject({ ok: false, code: "INVALID_GENERATION" });
    expect(new EventLedger(lease()).accept(ev(1, "d", { epoch: 0.5 }))).toMatchObject({ ok: false, code: "INVALID_EPOCH" });
  });
});
