import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import {
  authorizeGeneral,
  casDeployment,
  cellKey,
  registerCell,
  revokeItem,
  setReleaseStatus,
  type CellIdentity,
  type ReleaseDraft,
} from "../../app/achl/releases.js";
import { cohortBucket, recordAssignment, resolveRelease } from "../../app/achl/resolve.js";
import type { DatabaseSync } from "node:sqlite";
import type { PackageManifest } from "../../app/achl/packages.js";
import { OFFICE, OFFICE_CELL, addItem, create, mkDraft } from "./release-helpers.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const dirs: string[] = [];
const dbs: DatabaseSync[] = [];
let DATA = "";
afterEach(() => {
  for (const d of dbs.splice(0)) d.close();
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});
function openDb(): DatabaseSync {
  const dir = mkdtempSync(join(tmpdir(), "achl-res-"));
  dirs.push(dir);
  DATA = dir;
  const db = openAchlDb(join(dir, "achl.db"));
  dbs.push(db);
  seedAchl(db, SEED_ROOT);
  for (const [id, kind] of [["workbuddy_office-base@1", "prompt"], ["workbook-enumerate@1", "skill"], ["workbook-reconcile@1", "skill"], ["lab_legal-base@1", "prompt"]]) addItem(db, id, kind);
  registerCell(db, OFFICE_CELL, OFFICE);
  return db;
}

const A = OFFICE_CELL;
const manifest = (over: Partial<PackageManifest> = {}): PackageManifest => ({
  schema: 1, release: "r", family: "workbuddy_office", profile: "production", image: "img", policy: "p",
  prompt: "workbuddy_office-base@1", skill: "workbook-enumerate@1", active: ["read"], deferred: [], checks: [],
  limits: { turns: 10, repairs: 1, delegates: 0 }, ...over,
});
function draft(name: string, cell: string, itemIds: string[] = ["workbuddy_office-base@1"], m: Partial<PackageManifest> = {}): ReleaseDraft {
  return mkDraft(manifest({ release: name, ...m }), itemIds.map((id) => [id, id.includes("-base@") ? "prompt" : "skill"] as [string, string]), cell);
}
const officeCell: CellIdentity = OFFICE;
function stable(db: DatabaseSync, d: ReleaseDraft): string {
  create(db, DATA, d);
  setReleaseStatus(db, d.digest, "stable", "test", []);
  return d.digest;
}

describe("cohortBucket", () => {
  it("is stable across calls and always within 0..99", () => {
    expect(cohortBucket("s", "r1")).toBe(cohortBucket("s", "r1"));
    for (let i = 0; i < 500; i++) {
      const b = cohortBucket("salt", `run-${i}`);
      expect(b).toBeGreaterThanOrEqual(0);
      expect(b).toBeLessThanOrEqual(99);
    }
  });
});

describe("resolveRelease", () => {
  it("skips a revoked canary and falls back to the cell stable release", () => {
    const db = openDb();
    const s = stable(db, draft("stable-d", A));
    const c = draft("canary-d", A, ["workbook-reconcile@1"]);
    create(db, DATA, c);
    setReleaseStatus(db, c.digest, "canary", "test", []);
    casDeployment(db, A, 0, { stableDigest: s, candidateDigest: c.digest, percent: 100 });
    expect(resolveRelease(db, A, "run-1")).toMatchObject({ digest: c.digest, arm: "candidate" });
    revokeItem(db, "workbook-reconcile@1");
    expect(resolveRelease(db, A, "run-1")).toMatchObject({ digest: s, arm: "stable", revision: 1 });
  });

  it("serves the canary only to buckets below percent; the rest get stable", () => {
    const db = openDb();
    const s = stable(db, draft("stable-d", A));
    const c = draft("canary-d", A, ["workbook-reconcile@1"]);
    create(db, DATA, c);
    setReleaseStatus(db, c.digest, "canary", "test", []);
    casDeployment(db, A, 0, { stableDigest: s, candidateDigest: c.digest, percent: 30 });
    const salt = (db.prepare("SELECT cohort_salt FROM achl_deployment WHERE cell = ?").get(A) as { cohort_salt: string }).cohort_salt;
    let below = 0;
    let atOrAbove = 0;
    for (let i = 0; i < 300 && (below < 5 || atOrAbove < 5); i++) {
      const runId = `run-${i}`;
      const bucket = cohortBucket(salt, runId);
      const res = resolveRelease(db, A, runId);
      if (bucket < 30) {
        expect(res).toMatchObject({ arm: "candidate" });
        below++;
      } else {
        expect(res).toMatchObject({ arm: "stable", digest: s });
        atOrAbove++;
      }
    }
    expect(below).toBeGreaterThanOrEqual(5);
    expect(atOrAbove).toBeGreaterThanOrEqual(5);
  });

  it("falls back to the image baseline, and refuses when nothing is authorized or the baseline is not stable", () => {
    const db = openDb();
    const idB = { ...officeCell, language: "fr" };
    const B = cellKey(idB);
    registerCell(db, B, idB);
    expect(resolveRelease(db, B, "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    const d = draft("base-d", B);
    create(db, DATA, d);
    db.prepare("INSERT INTO achl_meta(key, value) VALUES (?, ?)").run(`baseline:${B}`, d.digest);
    expect(resolveRelease(db, B, "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    setReleaseStatus(db, d.digest, "stable", "test", []);
    expect(resolveRelease(db, B, "run-1")).toMatchObject({ digest: d.digest, arm: "baseline" });
  });

  it("G-1: a stable or canary release whose manifest mismatches the cell identity, or that belongs to another cell, is not served", () => {
    const db = openDb();
    const bad = draft("bad-img", A, ["workbuddy_office-base@1"], { image: "other" });
    // bypass createRelease's cell check to model a row that predates the guard
    db.prepare("INSERT INTO achl_release(scope, digest, parent, cell, manifest, item_ids, risk_class, status, created_at) VALUES ('local', ?, NULL, ?, ?, '[]', 'R1', 'stable', 1)").run(bad.digest, A, JSON.stringify(bad.manifest));
    casDeployment(db, A, 0, { stableDigest: bad.digest });
    expect(resolveRelease(db, A, "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    const idB = { ...officeCell, language: "fr" };
    const B = cellKey(idB);
    registerCell(db, B, idB);
    const good = stable(db, draft("good", B));
    casDeployment(db, A, 1, { stableDigest: good }); // release of cell B pointed at cell A
    expect(resolveRelease(db, A, "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    // canary: mismatching manifest is not served either
    db.prepare("UPDATE achl_release SET status = 'canary' WHERE digest = ?").run(bad.digest);
    casDeployment(db, A, 2, { candidateDigest: bad.digest, percent: 100 });
    expect(resolveRelease(db, A, "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
  });

  describe("general arm", () => {
    it("is skipped without an authorization row, then served once an admin authorizes it", () => {
      const db = openDb();
      const g = stable(db, draft("general-d", "general"));
      expect(resolveRelease(db, A, "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
      authorizeGeneral(db, A, g);
      expect(resolveRelease(db, A, "run-1")).toMatchObject({ digest: g, arm: "general" });
    });

    it("never serves a legal-family general release to an office cell (authorize refuses; a forged row is skipped)", () => {
      const db = openDb();
      const g = stable(db, draft("legal-general", "general", ["lab_legal-base@1"], { family: "lab_legal" }));
      expect(() => authorizeGeneral(db, A, g)).toThrow(/family/);
      db.prepare("INSERT INTO achl_meta(key, value) VALUES (?, ?)").run(`general:${A}`, g);
      expect(resolveRelease(db, A, "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    });

    it.each([["profile", { profile: "local" }], ["image", { image: "other" }], ["policy", { policy: "q" }]])(
      "refuses a general release with a different %s",
      (_n, m) => {
        const db = openDb();
        const g = stable(db, draft("g", "general", ["workbuddy_office-base@1"], m));
        expect(() => authorizeGeneral(db, A, g)).toThrow(/profile|image|policy/);
        db.prepare("INSERT INTO achl_meta(key, value) VALUES (?, ?)").run(`general:${A}`, g);
        expect(resolveRelease(db, A, "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
      },
    );

    it("refuses a template revision the cell does not have, an unregistered cell, and a non-general release", () => {
      const db = openDb();
      const rev = { ...officeCell, templateRevision: 7 };
      registerCell(db, cellKey(rev), rev);
      const g = stable(db, draft("g", "general"));
      expect(() => authorizeGeneral(db, cellKey(rev), g)).toThrow(/template revision/);
      expect(() => authorizeGeneral(db, "cell-none", g)).toThrow(/unregistered cell/);
      const l = stable(db, draft("local-d", A));
      expect(() => authorizeGeneral(db, A, l)).toThrow(/general/);
    });

    it("m-3: the template is found by the cell's own template (family + language + revision), not by family as an id", () => {
      const db = openDb();
      const g = stable(db, draft("g", "general"));
      db.prepare("UPDATE achl_template SET id = 'renamed-office' WHERE id = 'workbuddy_office'").run();
      authorizeGeneral(db, A, g); // still found: body.family matches
      const fr = { ...officeCell, language: "fr" };
      registerCell(db, cellKey(fr), fr);
      expect(() => authorizeGeneral(db, cellKey(fr), g)).toThrow(/template revision/);
    });

    it("skips a suspended authorized general release", () => {
      const db = openDb();
      const g = stable(db, draft("g", "general"));
      authorizeGeneral(db, A, g);
      setReleaseStatus(db, g, "suspended", "test", []);
      expect(resolveRelease(db, A, "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    });
  });

  it("m-2: registerCell refuses an identity whose key is not the cell", () => {
    const db = openDb();
    expect(() => registerCell(db, "cell-x", officeCell)).toThrow(/cell key/);
  });

  it("recordAssignment writes one row per run before dispatch", () => {
    const db = openDb();
    recordAssignment(db, { runId: "run-9", cell: "cell-a", digest: "d", arm: "stable", bucket: 42, origin: "user" });
    const row = db.prepare("SELECT run_id, arm, bucket FROM achl_assignment WHERE run_id = 'run-9'").get() as { run_id: string; arm: string; bucket: number };
    expect(row).toEqual({ run_id: "run-9", arm: "stable", bucket: 42 });
  });
});
