import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { afterEach, describe, expect, it } from "vitest";
import { openAchlDb, tx } from "../../app/achl/db.js";
import { ProviderStore } from "../../app/store.js";

const ACHL_TABLES = [
  "achl_template", "achl_check_code", "achl_fixture", "achl_catalog_item", "achl_lesson", "achl_release",
  "achl_deployment", "achl_assignment", "achl_run", "achl_receipt", "achl_outbox", "achl_gap", "achl_bucket",
  "achl_study", "achl_budget", "achl_charge", "achl_evaluation", "achl_suite_result", "achl_audit", "achl_route",
  "achl_model_role", "learning_slot", "achl_file", "achl_feedback", "achl_feedback_daily", "achl_meta",
];

const dirs: string[] = [];
function tempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), "achl-db-"));
  dirs.push(dir);
  return dir;
}
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

describe("openAchlDb", () => {
  it("creates every ACHL table idempotently and records the schema version", () => {
    const path = join(tempDir(), "achl.sqlite");
    const db = openAchlDb(path);
    openAchlDb(path).close();
    const names = (db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all() as { name: string }[]).map((r) => r.name);
    for (const t of ACHL_TABLES) expect(names).toContain(t);
    expect(names).not.toContain("sessions");
    expect(db.prepare("SELECT value FROM achl_meta WHERE key='schema_version'").get()).toEqual({ value: "1" });
    db.close();
  });
});

describe("tx", () => {
  it("rolls back a failed transaction", () => {
    const db = openAchlDb(":memory:");
    expect(() =>
      tx(db, () => {
        db.prepare("INSERT INTO achl_meta(key, value) VALUES ('probe', '1')").run();
        throw new Error("boom");
      }),
    ).toThrow("boom");
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_meta WHERE key='probe'").get()).toEqual({ n: 0 });
    expect(tx(db, () => 42)).toBe(42);
    db.close();
  });
});

describe("sessions v4 migration", () => {
  const key = Buffer.alloc(32, 7);
  const allowlist = { allowedBaseUrls: [], trustedLocalUrls: [] };

  it("keeps existing rows as chat sessions with no ACHL run", () => {
    const path = join(tempDir(), "v3.sqlite");
    const old = new DatabaseSync(path);
    old.exec(`CREATE TABLE sessions (
      id TEXT PRIMARY KEY, provider_id TEXT, model_label TEXT NOT NULL, prompt TEXT NOT NULL, status TEXT NOT NULL,
      outcome TEXT, cleanup TEXT, error_code TEXT, sandbox_id TEXT, created_at INTEGER NOT NULL, deadline INTEGER,
      create_requested_at INTEGER, finished_at INTEGER, cleanup_reason TEXT);
      INSERT INTO sessions (id, model_label, prompt, status, created_at) VALUES ('s1', 'm', 'p', 'completed', 1);
      PRAGMA user_version = 3;`);
    old.close();

    const store = new ProviderStore(path, key, allowlist);
    expect(store.getSession("s1")).toMatchObject({ id: "s1", profile: "chat", achlRunId: null });
    store.close();
  });

  it("setAchlRun marks a session as an ACHL run and stores its run ID", () => {
    const path = join(tempDir(), "v4.sqlite");
    const store = new ProviderStore(path, key, allowlist);
    const db = new DatabaseSync(path);
    db.prepare("INSERT INTO sessions (id, model_label, prompt, status, created_at) VALUES ('s2', 'm', 'p', 'starting', 1)").run();
    db.close();
    store.setAchlRun("s2", "run-1");
    expect(store.getSession("s2")).toMatchObject({ profile: "achl", achlRunId: "run-1" });
    store.close();
  });
});
