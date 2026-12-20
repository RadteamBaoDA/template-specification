import { DatabaseSync } from "node:sqlite";
import { beforeEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { drain, classify, projectorStats } from "../../app/achl/projector.js";
import { commitReceipt, EventLedger, type Lease } from "../../app/achl/receipt.js";
import { GrantStore } from "../../app/proxy.js";
import { charge, reconcileUnknown, remaining, budgetFailures, setBudget, setRoutePrice, wireGrantUsage } from "../../app/achl/budget.js";
import { erase, enforce, RETENTION_DAYS } from "../../app/achl/retention.js";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach } from "vitest";
const DAY = 86_400_000;
const PROJECTION = { schema: 1, turns: 2, toolCalls: 3, inputTokens: 900, outputTokens: 100, usageKnown: true };
const REL = "b".repeat(64);

let db: DatabaseSync;

function lease(runId: string): Lease {
  return { runId, attempt: 1, allocation: "a1", generation: 2, epoch: 1, policyRev: "p1", deploymentRev: "d1", templateId: "tpl-1" };
}

function run(runId: string, bucket = 0, origin = "user") {
  db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_expires_at) VALUES ('local', ?, 1, 2, 1, 500)").run(runId);
  db.prepare(
    "INSERT INTO achl_assignment(scope, run_id, cell, release_digest, arm, bucket, origin, assigned_at) VALUES ('local', ?, 'cell-a', ?, 'candidate', ?, ?, 0)",
  ).run(runId, REL, bucket, origin);
}

function receipt(runId: string, over: { outcome?: "verified" | "failed" | "cancelled"; code?: string; projection?: unknown; deferProcessing?: boolean } = {}) {
  const l = lease(runId);
  const ledger = new EventLedger(l);
  ledger.accept({ seq: 1, generation: 2, epoch: 1, digest: "d" });
  return commitReceipt(db, {
    lease: l,
    ledger,
    outcome: over.outcome ?? "verified",
    code: over.code ?? "NONE",
    firstCode: null,
    projection: over.projection === undefined ? PROJECTION : over.projection,
    deletionConfirmed: true,
    cell: "cell-a",
    deferProcessing: over.deferProcessing ?? true,
  });
}

function bucketRows() {
  return db.prepare("SELECT scope, cell, release_digest, cohort, origin, day, code, outcome, runs, usage_known_runs, sum_value, histogram FROM achl_bucket ORDER BY code, outcome").all() as Record<string, unknown>[];
}

beforeEach(() => {
  db = openAchlDb(":memory:");
});

describe("classify", () => {
  it("keeps quality codes as failures and sends infrastructure codes to excluded", () => {
    expect(classify("failed", "PROF_TOTAL_MISMATCH")).toEqual({ outcome: "failed", code: "PROF_TOTAL_MISMATCH" });
    for (const code of ["CAPACITY", "INVALID_TOOL", "TIMEOUT", "POLICY_DENIED", "PROVIDER_ERROR", "CHECK_UNAVAILABLE", "UNKNOWN"]) {
      expect(classify("failed", code)).toEqual({ outcome: "excluded", code });
    }
    expect(classify("failed", "SOMETHING_ELSE")).toEqual({ outcome: "excluded", code: "UNKNOWN" });
    expect(classify("verified", "NONE")).toEqual({ outcome: "verified", code: "OK" });
    // C-1: real check failures end as incomplete + quality code and still count as failures.
    expect(classify("incomplete", "OFFICE_COVERAGE")).toEqual({ outcome: "failed", code: "OFFICE_COVERAGE" });
    expect(classify("cancelled", "OFFICE_COVERAGE")).toEqual({ outcome: "excluded", code: "OFFICE_COVERAGE" });
  });
});

describe("projector", () => {
  it("replay is idempotent: a second drain never double counts", () => {
    run("r1");
    receipt("r1");
    expect(drain(db)).toBe(1);
    expect(drain(db)).toBe(0);
    expect(drain(db)).toBe(0);
    const rows = bucketRows();
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({ runs: 1, usage_known_runs: 1, sum_value: 1000 });
  });

  it("infra codes are excluded from the denominator", () => {
    run("r1");
    run("r2");
    run("r3");
    receipt("r1", { outcome: "verified", code: "NONE" });
    receipt("r2", { outcome: "failed", code: "PROF_TOTAL_MISMATCH" });
    receipt("r3", { outcome: "failed", code: "TIMEOUT" });
    drain(db);
    const byOutcome = Object.fromEntries(
      (db.prepare("SELECT outcome, SUM(runs) AS n FROM achl_bucket GROUP BY outcome").all() as { outcome: string; n: number }[]).map((r) => [r.outcome, r.n]),
    );
    expect(byOutcome).toEqual({ verified: 1, failed: 1, excluded: 1 });
  });

  it("projects an incomplete + quality-code receipt as a failure", () => {
    run("r1");
    receipt("r1", { outcome: "incomplete" as never, code: "OFFICE_COVERAGE" });
    drain(db);
    expect(bucketRows()).toMatchObject([{ code: "OFFICE_COVERAGE", outcome: "failed", runs: 1 }]);
  });

  it("a throwing row does not stall the queue; after 3 attempts it becomes a gap and a counter", () => {
    run("r1");
    run("r2");
    receipt("r1");
    receipt("r2", { code: "OK" });
    db.exec("UPDATE achl_receipt SET projection = '{bad' WHERE run_id = 'r1'");
    const before = projectorStats().failedRows;
    for (let i = 0; i < 3; i++) drain(db);
    expect(bucketRows()).toHaveLength(1); // r2 projected despite r1 failing
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_outbox WHERE processed_at IS NULL").get()).toEqual({ n: 0 });
    expect(db.prepare("SELECT cell, reason_code FROM achl_gap").all()).toEqual([{ cell: "cell-a", reason_code: "PROJECTION_FAILED_GAP" }]);
    expect(projectorStats().failedRows).toBe(before + 3);
  });

  it("commitReceipt returns its committed result when inline projection throws", () => {
    run("r1");
    db.exec("CREATE TRIGGER boom BEFORE INSERT ON achl_bucket BEGIN SELECT RAISE(ABORT, 'boom'); END");
    const r = receipt("r1", { deferProcessing: false });
    expect(r.receiptAccepted).toBe(true);
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_receipt").get()).toEqual({ n: 1 });
    db.exec("DROP TRIGGER boom");
    expect(drain(db)).toBe(1);
  });

  it("counts runs without usage as unknown, not zero tokens", () => {
    run("r1");
    receipt("r1", { projection: { ...PROJECTION, usageKnown: false, inputTokens: 0, outputTokens: 0 } });
    drain(db);
    expect(bucketRows()[0]).toMatchObject({ runs: 1, usage_known_runs: 0, sum_value: 0 });
  });

  it("skips outbox rows without an assignment but still marks them processed", () => {
    receipt("loose");
    expect(drain(db)).toBe(1);
    expect(bucketRows()).toEqual([]);
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_outbox WHERE processed_at IS NULL").get()).toEqual({ n: 0 });
  });

  it("bucket has no free text: every text column is an enum, a code token or an opaque id", () => {
    run("r1", 3, "user");
    run("r2", 4, "eval");
    receipt("r1", { outcome: "failed", code: "PROF_TOTAL_MISMATCH" });
    receipt("r2", { outcome: "cancelled", code: "USER_CANCELLED" });
    drain(db);
    const rows = bucketRows();
    expect(rows.length).toBeGreaterThan(0);
    for (const r of rows) {
      expect(String(r.scope)).toMatch(/^[a-z0-9_-]+$/);
      expect(String(r.cell)).toMatch(/^[a-z0-9_-]+$/);
      expect(String(r.release_digest)).toMatch(/^[0-9a-f]{64}$/);
      expect(["user", "eval", "sweep", "synthetic_traffic"]).toContain(r.origin);
      expect(["verified", "failed", "excluded"]).toContain(r.outcome);
      expect(String(r.day)).toMatch(/^\d{4}-\d{2}-\d{2}$/);
      expect(String(r.code)).toMatch(/^[A-Z0-9_:.\-]+$/);
    }
  });
});

describe("budget charging", () => {
  function study(id = "s1"): string {
    db.prepare(
      "INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status, spend_micro) VALUES ('local', ?, 'cell-a', ?, 'PROF_TOTAL_MISMATCH', '2026-12-18', 1, 'leased', 0)",
    ).run(id, REL);
    return id;
  }

  it("a null cost makes the study's remaining budget unknown", () => {
    setBudget(db, "local", 2);
    const id = study();
    charge(db, id, "solver", 0.5);
    expect(remaining(db, id)).toBeCloseTo(1.5, 6);
    charge(db, id, "judge", null);
    expect(remaining(db, id)).toBeNull();
  });

  it("GrantStore usage is charged with route prices; unknown usage is recorded unknown", () => {
    setBudget(db, "local", 10);
    const id = study();
    setRoutePrice(db, "local", "prov-1", 2, 1.0, 2.0);
    const grants = new GrantStore();
    wireGrantUsage(db, grants);
    const g = { runId: "r1", providerId: "prov-1", purpose: "run", studyId: id, achl: { routeRevision: "2" } } as never;
    grants.record(g, { input: 1_000_000, output: 500_000, known: true });
    expect(remaining(db, id)).toBeCloseTo(10 - 2, 6);
    grants.record(g, { input: 0, output: 0, known: false });
    expect(remaining(db, id)).toBeNull();
  });
});

describe("budget hardening", () => {
  function study(id = "s1"): string {
    db.prepare(
      "INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status, spend_micro) VALUES ('local', ?, 'cell-a', ?, 'PROF_TOTAL_MISMATCH', '2026-12-18', 1, 'leased', 0)",
    ).run(id, REL);
    return id;
  }

  it("a failing charge falls back to an unknown charge instead of free spend", () => {
    setBudget(db, "local", 10);
    const id = study();
    setRoutePrice(db, "local", "prov-1", 2, -1, 0); // negative price makes charge() throw
    const grants = new GrantStore();
    wireGrantUsage(db, grants);
    grants.record({ runId: "r1", providerId: "prov-1", purpose: "run", studyId: id, achl: { routeRevision: "2" } } as never, { input: 10, output: 10, known: true });
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_charge_unknown").get()).toEqual({ n: 1 });
    expect(remaining(db, id)).toBeNull();
  });

  it("surfaces a counter when even the unknown fallback fails", () => {
    const id = study();
    const grants = new GrantStore();
    wireGrantUsage(db, grants);
    db.exec("DROP TABLE achl_charge_unknown");
    const before = budgetFailures();
    grants.record({ runId: "r1", providerId: "p", purpose: "run", studyId: id } as never, { input: 1, output: 1, known: false });
    expect(budgetFailures()).toBe(before + 1);
  });

  it("eval grants are solver spend", () => {
    setBudget(db, "local", 10);
    const id = study();
    setRoutePrice(db, "local", "prov-1", 2, 1, 1);
    const grants = new GrantStore();
    wireGrantUsage(db, grants);
    grants.record({ runId: "r1", providerId: "prov-1", purpose: "eval", studyId: id, achl: { routeRevision: "2" } } as never, { input: 1_000_000, output: 0, known: true });
    expect(db.prepare("SELECT kind FROM achl_charge").get()).toEqual({ kind: "solver" });
  });

  it("reconcileUnknown clears a study's unknown rows and records the amount", () => {
    setBudget(db, "local", 10);
    const id = study();
    charge(db, id, "judge", null);
    expect(remaining(db, id)).toBeNull();
    expect(reconcileUnknown(db, id, 0.75)).toBe(1);
    expect(remaining(db, id)).toBeCloseTo(9.25, 6);
    expect(reconcileUnknown(db, id, 1)).toBe(0);
  });
});

describe("retention and erasure", () => {
  it("expires raw data at 7 days, aggregates at 30 and decision audit at 90", () => {
    expect(RETENTION_DAYS).toEqual({ raw: 7, aggregate: 30, decisionAudit: 90 });
    const now = Date.UTC(2026, 11, 19);
    const day = (n: number) => new Date(now - n * DAY).toISOString().slice(0, 10);
    for (const [d, n] of [[day(40), 1], [day(3), 1]] as const) {
      db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('local', 'cell-a', ?, 0, 'user', ?, 'NONE', 'verified', ?)").run(REL, d, n);
    }
    db.prepare("INSERT INTO achl_audit(scope, actor, created_at) VALUES ('local', 'u', ?)").run(now - 100 * DAY);
    db.prepare("INSERT INTO achl_audit(scope, actor, created_at) VALUES ('local', 'u', ?)").run(now - 10 * DAY);
    enforce(db, now);
    expect(db.prepare("SELECT day FROM achl_bucket").all()).toEqual([{ day: day(3) }]);
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_audit").get()).toEqual({ n: 1 });
  });

  it("erasing a study suspends dependent releases and keeps nothing it produced", () => {
    db.prepare("INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status) VALUES ('local', 'st1', 'cell-a', ?, 'X', '2026-12-18', 1, 'completed')").run(REL);
    db.prepare("INSERT INTO achl_evaluation(scope, id, study_id, arm, fixture_id, seed, attempt, pinned_identities) VALUES ('local', 'e1', 'st1', 'candidate', 'f1', 1, 1, '{}')").run();
    db.prepare("INSERT INTO achl_release(scope, digest, cell, manifest, item_ids, risk_class, status, study_id, created_at) VALUES ('local', ?, 'cell-a', '{}', '[]', 'low', 'candidate', 'st1', 0)").run(REL);
    expect(erase(db, { studyId: "st1" })).toEqual({ suspendedReleases: 1 });
    expect(db.prepare("SELECT status FROM achl_release").get()).toEqual({ status: "suspended" });
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_study").get()).toEqual({ n: 0 });
  });

  it("enforce nulls raw projections and deletes expired assignments", () => {
    const now = Date.now();
    run("old");
    db.prepare("UPDATE achl_assignment SET assigned_at = ?").run(now - 10 * DAY);
    db.prepare("UPDATE achl_run SET lease_expires_at = 1").run();
    receipt("old");
    drain(db);
    db.prepare("UPDATE achl_receipt SET created_at = ?").run(now - 10 * DAY);
    db.prepare("UPDATE achl_outbox SET created_at = ?").run(now - 10 * DAY);
    const r = enforce(db, now);
    expect(r.rawProjections).toBe(1);
    expect(r.rawAssignments).toBe(1);
    expect(db.prepare("SELECT projection FROM achl_receipt").get()).toEqual({ projection: null });
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_assignment").get()).toEqual({ n: 0 });
  });

  it("an unprocessed outbox row past raw retention becomes a gap, not a usage-unknown projection", () => {
    const now = Date.now();
    run("old");
    receipt("old");
    db.prepare("UPDATE achl_receipt SET created_at = ?").run(now - 10 * DAY);
    db.prepare("UPDATE achl_outbox SET created_at = ?").run(now - 10 * DAY);
    enforce(db, now);
    expect(drain(db)).toBe(0);
    expect(bucketRows()).toEqual([]);
    expect(db.prepare("SELECT reason_code FROM achl_gap").all()).toEqual([{ reason_code: "RAW_EXPIRED_UNPROJECTED_GAP" }]);
  });

  it("erasing a fixture suspends the whole lineage and audits each suspension", () => {
    db.prepare("INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status) VALUES ('local', 'st1', 'cell-a', ?, 'X', '2026-12-18', 1, 'completed')").run(REL);
    db.prepare("INSERT INTO achl_evaluation(scope, id, study_id, arm, fixture_id, seed, attempt, pinned_identities) VALUES ('local', 'e1', 'st1', 'candidate', 'f1', 1, 1, '{}')").run();
    db.prepare("INSERT INTO achl_catalog_item(scope, item_ref, kind, sha256, bytes, profile, status, origin_study) VALUES ('local', 'item1', 'lesson', 'x', 1, 'any', 'approved', 'st1')").run();
    const rel = (d: string, parent: string | null, items: string[], study: string | null) =>
      db.prepare("INSERT INTO achl_release(scope, digest, parent, cell, manifest, item_ids, risk_class, status, study_id, created_at) VALUES ('local', ?, ?, 'cell-a', '{}', ?, 'low', 'candidate', ?, 0)").run(d, parent, JSON.stringify(items), study);
    rel("r1", null, [], "st1");
    rel("r2", null, ["item1"], null); // references suspended item
    rel("r3", "r2", [], null); // parent chain includes a suspended release
    rel("r4", null, [], null); // unrelated
    expect(erase(db, { fixtureId: "f1" })).toEqual({ suspendedReleases: 3 });
    expect(db.prepare("SELECT digest, status FROM achl_release ORDER BY digest").all()).toEqual([
      { digest: "r1", status: "suspended" },
      { digest: "r2", status: "suspended" },
      { digest: "r3", status: "suspended" },
      { digest: "r4", status: "candidate" },
    ]);
    expect(db.prepare("SELECT status FROM achl_catalog_item").get()).toEqual({ status: "suspended" });
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_audit").get()).toEqual({ n: 4 }); // 3 releases + 1 item
  });

  it("erasing a study removes its unknown-charge rows", () => {
    db.prepare("INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status) VALUES ('local', 'st1', 'cell-a', ?, 'X', '2026-12-18', 1, 'completed')").run(REL);
    charge(db, "st1", "judge", null);
    erase(db, { studyId: "st1" });
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_charge_unknown").get()).toEqual({ n: 0 });
  });

  it("ordinary expiry keeps qualified evidence", () => {
    db.prepare("INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status) VALUES ('local', 'st2', 'cell-a', ?, 'X', '2026-01-01', 1, 'completed')").run(REL);
    db.prepare("INSERT INTO achl_release(scope, digest, cell, manifest, item_ids, risk_class, status, study_id, created_at) VALUES ('local', ?, 'cell-a', '{}', '[]', 'low', 'candidate', 'st2', 0)").run(REL);
    enforce(db, Date.now() + 365 * DAY);
    expect(db.prepare("SELECT status FROM achl_release").get()).toEqual({ status: "candidate" });
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_study").get()).toEqual({ n: 1 });
  });
});

describe("busy database", () => {
  const REL = "b".repeat(64);
  const dirs: string[] = [];
  afterEach(() => {
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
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
});
