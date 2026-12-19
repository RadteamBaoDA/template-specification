import type { DatabaseSync } from "node:sqlite";
import { nowMs, tx } from "./db.js";
import { TOKEN_EDGES } from "./projector.js";
import { RELEASE_SCOPE, audit, casDeployment, getRelease, setReleaseStatus } from "./releases.js";

// Canary stages (FR-REL-03). A stage advances only when its gates pass; the deployment moves by compare-and-swap.
export const STAGES = [5, 20, 50, 100] as const;
export const STAGE_MIN = { production: { hours: 24, runs: 100 }, local: { hours: 1 / 6, runs: 10 } } as const;
export type StageProfile = keyof typeof STAGE_MIN;
const MAX_STAGE_HOURS = 168;
const QUALITY_DECLINE = 0.03;
const RATIO_LIMIT = 1.1;
const HOUR = 3_600_000;
export const TICK_MS = 60_000;
// Representative token count per histogram bin; the open last bin is taken as 128 000.
const BIN_TOKENS = [...TOKEN_EDGES, 128_000];

export interface StageInput {
  hoursAtStage: number;
  completedCandidate: number;
  completedStable: number;
  stableRate: number;
  candidateRate: number;
  p95Ratio: number;
  tokenRatio: number;
  missingCheckDelta: number;
}
export interface StageDecision {
  disposition: "reverted" | "hold" | "stage_advance_eligible";
  reason: string;
}

// Gates in this order: quality, then the 168 h timeout, then guardrails, then stage data sufficiency.
export function evaluateStage(live: StageInput, profile: StageProfile): StageDecision {
  const min = STAGE_MIN[profile];
  if (live.stableRate - live.candidateRate > QUALITY_DECLINE + 1e-9) return { disposition: "reverted", reason: "QUALITY_DECLINE_GT_3PP" };
  const countsShort = live.completedCandidate < min.runs || live.completedStable < min.runs;
  if (live.hoursAtStage >= MAX_STAGE_HOURS && countsShort) return { disposition: "reverted", reason: "STAGE_HOLD_TIMEOUT_7D" };
  if (live.p95Ratio > RATIO_LIMIT || live.tokenRatio > RATIO_LIMIT || live.missingCheckDelta > 0) {
    return { disposition: "hold", reason: "RESOURCE_OR_MISSING_GUARDRAIL" };
  }
  if (live.hoursAtStage < min.hours || countsShort) return { disposition: "hold", reason: "INSUFFICIENT_STAGE_DATA" };
  return { disposition: "stage_advance_eligible", reason: "STAGE_GATES_MET" };
}

export interface LedgerCounts {
  assigned: number;
  verified: number;
  cancelled: number;
  failed: number;
  absent: number;
}

// Every assigned run stays in the denominator: cancelled and failed runs count, absent (no receipt yet) freezes expansion.
export function checkLedger(l: LedgerCounts): { ok: boolean; observedRate: string; frozen: boolean } {
  const whole = [l.assigned, l.verified, l.cancelled, l.failed, l.absent].every((n) => Number.isInteger(n) && n >= 0);
  return {
    ok: whole && l.verified + l.cancelled + l.failed + l.absent === l.assigned,
    observedRate: `${l.verified}/${l.assigned}`,
    frozen: l.absent > 0,
  };
}

// Reads only the assignments made inside the stage window (retention keeps that window for live releases).
export function ledgerFor(db: DatabaseSync, cell: string, digest: string, sinceMs: number): LedgerCounts {
  const rows = db
    .prepare(
      `SELECT r.outcome AS outcome FROM achl_assignment a
         LEFT JOIN achl_receipt r ON r.scope = a.scope AND r.run_id = a.run_id
        WHERE a.scope = ? AND a.cell = ? AND a.release_digest = ? AND a.assigned_at >= ?`,
    )
    .all(RELEASE_SCOPE, cell, digest, sinceMs) as { outcome: string | null }[];
  const c: LedgerCounts = { assigned: rows.length, verified: 0, cancelled: 0, failed: 0, absent: 0 };
  for (const r of rows) {
    if (r.outcome === null) c.absent++;
    else if (r.outcome === "verified") c.verified++;
    else if (r.outcome === "cancelled") c.cancelled++;
    else c.failed++;
  }
  return c;
}

const rateOf = (c: LedgerCounts): number => {
  const completed = c.assigned - c.absent;
  return completed > 0 ? c.verified / completed : 0;
};

interface ArmSignal {
  hist: number[];
  known: number;
  sum: number;
  missing: number;
}

// Live signals from the day buckets of the stage window. Buckets are day-granular, so the window starts at its UTC day.
function bucketSignals(db: DatabaseSync, cell: string, cand: string, stable: string | null, sinceMs: number): { p95Ratio: number; tokenRatio: number; missingCheckDelta: number } {
  const day = new Date(sinceMs).toISOString().slice(0, 10);
  const rows = db
    .prepare(
      `SELECT release_digest, code, runs, usage_known_runs, sum_value, histogram FROM achl_bucket
        WHERE scope = ? AND cell = ? AND release_digest IN (?, ?) AND day >= ?`,
    )
    .all(RELEASE_SCOPE, cell, cand, stable ?? "", day) as {
    release_digest: string;
    code: string;
    runs: number;
    usage_known_runs: number;
    sum_value: number;
    histogram: string | null;
  }[];
  const arm = (digest: string | null): ArmSignal => {
    const a: ArmSignal = { hist: new Array<number>(BIN_TOKENS.length).fill(0), known: 0, sum: 0, missing: 0 };
    for (const r of rows) {
      if (r.release_digest !== digest) continue;
      if (r.code === "CHECK_UNAVAILABLE") a.missing += r.runs;
      a.known += r.usage_known_runs;
      a.sum += r.sum_value;
      if (r.histogram) (JSON.parse(r.histogram) as number[]).forEach((v, i) => (a.hist[i] = (a.hist[i] ?? 0) + v));
    }
    return a;
  };
  const c = arm(cand);
  const s = stable === null ? null : arm(stable);
  const p95 = (h: number[]): number => {
    const total = h.reduce((x, y) => x + y, 0);
    if (total === 0) return -1;
    const target = Math.ceil(0.95 * total);
    let cum = 0;
    for (let i = 0; i < h.length; i++) {
      cum += h[i]!;
      if (cum >= target) return i;
    }
    return h.length - 1;
  };
  const ci = p95(c.hist);
  const si = s ? p95(s.hist) : -1;
  const p95Ratio = ci >= 0 && si >= 0 ? BIN_TOKENS[ci]! / BIN_TOKENS[si]! : 1;
  const tokenRatio = s && c.known > 0 && s.known > 0 && s.sum > 0 ? c.sum / c.known / (s.sum / s.known) : 1;
  return { p95Ratio, tokenRatio, missingCheckDelta: c.missing - (s?.missing ?? 0) };
}

export type Disposition = "suspended" | "reverted" | "none";
export interface SafetySignal {
  scopeRevoked?: boolean;
  isolationViolation?: boolean;
  emergencyRollbackRequested?: boolean;
  // A promotion computed before this signal is not applied: the deployment revision moves below, so its CAS fails.
  pendingPromotion?: boolean;
}
// What to do with attempts still running the candidate: revoke their grant and stop them.
export interface Fence {
  revoke?: (runId: string) => void;
  stop?: (runId: string) => void;
}

interface DepRow {
  cell: string;
  revision: number;
  stable_digest: string | null;
  candidate_digest: string | null;
  previous_stable_digest: string | null;
  percent: number;
  stage_started_at: number | null;
  threshold_profile: string;
}

// Runs assigned to the release that have no receipt yet.
function activeRuns(db: DatabaseSync, cell: string, digest: string): string[] {
  return (
    db
      .prepare(
        `SELECT a.run_id FROM achl_assignment a WHERE a.scope = ? AND a.cell = ? AND a.release_digest = ?
           AND NOT EXISTS (SELECT 1 FROM achl_receipt r WHERE r.scope = a.scope AND r.run_id = a.run_id)`,
      )
      .all(RELEASE_SCOPE, cell, digest) as { run_id: string }[]
  ).map((r) => r.run_id);
}

// Synchronous and self-contained: one SQLite transaction, no queue, no cache. Resolve reads the database on every call.
export function applySafety(db: DatabaseSync, cell: string, s: SafetySignal, fence: Fence = {}): Disposition {
  if (!s.isolationViolation && !s.emergencyRollbackRequested && !s.scopeRevoked) return "none";
  const dep = db.prepare("SELECT candidate_digest FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, cell) as
    | { candidate_digest: string | null }
    | undefined;
  const digest = dep?.candidate_digest ?? null;
  if (digest === null) return "none";
  const reason = s.isolationViolation ? "ISOLATION_VIOLATION" : s.emergencyRollbackRequested ? "EMERGENCY_ROLLBACK" : "SCOPE_REVOKED";
  const runs = s.isolationViolation ? activeRuns(db, cell, digest) : [];
  tx(db, () => {
    db.prepare("UPDATE achl_release SET status = 'suspended' WHERE scope = ? AND digest = ? AND status = 'canary'").run(RELEASE_SCOPE, digest);
    audit(db, { actor: "system", reasons: [reason], digests: [digest] });
    db.prepare(
      "UPDATE achl_deployment SET candidate_digest = NULL, percent = 0, stage_started_at = NULL, revision = revision + 1 WHERE scope = ? AND cell = ?",
    ).run(RELEASE_SCOPE, cell);
    for (const runId of runs) {
      db.prepare("UPDATE achl_run SET terminal_state = 'fenced', lease_owner = NULL WHERE scope = ? AND run_id = ? AND terminal_state IS NULL").run(RELEASE_SCOPE, runId);
    }
  });
  for (const runId of runs) {
    fence.revoke?.(runId);
    fence.stop?.(runId);
  }
  return s.isolationViolation ? "suspended" : "reverted";
}

function promote(db: DatabaseSync, d: DepRow, digest: string): boolean {
  if (getRelease(db, digest)?.status === "canary") setReleaseStatus(db, digest, "stable", "system", ["CANARY_PROMOTED"]);
  const r = casDeployment(db, d.cell, d.revision, { stableDigest: digest, previousStableDigest: d.stable_digest, candidateDigest: null, percent: 0, stageStartedAt: null });
  if (!r.ok) return false;
  if (d.stable_digest && d.stable_digest !== digest && getRelease(db, d.stable_digest)?.status === "stable") {
    setReleaseStatus(db, d.stable_digest, "retired", "system", ["SUPERSEDED"]);
  }
  audit(db, { actor: "system", reasons: ["STAGE_PROMOTED_STABLE"], digests: [digest], revision: r.revision });
  return true;
}

// A candidate whose release is no longer canary is cleared from the deployment; a canary that fails a gate is suspended first.
function clearCandidate(db: DatabaseSync, d: DepRow, reason: string): void {
  const r = casDeployment(db, d.cell, d.revision, { candidateDigest: null, percent: 0, stageStartedAt: null });
  if (r.ok) audit(db, { actor: "system", reasons: [reason], digests: d.candidate_digest ? [d.candidate_digest] : [], revision: r.revision });
}

function suspendCandidate(db: DatabaseSync, d: DepRow, digest: string, reason: string): void {
  setReleaseStatus(db, digest, "suspended", "system", [reason]);
  clearCandidate(db, d, reason);
}

// Every 60 s (startRollout): evaluates each canary against the contemporaneous stable and moves the deployment by CAS.
// Only one writer wins a revision; a conflict is retried on the next tick.
export function tick(db: DatabaseSync, now: number = nowMs()): { acted: number } {
  const rows = db
    .prepare(
      "SELECT cell, revision, stable_digest, candidate_digest, previous_stable_digest, percent, stage_started_at, threshold_profile FROM achl_deployment WHERE scope = ? AND candidate_digest IS NOT NULL",
    )
    .all(RELEASE_SCOPE) as unknown as DepRow[];
  let acted = 0;
  for (const d of rows) {
    const digest = d.candidate_digest!;
    const cand = getRelease(db, digest);
    if (cand?.status === "stable") {
      // Promoted but the deployment write did not land: finish it.
      if (promote(db, d, digest)) acted++;
      continue;
    }
    if (!cand || cand.status !== "canary") {
      clearCandidate(db, d, "CANDIDATE_NOT_CANARY");
      acted++;
      continue;
    }
    if (d.percent === 0) continue; // paused by an operator
    const profile: StageProfile = d.threshold_profile === "local" ? "local" : "production";
    const since = d.stage_started_at ?? now;
    const c = ledgerFor(db, d.cell, digest, since);
    const s: LedgerCounts = d.stable_digest ? ledgerFor(db, d.cell, d.stable_digest, since) : { assigned: 0, verified: 0, cancelled: 0, failed: 0, absent: 0 };
    const sig = bucketSignals(db, d.cell, digest, d.stable_digest, since);
    const decision = evaluateStage(
      {
        hoursAtStage: (now - since) / HOUR,
        completedCandidate: c.assigned - c.absent,
        completedStable: s.assigned - s.absent,
        stableRate: rateOf(s),
        candidateRate: rateOf(c),
        p95Ratio: sig.p95Ratio,
        tokenRatio: sig.tokenRatio,
        missingCheckDelta: sig.missingCheckDelta + (c.absent > 0 ? 1 : 0),
      },
      profile,
    );
    if (decision.disposition === "reverted") {
      suspendCandidate(db, d, digest, decision.reason);
      acted++;
    } else if (decision.disposition === "stage_advance_eligible") {
      const idx = STAGES.indexOf(d.percent as (typeof STAGES)[number]);
      if (idx === -1) continue;
      if (idx === STAGES.length - 1) {
        if (promote(db, d, digest)) acted++;
        continue;
      }
      const r = casDeployment(db, d.cell, d.revision, { percent: STAGES[idx + 1], stageStartedAt: now });
      if (r.ok) {
        audit(db, { actor: "system", reasons: ["STAGE_ADVANCED"], digests: [digest], revision: r.revision });
        acted++;
      }
    }
  }
  return { acted };
}

// Starts the 60 s rollout timer. Unref'd, so it never keeps the process alive; a failed pass is counted and retried next tick.
export function startRollout(db: DatabaseSync, intervalMs: number = TICK_MS): () => void {
  const timer = setInterval(() => {
    try {
      tick(db, nowMs());
    } catch {
      rolloutStats.tickErrors++;
    }
  }, intervalMs);
  timer.unref();
  return () => clearInterval(timer);
}

export const rolloutStats = { tickErrors: 0 };

// Admission of a candidate digest: a rejected or suspended digest never re-enters automatically (only an admin can).
export function admitCandidate(db: DatabaseSync, digest: string): boolean {
  const r = getRelease(db, digest);
  return !r || (r.status !== "rejected" && r.status !== "suspended");
}

// Called from erasure, inside its transaction. A deployment pointing at a release that is no longer canary or stable
// is cleared; a stable pointer falls back to the previous stable release when that is still retired (never suspended).
export function revertDeployments(db: DatabaseSync): void {
  const rows = db
    .prepare("SELECT cell, revision, stable_digest, candidate_digest, previous_stable_digest FROM achl_deployment WHERE scope = ?")
    .all(RELEASE_SCOPE) as { cell: string; revision: number; stable_digest: string | null; candidate_digest: string | null; previous_stable_digest: string | null }[];
  const statusOf = (digest: string | null): string | undefined => (digest === null ? undefined : getRelease(db, digest)?.status);
  for (const d of rows) {
    let candidate = d.candidate_digest;
    let stable = d.stable_digest;
    let previous = d.previous_stable_digest;
    const reasons: string[] = [];
    if (candidate !== null && statusOf(candidate) !== "canary" && statusOf(candidate) !== "stable") {
      candidate = null;
      reasons.push("ERASE_CANDIDATE_REVERTED");
    }
    if (stable !== null && statusOf(stable) !== "stable") {
      reasons.push("ERASE_STABLE_REVERTED");
      if (previous !== null && statusOf(previous) === "retired") {
        db.prepare("UPDATE achl_release SET status = 'stable' WHERE scope = ? AND digest = ?").run(RELEASE_SCOPE, previous);
        stable = previous;
        previous = null;
      } else {
        stable = null;
      }
    }
    if (reasons.length === 0) continue;
    db.prepare(
      "UPDATE achl_deployment SET candidate_digest = ?, stable_digest = ?, previous_stable_digest = ?, percent = CASE WHEN ? IS NULL THEN 0 ELSE percent END, stage_started_at = CASE WHEN ? IS NULL THEN NULL ELSE stage_started_at END, revision = revision + 1 WHERE scope = ? AND cell = ?",
    ).run(candidate, stable, previous, candidate, candidate, RELEASE_SCOPE, d.cell);
    audit(db, { actor: "system", policy: "erasure", reasons, digests: [d.candidate_digest, d.stable_digest].filter((x): x is string => x !== null), revision: d.revision + 1 });
  }
}
