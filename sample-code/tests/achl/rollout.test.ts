import { HIST_BINS, binOf, normalizeHist } from "../../app/achl/projector.js";
import { mkdtempSync, rmSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createApp, startServers, type Settings } from "../../app/main.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb, tx } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { acquire, cancelHolder, release as releaseSlot } from "../../app/achl/learning-slot.js";
import { resolveRelease, recordAssignment } from "../../app/achl/resolve.js";
import { casDeployment, cellKey, getRelease, registerCell, revokeItem, setReleaseStatus, type CellIdentity } from "../../app/achl/releases.js";
import { EventLedger, commitReceipt, type Lease } from "../../app/achl/receipt.js";
import { achlPolicy } from "../../app/achl/routes-policy.js";
import { onCancel } from "../../app/achl/learning-slot.js";
import { enforce } from "../../app/achl/retention.js";
import { erase } from "../../app/achl/retention.js";
import { EMERGENCY_KEY, achlOn, admitCandidate, applySafety, checkLedger, evaluateStage, ledgerFor, revertDeployments, tick, type Fence } from "../../app/achl/rollout.js";
import { CHECK_CODES } from "../../app/achl/templates.js";
import { authorize, roleOf, ROLE_ACTIONS } from "../../app/achl/admin.js";
import { OFFICE, OFFICE_CELL, addItem, create, mkDraft, registerOffice } from "./release-helpers.js";
import type { PackageManifest } from "../../app/achl/packages.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const NOW = Date.parse("2026-12-20T00:00:00Z");
const TOKEN = randomBytes(24).toString("hex");

const dirs: string[] = [];
const dbs: DatabaseSync[] = [];
const stores: ProviderStore[] = [];
afterEach(() => {
  for (const st of stores.splice(0)) st.close();
  for (const d of dbs.splice(0)) d.close();
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

let DATA = "";
function openDb(): DatabaseSync {
  const dir = mkdtempSync(join(tmpdir(), "achl-roll-"));
  dirs.push(dir);
  DATA = dir;
  const db = openAchlDb(join(dir, "achl.db"));
  dbs.push(db);
  seedAchl(db, SEED_ROOT);
  for (const [id, kind] of [["workbuddy_office-base@1", "prompt"], ["workbook-enumerate@1", "skill"], ["workbook-reconcile@1", "skill"]]) addItem(db, id, kind);
  registerOffice(db);
  return db;
}

const CELL = OFFICE_CELL;
const manifest = (release: string): PackageManifest => ({
  schema: 1, release, family: "workbuddy_office", profile: "production", image: "img", policy: "p",
  prompt: "workbuddy_office-base@1", skill: "workbook-enumerate@1", active: ["read"], deferred: [], checks: [],
  limits: { turns: 10, repairs: 1, delegates: 0 },
});
function release(db: DatabaseSync, name: string, skill = "workbook-enumerate@1", parent: string | null = null): string {
  const m = manifest(name);
  const d = mkDraft({ ...m, skill }, [["workbuddy_office-base@1", "prompt"], [skill, "skill"]], CELL, parent);
  create(db, DATA, d);
  return d.digest;
}

// Stable baseline and a canary candidate in the office cell; the deployment row is at revision 1.
function canaryCell(db: DatabaseSync, opts: { percent?: number; stageStartedAt?: number; profile?: "production" | "local"; candidatePercent?: number } = {}) {
  const stable = release(db, "stable-d");
  setReleaseStatus(db, stable, "stable", "test", []);
  const cand = release(db, "canary-d", "workbook-reconcile@1", stable);
  setReleaseStatus(db, cand, "canary", "test", []);
  const r = casDeployment(db, CELL, 0, {
    stableDigest: stable,
    candidateDigest: cand,
    percent: opts.percent ?? 5,
    stageStartedAt: opts.stageStartedAt ?? NOW - 25 * HOUR,
    thresholdProfile: opts.profile ?? "production",
  });
  if (!r.ok) throw new Error("setup cas failed");
  return { stable, cand };
}

// Writes assignments for a digest (and receipts when outcome is set). `outcome` null leaves the run without a receipt.
function runs(db: DatabaseSync, digest: string, arm: "candidate" | "stable", n: number, outcome: string | null, at: number, prefix: string): void {
  for (let i = 0; i < n; i++) {
    const runId = `${prefix}-${i}`;
    recordAssignment(db, { runId, cell: CELL, digest, arm, bucket: i % 100, origin: "user" });
    db.prepare("UPDATE achl_assignment SET assigned_at = ? WHERE scope = 'local' AND run_id = ?").run(at, runId);
    if (outcome !== null) {
      db.prepare(
        "INSERT INTO achl_receipt(scope, run_id, accepted_attempt, generation, outcome, code, first_code, projection, idempotency_key, created_at) VALUES ('local', ?, 1, 1, ?, NULL, NULL, NULL, ?, ?)",
      ).run(runId, outcome, `key-${runId}`, at);
    }
  }
}

const dep = (db: DatabaseSync) =>
  db.prepare("SELECT revision, stable_digest, candidate_digest, percent, stage_started_at FROM achl_deployment WHERE scope = 'local' AND cell = ?").get(CELL) as {
    revision: number;
    stable_digest: string | null;
    candidate_digest: string | null;
    percent: number;
    stage_started_at: number | null;
  };
const statusOf = (db: DatabaseSync, digest: string) => getRelease(db, digest)?.status;

// Day buckets of the stage window. `ok` verified runs and `missing` CHECK_UNAVAILABLE runs for one arm and origin.
function bucket(db: DatabaseSync, digest: string, o: { ok?: number; missing?: number; origin?: string; at?: number; sum?: number; hist?: number[] }): void {
  const day = new Date(o.at ?? NOW - 20 * HOUR).toISOString().slice(0, 10);
  const origin = o.origin ?? "user";
  const put = (code: string, outcome: string, n: number): void => {
    if (n === 0) return;
    const hist = o.hist ?? [0, n, 0, 0, 0];
    db.prepare(
      "INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs, usage_known_runs, sum_value, histogram, revision) VALUES ('local', ?, ?, 0, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
    ).run(CELL, digest, origin, day, code, outcome, n, n, o.sum ?? n * 1000, JSON.stringify(hist));
  };
  put("OK", "verified", o.ok ?? 0);
  put("CHECK_UNAVAILABLE", "failed", o.missing ?? 0);
}
const okBuckets = (db: DatabaseSync, cand: string, stable: string): void => {
  bucket(db, cand, { ok: 100 });
  bucket(db, stable, { ok: 100 });
};

const stageLive = (over: Partial<Parameters<typeof evaluateStage>[0]> = {}) => ({
  hoursAtStage: 30,
  completedCandidate: 100,
  completedStable: 100,
  stableRate: 0.9,
  candidateRate: 0.9,
  p95Ratio: 1,
  tokenRatio: 1,
  missingCheckDelta: 0,
  ...over,
});

describe("evaluateStage", () => {
  it("exactly 3pp no revert", () => {
    const r = evaluateStage(stageLive({ stableRate: 0.9, candidateRate: 0.87 }), "production");
    expect(r.disposition).not.toBe("reverted");
    expect(r.disposition).toBe("stage_advance_eligible");
  });

  it("over 3pp revert", () => {
    expect(evaluateStage(stageLive({ stableRate: 0.9, candidateRate: 0.86 }), "production")).toEqual({ disposition: "reverted", reason: "QUALITY_DECLINE_GT_3PP" });
  });

  it("p95 over 110 % holds", () => {
    expect(evaluateStage(stageLive({ p95Ratio: 1.11 }), "production")).toEqual({ disposition: "hold", reason: "RESOURCE_OR_MISSING_GUARDRAIL" });
    expect(evaluateStage(stageLive({ tokenRatio: 1.11 }), "production").disposition).toBe("hold");
    expect(evaluateStage(stageLive({ missingCheckDelta: 1 }), "production").disposition).toBe("hold");
  });

  it("insufficient stage holds", () => {
    expect(evaluateStage(stageLive({ hoursAtStage: 10 }), "production")).toEqual({ disposition: "hold", reason: "INSUFFICIENT_STAGE_DATA" });
    expect(evaluateStage(stageLive({ completedStable: 99 }), "production").disposition).toBe("hold");
  });

  it("7 d revert", () => {
    expect(evaluateStage(stageLive({ hoursAtStage: 168, completedCandidate: 5 }), "production")).toEqual({ disposition: "reverted", reason: "STAGE_HOLD_TIMEOUT_7D" });
  });

  it("stage advance satisfied", () => {
    expect(evaluateStage(stageLive(), "production")).toEqual({ disposition: "stage_advance_eligible", reason: expect.any(String) });
    expect(evaluateStage(stageLive({ hoursAtStage: 0.2, completedCandidate: 10, completedStable: 10 }), "local").disposition).toBe("stage_advance_eligible");
  });
});

describe("checkLedger", () => {
  it("ledger 90/100 exact denominator", () => {
    expect(checkLedger({ assigned: 100, verified: 90, cancelled: 4, interrupted: 0, failed: 6, absent: 0 })).toEqual({ ok: true, observedRate: "90/100", frozen: false });
  });

  it("sum mismatch rejected", () => {
    expect(checkLedger({ assigned: 100, verified: 90, cancelled: 4, interrupted: 0, failed: 5, absent: 0 }).ok).toBe(false);
  });

  it("absent runs freeze expansion", () => {
    expect(checkLedger({ assigned: 10, verified: 8, cancelled: 0, interrupted: 0, failed: 1, absent: 1 })).toMatchObject({ ok: true, frozen: true });
  });
});

describe("rollout ledger window", () => {
  it("counts only assignments made inside the stage window", () => {
    const db = openDb();
    const { cand } = canaryCell(db);
    runs(db, cand, "candidate", 3, "verified", NOW - 30 * DAY, "old");
    runs(db, cand, "candidate", 2, "verified", NOW - HOUR, "new");
    expect(ledgerFor(db, CELL, cand, NOW - 25 * HOUR)).toMatchObject({ assigned: 2, verified: 2 });
  });
});

describe("final review A-I1/A-I2 ledger", () => {
  const withRun = (db: DatabaseSync, runId: string, lease: number, terminal: string | null = null): void => {
    db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_owner, lease_expires_at, terminal_state) VALUES ('local', ?, 1, 1, 1, 'oneshot', ?, ?)").run(runId, lease, terminal);
  };
  it("A-I1: a receipt-less run whose lease lapsed or ended counts as interrupted, a live lease stays absent", () => {
    const db = openDb();
    const { cand } = canaryCell(db);
    runs(db, cand, "candidate", 3, null, NOW - HOUR, "x");
    withRun(db, "x-0", NOW + HOUR); // live
    withRun(db, "x-1", NOW - 1); // expired
    withRun(db, "x-2", NOW + HOUR, "killed"); // ended
    expect(ledgerFor(db, CELL, cand, NOW - 25 * HOUR, NOW)).toMatchObject({ assigned: 3, absent: 1, interrupted: 2, cancelled: 0 });
  });
  it("A-I1: a cancelled canary-arm run does not freeze the stage", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, cand, "candidate", 1, null, NOW - 20 * HOUR, "dead");
    withRun(db, "dead-0", NOW - 10 * HOUR);
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    runs(db, stable, "stable", 1, null, NOW - 20 * HOUR, "sdead"); // equal operational rate (FR-REL-03)
    withRun(db, "sdead-0", NOW - 10 * HOUR);
    okBuckets(db, cand, stable);
    tick(db, NOW);
    expect(dep(db).percent).toBe(20);
  });
  // Geometric 5 % bins: the p95 gate (> 1.1) fires for a 1.12x candidate and not for a 1.05x one.
  const p95Case = (factor: number): number => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    const at = (tokens: number): number[] => {
      const h = new Array<number>(HIST_BINS).fill(0);
      h[binOf(tokens)] = 100;
      return h;
    };
    bucket(db, stable, { ok: 100, hist: at(10_000) });
    bucket(db, cand, { ok: 100, hist: at(10_000 * factor) });
    tick(db, NOW);
    return dep(db).percent;
  };
  it("finer p95 bins: candidate p95 1.12x stable holds the stage, 1.05x advances it", () => {
    expect(p95Case(1.12)).toBe(5);
    expect(p95Case(1.05)).toBe(20);
  });
  it("a legacy 5-bin histogram row is read as coarse bins", () => {
    expect(normalizeHist([0, 3, 0, 0, 2])).toHaveLength(HIST_BINS);
    expect(normalizeHist([0, 3, 0, 0, 2]).reduce((a, b) => a + b, 0)).toBe(5);
    expect(normalizeHist([0, 3, 0, 0, 0])[binOf(4_000)]).toBe(3);
  });
  it("A-I2: sweep and eval origins stay out of the ledger", () => {
    const db = openDb();
    const { cand } = canaryCell(db);
    runs(db, cand, "candidate", 2, "verified", NOW - HOUR, "u");
    for (const origin of ["sweep", "eval"]) {
      recordAssignment(db, { runId: `o-${origin}`, cell: CELL, digest: cand, arm: "candidate", bucket: 1, origin: origin as "sweep" });
      db.prepare("UPDATE achl_assignment SET assigned_at = ? WHERE scope = 'local' AND run_id = ?").run(NOW - HOUR, `o-${origin}`);
    }
    expect(ledgerFor(db, CELL, cand, NOW - 25 * HOUR, NOW)).toMatchObject({ assigned: 2 });
  });
});

describe("OW2 rollout quality gates (N-1, O-1, O-3)", () => {
  const withRun = (db: DatabaseSync, runId: string): void => {
    db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_owner, lease_expires_at, terminal_state) VALUES ('local', ?, 1, 1, 1, 'oneshot', ?, NULL)").run(runId, NOW - 1);
  };
  const local = (db: DatabaseSync) => canaryCell(db, { percent: 5, stageStartedAt: NOW - 2 * HOUR, profile: "local" });
  it("N-1: one interrupted candidate run is not a quality failure", () => {
    const db = openDb();
    const { stable, cand } = local(db);
    runs(db, cand, "candidate", 10, "verified", NOW - HOUR, "c");
    runs(db, cand, "candidate", 1, null, NOW - HOUR, "dead");
    withRun(db, "dead-0");
    runs(db, stable, "stable", 10, "verified", NOW - HOUR, "s");
    bucket(db, cand, { ok: 10, at: NOW - HOUR });
    bucket(db, stable, { ok: 10, at: NOW - HOUR });
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("canary");
  });
  it("N-1: a stable in-flight (absent) run does not lower stable's operational rate", () => {
    const db = openDb();
    const { stable, cand } = local(db);
    // Candidate 10 verified + 1 interrupted: op 10/11. Stable 10 verified + 1 in flight: 10/11 if absent counts in
    // the denominator (candidate passes), 1.0 if it does not (candidate holds on the operational gate).
    runs(db, cand, "candidate", 10, "verified", NOW - HOUR, "c");
    runs(db, cand, "candidate", 1, null, NOW - HOUR, "dead");
    withRun(db, "dead-0");
    runs(db, stable, "stable", 10, "verified", NOW - HOUR, "s");
    runs(db, stable, "stable", 1, null, NOW - HOUR, "inflight");
    db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_owner, lease_expires_at, terminal_state) VALUES ('local', 'inflight-0', 1, 1, 1, 'oneshot', ?, NULL)").run(NOW + HOUR);
    bucket(db, cand, { ok: 10, at: NOW - HOUR });
    bucket(db, stable, { ok: 10, at: NOW - HOUR });
    tick(db, NOW);
    expect(dep(db).percent).toBe(5);
    expect(statusOf(db, cand)).toBe("canary");
  });
  const withCode = (db: DatabaseSync, runId: string, outcome: string, code: string): void => {
    db.prepare("UPDATE achl_receipt SET outcome = ?, code = ? WHERE scope = 'local' AND run_id = ?").run(outcome, code, runId);
  };
  const tenVsTen = (db: DatabaseSync, outcome: string, code: string) => {
    const { stable, cand } = local(db);
    runs(db, cand, "candidate", 10, "verified", NOW - HOUR, "c");
    runs(db, cand, "candidate", 1, "failed", NOW - HOUR, "x");
    withCode(db, "x-0", outcome, code);
    runs(db, stable, "stable", 10, "verified", NOW - HOUR, "s");
    bucket(db, cand, { ok: 10, missing: 0, at: NOW - HOUR });
    db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs, usage_known_runs, sum_value, histogram, revision) VALUES ('local', ?, ?, 0, 'user', ?, 'X', 'excluded', 1, 0, 0, NULL, 0)").run(CELL, cand, new Date(NOW - HOUR).toISOString().slice(0, 10));
    bucket(db, stable, { ok: 10, at: NOW - HOUR });
    return cand;
  };
  it("I-1: a launch/infrastructure failure (CAPACITY) is interrupted, not a quality failure", () => {
    const db = openDb();
    const cand = tenVsTen(db, "failed", "CAPACITY");
    expect(ledgerFor(db, CELL, cand, NOW - 2 * HOUR, NOW)).toMatchObject({ verified: 10, failed: 0, interrupted: 1, receipted: 11 });
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("canary");
    expect(dep(db).percent).toBe(5); // held by the operational gate, not advanced
  });
  it("I-1: an expired TIMEOUT is interrupted too", () => {
    const db = openDb();
    const cand = tenVsTen(db, "expired", "TIMEOUT");
    expect(ledgerFor(db, CELL, cand, NOW - 2 * HOUR, NOW)).toMatchObject({ failed: 0, interrupted: 1 });
  });
  it("I-1: an incomplete run with a quality code is still a quality failure and reverts", () => {
    const db = openDb();
    const cand = tenVsTen(db, "incomplete", CHECK_CODES[0]!.code);
    expect(ledgerFor(db, CELL, cand, NOW - 2 * HOUR, NOW)).toMatchObject({ failed: 1, interrupted: 0 });
    tick(db, NOW);
    expect(statusOf(db, cand)).not.toBe("canary");
  });
  it("I-2: operational rate below stable holds; at 7 days it reverts", () => {
    const op = { candidateOpRate: 0.2, stableOpRate: 1 };
    expect(evaluateStage(stageLive(op), "production")).toEqual({ disposition: "hold", reason: "OPERATIONAL_RATE_BELOW_STABLE" });
    expect(evaluateStage(stageLive({ ...op, hoursAtStage: 168 }), "production")).toEqual({ disposition: "reverted", reason: "STAGE_HOLD_TIMEOUT_7D" });
    expect(evaluateStage(stageLive({ candidateOpRate: 1, stableOpRate: 1 }), "production").disposition).toBe("stage_advance_eligible");
  });
  it("I-2: 100 verified + 100 interrupted does not advance although its quality rate is 1.0", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    // One transaction for the seeding: ~1,200 autocommit inserts are fsync-bound and exceed the default timeout under load.
    tx(db, () => {
      runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
      for (let i = 0; i < 100; i++) {
        runs(db, cand, "candidate", 1, null, NOW - 20 * HOUR, `d${i}`);
        withRun(db, `d${i}-0`);
      }
      runs(db, stable, "stable", 1000, "verified", NOW - 20 * HOUR, "s");
    });
    bucket(db, cand, { ok: 100 });
    bucket(db, stable, { ok: 1000 });
    tick(db, NOW);
    expect(dep(db).percent).toBe(5);
    expect(statusOf(db, cand)).toBe("canary");
  });
  it("O-1: a candidate with no runs yet is not reverted against one stable run", () => {
    const db = openDb();
    const { stable, cand } = local(db);
    runs(db, stable, "stable", 1, "verified", NOW - HOUR, "s");
    bucket(db, stable, { ok: 1, at: NOW - HOUR });
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("canary");
    expect(dep(db).percent).toBe(5);
  });
  it("O-3: fewer bucket runs than completed ledger runs is monitoring missing (hold)", () => {
    const db = openDb();
    const { stable, cand } = local(db);
    runs(db, cand, "candidate", 10, "verified", NOW - HOUR, "c");
    runs(db, stable, "stable", 10, "verified", NOW - HOUR, "s");
    bucket(db, cand, { ok: 9, at: NOW - HOUR }); // one projection missing
    bucket(db, stable, { ok: 10, at: NOW - HOUR });
    tick(db, NOW);
    expect(dep(db).percent).toBe(5);
    expect(statusOf(db, cand)).toBe("canary");
  });
});

describe("applySafety", () => {
  it("isolation violation fences immediately: suspends, reverts, revokes grants and fences attempts", () => {
    const db = openDb();
    const grants = new GrantStore();
    const { cand } = canaryCell(db, { percent: 100 });
    recordAssignment(db, { runId: "run-iso", cell: CELL, digest: cand, arm: "candidate", bucket: 1, origin: "user" });
    db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_owner, lease_expires_at, terminal_state) VALUES ('local', 'run-iso', 1, 1, 1, 'x', ?, NULL)").run(Date.now() + HOUR);
    const bearer = grants.issue("run-iso", "sb", "prov", "m", Date.now() + HOUR, { purpose: "run" });
    expect(grants.lookup(bearer)).toBeDefined();
    const stopped: string[] = [];
    const out = applySafety(db, CELL, { isolationViolation: true }, { revoke: (id) => grants.revoke(id), stop: (id) => stopped.push(id) });
    expect(out).toBe("suspended");
    expect(statusOf(db, cand)).toBe("suspended");
    expect(dep(db).candidate_digest).toBeNull();
    expect(grants.lookup(bearer)).toBeUndefined();
    expect(stopped).toEqual(["run-iso"]);
    expect((db.prepare("SELECT terminal_state FROM achl_run WHERE run_id = 'run-iso'").get() as { terminal_state: string }).terminal_state).toBe("fenced");
  });

  it("applySafety and revertDeployments bump the revision through casDeployment: a stale holder is refused", () => {
    const db = openDb();
    const { cand } = canaryCell(db, { percent: 100 });
    const held = dep(db).revision;
    applySafety(db, CELL, { emergencyRollbackRequested: true });
    expect(dep(db).revision).toBe(held + 1);
    expect(casDeployment(db, CELL, held, { percent: 50 })).toEqual({ ok: false, conflict: true });
    expect(dep(db).percent).toBe(0);
    expect(casDeployment(db, CELL, held + 1, { candidateDigest: cand, percent: 5 }).ok).toBe(true);
    // revertDeployments: the candidate is no longer canary, so the cell is cleared and the revision moves.
    const before = dep(db).revision; // cand was suspended by the rollback and is pointed at again above
    revertDeployments(db);
    expect(dep(db).revision).toBe(before + 1);
    expect(casDeployment(db, CELL, before, { percent: 50 })).toEqual({ ok: false, conflict: true });
    expect(dep(db).candidate_digest).toBeNull();
  });

  it("emergency rollback no queue no cache: takes effect synchronously and resolve sees it at once", async () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    expect(resolveRelease(db, CELL, "run-1")).toMatchObject({ digest: cand, arm: "candidate" });
    // A pending queued job must not delay the rollback.
    const pending = new Promise((r) => setTimeout(r, 30));
    const out = applySafety(db, CELL, { emergencyRollbackRequested: true });
    expect(out).toBe("reverted");
    expect(resolveRelease(db, CELL, "run-1")).toMatchObject({ digest: stable, arm: "stable" });
    await pending;
  });

  it("does nothing without a trigger or a candidate", () => {
    const db = openDb();
    canaryCell(db);
    expect(applySafety(db, CELL, { pendingPromotion: true })).toBe("none");
    expect(dep(db).candidate_digest).not.toBeNull();
  });
});

describe("rejected and suspended releases", () => {
  it("rejected digest never re-enters automatically", () => {
    const db = openDb();
    const d = release(db, "rej-d");
    expect(admitCandidate(db, d)).toBe(true);
    setReleaseStatus(db, d, "rejected", "test", ["KNOWN_FAILURE"]);
    expect(admitCandidate(db, d)).toBe(false);
  });

  it("a suspended release is never served", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    setReleaseStatus(db, cand, "suspended", "test", ["MANUAL"]);
    expect(resolveRelease(db, CELL, "run-1")).toMatchObject({ digest: stable, arm: "stable" });
  });

  it("illegal transitions are refused", () => {
    const db = openDb();
    const d = release(db, "t-d");
    setReleaseStatus(db, d, "rejected", "test", []);
    expect(() => setReleaseStatus(db, d, "canary", "test", [])).toThrow(/illegal release transition/);
    const e = release(db, "t-e");
    setReleaseStatus(db, e, "suspended", "test", []);
    expect(() => setReleaseStatus(db, e, "stable", "test", [])).toThrow(/illegal release transition/);
    expect(() => setReleaseStatus(db, e, "canary", "test", [])).toThrow(/illegal release transition/);
  });

  it("erasure suspends the release and reverts the deployment that pointed at it", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    db.prepare("INSERT INTO achl_evaluation(scope, id, study_id, arm, fixture_id, seed, attempt, pinned_identities) VALUES ('local', 'ev-1', 'study-1', 'candidate', 'fx-1', 1, 1, '{}')").run();
    db.prepare("UPDATE achl_release SET evaluation_id = 'ev-1' WHERE digest = ?").run(cand);
    const r = erase(db, { studyId: "study-1" });
    expect(r.suspendedReleases).toBeGreaterThanOrEqual(1);
    expect(statusOf(db, cand)).toBe("suspended");
    expect(dep(db).candidate_digest).toBeNull();
    expect(resolveRelease(db, CELL, "run-1")).toMatchObject({ digest: stable, arm: "stable" });
  });
});

describe("retention keeps the rollout window", () => {
  it("keeps assignments of a live canary past 7 days and expires the rest", () => {
    const db = openDb();
    const { cand } = canaryCell(db, { percent: 20, stageStartedAt: NOW - 9 * DAY });
    recordAssignment(db, { runId: "keep-1", cell: CELL, digest: cand, arm: "candidate", bucket: 1, origin: "user" });
    db.prepare("UPDATE achl_assignment SET assigned_at = ? WHERE run_id = 'keep-1'").run(NOW - 8 * DAY);
    recordAssignment(db, { runId: "drop-1", cell: CELL, digest: "gone-digest", arm: "candidate", bucket: 1, origin: "user" });
    db.prepare("UPDATE achl_assignment SET assigned_at = ? WHERE run_id = 'drop-1'").run(NOW - 8 * DAY);
    enforce(db, NOW);
    const left = (db.prepare("SELECT run_id FROM achl_assignment ORDER BY run_id").all() as { run_id: string }[]).map((r) => r.run_id);
    expect(left).toContain("keep-1");
    expect(left).not.toContain("drop-1");
  });
});

describe("tick", () => {
  it("advances a satisfied production stage and resets the stage clock", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    okBuckets(db, cand, stable);
    tick(db, NOW);
    expect(dep(db)).toMatchObject({ percent: 20, candidate_digest: cand, stage_started_at: NOW });
  });

  it("reverts a canary that declines more than 3 points", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 90, "verified", NOW - 20 * HOUR, "c");
    runs(db, cand, "candidate", 10, "failed", NOW - 20 * HOUR, "cf");
    db.prepare("UPDATE achl_receipt SET code = ? WHERE scope = 'local' AND run_id LIKE 'cf-%'").run(CHECK_CODES[0]!.code);
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("suspended");
    expect(dep(db)).toMatchObject({ candidate_digest: null, percent: 0, stable_digest: stable });
  });

  it("holds an insufficient stage and freezes when a canary run has no receipt", () => {
    const db = openDb();
    const { cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, cand, "candidate", 1, null, NOW - 20 * HOUR, "missing");
    runs(db, (dep(db).stable_digest as string), "stable", 100, "verified", NOW - 20 * HOUR, "s");
    tick(db, NOW);
    expect(dep(db).percent).toBe(5);
    expect(statusOf(db, cand)).toBe("canary");
  });
});

describe("concurrent promote", () => {
  it("one of two compare-and-set writes at the same revision wins", () => {
    const db = openDb();
    const { stable } = canaryCell(db, { percent: 5 });
    const a = release(db, "promo-a", "workbook-reconcile@1");
    const b = release(db, "promo-b", "workbook-enumerate@1");
    const rev = dep(db).revision;
    expect(casDeployment(db, CELL, rev, { candidateDigest: a, percent: 5 }).ok).toBe(true);
    expect(casDeployment(db, CELL, rev, { candidateDigest: b, percent: 5 }).ok).toBe(false);
    expect(dep(db).stable_digest).toBe(stable);
  });
});

describe("authorize", () => {
  it("roles map to actions; viewer cannot approve", () => {
    expect(ROLE_ACTIONS.approve).toEqual(["approver"]);
    expect(authorize("viewer", "approve", 1, 1)).toEqual({ ok: false, reason: "RBAC_DENIED", conflict: false });
    expect(authorize("viewer", "approve", 1, 2)).toEqual({ ok: false, reason: "RBAC_DENIED", conflict: true });
    expect(authorize("operator", "pause", 3, 3)).toEqual({ ok: true });
  });

  it("a stale revision is a conflict", () => {
    expect(authorize("approver", "approve", 1, 2)).toEqual({ ok: false, reason: "STALE_UI_CONFLICT", conflict: true });
  });
});

describe("emergency switch and admin API", () => {
  let dir: string;
  let settings: Settings;
  let store: ProviderStore;
  let db: DatabaseSync;
  let app: ReturnType<typeof createApp>;
  const auth = { Authorization: `Bearer ${TOKEN}` };

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "achl-admin-"));
    dirs.push(dir);
    settings = {
      operatorToken: TOKEN, masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [], trustedLocalUrls: [],
      proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
      sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: null,
      thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
    };
    store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
    db = openAchlDb(settings.dbPath);
    dbs.push(db);
    seedAchl(db, SEED_ROOT);
    addItem(db, "workbuddy_office-base@1", "prompt");
    addItem(db, "workbook-enumerate@1", "skill");
    addItem(db, "workbook-reconcile@1", "skill");
    registerOffice(db);
    DATA = dir;
    app = createApp(settings, store, { staticDir: false, achl: { db, start: async () => undefined } });
    canaryCell(db, { percent: 20 });
  });
  afterEach(() => store.close());

  it("viewer cannot approve (403)", async () => {
    const d = release(db, "approve-d", "workbook-reconcile@1");
    setReleaseStatus(db, d, "review", "test", []);
    const res = await request(app).post(`/api/achl/admin/releases/${d}/approve`).set(auth).set("x-achl-role", "viewer").send({ expectedRevision: dep(db).revision });
    expect(res.status).toBe(403);
    expect(res.body).toEqual({ error: "rbac_denied" });
    expect(statusOf(db, d)).toBe("review");
  });

  it("stale UI revision returns 409 stale_revision", async () => {
    const res = await request(app).post(`/api/achl/admin/cells/${CELL}/pause`).set(auth).send({ expectedRevision: 0 });
    expect(res.status).toBe(409);
    expect(res.body).toEqual({ error: "stale_revision" });
    expect(dep(db).percent).toBe(20);
  });

  it("emergency switch frees the learning slot, ends live studies, stops new runs and keeps the audit readable", async () => {
    db.prepare("INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status) VALUES ('local', 'study-live', ?, '', 'OFFICE_COVERAGE', '2026-12-19', 1, 'leased')").run(CELL);
    expect(acquire(db, "holder-a", 60_000)).toBe(true);
    const res = await request(app).post("/api/achl/admin/emergency").set(auth).send({ enabled: false });
    expect(res.status).toBe(200);
    expect(acquire(db, "holder-b", 60_000)).toBe(true);
    releaseSlot(db, "holder-b");
    expect((db.prepare("SELECT status FROM achl_study WHERE id = 'study-live'").get() as { status: string }).status).toBe("failed");
    const runs = await request(app).post("/api/achl/runs").set(auth).send({});
    expect(runs.status).toBe(503);
    const audit = await request(app).get("/api/achl/admin/audit?limit=50").set(auth);
    expect(audit.status).toBe(200);
    expect(JSON.stringify(audit.body)).toContain("EMERGENCY_DISABLED");
  });

  it("cancelHolder frees the slot row directly", () => {
    expect(acquire(db, "holder-c", 60_000)).toBe(true);
    cancelHolder(db);
    expect(acquire(db, "holder-d", 60_000)).toBe(true);
  });

  it("a rollback of the cell reverts the canary and is audited", async () => {
    const cand = dep(db).candidate_digest as string;
    const res = await request(app).post(`/api/achl/admin/cells/${CELL}/rollback`).set(auth).send({ expectedRevision: dep(db).revision });
    expect(res.status).toBe(200);
    expect(statusOf(db, cand)).toBe("suspended");
    expect(dep(db).candidate_digest).toBeNull();
  });
});

// ---- fix round 1 -------------------------------------------------------------------------------------------------

function mkAdmin(opts: { grants?: GrantStore; fence?: Fence; readOnly?: boolean; enabled?: boolean } = {}) {
  const d = mkdtempSync(join(tmpdir(), "achl-r1-"));
  dirs.push(d);
  DATA = d;
  const settings: Settings = {
    operatorToken: TOKEN, masterKey: randomBytes(32), dbPath: join(d, "t.sqlite"), allowedBaseUrls: [], trustedLocalUrls: [],
    proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
    sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: opts.enabled ?? true, learnerPort: 0, learnerToken: null,
    thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: d,
  };
  const store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
  stores.push(store);
  const db = openAchlDb(settings.dbPath);
  dbs.push(db);
  seedAchl(db, SEED_ROOT);
  for (const [id, kind] of [["workbuddy_office-base@1", "prompt"], ["workbook-enumerate@1", "skill"], ["workbook-reconcile@1", "skill"]]) addItem(db, id, kind);
  registerOffice(db);
  const app = createApp(settings, store, { staticDir: false, achl: { db, start: async () => undefined, grants: opts.grants, fence: opts.fence, readOnly: opts.readOnly } });
  return { settings, db, app };
}
const AUTH = { Authorization: `Bearer ${TOKEN}` };

// Promotes the canary: cand is stable, the old stable is retired and recorded as the previous stable.
function promoteCand(db: DatabaseSync, stable: string, cand: string): void {
  setReleaseStatus(db, cand, "stable", "test", []);
  setReleaseStatus(db, stable, "retired", "test", []);
  const r = casDeployment(db, CELL, dep(db).revision, { stableDigest: cand, previousStableDigest: stable, candidateDigest: null, percent: 0, stageStartedAt: null });
  if (!r.ok) throw new Error("promote cas failed");
}
const auditCount = (db: DatabaseSync, like = "%"): number =>
  (db.prepare("SELECT COUNT(*) AS n FROM achl_audit WHERE reasons LIKE ? OR digests LIKE ?").get(like, like) as { n: number }).n;

describe("R1-1 revoked content is never restored", () => {
  it("revokeItem suspends a retired release and rollback to it is refused", async () => {
    const { db, app } = mkAdmin();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    promoteCand(db, stable, cand);
    revokeItem(db, "workbook-enumerate@1");
    expect(statusOf(db, stable)).toBe("suspended");
    const res = await request(app).post(`/api/achl/admin/cells/${CELL}/rollback`).set(AUTH).send({ expectedRevision: dep(db).revision });
    expect(res.status).toBe(409);
    expect(dep(db).stable_digest).toBe(cand);
    expect(statusOf(db, cand)).toBe("stable");
  });

  it("a retired release with a revoked item (raw) or erased lineage is refused too", async () => {
    const { db, app } = mkAdmin();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    promoteCand(db, stable, cand);
    db.prepare("UPDATE achl_catalog_item SET status = 'revoked' WHERE item_ref = 'workbook-enumerate@1'").run();
    let res = await request(app).post(`/api/achl/admin/cells/${CELL}/rollback`).set(AUTH).send({ expectedRevision: dep(db).revision });
    expect(res.status).toBe(409);
    expect(statusOf(db, stable)).toBe("retired");
    db.prepare("UPDATE achl_catalog_item SET status = 'approved' WHERE item_ref = 'workbook-enumerate@1'").run();
    db.prepare("UPDATE achl_release SET study_id = 'ghost-study' WHERE digest = ?").run(stable);
    res = await request(app).post(`/api/achl/admin/cells/${CELL}/rollback`).set(AUTH).send({ expectedRevision: dep(db).revision });
    expect(res.status).toBe(409);
    expect(statusOf(db, stable)).toBe("retired");
  });

  it("suspended never goes to retired", () => {
    const db = openDb();
    const { cand } = canaryCell(db);
    setReleaseStatus(db, cand, "suspended", "test", []);
    expect(() => setReleaseStatus(db, cand, "retired", "test", [])).toThrow(/illegal release transition/);
  });

  it("erasure fallback never resurrects a revoked or suspended previous release", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    promoteCand(db, stable, cand);
    db.prepare("UPDATE achl_release SET status = 'suspended' WHERE digest = ?").run(cand);
    db.prepare("UPDATE achl_catalog_item SET status = 'revoked' WHERE item_ref = 'workbook-enumerate@1'").run();
    revertDeployments(db);
    expect(dep(db).stable_digest).toBeNull();
    expect(statusOf(db, stable)).toBe("retired");
  });

  it("erasure fallback to a clean previous release goes through the audited status change", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    promoteCand(db, stable, cand);
    db.prepare("UPDATE achl_release SET status = 'suspended' WHERE digest = ?").run(cand);
    revertDeployments(db);
    expect(dep(db).stable_digest).toBe(stable);
    expect(statusOf(db, stable)).toBe("stable");
    expect((db.prepare("SELECT COUNT(*) AS n FROM achl_audit WHERE reasons LIKE '%ERASE_FALLBACK_RESTORED%' AND digests LIKE ?").get(`%${stable}%`) as { n: number }).n).toBe(1);
  });

  it("a clean stable rollback works, suspends the replaced release and is atomic on a stale revision", async () => {
    const { db, app } = mkAdmin();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    promoteCand(db, stable, cand);
    const stale = await request(app).post(`/api/achl/admin/cells/${CELL}/rollback`).set(AUTH).send({ expectedRevision: dep(db).revision + 5 });
    expect(stale.status).toBe(409);
    expect(statusOf(db, stable)).toBe("retired");
    expect(statusOf(db, cand)).toBe("stable");
    const ok = await request(app).post(`/api/achl/admin/cells/${CELL}/rollback`).set(AUTH).send({ expectedRevision: dep(db).revision });
    expect(ok.body).toMatchObject({ outcome: "stable_rolled_back" });
    expect(statusOf(db, stable)).toBe("stable");
    expect(statusOf(db, cand)).toBe("suspended");
    expect(dep(db).stable_digest).toBe(stable);
  });
});

describe("R1-2 isolation fencing", () => {
  const LEASE: Lease = { runId: "run-iso", attempt: 1, allocation: "a1", generation: 2, epoch: 1, policyRev: "p1", deploymentRev: "d1", templateId: "t1" };
  function violated(db: DatabaseSync, cand: string) {
    recordAssignment(db, { runId: "run-iso", cell: CELL, digest: cand, arm: "candidate", bucket: 1, origin: "user" });
    db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_expires_at) VALUES ('local', 'run-iso', 1, 2, 1, ?)").run(Date.now() + HOUR);
  }

  it("a late receipt from a fenced attempt is rejected", () => {
    const db = openDb();
    const { cand } = canaryCell(db, { percent: 100 });
    violated(db, cand);
    expect(applySafety(db, CELL, { isolationViolation: true })).toBe("suspended");
    const ledger = new EventLedger(LEASE);
    ledger.accept({ seq: 1, generation: 2, epoch: 1, digest: "d1" });
    const r = commitReceipt(db, {
      lease: LEASE, ledger, outcome: "verified", code: "OK", firstCode: null,
      projection: { schema: 1, turns: 2, toolCalls: 3, inputTokens: 100, outputTokens: 20, usageKnown: true }, deletionConfirmed: true,
    });
    expect(r.reasonCodes).toEqual(["STALE_EPOCH"]);
    expect((db.prepare("SELECT COUNT(*) AS n FROM achl_receipt").get() as { n: number }).n).toBe(0);
  });

  it("a violating stable release is suspended and the cell reverts to a clean previous release", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    promoteCand(db, stable, cand);
    expect(applySafety(db, CELL, { isolationViolation: true })).toBe("suspended");
    expect(statusOf(db, cand)).toBe("suspended");
    expect(dep(db)).toMatchObject({ stable_digest: stable, candidate_digest: null });
    expect(statusOf(db, stable)).toBe("stable");
  });

  it("a violating stable release with no clean previous leaves the cell without a stable", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    promoteCand(db, stable, cand);
    db.prepare("UPDATE achl_catalog_item SET status = 'revoked' WHERE item_ref = 'workbook-enumerate@1'").run();
    expect(applySafety(db, CELL, { isolationViolation: true })).toBe("suspended");
    expect(dep(db).stable_digest).toBeNull();
    expect(statusOf(db, stable)).toBe("retired");
    expect(statusOf(db, cand)).toBe("suspended");
  });

  it("the admin safety route is the production caller: approver only, applies the default fence", async () => {
    const revoked: string[] = [];
    const stopped: string[] = [];
    const { db, app } = mkAdmin({ fence: { revoke: (id) => revoked.push(id), stop: (id) => stopped.push(id) } });
    const { cand } = canaryCell(db, { percent: 100 });
    violated(db, cand);
    const denied = await request(app).post(`/api/achl/admin/cells/${CELL}/safety`).set(AUTH).set("x-achl-role", "operator").send({ signal: "isolation_violation" });
    expect(denied.status).toBe(403);
    const res = await request(app).post(`/api/achl/admin/cells/${CELL}/safety`).set(AUTH).send({ signal: "isolation_violation" });
    expect(res.status).toBe(200);
    expect(res.body).toMatchObject({ disposition: "suspended" });
    expect(revoked).toEqual(["run-iso"]);
    expect(stopped).toEqual(["run-iso"]);
    expect(statusOf(db, cand)).toBe("suspended");
    const bad = await request(app).post(`/api/achl/admin/cells/${CELL}/safety`).set(AUTH).send({ signal: "nope" });
    expect(bad.status).toBe(422);
  });
});

describe("R1-3/4/5 monitoring and metrics", () => {
  it("missing monitoring holds expansion (no bucket rows for an arm that completed runs)", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    tick(db, NOW);
    expect(dep(db).percent).toBe(5);
    expect(statusOf(db, cand)).toBe("canary");
  });

  it("missing monitoring for a full window reverts", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 169 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("suspended");
    expect(dep(db).candidate_digest).toBeNull();
  });

  it("missing-check delta compares rates, not counts, at a 5 % split", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    bucket(db, cand, { ok: 95, missing: 5 }); // 5 % unavailable
    bucket(db, stable, { ok: 1890, missing: 10 }); // 0.5 % unavailable: 10x better, but more in absolute terms
    tick(db, NOW);
    expect(dep(db).percent).toBe(5);
    expect(statusOf(db, cand)).toBe("canary");
  });

  it("equal missing-check rates still advance", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    bucket(db, cand, { ok: 99, missing: 1 });
    bucket(db, stable, { ok: 1881, missing: 19 });
    tick(db, NOW);
    expect(dep(db).percent).toBe(20);
  });

  it("eval and sweep buckets do not count against the canary", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    okBuckets(db, cand, stable);
    bucket(db, cand, { missing: 5, origin: "eval" });
    bucket(db, stable, { ok: 500, origin: "sweep", sum: 500 * 90_000 });
    tick(db, NOW);
    expect(dep(db).percent).toBe(20);
  });
});

describe("R1-6 retention window", () => {
  it("keeps raw assignments only for a live candidate cell and only from the stage start", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 20, stageStartedAt: NOW - 8 * DAY });
    const put = (id: string, digest: string, at: number): void => {
      recordAssignment(db, { runId: id, cell: CELL, digest, arm: digest === cand ? "candidate" : "stable", bucket: 1, origin: "user" });
      db.prepare("UPDATE achl_assignment SET assigned_at = ? WHERE run_id = ?").run(at, id);
    };
    put("stable-in", stable, NOW - 8 * DAY + HOUR);
    put("stable-before", stable, NOW - 9 * DAY);
    put("cand-in", cand, NOW - 8 * DAY + HOUR);
    enforce(db, NOW);
    const left = (db.prepare("SELECT run_id FROM achl_assignment ORDER BY run_id").all() as { run_id: string }[]).map((r) => r.run_id);
    expect(left).toEqual(["cand-in", "stable-in"]);
    // no candidate: a long-lived stable keeps no raw assignments past 7 d
    db.prepare("UPDATE achl_deployment SET candidate_digest = NULL, percent = 0, stage_started_at = NULL WHERE cell = ?").run(CELL);
    enforce(db, NOW);
    expect((db.prepare("SELECT COUNT(*) AS n FROM achl_assignment").get() as { n: number }).n).toBe(0);
  });
});

describe("R1-7 emergency switch", () => {
  it("tick performs no writes while off; grants are revoked and the slot canceler runs", async () => {
    const grants = new GrantStore();
    const { db, app } = mkAdmin({ grants });
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    okBuckets(db, cand, stable);
    const achl = grants.issue("run-achl", "sb", "prov", "m", Date.now() + HOUR, { achl: { routeRevision: "1" } });
    const legacy = grants.issue("run-legacy", "sb", "prov", "m", Date.now() + HOUR);
    let cancelled = 0;
    const off = onCancel(() => void cancelled++);
    try {
      const res = await request(app).post("/api/achl/admin/emergency").set(AUTH).send({ enabled: false });
      expect(res.status).toBe(200);
    } finally {
      off();
    }
    expect(cancelled).toBe(1);
    expect(grants.lookup(achl)).toBeUndefined();
    expect(grants.lookup(legacy)).toBeDefined();
    const rev = dep(db).revision;
    const audits = auditCount(db);
    expect(tick(db, NOW).acted).toBe(0);
    expect(dep(db)).toMatchObject({ revision: rev, percent: 5, candidate_digest: cand });
    expect(auditCount(db)).toBe(audits);
  });

  it("the proxy policy denies ACHL grants while the switch is off", () => {
    const db = openDb();
    const grants = new GrantStore();
    const g = grants.lookup(grants.issue("run-p", "sb", "prov", "m", Date.now() + HOUR, { achl: { routeRevision: "1" } }))!;
    expect(achlPolicy(db, { achlEnabled: false } as Settings)(g, {})).toEqual({ ok: false, status: 403, code: "achl_disabled" });
    expect(achlPolicy(db, { achlEnabled: true } as Settings)(g, {})).not.toEqual({ ok: false, status: 403, code: "achl_disabled" });
    const legacy = grants.lookup(grants.issue("run-l", "sb", "prov", "m", Date.now() + HOUR))!;
    expect(achlPolicy(db, { achlEnabled: false } as Settings)(legacy, {})).toEqual({ ok: true });
  });

  it("achlOn reads the persisted switch, so a copy of settings sees it", () => {
    const db = openDb();
    const settings = { achlEnabled: true };
    const copy = { ...settings };
    expect(achlOn(db, copy)).toBe(true);
    db.prepare("INSERT INTO achl_meta(key, value) VALUES (?, '1')").run(EMERGENCY_KEY);
    expect(achlOn(db, copy)).toBe(false);
    expect(settings.achlEnabled).toBe(true);
    expect(achlOn(db, { achlEnabled: false })).toBe(false);
  });
});

describe("R1-8 ACHL_ENABLED=0 keeps audit readable", () => {
  it("the read-only admin router answers GET and refuses writers while the user API is 503", async () => {
    const { db, app } = mkAdmin({ enabled: false, readOnly: true });
    canaryCell(db, { percent: 5 });
    expect((await request(app).get("/api/achl/admin/audit").set(AUTH)).status).toBe(200);
    expect((await request(app).get("/api/achl/admin/cells").set(AUTH)).status).toBe(200);
    expect((await request(app).get("/api/achl/admin/profile").set(AUTH)).body).toEqual({ profile: expect.any(String) }); // T17 M-2
    expect((await request(app).post(`/api/achl/admin/cells/${CELL}/pause`).set(AUTH).send({ expectedRevision: dep(db).revision })).status).toBe(503);
    expect((await request(app).post("/api/achl/admin/emergency").set(AUTH).send({ enabled: true })).status).toBe(503);
    expect((await request(app).post("/api/achl/runs").set(AUTH).send({})).status).toBe(503);
  });

  it("cells label runs by origin (synthetic_traffic is never counted as a user run)", async () => {
    const { db, app } = mkAdmin({ enabled: true });
    canaryCell(db, { percent: 5 });
    const rel = (db.prepare("SELECT stable_digest AS d FROM achl_deployment WHERE cell = ?").get(CELL) as { d: string }).d;
    const ins = db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('local', ?, ?, 0, ?, '2026-12-01', 'NONE', 'verified', ?)");
    ins.run(CELL, rel, "synthetic_traffic", 7);
    ins.run(CELL, rel, "user", 2);
    const cells = (await request(app).get("/api/achl/admin/cells").set(AUTH)).body as { cell: string; runsByOrigin: Record<string, number> }[];
    expect(cells.find((c) => c.cell === CELL)!.runsByOrigin).toEqual({ synthetic_traffic: 7, user: 2 });
  });

  it("startServers with the env flag off still opens the database and mounts the audit", async () => {
    const { settings } = mkAdmin();
    const running = startServers({ ...settings, achlEnabled: false }, new GrantStore(), undefined, { sandbox: {} as never });
    try {
      await Promise.all(running.servers.map((sv) => (sv.listening ? undefined : new Promise((r) => sv.once("listening", r)))));
      const base = `http://127.0.0.1:${(running.servers[0]!.address() as { port: number }).port}`;
      expect((await request(base).get("/api/achl/admin/audit").set(AUTH)).status).toBe(200);
      expect((await request(base).post("/api/achl/runs").set(AUTH).send({})).status).toBe(503);
    } finally {
      await running.close();
    }
  });
});

describe("R1-9 R0/R1 candidates enter canary", () => {
  it("tick admits a candidate R1 release into the 5 % stage", () => {
    const db = openDb();
    const stable = release(db, "stable-d");
    setReleaseStatus(db, stable, "stable", "test", []);
    casDeployment(db, CELL, 0, { stableDigest: stable, percent: 0, thresholdProfile: "production" });
    const cand = release(db, "cand-d", "workbook-reconcile@1", stable);
    db.prepare("UPDATE achl_release SET risk_class = 'R1' WHERE digest = ?").run(cand);
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("canary");
    expect(dep(db)).toMatchObject({ candidate_digest: cand, percent: 5, stage_started_at: NOW });
    expect((db.prepare("SELECT COUNT(*) AS n FROM achl_audit WHERE reasons LIKE '%CANARY_ADMITTED%'").get() as { n: number }).n).toBe(1);
  });

  it("an R2 candidate stays, and only one canary runs per cell", () => {
    const db = openDb();
    const r2 = release(db, "r2-d", "workbook-reconcile@1");
    db.prepare("UPDATE achl_release SET risk_class = 'R2' WHERE digest = ?").run(r2);
    tick(db, NOW);
    expect(statusOf(db, r2)).toBe("candidate");
    db.prepare("UPDATE achl_release SET risk_class = 'R1' WHERE digest = ?").run(r2);
    const other = release(db, "r1-other");
    db.prepare("UPDATE achl_release SET risk_class = 'R1' WHERE digest = ?").run(other);
    tick(db, NOW);
    tick(db, NOW);
    expect([r2, other].filter((d) => statusOf(db, d) === "canary")).toHaveLength(1);
  });

  it("a rejected release is never admitted", () => {
    const db = openDb();
    const d = release(db, "rej2-d");
    setReleaseStatus(db, d, "rejected", "test", []);
    tick(db, NOW);
    expect(statusOf(db, d)).toBe("rejected");
  });
});

describe("R1-10 admin API hardening", () => {
  it("roleOf only accepts own roles", () => {
    const r = (v: string) => roleOf({ headers: { "x-achl-role": v } } as never);
    expect(r("toString")).toBe("viewer");
    expect(r("__proto__")).toBe("viewer");
    expect(r("operator")).toBe("operator");
  });

  it("RBAC answers before any 404 or 422", async () => {
    const { db, app } = mkAdmin();
    canaryCell(db, { percent: 5 });
    const v = (url: string, body: object = {}) => request(app).post(`/api/achl/admin${url}`).set(AUTH).set("x-achl-role", "viewer").send(body);
    expect((await v(`/releases/${"0".repeat(64)}/approve`)).status).toBe(403);
    expect((await v("/cells/not-a-cell/pause")).status).toBe(403);
    expect((await v(`/cells/${CELL}/rollback`)).status).toBe(403);
    expect((await request(app).get("/api/achl/admin/releases/nope").set(AUTH).set("x-achl-role", "viewer")).status).toBe(404);
  });

  it("two approvals at one revision: the second loses and its release stays in review", async () => {
    const { db, app } = mkAdmin();
    const stable = release(db, "stable-d");
    setReleaseStatus(db, stable, "stable", "test", []);
    casDeployment(db, CELL, 0, { stableDigest: stable, percent: 0, thresholdProfile: "production" });
    const a = release(db, "ra", "workbook-reconcile@1", stable);
    const b = release(db, "rb", "workbook-enumerate@1", stable);
    for (const d of [a, b]) {
      db.prepare("UPDATE achl_release SET risk_class = 'R2' WHERE digest = ?").run(d);
      setReleaseStatus(db, d, "review", "test", []);
    }
    const rev = dep(db).revision;
    const first = await request(app).post(`/api/achl/admin/releases/${a}/approve`).set(AUTH).send({ expectedRevision: rev });
    const second = await request(app).post(`/api/achl/admin/releases/${b}/approve`).set(AUTH).send({ expectedRevision: rev });
    expect(first.status).toBe(200);
    expect(second.status).toBe(409);
    expect(statusOf(db, b)).toBe("review");
    expect(dep(db).candidate_digest).toBe(a);
  });

  it("fixtures, roles, budget and file release routes work and are audited", async () => {
    const { db, app } = mkAdmin();
    const post = (url: string, body: object) => request(app).post(`/api/achl/admin${url}`).set(AUTH).send(body);
    const created = await post("/fixtures", { id: "fx-r1", family: "workbuddy_office", split: "dev", codes: ["OFFICE_COVERAGE"], prompt: "do it", requiredChecks: [] });
    expect(created.status).toBe(201);
    expect((await post("/fixtures/fx-r1/approve", {})).body).toMatchObject({ status: "approved" });
    expect((await post("/fixtures/fx-r1/revoke", {})).body).toMatchObject({ status: "revoked" });
    expect((await request(app).get("/api/achl/admin/fixtures").set(AUTH)).status).toBe(200);
    db.prepare("INSERT INTO providers(id, name, base_url, model) VALUES ('p1', 'n', 'http://x', 'm')").run();
    expect((await request(app).put("/api/achl/admin/roles/editor").set(AUTH).send({ providerId: "p1" })).status).toBe(200);
    expect((await request(app).put("/api/achl/admin/roles/nope").set(AUTH).send({ providerId: "p1" })).status).toBe(422);
    expect((await request(app).put("/api/achl/admin/budget").set(AUTH).send({ limitUsd: 5 })).body).toEqual({ limitUsd: 5 });
    expect((await request(app).put("/api/achl/admin/budget").set(AUTH).send({ limitUsd: -1 })).status).toBe(422);
    db.prepare(
      "INSERT INTO achl_file(scope, id, owner, role, sha256, size, scan_status, created_at, expires_at) VALUES ('local', 'file-1', 'o', 'input', 'x', 1, 'secret_blocked', 1, 2)",
    ).run();
    expect((await post("/files/file-1/release", {})).status).toBe(200);
    expect((await post("/files/file-1/release", {})).status).toBe(404);
    const row = db.prepare("SELECT reasons, digests FROM achl_audit WHERE reasons LIKE '%FILE_RELEASED%'").get() as { reasons: string; digests: string };
    expect(JSON.parse(row.digests)).toEqual(["file-1"]);
    for (const reason of ["FIXTURE_DRAFTED", "FIXTURE_APPROVED", "FIXTURE_REVOKED", "ROLE_SET", "BUDGET_SET"]) expect(auditCount(db, `%${reason}%`)).toBe(1);
  });
});

describe("R2-1/2 stale parent", () => {
  it("a queued candidate whose parent is no longer the stable release is held, not admitted", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    const c = release(db, "queued-c", "workbook-reconcile@1", stable);
    db.prepare("UPDATE achl_release SET risk_class = 'R1' WHERE digest = ?").run(c);
    promoteCand(db, stable, cand);
    tick(db, NOW);
    expect(statusOf(db, c)).toBe("held");
    expect(dep(db).candidate_digest).toBeNull();
    expect(auditCount(db, "%STALE_PARENT_RELEASE%")).toBe(1);
  });

  it("admin approve refuses a release whose parent is not the current stable", async () => {
    const { db, app } = mkAdmin();
    const stable = release(db, "stable-d");
    setReleaseStatus(db, stable, "stable", "test", []);
    casDeployment(db, CELL, 0, { stableDigest: stable, percent: 0, thresholdProfile: "production" });
    const other = release(db, "other-p");
    const a = release(db, "stale-a", "workbook-reconcile@1", other);
    db.prepare("UPDATE achl_release SET risk_class = 'R2' WHERE digest = ?").run(a);
    setReleaseStatus(db, a, "review", "test", []);
    const res = await request(app).post(`/api/achl/admin/releases/${a}/approve`).set(AUTH).send({ expectedRevision: dep(db).revision });
    expect(res.status).toBe(409);
    expect(res.body).toMatchObject({ error: "stale_parent" });
    expect(statusOf(db, a)).toBe("review");
    expect(dep(db).candidate_digest).toBeNull();
  });
});

describe("R2-3/4/5 safety route digest, fence run set, audit", () => {
  const safety = (app: ReturnType<typeof mkAdmin>["app"], body: object) => request(app).post(`/api/achl/admin/cells/${CELL}/safety`).set(AUTH).send(body);

  it("a digest naming the stable suspends it even while a canary is live", async () => {
    const { db, app } = mkAdmin();
    const { stable, cand } = canaryCell(db, { percent: 5 });
    const res = await safety(app, { signal: "isolation_violation", digest: stable });
    expect(res.body).toMatchObject({ disposition: "suspended" });
    expect(statusOf(db, stable)).toBe("suspended");
    expect(dep(db)).toMatchObject({ stable_digest: null, candidate_digest: null });
    expect(statusOf(db, cand)).toBe("suspended");
    expect(auditCount(db, "%ISOLATION_VIOLATION%")).toBeGreaterThan(0);
    expect(auditCount(db, "%STALE_PARENT_RELEASE%")).toBe(1);
  });

  it("scope_revoked naming the stable suspends it too", async () => {
    const { db, app } = mkAdmin();
    const { stable } = canaryCell(db, { percent: 5 });
    expect((await safety(app, { signal: "scope_revoked", digest: stable })).body).toMatchObject({ disposition: "suspended" });
    expect(statusOf(db, stable)).toBe("suspended");
  });

  it("a digest naming the canary acts on the canary; a bad or undeployed digest is refused", async () => {
    const { db, app } = mkAdmin();
    const { stable, cand } = canaryCell(db, { percent: 5 });
    expect((await safety(app, { signal: "isolation_violation", digest: "XYZ" })).body).toMatchObject({ error: "invalid_digest" });
    const missing = await safety(app, { signal: "isolation_violation", digest: "a".repeat(64) });
    expect(missing.status).toBe(409);
    expect(missing.body).toMatchObject({ error: "digest_not_deployed" });
    expect(statusOf(db, stable)).toBe("stable");
    expect((await safety(app, { signal: "isolation_violation", digest: cand })).body).toMatchObject({ disposition: "suspended" });
    expect(statusOf(db, cand)).toBe("suspended");
    expect(statusOf(db, stable)).toBe("stable");
  });

  it("the fence covers only live runs: a RELEASE_MOVED-style run (expired lease, no receipt) and terminal ids are not stopped", () => {
    const db = openDb();
    const { cand } = canaryCell(db, { percent: 100 });
    for (const id of ["run-live", "run-moved", "run-done"]) recordAssignment(db, { runId: id, cell: CELL, digest: cand, arm: "candidate", bucket: 1, origin: "user" });
    db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_expires_at) VALUES ('local', 'run-live', 1, 1, 1, ?)").run(Date.now() + HOUR);
    db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_expires_at) VALUES ('local', 'run-moved', 1, 1, 1, ?)").run(Date.now() - HOUR);
    db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_expires_at, terminal_state) VALUES ('local', 'run-done', 1, 1, 1, ?, 'failed')").run(Date.now() + HOUR);
    const stopped: string[] = [];
    applySafety(db, CELL, { isolationViolation: true }, { stop: (id) => stopped.push(id) });
    expect(stopped).toEqual(["run-live"]);
  });

  it("route actions are audited as admin and the stable path records the new revision", async () => {
    const { db, app } = mkAdmin();
    const { stable } = canaryCell(db, { percent: 5 });
    await safety(app, { signal: "isolation_violation", digest: stable });
    const rows = db.prepare("SELECT actor, revision FROM achl_audit WHERE reasons LIKE '%ISOLATION_VIOLATION%'").all() as { actor: string; revision: number | null }[];
    expect(rows.length).toBeGreaterThan(0);
    expect(rows.every((r) => r.actor === "admin")).toBe(true);
    expect(rows.some((r) => r.revision === dep(db).revision)).toBe(true);
  });
});

describe("R3 scope revocation, stale canary, candidate path", () => {
  it("scope_revoked on a cell with only a stable release drops it to the baseline, never the previous release", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    promoteCand(db, stable, cand);
    expect(applySafety(db, CELL, { scopeRevoked: true })).not.toBe("none");
    expect(dep(db)).toMatchObject({ stable_digest: null, candidate_digest: null });
    expect(statusOf(db, cand)).toBe("suspended");
    expect(auditCount(db, "%ISOLATION_FALLBACK_RESTORED%")).toBe(0);
  });

  it("scope_revoked with a stable and a canary drops both, with or without a digest", () => {
    for (const named of [false, true]) {
      const db = openDb();
      const { stable, cand } = canaryCell(db, { percent: 5 });
      const stopped: string[] = [];
      recordAssignment(db, { runId: "run-c", cell: CELL, digest: cand, arm: "candidate", bucket: 1, origin: "user" });
      db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_expires_at) VALUES ('local', 'run-c', 1, 1, 1, ?)").run(Date.now() + HOUR);
      expect(applySafety(db, CELL, { scopeRevoked: true, ...(named ? { digest: stable } : {}) }, { stop: (id) => stopped.push(id) })).not.toBe("none");
      expect(dep(db)).toMatchObject({ stable_digest: null, candidate_digest: null });
      expect(statusOf(db, stable)).toBe("suspended");
      expect(statusOf(db, cand)).toBe("suspended");
      expect(stopped).toEqual(["run-c"]);
      expect(auditCount(db, "%ISOLATION_FALLBACK_RESTORED%")).toBe(0);
    }
  });

  it("scope_revoked on the candidate path suspends through the audited status change and fences its runs", () => {
    const db = openDb();
    const { cand } = canaryCell(db, { percent: 5 });
    db.prepare("UPDATE achl_deployment SET stable_digest = NULL WHERE scope = 'local' AND cell = ?").run(CELL);
    const stopped: string[] = [];
    recordAssignment(db, { runId: "run-c", cell: CELL, digest: cand, arm: "candidate", bucket: 1, origin: "user" });
    db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_expires_at) VALUES ('local', 'run-c', 1, 1, 1, ?)").run(Date.now() + HOUR);
    applySafety(db, CELL, { scopeRevoked: true }, { stop: (id) => stopped.push(id) });
    expect(statusOf(db, cand)).toBe("suspended");
    expect(stopped).toEqual(["run-c"]);
    expect(auditCount(db, "%SCOPE_REVOKED%")).toBe(2); // the status change (setReleaseStatus) and the deployment revision row
  });

  it("tick reverts a canary whose parent is no longer the stable release; it cannot promote", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100 });
    db.prepare("UPDATE achl_deployment SET stable_digest = NULL WHERE scope = 'local' AND cell = ?").run(CELL);
    expect(stable).not.toBe(cand);
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("suspended");
    expect(dep(db)).toMatchObject({ stable_digest: null, candidate_digest: null });
    expect(auditCount(db, "%STALE_PARENT_RELEASE%")).toBe(2); // status change + deployment clear
  });
});

describe("SEC approval never serves revoked content", () => {
  function reviewCell() {
    const m = mkAdmin();
    const stable = release(m.db, "sec-stable");
    setReleaseStatus(m.db, stable, "stable", "test", []);
    const r = casDeployment(m.db, CELL, 0, { stableDigest: stable, thresholdProfile: "production" });
    if (!r.ok) throw new Error("setup cas failed");
    const rev = release(m.db, "sec-review", "workbook-reconcile@1", stable);
    setReleaseStatus(m.db, rev, "review", "test", []);
    return { ...m, stable, rev };
  }
  const approve = (app: ReturnType<typeof mkAdmin>["app"], db: DatabaseSync, d: string) =>
    request(app).post(`/api/achl/admin/releases/${d}/approve`).set(AUTH).send({ expectedRevision: dep(db).revision });

  it("a suspended release whose item was revoked is not reactivated", async () => {
    const { db, app, rev } = reviewCell();
    revokeItem(db, "workbook-reconcile@1");
    expect(statusOf(db, rev)).toBe("suspended");
    const before = auditCount(db, "%ADMIN_APPROVED_REACTIVATION%");
    const res = await approve(app, db, rev);
    expect(res.status).toBe(409);
    expect(res.body.error).toBe("release_not_restorable");
    expect(statusOf(db, rev)).toBe("suspended");
    expect(auditCount(db, "%ADMIN_APPROVED_REACTIVATION%")).toBe(before);
  });

  it("a suspended release with intact items still reactivates to review", async () => {
    const { db, app, rev } = reviewCell();
    setReleaseStatus(db, rev, "suspended", "test", ["MANUAL"]);
    const res = await approve(app, db, rev);
    expect(res.status).toBe(200);
    expect(statusOf(db, rev)).toBe("review");
  });

  // Raw UPDATE revocation is defence in depth: revokeItem suspends the release first, so this state is unreachable in one process.
  it("a review release whose item is revoked after reactivation cannot enter canary", async () => {
    const { db, app, rev } = reviewCell();
    setReleaseStatus(db, rev, "suspended", "test", ["MANUAL"]);
    expect((await approve(app, db, rev)).status).toBe(200);
    db.prepare("UPDATE achl_catalog_item SET status = 'revoked' WHERE item_ref = 'workbook-reconcile@1'").run();
    const before = dep(db);
    const res = await approve(app, db, rev);
    expect(res.status).toBe(409);
    expect(res.body.error).toBe("release_not_restorable");
    expect(statusOf(db, rev)).toBe("review");
    expect(dep(db)).toEqual(before);
  });

  it("missing evaluation evidence is refused", async () => {
    const { db, app, rev } = reviewCell();
    setReleaseStatus(db, rev, "suspended", "test", ["MANUAL"]);
    db.prepare("UPDATE achl_release SET evaluation_id = 'ghost-eval' WHERE digest = ?").run(rev);
    const res = await approve(app, db, rev);
    expect(res.status).toBe(409);
    expect(statusOf(db, rev)).toBe("suspended");
  });

  // Defence in depth: through revokeItem the release is suspended first, so this raw-UPDATE state is unreachable in one
  // process; the tests below pin the check itself.
  it("automatic admission suspends a candidate whose item is revoked", () => {
    const { db, stable } = reviewCell();
    const cand = release(db, "sec-auto", "workbook-reconcile@1", stable);
    db.prepare("UPDATE achl_catalog_item SET status = 'revoked' WHERE item_ref = 'workbook-reconcile@1'").run();
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("suspended");
    expect(dep(db).candidate_digest).toBeNull();
    expect(auditCount(db, "%CONTENT_NOT_SERVABLE%")).toBe(1);
  });

  it("promotion suspends a canary whose item is revoked", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 100, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    okBuckets(db, cand, stable);
    db.prepare("UPDATE achl_catalog_item SET status = 'revoked' WHERE item_ref = 'workbook-reconcile@1'").run();
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("suspended");
    expect(statusOf(db, stable)).toBe("stable");
    expect(dep(db)).toMatchObject({ stable_digest: stable, candidate_digest: null });
    expect(auditCount(db, "%CONTENT_NOT_SERVABLE%")).toBeGreaterThanOrEqual(1);
  });

  it("a revoked item in a retired ancestor does not block a clean descendant of the stable release", () => {
    const db = openDb();
    const a = release(db, "anc-a"); // enumerate
    setReleaseStatus(db, a, "stable", "test", []);
    const b = release(db, "anc-b", "workbook-reconcile@1", a);
    setReleaseStatus(db, b, "canary", "test", []);
    setReleaseStatus(db, b, "stable", "test", []);
    setReleaseStatus(db, a, "retired", "test", []);
    const r = casDeployment(db, CELL, 0, { stableDigest: b, thresholdProfile: "production" });
    if (!r.ok) throw new Error("setup cas failed");
    revokeItem(db, "workbook-enumerate@1");
    expect(statusOf(db, a)).toBe("suspended");
    expect(statusOf(db, b)).toBe("stable");
    const c = release(db, "anc-c", "workbook-reconcile@1", b);
    db.prepare("UPDATE achl_release SET risk_class = 'R1' WHERE digest = ?").run(c);
    tick(db, NOW);
    expect(statusOf(db, c)).toBe("canary");
    expect(dep(db)).toMatchObject({ stable_digest: b, candidate_digest: c });
  });
});

describe("F-1 pending projection freezes, stale pending is missing", () => {
  const pend = (db: DatabaseSync, runId: string, createdAt: number): void => {
    db.prepare("INSERT INTO achl_outbox(scope, receipt_run_id, created_at, processed_at) VALUES ('local', ?, ?, NULL)").run(runId, createdAt);
  };
  const setup = (db: DatabaseSync, createdAt: number) => {
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 169 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    bucket(db, cand, { ok: 99 }); // one projection still pending
    bucket(db, stable, { ok: 100 });
    pend(db, "c-0", createdAt);
    return cand;
  };
  it("a fresh pending row at 169 h holds: neither advances nor reverts", () => {
    const db = openDb();
    const cand = setup(db, NOW - HOUR);
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("canary");
    expect(dep(db).percent).toBe(5);
  });
  it("a row pending for more than 24 h counts as missing (reverts at 7 d)", () => {
    const db = openDb();
    const cand = setup(db, NOW - 25 * HOUR);
    tick(db, NOW);
    expect(statusOf(db, cand)).toBe("suspended");
  });
  it("all processed: gates met advance as before", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 100, "verified", NOW - 20 * HOUR, "c");
    runs(db, stable, "stable", 100, "verified", NOW - 20 * HOUR, "s");
    okBuckets(db, cand, stable);
    tick(db, NOW);
    expect(dep(db).percent).toBe(20);
  });
});

describe("pending projection", () => {
  const REL = "b".repeat(64);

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
});
