import type { DatabaseSync } from "node:sqlite";
import { nowMs, tx } from "./db.js";
import { SEED_SCOPE } from "./fixtures.js";
import { projectOutboxRow } from "./projector.js";

// One ACHL scope (`local`, spec §465). DEFAULT_CELL is only the placeholder for callers that pass no `cell` (unit tests); the one-shot always passes its real cell.
const DEFAULT_CELL = "default";
// Raw retention window (plan global constraints: raw 7 d).
const RAW_RETENTION_MS = 7 * 24 * 60 * 60 * 1000;

// Design §5.1 outcome enum.
export const ACHL_OUTCOMES = ["verified", "incomplete", "failed", "cancelled", "expired", "killed"] as const;
export type AchlOutcome = (typeof ACHL_OUTCOMES)[number];
function isOutcome(v: unknown): v is AchlOutcome {
  return typeof v === "string" && (ACHL_OUTCOMES as readonly string[]).includes(v);
}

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
    if (!Number.isInteger(e.generation)) return "INVALID_GENERATION";
    if (e.generation !== l.generation) return e.generation < l.generation ? "STALE_GENERATION" : "INVALID_GENERATION";
    if (!Number.isInteger(e.epoch)) return "INVALID_EPOCH";
    if (e.epoch !== l.epoch) return e.epoch < l.epoch ? "STALE_EPOCH" : "INVALID_EPOCH";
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
  outcome?: AchlOutcome;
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
    if (r.outcome !== undefined && !isOutcome(r.outcome)) return { ok: false };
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
  outcome: AchlOutcome;
  code: string;
  firstCode: string | null;
  projection: unknown;
  deletionConfirmed: boolean;
  killedBeforeUpload?: boolean;
  oneshot?: boolean;
  cell?: string;
  // Crash staging: skip inline post-commit processing to simulate a crash or a dropped wakeup.
  deferProcessing?: boolean;
}

interface Decision {
  result: ReceiptResult;
  outboxId: number | null;
}

function writeGap(db: DatabaseSync, cell: string, reason: string): void {
  db.prepare("INSERT INTO achl_gap(scope, cell, reason_code, created_at) VALUES (?, ?, ?, ?)").run(SEED_SCOPE, cell, reason, nowMs());
}

// Decides the lifecycle outcome and writes the receipt, projection and outbox row in one transaction.
export function commitReceipt(db: DatabaseSync, input: CommitInput): ReceiptResult {
  const { lease, ledger } = input;
  const cell = input.cell ?? DEFAULT_CELL;
  if (!isOutcome(input.outcome) || !isToken(input.code) || (input.firstCode !== null && !isToken(input.firstCode))) {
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

    // 2. DB fence: the lease must match the current (highest-attempt) run row; behind is stale, ahead is invalid.
    const cur = db
      .prepare("SELECT generation, epoch FROM achl_run WHERE scope = ? AND run_id = ? ORDER BY attempt DESC LIMIT 1")
      .get(SEED_SCOPE, lease.runId) as { generation: number; epoch: number } | undefined;
    if (cur) {
      if (lease.generation !== cur.generation) return reject(lease.generation < cur.generation ? "STALE_GENERATION" : "INVALID_GENERATION");
      if (lease.epoch !== cur.epoch) return reject(lease.epoch < cur.epoch ? "STALE_EPOCH" : "INVALID_EPOCH");
    }

    const stored = db
      .prepare("SELECT accepted_attempt, outcome, code, first_code, projection FROM achl_receipt WHERE scope = ? AND run_id = ?")
      .get(SEED_SCOPE, lease.runId) as
      | { accepted_attempt: number; outcome: string; code: string | null; first_code: string | null; projection: string | null }
      | undefined;
    const expired =
      db.prepare("SELECT 1 FROM achl_projection_expiry WHERE scope = ? AND run_id = ?").get(SEED_SCOPE, lease.runId) !== undefined;

    // 3. Replay and expiry. A replay never inserts a second receipt or outbox row; it must match the stored receipt exactly.
    if (stored) {
      if (expired) return reject("DUPLICATE_POST_EXPIRY");
      if (
        stored.accepted_attempt !== lease.attempt ||
        stored.outcome !== input.outcome ||
        stored.code !== input.code ||
        stored.first_code !== input.firstCode
      ) {
        return reject("REPLAY_CONFLICT");
      }
      return {
        result: {
          disposition: "deduplicated",
          receiptAccepted: true,
          projectionAccepted: stored.projection !== null,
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

    // 4. Server-side template authorization.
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

    // 5. Kill versus final upload.
    if (input.killedBeforeUpload) {
      db.prepare("UPDATE achl_run SET terminal_state = 'killed' WHERE scope = ? AND run_id = ? AND terminal_state IS NULL").run(SEED_SCOPE, lease.runId);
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

    // 6. Projection: an invalid one keeps the receipt and records a gap; an absent one is not validated.
    const proj = input.projection === undefined ? { ok: true as const, value: null } : validateProjection(input.projection, { oneshot: input.oneshot });
    const projOk = proj.ok;
    const reasons: string[] = [];
    if (!projOk) reasons.push("PROJECTION_REJECTED_GAP");
    if (ledger.hadReorder) reasons.push("REORDERED_BUFFERED");
    if (ledger.hadDuplicate && reasons.length === 0) reasons.push("DUPLICATE_IGNORED");
    if (reasons.length === 0) reasons.push("RECEIPT_COMMITTED");
    const disposition: Disposition = ledger.hadDuplicate && projOk && !ledger.hadReorder ? "deduplicated" : "accepted";

    db.prepare(
      "INSERT INTO achl_receipt(scope, run_id, accepted_attempt, generation, outcome, code, first_code, projection, idempotency_key, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    ).run(
      SEED_SCOPE,
      lease.runId,
      lease.attempt,
      lease.generation,
      input.outcome,
      input.code,
      input.firstCode,
      proj.ok && proj.value ? JSON.stringify(proj.value) : null,
      `${lease.runId}:${lease.attempt}`,
      nowMs(),
    );
    const outbox = db.prepare("INSERT INTO achl_outbox(scope, receipt_run_id, created_at) VALUES (?, ?, ?)").run(SEED_SCOPE, lease.runId, nowMs());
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

  const outboxId = decision.outboxId;
  if (outboxId !== null && !input.deferProcessing) {
    try {
      tx(db, () => processOutbox(db, outboxId));
    } catch {
      // the receipt is durable; the projector timer / rescanCommitted recovers the unprocessed row
    }
  }
  return decision.result;
}

// Post-commit step for one outbox row: projects it into achl_bucket. Callers wrap it in a transaction.
function processOutbox(db: DatabaseSync, id: number): number {
  return projectOutboxRow(db, id);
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

// Expires receipts older than the raw retention window and runs whose lease has expired by `now`.
export function expireProjections(db: DatabaseSync, now: number): void {
  tx(db, () => {
    db.prepare(
      "INSERT OR IGNORE INTO achl_projection_expiry(scope, run_id, expired_at) SELECT scope, run_id, ? FROM achl_run WHERE lease_expires_at IS NOT NULL AND lease_expires_at <= ?",
    ).run(now, now);
    db.prepare(
      "INSERT OR IGNORE INTO achl_projection_expiry(scope, run_id, expired_at) SELECT scope, run_id, ? FROM achl_receipt WHERE created_at <= ?",
    ).run(now, now - RAW_RETENTION_MS);
  });
}
