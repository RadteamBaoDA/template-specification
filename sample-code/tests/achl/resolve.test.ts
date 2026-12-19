import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { casDeployment, createRelease, revokeItem, setReleaseStatus, type ReleaseDraft } from "../../app/achl/releases.js";
import { cohortBucket, recordAssignment, resolveRelease } from "../../app/achl/resolve.js";
import type { DatabaseSync } from "node:sqlite";
import type { PackageManifest } from "../../app/achl/packages.js";

const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});
function openDb(): DatabaseSync {
  const dir = mkdtempSync(join(tmpdir(), "achl-res-"));
  dirs.push(dir);
  return openAchlDb(join(dir, "achl.db"));
}

const manifest: PackageManifest = {
  schema: 1, release: "r", family: "workbuddy_office", profile: "production", image: "img", policy: "p",
  prompt: "base", skill: "s1@1", active: ["read"], deferred: [], checks: [], limits: { turns: 10, repairs: 1, delegates: 0 },
};
function draft(digest: string, cell: string, itemIds: string[] = ["base@1"]): ReleaseDraft {
  return {
    digest, parent: null, cell, manifest, itemIds, riskClass: "R1",
    items: itemIds.map((id) => ({ id, kind: "prompt", approved: true })),
  };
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
    createRelease(db, draft("stable-d", "cell-a"));
    setReleaseStatus(db, "stable-d", "stable", "test", []);
    createRelease(db, draft("canary-d", "cell-a", ["canary@1"]));
    setReleaseStatus(db, "canary-d", "canary", "test", []);
    casDeployment(db, "cell-a", 0, { stableDigest: "stable-d", candidateDigest: "canary-d", percent: 100 });

    expect(resolveRelease(db, "cell-a", "run-1")).toMatchObject({ digest: "canary-d", arm: "candidate" });

    revokeItem(db, "canary@1");

    expect(resolveRelease(db, "cell-a", "run-1")).toMatchObject({ digest: "stable-d", arm: "stable", revision: 1 });
    db.close();
  });

  it("falls back to the general release, then refuses when nothing is authorized", () => {
    const db = openDb();
    expect(resolveRelease(db, "cell-b", "run-1")).toEqual({ refused: "NO_AUTHORIZED_RELEASE" });
    createRelease(db, draft("general-d", "general"));
    setReleaseStatus(db, "general-d", "stable", "test", []);
    expect(resolveRelease(db, "cell-b", "run-1")).toMatchObject({ digest: "general-d", arm: "general" });
    db.close();
  });

  it("recordAssignment writes one row per run before dispatch", () => {
    const db = openDb();
    recordAssignment(db, { runId: "run-9", cell: "cell-a", digest: "d", arm: "stable", bucket: 42, origin: "user" });
    const row = db.prepare("SELECT run_id, arm, bucket FROM achl_assignment WHERE run_id = 'run-9'").get() as { run_id: string; arm: string; bucket: number };
    expect(row).toEqual({ run_id: "run-9", arm: "stable", bucket: 42 });
    db.close();
  });
});
