import type { DatabaseSync } from "node:sqlite";
import { type ReleaseStatus } from "../../app/achl/releases.js";
import { SEED_SCOPE } from "../../app/achl/fixtures.js";

// Shared staging for the contract adapters. Reply shapes are plain JSON objects.
export type Json = Record<string, any>;
export interface Staged {
  /** Work for the Python learner process, when this case needs it. */
  py?: { op: "qualification_case" | "study_arms"; input: unknown };
  /** Builds the reply once the Python answer (if any) is known. */
  done(py?: Json): Json | Promise<Json>;
}
export interface Registry {
  profiles: { profileId: string; provider?: string; modelId?: string; solverVersion?: string; region?: string; localOnly?: boolean }[];
  editorVersion: string;
  judgeVersion: string;
}

export const DAY_MS = 86_400_000;

/** "rev-3" -> 3. Contract revisions are labels; the module revisions are integers. */
export const revNum = (label: unknown): number => Number(/\d+/.exec(String(label ?? ""))?.[0] ?? 1);

export function insertRelease(
  db: DatabaseSync,
  r: { digest: string; cell: string; status: ReleaseStatus; parent?: string | null; manifest?: object; riskClass?: string; studyId?: string | null; evaluationId?: string | null },
): void {
  db.prepare(
    "INSERT OR REPLACE INTO achl_release(scope, digest, parent, cell, manifest, item_ids, risk_class, status, study_id, evaluation_id, created_at) VALUES (?, ?, ?, ?, ?, '[]', ?, ?, ?, ?, ?)",
  ).run(SEED_SCOPE, r.digest, r.parent ?? null, r.cell, JSON.stringify(r.manifest ?? {}), r.riskClass ?? "R1", r.status, r.studyId ?? null, r.evaluationId ?? null, Date.now());
}

export const reason = (...codes: string[]): string[] => (codes.length ? codes : ["CONTRACT_CASE_PROCESSED"]);
