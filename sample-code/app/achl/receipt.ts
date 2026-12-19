import type { DatabaseSync } from "node:sqlite";
import { nowMs, tx } from "./db.js";

// ponytail: single scope and cell until the multi-tenant learning cells land; callers may pass `cell`.
const SCOPE = "default";
const DEFAULT_CELL = "default";

export interface Lease {
  runId: string;
  attempt: number;
  allocation: string;
  // Current fence values; an event must match them exactly.
  generation: number;
  epoch: number;
  policyRev: string;
  deploymentRev: string;
  templateId: string | null;
}

export interface LedgerEvent {
  seq: number;
  generation: number;
  epoch: number;
  policyRev?: string;
  deploymentRev?: string;
  allocation?: string;
  digest: string;
}

export type FenceCode =
  | "STALE_GENERATION"
  | "INVALID_GENERATION"
  | "STALE_EPOCH"
  | "INVALID_EPOCH"
  | "STALE_BINDING"
  | "INVALID_SEQ"
  | "CONFLICTING_DUPLICATE";

export type AcceptResult =
  | { ok: true; duplicate: boolean; reordered: boolean }
  | { ok: false; code: FenceCode };

// Per-run event ledger. A fencing failure poisons the whole run: the first rejection wins and the ack stays 0.
export class EventLedger {
  private readonly seen = new Map<number, string>();
  private lastSeq = 0;
  private duplicate = false;
  private reordered = false;
  private rejection: FenceCode | null = null;

  constructor(private readonly lease: Lease) {}

  get rejectedCode(): FenceCode | null {
    return this.rejection;
  }

  get hadDuplicate(): boolean {
    return this.duplicate;
  }

  get hadReorder(): boolean {
    return this.reordered;
  }

  get contiguousAckSeq(): number {
    if (this.rejection) return 0;
    let n = 0;
    while (this.seen.has(n + 1)) n += 1;
    return n;
  }

  accept(e: LedgerEvent): AcceptResult {
    if (this.rejection) return { ok: false, code: this.rejection };
    const fenced = this.fence(e);
    if (fenced) {
      this.rejection = fenced;
      return { ok: false, code: fenced };
    }
    const reorderedNow = e.seq < this.lastSeq;
    if (reorderedNow) this.reordered = true;
    this.lastSeq = e.seq;
    const prior = this.seen.get(e.seq);
    if (prior !== undefined) {
      if (prior !== e.digest) {
        this.rejection = "CONFLICTING_DUPLICATE";
        return { ok: false, code: this.rejection };
      }
      this.duplicate = true;
      return { ok: true, duplicate: true, reordered: reorderedNow };
    }
    this.seen.set(e.seq, e.digest);
    return { ok: true, duplicate: false, reordered: reorderedNow };
  }

  private fence(e: LedgerEvent): FenceCode | null {
    const l = this.lease;
    if (!Number.isInteger(e.generation) || e.generation !== l.generation) {
      return e.generation < l.generation ? "STALE_GENERATION" : "INVALID_GENERATION";
    }
    if (!Number.isInteger(e.epoch) || e.epoch !== l.epoch) {
      return e.epoch < l.epoch ? "STALE_EPOCH" : "INVALID_EPOCH";
    }
    if (
      (e.policyRev !== undefined && e.policyRev !== l.policyRev) ||
      (e.deploymentRev !== undefined && e.deploymentRev !== l.deploymentRev) ||
      (e.allocation !== undefined && e.allocation !== l.allocation)
    ) {
      return "STALE_BINDING";
    }
    if (!Number.isInteger(e.seq) || e.seq < 1) return "INVALID_SEQ";
    return null;
  }
}

export interface Projection {
  schema: 1;
  turns: number;
  toolCalls: number;
  inputTokens: number;
  outputTokens: number;
  usageKnown: boolean;
  outcome?: string;
  code?: string;
  firstCode?: string | null;
  invalidCalls?: number;
  repairs?: number;
  durationMs?: number;
}

const BASE_COUNTS = ["turns", "toolCalls", "inputTokens", "outputTokens"] as const;
const BE_COUNTS = ["invalidCalls", "repairs", "durationMs"] as const;
const BE_TOKENS = ["outcome", "code"] as const;
const TOKEN = /^[A-Za-z][A-Za-z0-9_]{0,63}$/;

function isCount(v: unknown): v is number {
  return typeof v === "number" && Number.isInteger(v) && v >= 0 && v <= 1e9;
}

function isToken(v: unknown): v is string {
  return typeof v === "string" && TOKEN.test(v);
}

// Numeric-only schema: any extra key, free text or out-of-range number fails. BE-only fields are admitted for oneshot.
export function validateProjection(raw: unknown, opts: { oneshot?: boolean } = {}): { ok: true; value: Projection } | { ok: false } {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return { ok: false };
  const r = raw as Record<string, unknown>;
  const base = ["schema", "usageKnown", ...BASE_COUNTS];
  const allowed = opts.oneshot ? [...base, ...BE_COUNTS, ...BE_TOKENS, "firstCode"] : base;
  if (Object.keys(r).some((k) => !allowed.includes(k))) return { ok: false };
  if (r.schema !== 1 || typeof r.usageKnown !== "boolean") return { ok: false };
  if (!BASE_COUNTS.every((k) => isCount(r[k]))) return { ok: false };
  if (opts.oneshot) {
    if (r.outcome !== undefined && !isToken(r.outcome)) return { ok: false };
    if (r.code !== undefined && !isToken(r.code)) return { ok: false };
    if (r.firstCode !== undefined && r.firstCode !== null && !isToken(r.firstCode)) return { ok: false };
    if (!BE_COUNTS.every((k) => r[k] === undefined || isCount(r[k]))) return { ok: false };
  }
  return { ok: true, value: r as unknown as Projection };
}

export type Disposition = "accepted" | "deduplicated" | "rejected" | "unverified" | "incomplete";

export interface ReceiptResult {
  disposition: Disposition;
  receiptAccepted: boolean;
  projectionAccepted: boolean;
  acceptedCount: 0 | 1;
  contiguousAckSeq: number;
  collectionGapPersisted: boolean;
  deletionReconciled: boolean;
  reasonCodes: string[];
}

export interface CommitInput {
  lease: Lease;
  ledger: EventLedger;
  outcome: string;
  code: string;
  firstCode: string | null;
  projection: unknown;
  deletionConfirmed: boolean;
  killedBeforeUpload?: boolean;
  oneshot?: boolean;
  cell?: string;
  // Test hook: skip inline post-commit processing to simulate a crash or a dropped wakeup.
  failPostCommit?: boolean;
}

interface Decision {
  result: ReceiptResult;
  outboxId: number | null;
}

function writeGap(db: DatabaseSync, cell: string, reason: string): void {
  db.prepare("INSERT INTO achl_gap(scope, cell, reason_code, created_at) VALUES (?, ?, ?, ?)").run(SCOPE, cell, reason, nowMs());
}

// Decides the lifecycle outcome and writes the receipt, projection and outbox row in one transaction.
export function commitReceipt(db: DatabaseSync, input: CommitInput): ReceiptResult {
  const { lease, ledger } = input;
  const cell = input.cell ?? DEFAULT_CELL;
  if (!isToken(input.outcome) || !isToken(input.code) || (input.firstCode !== null && !isToken(input.firstCode))) {
    throw new Error("achl_invalid_reason_token");
  }

  const decision = tx<Decision>(db, () => {
    const ack = ledger.contiguousAckSeq;
    const deletionReconciled = input.deletionConfirmed;
    const reject = (reason: string, extra: Partial<ReceiptResult> = {}): Decision => ({
      result: {
        disposition: "rejected",
        receiptAccepted: false,
        projectionAccepted: false,
        acceptedCount: 0,
        contiguousAckSeq: ack,
        collectionGapPersisted: false,
        deletionReconciled,
        reasonCodes: [reason],
        ...extra,
      },
      outboxId: null,
    });

    // 1. Fencing: any rejection from the ledger ends the run with nothing written.
    if (ledger.rejectedCode) return reject(ledger.rejectedCode);

    const hasReceipt = db.prepare("SELECT 1 FROM achl_receipt WHERE scope = ? AND run_id = ?").get(SCOPE, lease.runId) !== undefined;
    const expired =
      db.prepare("SELECT 1 FROM achl_projection_expiry WHERE scope = ? AND run_id = ?").get(SCOPE, lease.runId) !== undefined;

    // 2. Replay and expiry. A replay never inserts a second receipt or outbox row.
    if (hasReceipt) {
      if (expired) return reject("DUPLICATE_POST_EXPIRY");
      return {
        result: {
          disposition: "deduplicated",
          receiptAccepted: true,
          projectionAccepted: true,
          acceptedCount: 1,
          contiguousAckSeq: ack,
          collectionGapPersisted: false,
          deletionReconciled,
          reasonCodes: ["REPLAY_IDEMPOTENT"],
        },
        outboxId: null,
      };
    }
    if (expired) {
      writeGap(db, cell, "UNPROCESSED_POST_EXPIRY_GAP");
      return reject("UNPROCESSED_POST_EXPIRY_GAP", { collectionGapPersisted: true });
    }

    // 3. Server-side template authorization.
    if (!lease.templateId) {
      return {
        result: {
          disposition: "unverified",
          receiptAccepted: false,
          projectionAccepted: false,
          acceptedCount: 0,
          contiguousAckSeq: ack,
          collectionGapPersisted: false,
          deletionReconciled,
          reasonCodes: ["NO_TEMPLATE_NO_AUTO_VERIFY"],
        },
        outboxId: null,
      };
    }

    // 4. Kill versus final upload.
    if (input.killedBeforeUpload) {
      return {
        result: {
          disposition: "incomplete",
          receiptAccepted: false,
          projectionAccepted: false,
          acceptedCount: 0,
          contiguousAckSeq: ack,
          collectionGapPersisted: false,
          deletionReconciled,
          reasonCodes: ["KILLED_BEFORE_UPLOAD"],
        },
        outboxId: null,
      };
    }

    // 5. Projection: an invalid one keeps the receipt and records a gap; an absent one is not validated.
    const proj = input.projection === undefined ? { ok: true as const, value: null } : validateProjection(input.projection, { oneshot: input.oneshot });
    const projOk = proj.ok;
    const reasons: string[] = [];
    if (!projOk) reasons.push("PROJECTION_REJECTED_GAP");
    if (ledger.hadReorder) reasons.push("REORDERED_BUFFERED");
    if (ledger.hadDuplicate && reasons.length === 0) reasons.push("DUPLICATE_IGNORED");
    if (reasons.length === 0) reasons.push("RECEIPT_COMMITTED");
    const disposition: Disposition = ledger.hadDuplicate && projOk && !ledger.hadReorder ? "deduplicated" : "accepted";

    db.prepare(
      "INSERT INTO achl_receipt(scope, run_id, accepted_attempt, outcome, code, first_code, projection, idempotency_key, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    ).run(
      SCOPE,
      lease.runId,
      lease.attempt,
      input.outcome,
      input.code,
      input.firstCode,
      proj.ok && proj.value ? JSON.stringify(proj.value) : null,
      `${lease.runId}:${lease.attempt}`,
      nowMs(),
    );
    const outbox = db.prepare("INSERT INTO achl_outbox(scope, receipt_run_id, created_at) VALUES (?, ?, ?)").run(SCOPE, lease.runId, nowMs());
    if (!projOk) writeGap(db, cell, "PROJECTION_REJECTED_GAP");

    return {
      result: {
        disposition,
        receiptAccepted: true,
        projectionAccepted: projOk,
        acceptedCount: 1,
        contiguousAckSeq: ack,
        collectionGapPersisted: !projOk,
        deletionReconciled,
        reasonCodes: reasons,
      },
      outboxId: Number(outbox.lastInsertRowid),
    };
  });

  if (decision.outboxId !== null && !input.failPostCommit) processOutbox(db, decision.outboxId);
  return decision.result;
}

// ponytail: "processing" only marks the outbox row; numeric bucket aggregation lands with the aggregate task.
function processOutbox(db: DatabaseSync, id: number): number {
  return Number(db.prepare("UPDATE achl_outbox SET processed_at = ? WHERE id = ? AND processed_at IS NULL").run(nowMs(), id).changes);
}

function drain(db: DatabaseSync, sql: string): number {
  return tx(db, () => {
    const rows = db.prepare(sql).all() as { id: number }[];
    let n = 0;
    for (const r of rows) n += processOutbox(db, r.id);
    return n;
  });
}

// Recovers receipts committed whose post-commit step never ran (crash after commit).
export function rescanCommitted(db: DatabaseSync): number {
  return drain(
    db,
    "SELECT o.id AS id FROM achl_outbox o JOIN achl_receipt r ON r.scope = o.scope AND r.run_id = o.receipt_run_id WHERE o.processed_at IS NULL",
  );
}

// Recovers outbox rows whose wakeup was lost.
export function sweepOutbox(db: DatabaseSync): number {
  return drain(db, "SELECT id FROM achl_outbox WHERE processed_at IS NULL");
}

// Expires projections for every known run. ponytail: no per-run cutoff yet; add a created_at cutoff with the retention job.
export function expireProjections(db: DatabaseSync, now: number): void {
  tx(db, () => {
    db.prepare("INSERT OR IGNORE INTO achl_projection_expiry(scope, run_id, expired_at) SELECT scope, run_id, ? FROM achl_run").run(now);
    db.prepare("INSERT OR IGNORE INTO achl_projection_expiry(scope, run_id, expired_at) SELECT scope, run_id, ? FROM achl_receipt").run(now);
  });
}
