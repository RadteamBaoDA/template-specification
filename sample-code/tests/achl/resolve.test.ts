import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import {
  RELEASE_SCOPE,
  authorizeGeneral,
  casDeployment,
  createRelease,
  registerCell,
  revokeItem,
  setReleaseStatus,
  type CellIdentity,
  type ReleaseDraft,
} from "../../app/achl/releases.js";
import { cohortBucket, recordAssignment, resolveRelease } from "../../app/achl/resolve.js";
import type { DatabaseSync } from "node:sqlite";
import type { PackageManifest } from "../../app/achl/packages.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const dirs: string[] = [];
const dbs: DatabaseSync[] = [];
afterEach(() => {
  for (const d of dbs.splice(0)) d.close();
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});
function openDb(): DatabaseSync {
  const dir = mkdtempSync(join(tmpdir(), "achl-res-"));
  dirs.push(dir);
  const db = openAchlDb(join(dir, "achl.db"));
  dbs.push(db);
  seedAchl(db, SEED_ROOT);
  return db;
}

const manifest = (over: Partial<PackageManifest> = {}): PackageManifest => ({
  schema: 1, release: "r", family: "workbuddy_office", profile: "production", image: "img", policy: "p",
  prompt: "workbuddy_office-base@1", skill: "workbook-enumerate@1", active: ["read"], deferred: [], checks: [],
  limits: { turns: 10, repairs: 1, delegates: 0 }, ...over,
});
function draft(digest: string, cell: string, itemIds: string[] = ["workbuddy_office-base@1"], m: Partial<PackageManifest> = {}): ReleaseDraft {
  return { digest, parent: null, cell, manifest: manifest(m), itemIds, riskClass: "R1", items: itemIds.map((id) => ({ id, kind: id.includes("-base@") ? "prompt" : "skill" })) };
}
const officeCell: CellIdentity = { scope: RELEASE_SCOPE, family: "workbuddy_office", templateRevision: 1, language: "en", profile: "production", image: "img", policy: "p" };
function stable(db: DatabaseSync, d: ReleaseDraft): void {
  createRelease(db, d);
  setReleaseStatus(db, d.digest, "stable", "test", []);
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
    stable(db, draft("stable-d", "cell-a"));
    createRelease(db, draft("canary-d", "cell-a", ["workbook-reconcile@1"]));
    setReleaseStatus(db, "canary-d", "canary", "test", []);
    casDeployment(db, "cell-a", 0, { stableDigest: "stable-d", candidateDigest: "canary-d", percent: 100 });
    expect(resolveRelease(db, "cell-a", "run-1")).toMatchObject({ digest: "canary-d", arm: "candidate" });
    revokeItem(db, "workbook-reconcile@1");
    expect(resolveRelease(db, "cell-a", "run-1")).toMatchObject({ digest: "stable-d", arm: "stable", revision: 1 });
  });

  it("serves the canary only to buckets below percent; the rest get stable", () => {
    const db = openDb();
    stable(db, draft("stable-d", "cell-a"));
    createRelease(db, draft("canary-d", "cell-a", ["workbook-reconcile@1"]));
    setReleaseStatus(db, "canary-d", "canary", "test", []);
    casDeployment(db, "cell-a", 0, { stableDigest: "stable-d", candidateDigest: "canary-d", percent: 30 });
    const salt = (db.prepare("SELECT cohort_salt FROM achl_deployment WHERE cell = 'cell-a'").get() as { cohort_salt: string }).cohort_salt;
    let below = 0;
    let atOrAbove = 0;
    for (let i = 0; i < 300 && (below < 5 || atOrAbove < 5); i++) {
      const runId = `run-${i}`;
      const bucket = cohortBucket(salt, runId);
      const res = resolveRelease(db, "cell-a", runId);
      if (bucket < 30) {
        expect(res).toMatchObject({ arm: "candidate" });
        below++;
      } else {
        expect(res).toMatchObject({ arm: "stable", digest: "stable-d" });
        atOrAbove++;
      }
    }
    expect(below).toBeGreaterThanOrEqual(5);
    expect(atOrAbove).toBeGreaterThanOrEqual(5);
  });

  it("falls back to the image baseline, and refuses when nothing is authorized or the baseline is not stable", () => {
    const db = openDb();
    expect(resolveRelease(db, "cell-b", "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    createRelease(db, draft("base-d", "cell-b"));
    db.prepare("INSERT INTO achl_meta(key, value) VALUES ('baseline:cell-b', 'base-d')").run();
    expect(resolveRelease(db, "cell-b", "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    setReleaseStatus(db, "base-d", "stable", "test", []);
    expect(resolveRelease(db, "cell-b", "run-1")).toMatchObject({ digest: "base-d", arm: "baseline" });
  });

  describe("general arm", () => {
    it("is skipped without an authorization row, then served once an admin authorizes it", () => {
      const db = openDb();
      registerCell(db, "cell-b", officeCell);
      stable(db, draft("general-d", "general"));
      expect(resolveRelease(db, "cell-b", "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
      authorizeGeneral(db, "cell-b", "general-d");
      expect(resolveRelease(db, "cell-b", "run-1")).toMatchObject({ digest: "general-d", arm: "general" });
    });

    it("never serves a legal-family general release to an office cell (authorize refuses; a forged row is skipped)", () => {
      const db = openDb();
      registerCell(db, "cell-b", officeCell);
      stable(db, draft("legal-general", "general", ["lab_legal-base@1"], { family: "lab_legal" }));
      expect(() => authorizeGeneral(db, "cell-b", "legal-general")).toThrow(/family/);
      db.prepare("INSERT INTO achl_meta(key, value) VALUES ('general:cell-b', 'legal-general')").run();
      expect(resolveRelease(db, "cell-b", "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    });

    it.each([["profile", { profile: "local" }], ["image", { image: "other" }], ["policy", { policy: "q" }]])(
      "refuses a general release with a different %s",
      (_n, m) => {
        const db = openDb();
        registerCell(db, "cell-b", officeCell);
        stable(db, draft("g", "general", ["workbuddy_office-base@1"], m));
        expect(() => authorizeGeneral(db, "cell-b", "g")).toThrow(/profile|image|policy/);
        db.prepare("INSERT INTO achl_meta(key, value) VALUES ('general:cell-b', 'g')").run();
        expect(resolveRelease(db, "cell-b", "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
      },
    );

    it("refuses a template revision the cell does not have, an unregistered cell, and a non-general release", () => {
      const db = openDb();
      registerCell(db, "cell-rev", { ...officeCell, templateRevision: 7 });
      stable(db, draft("g", "general"));
      expect(() => authorizeGeneral(db, "cell-rev", "g")).toThrow(/template revision/);
      expect(() => authorizeGeneral(db, "cell-none", "g")).toThrow(/unregistered cell/);
      registerCell(db, "cell-b", officeCell);
      stable(db, draft("local-d", "cell-b"));
      expect(() => authorizeGeneral(db, "cell-b", "local-d")).toThrow(/general/);
    });

    it("skips a suspended authorized general release", () => {
      const db = openDb();
      registerCell(db, "cell-b", officeCell);
      stable(db, draft("g", "general"));
      authorizeGeneral(db, "cell-b", "g");
      setReleaseStatus(db, "g", "suspended", "test", []);
      expect(resolveRelease(db, "cell-b", "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    });
  });

  it("recordAssignment writes one row per run before dispatch", () => {
    const db = openDb();
    recordAssignment(db, { runId: "run-9", cell: "cell-a", digest: "d", arm: "stable", bucket: 42, origin: "user" });
    const row = db.prepare("SELECT run_id, arm, bucket FROM achl_assignment WHERE run_id = 'run-9'").get() as { run_id: string; arm: string; bucket: number };
    expect(row).toEqual({ run_id: "run-9", arm: "stable", bucket: 42 });
  });
});
