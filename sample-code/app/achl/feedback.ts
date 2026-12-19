import type { DatabaseSync } from "node:sqlite";
import { ApiError } from "../store.js";
import { nowMs, tx } from "./db.js";
import { SEED_SCOPE } from "./fixtures.js";
import { utcDay } from "./triggers.js";

export type Vote = "up" | "down";
export type Reason = "wrong_result" | "missing_part" | "bad_format" | "other";
export const VOTES: readonly string[] = ["up", "down"];
export const REASONS: readonly string[] = ["wrong_result", "missing_part", "bad_format", "other"];

// One vote per run (a later vote replaces it). Only the daily counter per cell, release, vote and reason changes:
// no bucket, no study, no canary input (D-11).
export function recordFeedback(db: DatabaseSync, runId: string, vote: Vote, reason: Reason | null): void {
  if (!VOTES.includes(vote) || (reason !== null && !REASONS.includes(reason))) throw new ApiError(422, "invalid_feedback");
  tx(db, () => {
    const a = db
      .prepare("SELECT cell, release_digest FROM achl_assignment WHERE scope = ? AND run_id = ? AND origin = 'user'")
      .get(SEED_SCOPE, runId) as { cell: string; release_digest: string } | undefined;
    if (!a) throw new ApiError(404, "run_not_found");
    if (!db.prepare("SELECT 1 FROM achl_receipt WHERE scope = ? AND run_id = ?").get(SEED_SCOPE, runId)) throw new ApiError(409, "run_not_finished");
    const day = utcDay(nowMs());
    const bump = db.prepare(
      `INSERT INTO achl_feedback_daily(scope, cell, release_digest, day, vote, reason, n) VALUES (?, ?, ?, ?, ?, ?, ?)
       ON CONFLICT(scope, cell, release_digest, day, vote, reason) DO UPDATE SET n = n + excluded.n`,
    );
    const prior = db.prepare("SELECT vote, reason, created_at FROM achl_feedback WHERE scope = ? AND run_id = ?").get(SEED_SCOPE, runId) as
      | { vote: string; reason: string | null; created_at: number }
      | undefined;
    // The replaced vote leaves the counter of the day it was cast on.
    if (prior) bump.run(SEED_SCOPE, a.cell, a.release_digest, utcDay(prior.created_at), prior.vote, prior.reason ?? "none", -1);
    bump.run(SEED_SCOPE, a.cell, a.release_digest, day, vote, reason ?? "none", 1);
    db.prepare(
      "INSERT INTO achl_feedback(scope, run_id, vote, reason, created_at) VALUES (?, ?, ?, ?, ?) ON CONFLICT(run_id) DO UPDATE SET vote = excluded.vote, reason = excluded.reason, created_at = excluded.created_at",
    ).run(SEED_SCOPE, runId, vote, reason, nowMs());
  });
}
