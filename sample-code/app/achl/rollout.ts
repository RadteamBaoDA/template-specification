import type { DatabaseSync } from "node:sqlite";
import { nowMs, tx } from "./db.js";
import { HIST_BINS, TOKEN_EDGES, classify, normalizeHist } from "./projector.js";
import { GENERAL_CELL, RELEASE_SCOPE, audit, casDeployment, getRelease, restorable, servableContent, setReleaseStatus } from "./releases.js";

// The runtime emergency switch (admin API) is persisted here; while set, nothing in this module writes.
export const EMERGENCY_KEY = "emergency_off";
export const isEmergencyOff = (db: DatabaseSync): boolean => db.prepare("SELECT 1 FROM achl_meta WHERE key = ?").get(EMERGENCY_KEY) !== undefined;

// Canary stages (FR-REL-03). A stage advances only when its gates pass; the deployment moves by compare-and-swap.
export const STAGES = [5, 20, 50, 100] as const;
export const STAGE_MIN = { production: { hours: 24, runs: 100 }, local: { hours: 1 / 6, runs: 10 } } as const;
export type StageProfile = keyof typeof STAGE_MIN;
const MAX_STAGE_HOURS = 168;
const QUALITY_DECLINE = 0.03;
const RATIO_LIMIT = 1.1;
const HOUR = 3_600_000;
// FR-REL-04: a projection pending longer than one full window is missing data, not lag.
const PENDING_MAX_MS = 24 * HOUR;
export const TICK_MS = 60_000;
// Representative token count per histogram bin (its upper bound); the open last bin is taken as the last edge.
// ponytail: the ratio of bin upper bounds is exact only to +-1 bin (5 %); it errs toward holding. Log-interpolate within the bin if finer is needed.
const BIN_TOKENS = [...TOKEN_EDGES, TOKEN_EDGES[TOKEN_EDGES.length - 1]!];

export interface StageInput {
  hoursAtStage: number;
  completedCandidate: number;
  completedStable: number;
  stableRate: number;
  candidateRate: number;
  p95Ratio: number;
  tokenRatio: number;
  missingCheckDelta: number;
  // verified / (assigned - absent) per arm (FR-REL-03 operational guard); interrupted and cancelled runs stay in the denominator, in-flight (absent) runs are excluded.
  candidateOpRate?: number;
  stableOpRate?: number;
  // No day-bucket rows for an arm that completed runs: the projector is down or lagging.
  monitoringMissing?: boolean;
  // A receipt's projection is still pending (younger than one window): unknown monitoring data, freezes expansion, never reverts.
  monitoringPending?: boolean;
}
export interface StageDecision {
  disposition: "reverted" | "hold" | "stage_advance_eligible";
  reason: string;
}

// Gates in this order: quality, then the 168 h timeout, then guardrails, then stage data sufficiency.
export function evaluateStage(live: StageInput, profile: StageProfile): StageDecision {
  const min = STAGE_MIN[profile];
  // completedCandidate/Stable count quality-eligible runs (verified + failed). The decline gate needs both arms at min.runs:
  // an arm with no completed runs has no rate to compare (FR-REL-04 "a qualified window").
  const qualified = live.completedCandidate >= min.runs && live.completedStable >= min.runs;
  if (qualified && live.stableRate - live.candidateRate > QUALITY_DECLINE + 1e-9) return { disposition: "reverted", reason: "QUALITY_DECLINE_GT_3PP" };
  const countsShort = live.completedCandidate < min.runs || live.completedStable < min.runs;
  // Operational gate (FR-REL-03): not a quality decline, so it holds, and reverts only at the 7-day stage limit.
  const opShort = (live.candidateOpRate ?? 1) + 1e-9 < (live.stableOpRate ?? 0);
  if (live.hoursAtStage >= MAX_STAGE_HOURS && (countsShort || opShort)) return { disposition: "reverted", reason: "STAGE_HOLD_TIMEOUT_7D" };
  if (live.monitoringMissing) {
    return live.hoursAtStage >= MAX_STAGE_HOURS ? { disposition: "reverted", reason: "MONITORING_MISSING_7D" } : { disposition: "hold", reason: "MONITORING_MISSING" };
  }
  if (live.monitoringPending) return { disposition: "hold", reason: "MONITORING_PENDING" };
  if (live.p95Ratio > RATIO_LIMIT || live.tokenRatio > RATIO_LIMIT || live.missingCheckDelta > 0) {
    return { disposition: "hold", reason: "RESOURCE_OR_MISSING_GUARDRAIL" };
  }
  if (opShort) return { disposition: "hold", reason: "OPERATIONAL_RATE_BELOW_STABLE" };
  if (live.hoursAtStage < min.hours || countsShort) return { disposition: "hold", reason: "INSUFFICIENT_STAGE_DATA" };
  return { disposition: "stage_advance_eligible", reason: "STAGE_GATES_MET" };
}

export interface LedgerCounts {
  assigned: number;
  verified: number;
  cancelled: number;
  // Operational, never a quality failure: receipt-less runs whose lease lapsed or ended (killed, fenced, lost lease),
  // and receipted launch/infra failures or timeouts.
  interrupted: number;
  failed: number;
  absent: number;
  // Runs with a receipt whose outbox row is processed (a projected bucket run) or has been pending for a full window or more
  // (counted so the missing-monitoring guardrail sees it), whatever their outcome. tick reads it as `?? 0`.
  receipted?: number;
  // Receipted runs whose projection has been pending for under one window (PENDING_MAX_MS); older pending rows count as receipted, i.e. missing.
  pending?: number;
}

// Every assigned run is accounted for operationally; absent (no receipt yet) freezes expansion. Quality counts only verified + failed.
export function checkLedger(l: LedgerCounts): { ok: boolean; observedRate: string; frozen: boolean } {
  const interrupted = l.interrupted ?? 0;
  const whole = [l.assigned, l.verified, l.cancelled, interrupted, l.failed, l.absent].every((n) => Number.isInteger(n) && n >= 0);
  return {
    ok: whole && l.verified + l.cancelled + interrupted + l.failed + l.absent === l.assigned,
    observedRate: `${l.verified}/${l.assigned}`,
    frozen: l.absent > 0,
  };
}

// Reads only the assignments made inside the stage window (retention keeps that window for live releases).
export function ledgerFor(db: DatabaseSync, cell: string, digest: string, sinceMs: number, now: number = nowMs()): LedgerCounts {
  // Same origin set as bucketSignals. A receipt-less run is absent only while its lease is live; a run whose lease lapsed
  // or ended (cancelled, killed, crashed) counts as interrupted so it cannot freeze the stage, nor count as a quality failure.
  const rows = db
    .prepare(
      `SELECT r.outcome AS outcome, r.code AS code,
              EXISTS (SELECT 1 FROM achl_outbox o WHERE o.scope = a.scope AND o.receipt_run_id = a.run_id AND o.processed_at IS NULL AND o.created_at > ?) AS pending,
              EXISTS (SELECT 1 FROM achl_run u WHERE u.scope = a.scope AND u.run_id = a.run_id) AS has_run,
              EXISTS (SELECT 1 FROM achl_run u WHERE u.scope = a.scope AND u.run_id = a.run_id AND u.terminal_state IS NULL AND u.lease_expires_at > ?) AS live
         FROM achl_assignment a
         LEFT JOIN achl_receipt r ON r.scope = a.scope AND r.run_id = a.run_id
        WHERE a.scope = ? AND a.cell = ? AND a.release_digest = ? AND a.assigned_at >= ? AND a.origin IN ('user', 'synthetic_traffic')`,
    )
    .all(now - PENDING_MAX_MS, now, RELEASE_SCOPE, cell, digest, sinceMs) as { outcome: string | null; code: string | null; pending: number; has_run: number; live: number }[];
  const c: LedgerCounts = { assigned: rows.length, verified: 0, cancelled: 0, interrupted: 0, failed: 0, absent: 0, receipted: 0, pending: 0 };
  for (const r of rows) {
    if (r.outcome === null) {
      if (r.has_run && !r.live) c.interrupted++;
      else c.absent++;
      continue;
    }
    if (r.pending) c.pending!++; // a young pending projection is lag: it freezes expansion but is not a missing one
    else c.receipted!++;
    if (r.outcome === "verified") c.verified++;
    else if (r.outcome === "cancelled") c.cancelled++;
    else if (classify(r.outcome, r.code).outcome === "failed") c.failed++;
    else c.interrupted++; // launch/infra failure or timeout: operational, not quality (FR-REL-05)
  }
  return c;
}

// Quality-eligible runs: a verified or failed receipt. Cancelled, interrupted and absent runs are not task quality.
const eligible = (c: LedgerCounts): number => c.verified + c.failed;
const rateOf = (c: LedgerCounts): number => (eligible(c) > 0 ? c.verified / eligible(c) : 0);

interface ArmSignal {
  hist: number[];
  known: number;
  sum: number;
  missing: number;
  runs: number;
}

// Live signals from the day buckets of the stage window. Buckets are day-granular, so the window starts at its UTC day
// (runs from earlier that day are included: an accepted approximation). Only user-origin traffic counts: eval and sweep
// runs of the stable release must not stand in for contemporaneous user traffic.
// tokenRatio is the ratio of mean tokens per usage-known run (bucket sums). p95 stays histogram-based: bins are geometric
// (x1.05, 64..256k tokens), so p95Ratio resolves finer than the 1.1 gate; a legacy 5-bin row counts at its coarse upper bound.
function bucketSignals(
  db: DatabaseSync, cell: string, cand: string, stable: string | null, sinceMs: number, completed: { candidate: number; stable: number },
): { p95Ratio: number; tokenRatio: number; missingCheckDelta: number; monitoringMissing: boolean } {
  const day = new Date(sinceMs).toISOString().slice(0, 10);
  const rows = db
    .prepare(
      `SELECT release_digest, code, runs, usage_known_runs, sum_value, histogram FROM achl_bucket
        WHERE scope = ? AND cell = ? AND release_digest IN (?, ?) AND day >= ? AND origin IN ('user', 'synthetic_traffic')`,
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
    const a: ArmSignal = { hist: new Array<number>(HIST_BINS).fill(0), known: 0, sum: 0, missing: 0, runs: 0 };
    for (const r of rows) {
      if (r.release_digest !== digest) continue;
      a.runs += r.runs;
      if (r.code === "CHECK_UNAVAILABLE") a.missing += r.runs;
      a.known += r.usage_known_runs;
      a.sum += r.sum_value;
      if (r.histogram) normalizeHist(JSON.parse(r.histogram) as number[]).forEach((v, i) => (a.hist[i] = (a.hist[i] ?? 0) + v));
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
  // Rates, not counts: at a 5 % split the arms differ in size by an order of magnitude.
  const delta = (c.runs > 0 ? c.missing / c.runs : 0) - (s && s.runs > 0 ? s.missing / s.runs : 0);
  // `completed` = runs with a receipt; each should have a projected bucket run (AC-17: a shortfall is a missing projection).
  const monitoringMissing = completed.candidate > c.runs || (stable !== null && completed.stable > (s?.runs ?? 0));
  return { p95Ratio, tokenRatio, missingCheckDelta: delta > 1e-9 ? delta : 0, monitoringMissing };
}

export type Disposition = "suspended" | "reverted" | "none";
export interface SafetySignal {
  // Names the violating release when it is the stable one (default: the candidate, else the stable).
  digest?: string;
  scopeRevoked?: boolean;
  isolationViolation?: boolean;
  // Audit actor of the actions: "system" for the automatic paths, "admin" when an operator signalled it.
  actor?: "system" | "admin";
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

// Runs assigned to the release that are still live: no receipt and an achl_run row with an unexpired lease and no terminal
// state. RELEASE_MOVED and crashed runs keep their row but their lease lapses, so dead ids never enter the stop list.
function activeRuns(db: DatabaseSync, cell: string, digest: string): string[] {
  return (
    db
      .prepare(
        `SELECT a.run_id FROM achl_assignment a WHERE a.scope = ? AND a.cell = ? AND a.release_digest = ?
           AND NOT EXISTS (SELECT 1 FROM achl_receipt r WHERE r.scope = a.scope AND r.run_id = a.run_id)
           AND EXISTS (SELECT 1 FROM achl_run u WHERE u.scope = a.scope AND u.run_id = a.run_id AND u.terminal_state IS NULL AND u.lease_expires_at > ?)
         ORDER BY a.run_id`,
      )
      .all(RELEASE_SCOPE, cell, digest, nowMs()) as { run_id: string }[]
  ).map((r) => r.run_id);
}

// Synchronous and self-contained: one SQLite transaction, no queue, no cache. Resolve reads the database on every call.
// Fences the attempts still running a release: the epoch moves, so a late receipt from them is STALE_EPOCH.
// A run with no achl_run row has no lease to fence here; its grant is revoked by the caller's fence.
function fenceRuns(db: DatabaseSync, runs: string[]): void {
  for (const runId of runs) {
    db.prepare("UPDATE achl_run SET terminal_state = 'fenced', lease_owner = NULL, epoch = epoch + 1 WHERE scope = ? AND run_id = ? AND terminal_state IS NULL").run(RELEASE_SCOPE, runId);
  }
}

// Deployment changes here bypass casDeployment on purpose: a safety action always wins, and the revision bump invalidates
// any in-flight compare-and-set (an operator or tick holding the old revision fails and retries).
export function applySafety(db: DatabaseSync, cell: string, s: SafetySignal, fence: Fence = {}): Disposition {
  if (!s.isolationViolation && !s.emergencyRollbackRequested && !s.scopeRevoked) return "none";
  const actor = s.actor ?? "system";
  const dep = db.prepare("SELECT candidate_digest, stable_digest, previous_stable_digest, percent, stage_started_at FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, cell) as
    | { candidate_digest: string | null; stable_digest: string | null; previous_stable_digest: string | null; percent: number; stage_started_at: number | null }
    | undefined;
  if (!dep) return "none";
  const { stable_digest: stable, candidate_digest: cand } = dep;
  // A revoked scope (FR-SCP-02) drops its stable and its canary and reverts to the eligible baseline; a violating stable
  // release (no canary, or named by the signal) is suspended at once and the cell falls back to a clean previous release.
  const dropStable = stable !== null && (!!s.scopeRevoked || (!!s.isolationViolation && (cand === null || s.digest === stable)));
  // A canary built on a suspended stable release is stale: it carries that release's content.
  const candParent = cand === null ? null : (getRelease(db, cand)?.parent ?? null);
  const dropCand = cand !== null && (!!s.scopeRevoked || !!s.isolationViolation ? !dropStable || s.scopeRevoked || candParent === stable : !!s.emergencyRollbackRequested);
  if (!dropStable && !dropCand) return "none";
  const stableReason = s.isolationViolation ? "ISOLATION_VIOLATION" : "SCOPE_REVOKED";
  const candReason = s.scopeRevoked ? "SCOPE_REVOKED" : dropStable ? "STALE_PARENT_RELEASE" : s.isolationViolation ? "ISOLATION_VIOLATION" : "EMERGENCY_ROLLBACK";
  const stableRuns = dropStable ? activeRuns(db, cell, stable!) : [];
  // The emergency rollback keeps running attempts pinned; a violation, a revocation or a stale parent fences them.
  const candRuns = dropCand && candReason !== "EMERGENCY_ROLLBACK" ? activeRuns(db, cell, cand!) : [];
  tx(db, () => {
    if (dropStable && getRelease(db, stable!)?.status === "stable") setReleaseStatus(db, stable!, "suspended", actor, [stableReason]);
    if (dropCand && getRelease(db, cand!)?.status === "canary") setReleaseStatus(db, cand!, "suspended", actor, [candReason]);
    let next = dropStable ? null : stable;
    const prev = dep.previous_stable_digest;
    // Never restore a learned release of a revoked scope.
    if (dropStable && !s.scopeRevoked && prev !== null && restorable(db, prev)) {
      setReleaseStatus(db, prev, "stable", actor, ["ISOLATION_FALLBACK_RESTORED"]);
      next = prev;
    }
    db.prepare(
      `UPDATE achl_deployment SET stable_digest = ?, previous_stable_digest = ${dropStable ? "NULL" : "previous_stable_digest"},
         candidate_digest = ?, percent = ?, stage_started_at = ?, revision = revision + 1 WHERE scope = ? AND cell = ?`,
    ).run(next, dropCand ? null : cand, dropCand ? 0 : dep.percent, dropCand ? null : dep.stage_started_at, RELEASE_SCOPE, cell);
    const rev = (db.prepare("SELECT revision FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, cell) as { revision: number }).revision;
    audit(db, dropStable ? { actor, reasons: [stableReason], digests: [stable!], revision: rev } : { actor, reasons: [candReason], digests: [cand!], revision: rev });
    fenceRuns(db, [...stableRuns, ...candRuns]);
  });
  for (const runId of [...stableRuns, ...candRuns]) {
    fence.revoke?.(runId);
    fence.stop?.(runId);
  }
  return dropStable || s.isolationViolation ? "suspended" : "reverted";
}

// One transaction, compare-and-set first: a lost race changes no release status (never two stable releases).
function promote(db: DatabaseSync, d: DepRow, digest: string): boolean {
  const rel = getRelease(db, digest);
  // A canary built on a release that is no longer the stable one never becomes stable without review.
  if (rel?.status === "canary" && rel.parent !== d.stable_digest) {
    suspendCandidate(db, d, digest, "STALE_PARENT_RELEASE");
    return false;
  }
  return tx(db, () => {
    if (rel && !servableContent(db, rel)) {
      suspendCandidate(db, d, digest, "CONTENT_NOT_SERVABLE");
      return false;
    }
    const r = casDeployment(db, d.cell, d.revision, { stableDigest: digest, previousStableDigest: d.stable_digest, candidateDigest: null, percent: 0, stageStartedAt: null });
    if (!r.ok) return false;
    if (getRelease(db, digest)?.status === "canary") setReleaseStatus(db, digest, "stable", "system", ["CANARY_PROMOTED"]);
    if (d.stable_digest && d.stable_digest !== digest && getRelease(db, d.stable_digest)?.status === "stable") {
      setReleaseStatus(db, d.stable_digest, "retired", "system", ["SUPERSEDED"]);
    }
    audit(db, { actor: "system", reasons: ["STAGE_PROMOTED_STABLE"], digests: [digest], revision: r.revision });
    return true;
  });
}

// An R0/R1 release that qualified (status candidate) enters the 5 % stage of its cell; one canary per cell, oldest first.
// R2 stays in review until an approver approves it. A rejected or suspended digest is never admitted.
function admitCandidates(db: DatabaseSync, now: number): number {
  const rows = db
    .prepare("SELECT digest, cell, parent FROM achl_release WHERE scope = ? AND status = 'candidate' AND risk_class IN ('R0', 'R1') AND cell <> ? ORDER BY created_at, digest")
    .all(RELEASE_SCOPE, GENERAL_CELL) as { digest: string; cell: string; parent: string | null }[];
  let n = 0;
  const busy = new Set<string>();
  for (const r of rows) {
    if (busy.has(r.cell) || !admitCandidate(db, r.digest)) continue;
    const d = db.prepare("SELECT revision, candidate_digest, stable_digest FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, r.cell) as
      | { revision: number; candidate_digest: string | null; stable_digest: string | null }
      | undefined;
    if (d?.candidate_digest) {
      busy.add(r.cell);
      continue;
    }
    // Risk was computed against the parent. When the stable release has moved on, the label no longer describes the diff.
    if (r.parent !== (d?.stable_digest ?? null)) {
      setReleaseStatus(db, r.digest, "held", "system", ["STALE_PARENT_RELEASE"]);
      continue;
    }
    busy.add(r.cell);
    const admitted = tx(db, () => {
      const full = getRelease(db, r.digest);
      if (full && !servableContent(db, full)) {
        setReleaseStatus(db, r.digest, "suspended", "system", ["CONTENT_NOT_SERVABLE"]);
        return false;
      }
      const cas = casDeployment(db, r.cell, d?.revision ?? 0, { candidateDigest: r.digest, percent: STAGES[0], stageStartedAt: now });
      if (!cas.ok) return false;
      setReleaseStatus(db, r.digest, "canary", "system", ["CANARY_ADMITTED"]);
      return true;
    });
    if (admitted) n++;
  }
  return n;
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
  if (isEmergencyOff(db)) return { acted: 0 }; // the emergency switch: no writers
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
    if (cand.parent !== d.stable_digest) {
      suspendCandidate(db, d, digest, "STALE_PARENT_RELEASE");
      acted++;
      continue;
    }
    if (d.percent === 0) continue; // paused by an operator
    const profile: StageProfile = d.threshold_profile === "local" ? "local" : "production";
    const since = d.stage_started_at ?? now;
    const c = ledgerFor(db, d.cell, digest, since, now);
    const s: LedgerCounts = d.stable_digest ? ledgerFor(db, d.cell, d.stable_digest, since, now) : { assigned: 0, verified: 0, cancelled: 0, interrupted: 0, failed: 0, absent: 0 };
    const sig = bucketSignals(db, d.cell, digest, d.stable_digest, since, { candidate: c.receipted ?? 0, stable: s.receipted ?? 0 });
    const decision = evaluateStage(
      {
        hoursAtStage: (now - since) / HOUR,
        completedCandidate: eligible(c),
        completedStable: eligible(s),
        stableRate: rateOf(s),
        candidateRate: rateOf(c),
        p95Ratio: sig.p95Ratio,
        tokenRatio: sig.tokenRatio,
        missingCheckDelta: sig.missingCheckDelta + (c.absent > 0 ? 1 : 0),
        monitoringMissing: sig.monitoringMissing,
        monitoringPending: (c.pending ?? 0) > 0 || (s.pending ?? 0) > 0,
        // In-flight (absent) runs are excluded from both arms: the candidate's freezes via missingCheckDelta, and a
        // stable in-flight run must not lower the bar the candidate is measured against.
        candidateOpRate: c.assigned - c.absent > 0 ? c.verified / (c.assigned - c.absent) : 0,
        stableOpRate: s.assigned - s.absent > 0 ? s.verified / (s.assigned - s.absent) : 0,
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
  return { acted: acted + admitCandidates(db, now) };
}

// Starts the 60 s rollout timer. Unref'd, so it never keeps the process alive; a failed pass is counted and retried next tick.
export function startRollout(db: DatabaseSync, intervalMs: number = TICK_MS, active: () => boolean = () => true): () => void {
  const timer = setInterval(() => {
    if (!active()) return; // emergency switch: no writers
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
      if (previous !== null && restorable(db, previous)) {
        setReleaseStatus(db, previous, "stable", "system", ["ERASE_FALLBACK_RESTORED"]);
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
