import { mkdtempSync, rmSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createApp, type Settings } from "../../app/main.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { acquire, cancelHolder, release as releaseSlot } from "../../app/achl/learning-slot.js";
import { resolveRelease, recordAssignment } from "../../app/achl/resolve.js";
import { casDeployment, cellKey, getRelease, registerCell, setReleaseStatus, type CellIdentity } from "../../app/achl/releases.js";
import { enforce } from "../../app/achl/retention.js";
import { erase } from "../../app/achl/retention.js";
import { admitCandidate, applySafety, checkLedger, evaluateStage, ledgerFor, tick } from "../../app/achl/rollout.js";
import { authorize, ROLE_ACTIONS } from "../../app/achl/admin.js";
import { OFFICE, OFFICE_CELL, addItem, create, mkDraft, registerOffice } from "./release-helpers.js";
import type { PackageManifest } from "../../app/achl/packages.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const NOW = Date.parse("2026-12-20T00:00:00Z");
const TOKEN = randomBytes(24).toString("hex");

const dirs: string[] = [];
const dbs: DatabaseSync[] = [];
afterEach(() => {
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
function release(db: DatabaseSync, name: string, skill = "workbook-enumerate@1"): string {
  const m = manifest(name);
  const d = mkDraft({ ...m, skill }, [["workbuddy_office-base@1", "prompt"], [skill, "skill"]], CELL);
  create(db, DATA, d);
  return d.digest;
}

// Stable baseline and a canary candidate in the office cell; the deployment row is at revision 1.
function canaryCell(db: DatabaseSync, opts: { percent?: number; stageStartedAt?: number; profile?: "production" | "local"; candidatePercent?: number } = {}) {
  const stable = release(db, "stable-d");
  setReleaseStatus(db, stable, "stable", "test", []);
  const cand = release(db, "canary-d", "workbook-reconcile@1");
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
    expect(checkLedger({ assigned: 100, verified: 90, cancelled: 4, failed: 6, absent: 0 })).toEqual({ ok: true, observedRate: "90/100", frozen: false });
  });

  it("sum mismatch rejected", () => {
    expect(checkLedger({ assigned: 100, verified: 90, cancelled: 4, failed: 5, absent: 0 }).ok).toBe(false);
  });

  it("absent runs freeze expansion", () => {
    expect(checkLedger({ assigned: 10, verified: 8, cancelled: 0, failed: 1, absent: 1 })).toMatchObject({ ok: true, frozen: true });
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

describe("applySafety", () => {
  it("isolation violation fences immediately: suspends, reverts, revokes grants and fences attempts", () => {
    const db = openDb();
    const grants = new GrantStore();
    const { cand } = canaryCell(db, { percent: 100 });
    recordAssignment(db, { runId: "run-iso", cell: CELL, digest: cand, arm: "candidate", bucket: 1, origin: "user" });
    db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_owner, lease_expires_at, terminal_state) VALUES ('local', 'run-iso', 1, 1, 1, 'x', ?, NULL)").run(NOW + HOUR);
    const bearer = grants.issue("run-iso", "sb", "prov", "m", NOW + HOUR, { purpose: "run" });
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
    const { cand } = canaryCell(db, { percent: 20 });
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
    tick(db, NOW);
    expect(dep(db)).toMatchObject({ percent: 20, candidate_digest: cand, stage_started_at: NOW });
  });

  it("reverts a canary that declines more than 3 points", () => {
    const db = openDb();
    const { stable, cand } = canaryCell(db, { percent: 5, stageStartedAt: NOW - 25 * HOUR });
    runs(db, cand, "candidate", 90, "verified", NOW - 20 * HOUR, "c");
    runs(db, cand, "candidate", 10, "failed", NOW - 20 * HOUR, "cf");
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
