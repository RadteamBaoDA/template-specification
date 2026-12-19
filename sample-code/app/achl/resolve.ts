import type { DatabaseSync } from "node:sqlite";
import { nowMs } from "./db.js";
import { GENERAL_CELL, RELEASE_SCOPE, getCellIdentity, getRelease, manifestMismatch } from "./releases.js";

export { GENERAL_CELL };

// FNV-1a 32-bit over the UTF-8 bytes of `${salt}:${runId}`, mod 100.
export function cohortBucket(salt: string, runId: string): number {
  let h = 2166136261;
  for (const byte of Buffer.from(`${salt}:${runId}`, "utf8")) {
    h ^= byte;
    h = Math.imul(h, 16777619);
  }
  return (h >>> 0) % 100;
}

export type Arm = "candidate" | "stable" | "general" | "baseline";
export type Resolution = { digest: string; arm: Arm; revision: number } | { refused: "NO_AUTHORIZED_RELEASE" };

function isLive(db: DatabaseSync, digest: string, status: "canary" | "stable"): boolean {
  const row = db.prepare("SELECT status FROM achl_release WHERE scope = ? AND digest = ?").get(RELEASE_SCOPE, digest) as
    | { status: string }
    | undefined;
  return row?.status === status;
}

// Precedence: cell canary (bucket below percent) → cell stable → authorized general release → image baseline.
// Anything suspended, retired or otherwise not live is skipped.
export function resolveRelease(db: DatabaseSync, cell: string, runId: string): Resolution {
  const dep = db
    .prepare("SELECT revision, stable_digest, candidate_digest, cohort_salt, percent FROM achl_deployment WHERE scope = ? AND cell = ?")
    .get(RELEASE_SCOPE, cell) as
    | { revision: number; stable_digest: string | null; candidate_digest: string | null; cohort_salt: string; percent: number }
    | undefined;
  const revision = dep?.revision ?? 0;

  if (
    dep?.candidate_digest &&
    dep.percent > 0 &&
    cohortBucket(dep.cohort_salt, runId) < dep.percent &&
    isLive(db, dep.candidate_digest, "canary")
  ) {
    return { digest: dep.candidate_digest, arm: "candidate", revision };
  }
  if (dep?.stable_digest && isLive(db, dep.stable_digest, "stable")) {
    return { digest: dep.stable_digest, arm: "stable", revision };
  }
  // General arm: only an admin-authorized release (achl_meta general:<cell>) that still matches the cell identity.
  const auth = db.prepare("SELECT value FROM achl_meta WHERE key = ?").get(`general:${cell}`) as { value: string } | undefined;
  const ident = auth ? getCellIdentity(db, cell) : undefined;
  const general = auth && ident ? getRelease(db, auth.value) : undefined;
  if (general && general.cell === GENERAL_CELL && general.status === "stable" && manifestMismatch(general.manifest, ident!) === null) {
    return { digest: general.digest, arm: "general", revision };
  }
  const baseline = db
    .prepare("SELECT value FROM achl_meta WHERE key = ?")
    .get(`baseline:${cell}`) as { value: string } | undefined;
  if (baseline && isLive(db, baseline.value, "stable")) return { digest: baseline.value, arm: "baseline", revision };
  return { refused: "NO_AUTHORIZED_RELEASE" };
}

export interface AssignmentRecord {
  runId: string;
  cell: string;
  digest: string;
  arm: Arm;
  bucket: number;
  origin: "user" | "eval" | "sweep" | "synthetic_traffic";
}

// Written before dispatch so every run has a recorded arm.
export function recordAssignment(db: DatabaseSync, a: AssignmentRecord): void {
  db.prepare(
    "INSERT INTO achl_assignment(scope, run_id, cell, release_digest, arm, bucket, origin, assigned_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
  ).run(RELEASE_SCOPE, a.runId, a.cell, a.digest, a.arm, a.bucket, a.origin, nowMs());
}
