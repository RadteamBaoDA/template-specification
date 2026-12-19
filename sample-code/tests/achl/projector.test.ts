import type { DatabaseSync } from "node:sqlite";
import { beforeEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { drain, classify } from "../../app/achl/projector.js";
import { commitReceipt, EventLedger, type Lease } from "../../app/achl/receipt.js";
import { GrantStore } from "../../app/proxy.js";
import { charge, remaining, setBudget, setRoutePrice, wireGrantUsage } from "../../app/achl/budget.js";
import { erase, enforce, RETENTION_DAYS } from "../../app/achl/retention.js";
const DAY = 86_400_000;
const PROJECTION = { schema: 1, turns: 2, toolCalls: 3, inputTokens: 900, outputTokens: 100, usageKnown: true };
const REL = "b".repeat(64);

let db: DatabaseSync;

function lease(runId: string): Lease {
  return { runId, attempt: 1, allocation: "a1", generation: 2, epoch: 1, policyRev: "p1", deploymentRev: "d1", templateId: "tpl-1" };
}

function run(runId: string, bucket = 0, origin = "user") {
  db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_expires_at) VALUES ('default', ?, 1, 2, 1, 500)").run(runId);
  db.prepare(
    "INSERT INTO achl_assignment(scope, run_id, cell, release_digest, arm, bucket, origin, assigned_at) VALUES ('default', ?, 'cell-a', ?, 'candidate', ?, ?, 0)",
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
  return db.prepare("SELECT cell, release_digest, cohort, origin, day, code, outcome, runs, usage_known_runs, sum_value, histogram FROM achl_bucket ORDER BY code, outcome").all() as Record<string, unknown>[];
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
    expect(classify("verified", "NONE")).toEqual({ outcome: "verified", code: "NONE" });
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
      "INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status, spend_micro) VALUES ('default', ?, 'cell-a', ?, 'PROF_TOTAL_MISMATCH', '2026-12-18', 1, 'leased', 0)",
    ).run(id, REL);
    return id;
  }

  it("a null cost makes the study's remaining budget unknown", () => {
    setBudget(db, "default", 2);
    const id = study();
    charge(db, id, "solver", 0.5);
    expect(remaining(db, id)).toBeCloseTo(1.5, 6);
    charge(db, id, "judge", null);
    expect(remaining(db, id)).toBeNull();
  });

  it("GrantStore usage is charged with route prices; unknown usage is recorded unknown", () => {
    setBudget(db, "default", 10);
    const id = study();
    setRoutePrice(db, "default", "prov-1", 2, 1.0, 2.0);
    const grants = new GrantStore();
    wireGrantUsage(db, grants);
    const g = { runId: "r1", providerId: "prov-1", purpose: "run", studyId: id, achl: { routeRevision: "2" } } as never;
    grants.record(g, { input: 1_000_000, output: 500_000, known: true });
    expect(remaining(db, id)).toBeCloseTo(10 - 2, 6);
    grants.record(g, { input: 0, output: 0, known: false });
    expect(remaining(db, id)).toBeNull();
  });
});

describe("retention and erasure", () => {
  it("expires raw data at 7 days, aggregates at 30 and decision audit at 90", () => {
    expect(RETENTION_DAYS).toEqual({ raw: 7, aggregate: 30, decisionAudit: 90 });
    const now = Date.UTC(2026, 11, 19);
    const day = (n: number) => new Date(now - n * DAY).toISOString().slice(0, 10);
    for (const [d, n] of [[day(40), 1], [day(3), 1]] as const) {
      db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('default', 'cell-a', ?, 0, 'user', ?, 'NONE', 'verified', ?)").run(REL, d, n);
    }
    db.prepare("INSERT INTO achl_audit(scope, actor, created_at) VALUES ('default', 'u', ?)").run(now - 100 * DAY);
    db.prepare("INSERT INTO achl_audit(scope, actor, created_at) VALUES ('default', 'u', ?)").run(now - 10 * DAY);
    enforce(db, now);
    expect(db.prepare("SELECT day FROM achl_bucket").all()).toEqual([{ day: day(3) }]);
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_audit").get()).toEqual({ n: 1 });
  });

  it("erasing a study suspends dependent releases and keeps nothing it produced", () => {
    db.prepare("INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status) VALUES ('default', 'st1', 'cell-a', ?, 'X', '2026-12-18', 1, 'completed')").run(REL);
    db.prepare("INSERT INTO achl_evaluation(scope, id, study_id, arm, fixture_id, seed, attempt, pinned_identities) VALUES ('default', 'e1', 'st1', 'candidate', 'f1', 1, 1, '{}')").run();
    db.prepare("INSERT INTO achl_release(scope, digest, cell, manifest, item_ids, risk_class, status, study_id, created_at) VALUES ('default', ?, 'cell-a', '{}', '[]', 'low', 'qualified', 'st1', 0)").run(REL);
    expect(erase(db, { studyId: "st1" })).toEqual({ suspendedReleases: 1 });
    expect(db.prepare("SELECT status FROM achl_release").get()).toEqual({ status: "suspended" });
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_study").get()).toEqual({ n: 0 });
  });

  it("ordinary expiry keeps qualified evidence", () => {
    db.prepare("INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status) VALUES ('default', 'st2', 'cell-a', ?, 'X', '2026-01-01', 1, 'completed')").run(REL);
    db.prepare("INSERT INTO achl_release(scope, digest, cell, manifest, item_ids, risk_class, status, study_id, created_at) VALUES ('default', ?, 'cell-a', '{}', '[]', 'low', 'qualified', 'st2', 0)").run(REL);
    enforce(db, Date.now() + 365 * DAY);
    expect(db.prepare("SELECT status FROM achl_release").get()).toEqual({ status: "qualified" });
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_study").get()).toEqual({ n: 1 });
  });
});
