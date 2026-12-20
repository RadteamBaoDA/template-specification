import { existsSync, readdirSync, rmSync, statSync } from "node:fs";
import { join } from "node:path";
import type { DatabaseSync } from "node:sqlite";
import { nowMs, tx } from "./db.js";
import { setReleaseStatus } from "./releases.js";
import { expireProjections } from "./receipt.js";
import { revertDeployments } from "./rollout.js";

// Plan retention: raw 7 d, aggregate 30 d, decision audit 90 d.
export const RETENTION_DAYS = { raw: 7, aggregate: 30, decisionAudit: 90 } as const;
const DAY_MS = 86_400_000;

// Expires raw per-run data and aggregate buckets past their window. Qualified evidence (studies, evaluations, releases) is kept.
// expireProjections opens its own transaction, so it runs before ours.
export function enforce(
  db: DatabaseSync, now: number, dataDir?: string,
): { rawProjections: number; rawAssignments: number; aggregate: number; audit: number; files: number } {
  expireProjections(db, now);
  const rawCutoff = now - RETENTION_DAYS.raw * DAY_MS;
  const aggregateCutoff = new Date(now - RETENTION_DAYS.aggregate * DAY_MS).toISOString().slice(0, 10);
  const auditCutoff = now - RETENTION_DAYS.decisionAudit * DAY_MS;
  let gone: { sha256: string }[] = [];
  const out = tx(db, () => {
    // FR-DAT-05: an unprocessed row whose raw projection expires now is a collection gap, never a usage-unknown projection.
    const stale = db
      .prepare(
        `SELECT o.id, o.scope, a.cell FROM achl_outbox o
           JOIN achl_receipt r ON r.scope = o.scope AND r.run_id = o.receipt_run_id
           LEFT JOIN achl_assignment a ON a.scope = o.scope AND a.run_id = o.receipt_run_id
          WHERE o.processed_at IS NULL AND o.created_at <= ? AND r.projection IS NOT NULL`,
      )
      .all(rawCutoff) as { id: number; scope: string; cell: string | null }[];
    for (const o of stale) {
      db.prepare("UPDATE achl_outbox SET processed_at = ? WHERE id = ?").run(now, o.id);
      db.prepare("INSERT INTO achl_gap(scope, cell, reason_code, created_at) VALUES (?, ?, 'RAW_EXPIRED_UNPROJECTED_GAP', ?)").run(o.scope, o.cell ?? "unknown", now);
    }
    const rawProjections = Number(
      db.prepare("UPDATE achl_receipt SET projection = NULL WHERE created_at <= ? AND projection IS NOT NULL").run(rawCutoff).changes,
    );
    db.prepare("DELETE FROM achl_outbox WHERE processed_at IS NOT NULL AND created_at <= ?").run(rawCutoff);
    // The rollout ledger reads only the current stage window: both arms of a cell with a live candidate keep their raw
    // assignments from stage_started_at on. Everything else expires with the 7 d raw window.
    const rawAssignments = Number(
      db
        .prepare(
          `DELETE FROM achl_assignment WHERE assigned_at <= ? AND NOT EXISTS (
             SELECT 1 FROM achl_outbox o WHERE o.scope = achl_assignment.scope AND o.receipt_run_id = achl_assignment.run_id AND o.processed_at IS NULL)
           AND NOT EXISTS (
             SELECT 1 FROM achl_deployment d WHERE d.scope = achl_assignment.scope AND d.cell = achl_assignment.cell
              AND d.candidate_digest IS NOT NULL AND d.stage_started_at IS NOT NULL AND achl_assignment.assigned_at >= d.stage_started_at
              AND (d.candidate_digest = achl_assignment.release_digest OR d.stable_digest = achl_assignment.release_digest))`,
        )
        .run(rawCutoff).changes,
    );
    const aggregate = Number(db.prepare("DELETE FROM achl_bucket WHERE day < ?").run(aggregateCutoff).changes);
    const audit = Number(db.prepare("DELETE FROM achl_audit WHERE created_at <= ?").run(auditCutoff).changes);
    // User files past their expiry (held secret_blocked/pii_warn outputs included) go with their rows; a content-addressed
    // blob goes only when no remaining row names its sha.
    gone = db.prepare("SELECT DISTINCT sha256 FROM achl_file WHERE expires_at <= ?").all(now) as { sha256: string }[];
    const files = Number(db.prepare("DELETE FROM achl_file WHERE expires_at <= ?").run(now).changes);
    return { rawProjections, rawAssignments, aggregate, audit, files };
  });
  // File system work runs after the commit and never fails the pass: a locked blob (EBUSY/EPERM on Windows) is retried next hour.
  if (dataDir !== undefined) {
    for (const { sha256 } of gone) {
      try {
        if (db.prepare("SELECT 1 FROM achl_file WHERE sha256 = ?").get(sha256) === undefined) rmSync(join(dataDir, "files", sha256), { force: true });
      } catch {
        // best effort
      }
    }
    pruneDraftPackages(db, dataDir, now);
  }
  return out;
}

// Draft packages (built, never released) older than a day are dead weight: remove dirs no release names.
function pruneDraftPackages(db: DatabaseSync, dataDir: string, now: number): void {
  const root = join(dataDir, "packages");
  if (!existsSync(root)) return;
  const known = new Set((db.prepare("SELECT digest FROM achl_release").all() as { digest: string }[]).map((r) => r.digest));
  for (const name of readdirSync(root)) {
    if (known.has(name)) continue;
    try {
      if (now - statSync(join(root, name)).mtimeMs > DAY_MS) rmSync(join(root, name), { recursive: true, force: true });
    } catch {
      // best effort
    }
  }
}

// Explicit erasure invalidates lineage (design §6): the study's releases and catalog items, every release that
// references a suspended item, and every release whose parent chain includes a suspended release are suspended.
// Each suspension writes an achl_audit row (enum reason + opaque ref only).
export function erase(db: DatabaseSync, target: { studyId: string } | { fixtureId: string }): { suspendedReleases: number } {
  return tx(db, () => {
    const isFixture = "fixtureId" in target;
    const studyIds = isFixture
      ? (db.prepare("SELECT DISTINCT study_id AS id FROM achl_evaluation WHERE fixture_id = ?").all(target.fixtureId) as { id: string }[]).map((r) => r.id)
      : [target.studyId];
    const audit = (scope: string, reason: string, ref: string): void => {
      db.prepare("INSERT INTO achl_audit(scope, actor, policy, reasons, digests, created_at) VALUES (?, 'system', 'erasure', ?, ?, ?)").run(
        scope,
        JSON.stringify([reason]),
        JSON.stringify([ref]),
        nowMs(),
      );
    };
    const suspendRelease = (scope: string, digest: string, reason: string): void => {
      void scope; // ponytail: single scope; setReleaseStatus writes to RELEASE_SCOPE
      setReleaseStatus(db, digest, "suspended", "system", [reason], "erasure");
      suspendedReleases++;
    };
    let suspendedReleases = 0;
    for (const id of studyIds) {
      // Releases whose study or whose evaluation evidence belongs to this study lose their evidence with it.
      const dependents = db
        .prepare(
          `SELECT scope, digest FROM achl_release WHERE status NOT IN ('suspended', 'rejected') AND (study_id = ?
             OR evaluation_id IN (SELECT id FROM achl_evaluation WHERE study_id = ?))`,
        )
        .all(id, id) as { scope: string; digest: string }[];
      for (const r of dependents) {
        suspendRelease(r.scope, r.digest, "ERASE_STUDY_RELEASE");
      }
      for (const i of db.prepare("SELECT scope, item_ref FROM achl_catalog_item WHERE origin_study = ? AND status <> 'suspended'").all(id) as { scope: string; item_ref: string }[]) {
        db.prepare("UPDATE achl_catalog_item SET status = 'suspended' WHERE scope = ? AND item_ref = ?").run(i.scope, i.item_ref);
        audit(i.scope, "ERASE_STUDY_ITEM", i.item_ref);
      }
    }
    // Propagate to a fixed point: releases built on suspended items or on suspended parents.
    const badItems = new Set((db.prepare("SELECT scope, item_ref FROM achl_catalog_item WHERE status = 'suspended'").all() as { scope: string; item_ref: string }[]).map((r) => `${r.scope}\u0000${r.item_ref}`));
    for (let changed = true; changed; ) {
      changed = false;
      const suspended = new Set((db.prepare("SELECT scope, digest FROM achl_release WHERE status = 'suspended'").all() as { scope: string; digest: string }[]).map((r) => `${r.scope}\u0000${r.digest}`));
      for (const r of db.prepare("SELECT scope, digest, parent, item_ids FROM achl_release WHERE status NOT IN ('suspended', 'rejected')").all() as {
        scope: string;
        digest: string;
        parent: string | null;
        item_ids: string;
      }[]) {
        let ids: unknown = [];
        try {
          ids = JSON.parse(r.item_ids);
        } catch {
          // malformed item list: treat as no items
        }
        if (Array.isArray(ids) && ids.some((x) => badItems.has(`${r.scope}\u0000${String(x)}`))) {
          suspendRelease(r.scope, r.digest, "ERASE_ITEM_LINEAGE");
          changed = true;
        } else if (r.parent !== null && suspended.has(`${r.scope}\u0000${r.parent}`)) {
          suspendRelease(r.scope, r.digest, "ERASE_PARENT_LINEAGE");
          changed = true;
        }
      }
    }
    // Suspended releases must not stay pointed at by a deployment (a stable or canary digest is never served once erased).
    revertDeployments(db);
    if (isFixture) {
      for (const l of db.prepare("SELECT scope, item_ref, fixture_refs FROM achl_lesson WHERE fixture_refs IS NOT NULL").all() as { scope: string; item_ref: string; fixture_refs: string }[]) {
        let refs: unknown;
        try {
          refs = JSON.parse(l.fixture_refs);
        } catch {
          continue;
        }
        if (Array.isArray(refs) && refs.includes(target.fixtureId)) {
          db.prepare("UPDATE achl_lesson SET fixture_refs = ? WHERE scope = ? AND item_ref = ?").run(JSON.stringify(refs.filter((x) => x !== target.fixtureId)), l.scope, l.item_ref);
        }
      }
      db.prepare("DELETE FROM achl_evaluation WHERE fixture_id = ?").run(target.fixtureId);
      db.prepare("DELETE FROM achl_fixture WHERE id = ?").run(target.fixtureId);
    } else {
      db.prepare("DELETE FROM achl_evaluation WHERE study_id = ?").run(target.studyId);
      db.prepare("DELETE FROM achl_charge_reconcile WHERE unknown_id IN (SELECT id FROM achl_charge_unknown WHERE study_id = ?)").run(target.studyId);
      db.prepare("DELETE FROM achl_charge_unknown WHERE study_id = ?").run(target.studyId);
      db.prepare("DELETE FROM achl_study WHERE id = ?").run(target.studyId);
    }
    return { suspendedReleases };
  });
}
