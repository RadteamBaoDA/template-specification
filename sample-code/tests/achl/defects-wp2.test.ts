import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { setBudget } from "../../app/achl/budget.js";
import { drain } from "../../app/achl/projector.js";
import { commitReceipt, EventLedger, type Lease } from "../../app/achl/receipt.js";
import { ledgerFor } from "../../app/achl/rollout.js";
import { admitStudy, findTriggers } from "../../app/achl/triggers.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const REL = "b".repeat(64);
const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

describe("B9 pending projection is not a missing one", () => {
  it("counts a receipt as receipted only once its outbox row is processed", () => {
    const db = openAchlDb(":memory:");
    for (const id of ["r-done", "r-pending"]) {
      db.prepare("INSERT INTO achl_assignment(scope, run_id, cell, release_digest, arm, bucket, origin, assigned_at) VALUES ('local', ?, 'c', ?, 'candidate', 0, 'user', 1000)").run(id, REL);
      db.prepare("INSERT INTO achl_receipt(scope, run_id, accepted_attempt, generation, outcome, code, first_code, projection, idempotency_key, created_at) VALUES ('local', ?, 1, 1, 'verified', NULL, NULL, NULL, ?, 1000)").run(id, `k-${id}`);
    }
    db.prepare("INSERT INTO achl_outbox(scope, receipt_run_id, created_at, processed_at) VALUES ('local', 'r-done', 1, 2)").run();
    db.prepare("INSERT INTO achl_outbox(scope, receipt_run_id, created_at, processed_at) VALUES ('local', 'r-pending', 1, NULL)").run();
    const c = ledgerFor(db, "c", REL, 0, 5000);
    expect(c).toMatchObject({ assigned: 2, verified: 2, receipted: 1 });
  });
});

describe("B10 a busy database is not a projection failure", () => {
  it("keeps the row unprocessed and records no gap", () => {
    const dir = mkdtempSync(join(tmpdir(), "achl-b10-"));
    dirs.push(dir);
    const path = join(dir, "achl.db");
    const db = openAchlDb(path);
    const other = new DatabaseSync(path);
    try {
      db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_expires_at) VALUES ('local', 'r1', 1, 2, 1, 500)").run();
      db.prepare("INSERT INTO achl_assignment(scope, run_id, cell, release_digest, arm, bucket, origin, assigned_at) VALUES ('local', 'r1', 'cell-a', ?, 'candidate', 0, 'user', 0)").run(REL);
      const lease: Lease = { runId: "r1", attempt: 1, allocation: "a1", generation: 2, epoch: 1, policyRev: "p1", deploymentRev: "d1", templateId: "t" };
      const ledger = new EventLedger(lease);
      ledger.accept({ seq: 1, generation: 2, epoch: 1, digest: "d" });
      commitReceipt(db, {
        lease, ledger, outcome: "verified", code: "NONE", firstCode: null,
        projection: { schema: 1, turns: 1, toolCalls: 1, inputTokens: 1, outputTokens: 1, usageKnown: true },
        deletionConfirmed: true, cell: "cell-a", deferProcessing: true,
      });
      db.exec("PRAGMA busy_timeout=0");
      other.exec("BEGIN IMMEDIATE");
      drain(db);
      drain(db); // two busy passes must not count toward MAX_ATTEMPTS (3)
      other.exec("ROLLBACK");
      db.exec("CREATE TRIGGER boom BEFORE INSERT ON achl_bucket BEGIN SELECT RAISE(ABORT, 'boom'); END");
      drain(db); // one genuine failure: attempts is 1, not 3
      db.exec("DROP TRIGGER boom");
      expect((db.prepare("SELECT COUNT(*) AS n FROM achl_gap").get() as { n: number }).n).toBe(0);
      expect((db.prepare("SELECT COUNT(*) AS n FROM achl_outbox WHERE processed_at IS NULL").get() as { n: number }).n).toBe(1);
      expect(drain(db)).toBe(1);
    } finally {
      other.close();
      db.close();
    }
  });
});

describe("B12 inherited object keys are not profiles", () => {
  let db: DatabaseSync;
  beforeEach(() => {
    db = openAchlDb(":memory:");
    seedAchl(db, SEED_ROOT);
  });
  it("falls back to the caller profile for threshold_profile='constructor'", () => {
    const NOW = Date.UTC(2026, 11, 19, 12, 0, 0);
    const day = new Date(NOW - 86_400_000).toISOString().slice(0, 10);
    const ins = db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('default','cell-a',?,0,'user',?,?,?,?)");
    ins.run(REL, day, "NONE", "verified", 190);
    ins.run(REL, day, "PROF_TOTAL_MISMATCH", "failed", 10);
    const t = findTriggers(db, "production", NOW)[0]!;
    setBudget(db, "default", 5);
    db.prepare("INSERT INTO achl_deployment(scope, cell, revision, cohort_salt, percent, threshold_profile) VALUES ('default', 'cell-a', 1, 's', 0, 'constructor')").run();
    expect(admitStudy(db, t, { inCanary: false, activeStudy: false, profile: "production" }).admitted).toBe(true);
  });
});
