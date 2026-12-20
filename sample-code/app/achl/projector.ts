import type { DatabaseSync } from "node:sqlite";
import { nowMs, tx } from "./db.js";
import { CHECK_CODES } from "./templates.js";

// Only quality codes count as failures; infrastructure codes leave the denominator (excluded).
export const QUALITY_CODES: ReadonlySet<string> = new Set(CHECK_CODES.map((c) => c.code));
export const EXCLUDED_CODES: ReadonlySet<string> = new Set([
  "CAPACITY",
  "INVALID_TOOL",
  "TIMEOUT",
  "POLICY_DENIED",
  "PROVIDER_ERROR",
  "CHECK_UNAVAILABLE",
  "CODE_NO_TESTS",
  "UNKNOWN",
]);

// Geometric histogram over total tokens: edge i = 64 * 1.05^i (inclusive upper bound) up to 256k, the last bin is
// open-ended. Adjacent bins are 5 % apart, finer than the 1.1 p95 gate. Counts only (AR-1).
export const TOKEN_EDGES: readonly number[] = Array.from({ length: Math.ceil(Math.log(4096) / Math.log(1.05)) + 1 }, (_, i) => 64 * 1.05 ** i);
export const HIST_BINS = TOKEN_EDGES.length + 1;
const LEGACY_EDGES = [1_000, 4_000, 16_000, 64_000]; // rows written before the geometric bins have 5 counts

export type BucketOutcome = "verified" | "failed" | "excluded";

/** Bin index of a token count. */
export function binOf(tokens: number): number {
  const i = TOKEN_EDGES.findIndex((edge) => tokens <= edge);
  return i === -1 ? TOKEN_EDGES.length : i;
}

/** A stored histogram as HIST_BINS counts. A legacy 5-bin row is coarse: each count moves to the bin of its upper bound. */
export function normalizeHist(h: number[]): number[] {
  if (h.length === HIST_BINS) return h;
  const out = new Array<number>(HIST_BINS).fill(0);
  h.forEach((n, i) => {
    const j = binOf(i < LEGACY_EDGES.length ? LEGACY_EDGES[i]! : 128_000); // the old open bin stood for 128k
    out[j] = (out[j] ?? 0) + n;
  });
  return out;
}

// Maps a receipt to bucket enums only. Any code outside the fixed sets is recorded as UNKNOWN (AR-1: no free text).
export function classify(outcome: string, code: string | null): { outcome: BucketOutcome; code: string } {
  if (outcome === "verified") return { outcome: "verified", code: "OK" };
  if (code !== null && QUALITY_CODES.has(code)) {
    // A check failure ends as incomplete or failed; either way it is a failure of that quality code.
    return { outcome: outcome === "incomplete" || outcome === "failed" ? "failed" : "excluded", code };
  }
  return { outcome: "excluded", code: code !== null && EXCLUDED_CODES.has(code) ? code : "UNKNOWN" };
}

interface ProjectRow {
  processed_at: number | null;
  scope: string;
  outcome: string;
  code: string | null;
  projection: string | null;
  created_at: number;
  cell: string | null;
  release_digest: string | null;
  bucket: number | null;
  origin: string | null;
}

// Projects one outbox row into achl_bucket and marks it processed. Caller owns the transaction. Idempotent: a processed row is a no-op.
export function projectOutboxRow(db: DatabaseSync, id: number): number {
  const row = db
    .prepare(
      `SELECT o.processed_at, o.scope, r.outcome, r.code, r.projection, r.created_at,
              a.cell, a.release_digest, a.bucket, a.origin
         FROM achl_outbox o
         JOIN achl_receipt r ON r.scope = o.scope AND r.run_id = o.receipt_run_id
         LEFT JOIN achl_assignment a ON a.scope = o.scope AND a.run_id = o.receipt_run_id
        WHERE o.id = ?`,
    )
    .get(id) as ProjectRow | undefined;
  if (!row || row.processed_at !== null) return 0;

  const mark = (): number => Number(db.prepare("UPDATE achl_outbox SET processed_at = ? WHERE id = ? AND processed_at IS NULL").run(nowMs(), id).changes);
  // A run with no assignment is not an experiment run: nothing to count.
  if (row.release_digest === null || row.cell === null || row.bucket === null || row.origin === null) return mark();

  const { outcome, code } = classify(row.outcome, row.code);
  const day = new Date(row.created_at).toISOString().slice(0, 10);

  let tokens: number | null = null;
  if (row.projection !== null) {
    const p = JSON.parse(row.projection) as { usageKnown?: unknown; inputTokens?: unknown; outputTokens?: unknown };
    if (p.usageKnown === true && typeof p.inputTokens === "number" && typeof p.outputTokens === "number") tokens = p.inputTokens + p.outputTokens;
  }

  const key = [row.scope, row.cell, row.release_digest, row.bucket, row.origin, day, code, outcome];
  const cur = db
    .prepare(
      "SELECT histogram FROM achl_bucket WHERE scope = ? AND cell = ? AND release_digest = ? AND cohort = ? AND origin = ? AND day = ? AND code = ? AND outcome = ?",
    )
    .get(...key) as { histogram: string | null } | undefined;
  const hist = cur?.histogram ? normalizeHist(JSON.parse(cur.histogram) as number[]) : new Array<number>(HIST_BINS).fill(0);
  if (tokens !== null) hist[binOf(tokens)] = (hist[binOf(tokens)] ?? 0) + 1;

  db.prepare(
    `INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs, usage_known_runs, sum_value, histogram, revision)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?, 0)
     ON CONFLICT(scope, cell, release_digest, cohort, origin, day, code, outcome) DO UPDATE SET
       runs = runs + 1,
       usage_known_runs = usage_known_runs + excluded.usage_known_runs,
       sum_value = sum_value + excluded.sum_value,
       histogram = excluded.histogram,
       revision = revision + 1`,
  ).run(...key, tokens === null ? 0 : 1, tokens ?? 0, JSON.stringify(hist));

  return mark();
}

const MAX_ATTEMPTS = 3;
const attempts = new Map<number, number>(); // in-memory: a restart resets the count, which only delays the gap
const stats = { failedRows: 0, gapRows: 0, timerErrors: 0 };

// Counters for rows the projector could not project; never carries payload.
export function projectorStats(): Readonly<typeof stats> {
  return { ...stats };
}

// Drains up to `limit` unprocessed outbox rows, one transaction per row. Returns the number of rows projected.
export function drain(db: DatabaseSync, limit = 200): number {
  const ids = (db.prepare("SELECT id FROM achl_outbox WHERE processed_at IS NULL ORDER BY id LIMIT ?").all(limit) as { id: number }[]).map((r) => r.id);
  let n = 0;
  for (const id of ids) {
    try {
      n += tx(db, () => projectOutboxRow(db, id));
      attempts.delete(id);
    } catch (e) {
      if (/locked|busy/i.test(e instanceof Error ? e.message : String(e))) continue; // contention, not a projection fault
      stats.failedRows++;
      const a = (attempts.get(id) ?? 0) + 1;
      attempts.set(id, a);
      if (a >= MAX_ATTEMPTS) {
        attempts.delete(id);
        try {
          tx(db, () => {
            const o = db.prepare("SELECT o.scope, a.cell FROM achl_outbox o LEFT JOIN achl_assignment a ON a.scope = o.scope AND a.run_id = o.receipt_run_id WHERE o.id = ?").get(id) as
              | { scope: string; cell: string | null }
              | undefined;
            db.prepare("UPDATE achl_outbox SET processed_at = ? WHERE id = ? AND processed_at IS NULL").run(nowMs(), id);
            if (o) db.prepare("INSERT INTO achl_gap(scope, cell, reason_code, created_at) VALUES (?, ?, 'PROJECTION_FAILED_GAP', ?)").run(o.scope, o.cell ?? "unknown", nowMs());
          });
          stats.gapRows++;
        } catch {
          // still unprocessed; counted above and retried next pass
        }
      }
    }
  }
  return n;
}

// Periodic projector (5 s). The immediate wake after each receipt is commitReceipt's inline processing.
export function startProjector(db: DatabaseSync, intervalMs = 5000, active: () => boolean = () => true): () => void {
  const timer = setInterval(() => {
    if (!active()) return; // emergency switch: no writers
    try {
      drain(db);
    } catch {
      stats.timerErrors++; // the pass itself failed (e.g. DB busy); rows stay unprocessed and the next tick retries
    }
  }, intervalMs);
  timer.unref();
  return () => clearInterval(timer);
}
