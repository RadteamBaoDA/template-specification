import type { DatabaseSync } from "node:sqlite";
import { tx } from "./db.js";
import { expireProjections } from "./receipt.js";

// Plan retention: raw 7 d, aggregate 30 d, decision audit 90 d.
export const RETENTION_DAYS = { raw: 7, aggregate: 30, decisionAudit: 90 } as const;
const DAY_MS = 86_400_000;

// Expires raw per-run data and aggregate buckets past their window. Qualified evidence (studies, evaluations, releases) is kept.
// expireProjections opens its own transaction, so it runs before ours.
export function enforce(db: DatabaseSync, now: number): { rawProjections: number; rawAssignments: number; aggregate: number; audit: number } {
  expireProjections(db, now);
  const rawCutoff = now - RETENTION_DAYS.raw * DAY_MS;
  const aggregateCutoff = new Date(now - RETENTION_DAYS.aggregate * DAY_MS).toISOString().slice(0, 10);
  const auditCutoff = now - RETENTION_DAYS.decisionAudit * DAY_MS;
  return tx(db, () => {
    const rawProjections = Number(
      db.prepare("UPDATE achl_receipt SET projection = NULL WHERE created_at <= ? AND projection IS NOT NULL").run(rawCutoff).changes,
    );
    db.prepare("DELETE FROM achl_outbox WHERE processed_at IS NOT NULL AND created_at <= ?").run(rawCutoff);
    const rawAssignments = Number(
      db
        .prepare(
          `DELETE FROM achl_assignment WHERE assigned_at <= ? AND NOT EXISTS (
             SELECT 1 FROM achl_outbox o WHERE o.scope = achl_assignment.scope AND o.receipt_run_id = achl_assignment.run_id AND o.processed_at IS NULL)`,
        )
        .run(rawCutoff).changes,
    );
    const aggregate = Number(db.prepare("DELETE FROM achl_bucket WHERE day < ?").run(aggregateCutoff).changes);
    const audit = Number(db.prepare("DELETE FROM achl_audit WHERE created_at <= ?").run(auditCutoff).changes);
    return { rawProjections, rawAssignments, aggregate, audit };
  });
}

// Explicit erasure invalidates lineage: releases and catalog items built from the study (or from studies that used the fixture) are suspended.
export function erase(db: DatabaseSync, target: { studyId: string } | { fixtureId: string }): { suspendedReleases: number } {
  return tx(db, () => {
    const isFixture = "fixtureId" in target;
    const studyIds = isFixture
      ? (db.prepare("SELECT DISTINCT study_id AS id FROM achl_evaluation WHERE fixture_id = ?").all(target.fixtureId) as { id: string }[]).map((r) => r.id)
      : [target.studyId];
    let suspendedReleases = 0;
    for (const id of studyIds) {
      suspendedReleases += Number(db.prepare("UPDATE achl_release SET status = 'suspended' WHERE study_id = ? AND status <> 'suspended'").run(id).changes);
      db.prepare("UPDATE achl_catalog_item SET status = 'suspended' WHERE origin_study = ?").run(id);
    }
    if (isFixture) {
      db.prepare("DELETE FROM achl_evaluation WHERE fixture_id = ?").run(target.fixtureId);
      db.prepare("DELETE FROM achl_fixture WHERE id = ?").run(target.fixtureId);
    } else {
      db.prepare("DELETE FROM achl_evaluation WHERE study_id = ?").run(target.studyId);
      db.prepare("DELETE FROM achl_study WHERE id = ?").run(target.studyId);
    }
    return { suspendedReleases };
  });
}
