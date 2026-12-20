import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import { beforeEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { setBudget, charge, reconcileUnknown } from "../../app/achl/budget.js";
import { admitStudy, findTriggers, needsFixture, THRESHOLDS, type Trigger } from "../../app/achl/triggers.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const DAY = 86_400_000;
const NOW = Date.UTC(2026, 11, 19, 12, 0, 0);
const dayAgo = (n: number) => new Date(NOW - n * DAY).toISOString().slice(0, 10);
const CODE = "PROF_TOTAL_MISMATCH";
const REL = "a".repeat(64);

let db: DatabaseSync;

interface BucketSeed {
  scope?: string;
  cell?: string;
  release?: string;
  day?: string;
  code?: string;
  outcome?: "verified" | "failed" | "excluded";
  runs: number;
}

function bucket(b: BucketSeed): void {
  db.prepare(
    "INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES (?, ?, ?, 0, 'user', ?, ?, ?, ?)",
  ).run(b.scope ?? "default", b.cell ?? "cell-a", b.release ?? REL, b.day ?? dayAgo(1), b.code ?? "NONE", b.outcome ?? "verified", b.runs);
}

// Eligible = verified + failed runs; failures are counted per quality code.
function cohort(opts: { eligible: number; failures: number; scope?: string; cell?: string; release?: string; code?: string; day?: string }): void {
  const base = { scope: opts.scope, cell: opts.cell, release: opts.release, day: opts.day };
  bucket({ ...base, outcome: "verified", runs: opts.eligible - opts.failures });
  bucket({ ...base, outcome: "failed", code: opts.code ?? CODE, runs: opts.failures });
}

function onlyTrigger(): Trigger {
  const found = findTriggers(db, "production", NOW);
  expect(found).toHaveLength(1);
  return found[0]!;
}

beforeEach(() => {
  db = openAchlDb(":memory:");
  seedAchl(db, SEED_ROOT);
});

describe("findTriggers thresholds (production profile)", () => {
  it("does not trigger at 99 eligible runs", () => {
    cohort({ eligible: 99, failures: 10 });
    expect(findTriggers(db, "production", NOW)).toEqual([]);
  });

  it("does not trigger at 100 eligible runs with only 9 failures", () => {
    cohort({ eligible: 100, failures: 9 });
    expect(findTriggers(db, "production", NOW)).toEqual([]);
  });

  it("does not trigger below the 5 % rate (4.9 %)", () => {
    cohort({ eligible: 205, failures: 10 });
    expect(findTriggers(db, "production", NOW)).toEqual([]);
  });

  it("admits exactly 5 % (200 eligible, 10 failures)", () => {
    cohort({ eligible: 200, failures: 10 });
    const t = onlyTrigger();
    expect(t.eligible).toBe(200);
    expect(t.failures).toBe(10);
    expect(t.code).toBe(CODE);
  });

  it("uses the local profile floors (10 / 3)", () => {
    expect(THRESHOLDS.local).toMatchObject({ eligible: 10, failures: 3, days: 7 });
    cohort({ eligible: 10, failures: 3 });
    expect(findTriggers(db, "local", NOW)).toHaveLength(1);
    expect(findTriggers(db, "production", NOW)).toEqual([]);
  });
});

describe("findTriggers window", () => {
  it("excludes day 0 (today)", () => {
    cohort({ eligible: 200, failures: 10, day: dayAgo(0) });
    expect(findTriggers(db, "production", NOW)).toEqual([]);
  });

  it("excludes an expired bucket (8 days ago)", () => {
    cohort({ eligible: 200, failures: 10, day: dayAgo(8) });
    expect(findTriggers(db, "production", NOW)).toEqual([]);
  });

  it("counts day 1 and day 7 together", () => {
    cohort({ eligible: 100, failures: 5, day: dayAgo(1) });
    cohort({ eligible: 100, failures: 5, day: dayAgo(7) });
    const t = onlyTrigger();
    expect(t.eligible).toBe(200);
    expect(t.failures).toBe(10);
    expect(t.window).toBe(`${dayAgo(7)}..${dayAgo(1)}`);
  });
});

describe("findTriggers ranking and scope", () => {
  it("ranks by failures descending, then code ascending", () => {
    // One shared verified baseline (100) plus per-code failures; eligible = 140, so each code clears 5 %.
    bucket({ outcome: "verified", runs: 100 });
    bucket({ outcome: "failed", code: "PROF_TOTAL_MISMATCH", runs: 10 });
    bucket({ outcome: "failed", code: "LEGAL_SOURCE", runs: 20 });
    bucket({ outcome: "failed", code: "CODE_REGRESSION", runs: 10 });
    const codes = findTriggers(db, "production", NOW).map((t) => t.code);
    expect(codes).toEqual(["LEGAL_SOURCE", "CODE_REGRESSION", "PROF_TOTAL_MISMATCH"]);
  });

  it("never pools two tenants", () => {
    // Each tenant alone is below 100 eligible; pooled they would reach 120 / 12.
    cohort({ eligible: 60, failures: 6, scope: "tenant-a" });
    cohort({ eligible: 60, failures: 6, scope: "tenant-b" });
    expect(findTriggers(db, "production", NOW)).toEqual([]);
  });

  it("builds an opaque cellRef and a study key with no free text", () => {
    cohort({ eligible: 200, failures: 10 });
    const t = onlyTrigger();
    expect(t.cellRef).toMatch(/^[0-9a-f]{64}$/);
    expect(t.cellRef).not.toContain("cell-a");
    expect(t.studyKey).toBe(`default:cell-a:${REL}:${CODE}:${t.window}:${t.fixtureRev}`);
  });

  it("flags cells with no approved fixture as needs_fixture and does not return them", () => {
    const empty = openAchlDb(":memory:");
    db = empty;
    cohort({ eligible: 200, failures: 10 });
    expect(findTriggers(db, "production", NOW)).toEqual([]);
    expect(needsFixture(db, "production", NOW)).toEqual([{ scope: "default", cell: "cell-a", parent: REL, code: CODE, status: "needs_fixture" }]);
  });

  it("ignores origin eval (study fixture rollouts) when counting", () => {
    db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('default','cell-a',?,0,'eval',?,'NONE','verified',190)").run(REL, dayAgo(1));
    db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('default','cell-a',?,0,'eval',?,?,'failed',10)").run(REL, dayAgo(1), CODE);
    expect(findTriggers(db, "production", NOW)).toEqual([]);
  });
});

describe("admitStudy", () => {
  function triggerReady(): Trigger {
    cohort({ eligible: 200, failures: 10 });
    return onlyTrigger();
  }

  it("refuses a cell that is in canary", () => {
    const r = admitStudy(db, triggerReady(), { inCanary: true, activeStudy: false });
    expect(r).toEqual({ admitted: false, disposition: "suppressed", reason: "CELL_IN_CANARY" });
  });

  it("refuses while an active study exists for the cell", () => {
    setBudget(db, "default", 5);
    const t = triggerReady();
    expect(admitStudy(db, t, { inCanary: false, activeStudy: false }).admitted).toBe(true);
    const second = admitStudy(db, t, { inCanary: false, activeStudy: false });
    expect(second).toEqual({ admitted: false, disposition: "suppressed", reason: "ACTIVE_STUDY_EXISTS" });
  });

  it("denies a missing budget", () => {
    const r = admitStudy(db, triggerReady(), { inCanary: false, activeStudy: false });
    expect(r).toEqual({ admitted: false, disposition: "denied", reason: "NO_BUDGET_NO_PAID_WORK" });
  });

  it("denies invalid stored budget values", () => {
    db.prepare("INSERT INTO achl_budget(scope, kind, ceiling_micro) VALUES ('default', 'study', -1)").run();
    const r = admitStudy(db, triggerReady(), { inCanary: false, activeStudy: false });
    expect(r).toEqual({ admitted: false, disposition: "denied", reason: "INVALID_BUDGET_VALUES" });
  });

  it("denies when spend is over budget", () => {
    setBudget(db, "default", 1);
    const t = triggerReady();
    expect(admitStudy(db, t, { inCanary: false, activeStudy: false }).admitted).toBe(true);
    const r = admitStudy(db, t, { inCanary: false, activeStudy: false });
    expect(r.admitted).toBe(false);
    // Spend the whole budget on the admitted study, then a new admission for another window is denied.
    const study = db.prepare("SELECT id FROM achl_study").get() as { id: string };
    charge(db, study.id, "solver", 1.5);
    db.prepare("UPDATE achl_study SET status = 'completed' WHERE id = ?").run(study.id);
    const next = { ...t, window: "x", studyKey: "x" };
    expect(admitStudy(db, next, { inCanary: false, activeStudy: false })).toEqual({
      admitted: false,
      disposition: "denied",
      reason: "BUDGET_EXCEEDED",
    });
  });

  it("admits with budget and a qualifying trigger", () => {
    setBudget(db, "default", 5);
    const r = admitStudy(db, triggerReady(), { inCanary: false, activeStudy: false });
    expect(r.admitted).toBe(true);
    const row = db.prepare("SELECT cell, status, code FROM achl_study").get() as { cell: string; status: string; code: string };
    expect(row).toEqual({ cell: "cell-a", status: "leased", code: CODE });
  });

  it("refuses a trigger below the production floor (100 eligible)", () => {
    setBudget(db, "default", 5);
    const weak = { ...triggerReady(), eligible: 99, failures: 10 };
    expect(admitStudy(db, weak, { inCanary: false, activeStudy: false, profile: "production" })).toEqual({
      admitted: false,
      disposition: "no_study",
      reason: "BELOW_SCOPED_THRESHOLD",
    });
  });

  it("an unreconciled unknown charge blocks admission; reconcile lets it proceed", () => {
    setBudget(db, "default", 50);
    const t = triggerReady();
    const first = admitStudy(db, t, { inCanary: false, activeStudy: false });
    expect(first.admitted).toBe(true);
    const id = (db.prepare("SELECT id FROM achl_study").get() as { id: string }).id;
    db.prepare("UPDATE achl_study SET status = 'completed' WHERE id = ?").run(id);
    charge(db, id, "judge", null);
    const next = { ...t, window: "x", studyKey: "x" };
    expect(admitStudy(db, next, { inCanary: false, activeStudy: false })).toEqual({ admitted: false, disposition: "denied", reason: "NO_BUDGET_NO_PAID_WORK" });
    reconcileUnknown(db, id, 0.1);
    expect(admitStudy(db, next, { inCanary: false, activeStudy: false }).admitted).toBe(true);
  });

  it("uses the cell's deployment threshold profile over the caller's", () => {
    setBudget(db, "default", 5);
    cohort({ eligible: 10, failures: 3 });
    const small = findTriggers(db, "local", NOW)[0]!;
    const dep = (p: string) =>
      db.prepare("INSERT OR REPLACE INTO achl_deployment(scope, cell, revision, cohort_salt, percent, threshold_profile) VALUES ('default','cell-a',1,'s',0,?)").run(p);
    dep("production");
    expect(admitStudy(db, small, { inCanary: false, activeStudy: false, profile: "local" })).toMatchObject({ reason: "BELOW_SCOPED_THRESHOLD" });
    dep("local");
    expect(admitStudy(db, small, { inCanary: false, activeStudy: false, profile: "production" }).admitted).toBe(true);
  });

  it("maps a natural-key unique violation to STUDY_ALREADY_RECORDED", () => {
    setBudget(db, "default", 5);
    const t = triggerReady();
    expect(admitStudy(db, t, { inCanary: false, activeStudy: false }).admitted).toBe(true);
    db.prepare("UPDATE achl_study SET status = 'completed'").run();
    // Simulate the race: the pre-check misses, the unique index catches it.
    const racy = new Proxy(db, {
      get(target, prop) {
        if (prop === "prepare") {
          return (sql: string) => (sql.includes("parent_digest = ? AND code = ?") ? { get: () => undefined } : target.prepare(sql));
        }
        const v = Reflect.get(target, prop) as unknown;
        return typeof v === "function" ? v.bind(target) : v;
      },
    });
    expect(admitStudy(racy, t, { inCanary: false, activeStudy: false })).toEqual({ admitted: false, disposition: "suppressed", reason: "STUDY_ALREADY_RECORDED" });
  });
});

describe("inherited keys", () => {
  const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
  const REL = "b".repeat(64);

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
});
