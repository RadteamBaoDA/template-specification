import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { afterEach, describe, expect, it } from "vitest";
import { assertNodeMajor, loadSettings } from "../app/config.js";
import { openAchlDb } from "../app/achl/db.js";
import { getRelease } from "../app/achl/releases.js";
// @ts-expect-error plain .mjs without types
import { assertNodeMajor as checkerAssertNodeMajor } from "../deploy/checker/run-checks.mjs";
import { addItem, create, mkDraft, OFFICE_CELL, registerOffice } from "./achl/release-helpers.js";

const base = { AGENT_OPERATOR_TOKEN: "x".repeat(32), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64") };
const D = (c: string) => `sha256:${c.repeat(64)}`;
const pinned = { AGENT_SANDBOX_IMAGE: `a@${D("a")}`, ACHL_SANDBOX_IMAGE: `b@${D("b")}`, ACHL_CHECKER_IMAGE: `c@${D("c")}` };

describe("production image pinning", () => {
  it("production refuses a bare tag for each image setting, naming the variable", () => {
    for (const k of Object.keys(pinned)) {
      expect(() => loadSettings({ ...base, ACHL_THRESHOLD_PROFILE: "production", ...pinned, [k]: "img:latest" })).toThrow(new RegExp(k));
    }
    expect(() => loadSettings({ ...base, ACHL_THRESHOLD_PROFILE: "production" })).toThrow(/sha256/); // defaults are tags
    expect(() => loadSettings({ ...base, ACHL_THRESHOLD_PROFILE: "production", ...pinned, ACHL_CHECKER_IMAGE: "c@sha256:abc" })).toThrow(/ACHL_CHECKER_IMAGE/);
  });
  it("production accepts digests; local accepts tags", () => {
    expect(loadSettings({ ...base, ACHL_THRESHOLD_PROFILE: "production", ...pinned })).toMatchObject({ achlImage: pinned.ACHL_SANDBOX_IMAGE, checkerImage: pinned.ACHL_CHECKER_IMAGE, sandboxImage: pinned.AGENT_SANDBOX_IMAGE });
    expect(loadSettings({ ...base, ACHL_THRESHOLD_PROFILE: "local", ACHL_CHECKER_IMAGE: "img:tag" }).checkerImage).toBe("img:tag");
    expect(loadSettings(base).achlImage).toBe("agent-sample-achl:local");
  });
});

describe("Node major guard", () => {
  it.each([[assertNodeMajor], [checkerAssertNodeMajor]])("rejects Node < 24 with a clear error and accepts >= 24", (assert: (v: string) => void) => {
    expect(() => assert("22.11.0")).toThrow(/Node 24/);
    expect(() => assert("23.9.1")).toThrow(/Node 24/);
    expect(() => assert("garbage")).toThrow(/Node 24/);
    expect(() => assert("24.0.0")).not.toThrow();
    expect(() => assert("25.1.0")).not.toThrow();
  });
});

describe("release image record", () => {
  const dirs: string[] = [];
  afterEach(() => { for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true }); });
  const tmp = () => { const d = mkdtempSync(join(tmpdir(), "img-")); dirs.push(d); return d; };

  it("stores the sandbox and checker images a release was created with; absent = null", () => {
    const dir = tmp();
    const db = openAchlDb(join(dir, "a.sqlite"));
    registerOffice(db);
    addItem(db, "p@1", "prompt");
    const m1 = { release: "r1", family: "workbuddy_office", profile: "production", image: "img", policy: "p", active: [], deferred: [], checks: [] } as never;
    const images = { sandbox: pinned.ACHL_SANDBOX_IMAGE, checker: pinned.ACHL_CHECKER_IMAGE };
    const d1 = mkDraft(m1, [["p@1", "prompt"]], OFFICE_CELL);
    create(db, dir, { ...d1, images });
    expect(getRelease(db, d1.digest)?.images).toEqual(images);
    const m2 = { ...(m1 as object), release: "r2" } as never;
    const d2 = mkDraft(m2, [["p@1", "prompt"]], OFFICE_CELL);
    create(db, dir, d2);
    expect(getRelease(db, d2.digest)?.images).toBeNull();
    db.close();
  });

  it("opens a database whose achl_release predates the images column", () => {
    const path = join(tmp(), "old.sqlite");
    const old = new DatabaseSync(path);
    old.exec(`CREATE TABLE achl_release (scope TEXT NOT NULL, digest TEXT NOT NULL, parent TEXT, cell TEXT NOT NULL, manifest TEXT NOT NULL, item_ids TEXT NOT NULL, risk_class TEXT NOT NULL, status TEXT NOT NULL, study_id TEXT, evaluation_id TEXT, created_at INTEGER NOT NULL, PRIMARY KEY (scope, digest));
      INSERT INTO achl_release VALUES ('local','d',NULL,'c','{}','[]','R1','stable',NULL,NULL,1);`);
    old.close();
    const db = openAchlDb(path);
    expect(db.prepare("SELECT digest, images FROM achl_release").get()).toEqual({ digest: "d", images: null });
    db.close();
  });
});
