import { spawn, type ChildProcess } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { afterEach, describe, expect, it } from "vitest";
import { openAchlDb, tx } from "../../app/achl/db.js";
import { ProviderStore } from "../../app/store.js";

import { vi } from "vitest";
const ACHL_TABLES = [
  "achl_template", "achl_fixture", "achl_catalog_item", "achl_release",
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
  it("creates every ACHL table idempotently", () => {
    const path = join(tempDir(), "achl.sqlite");
    const db = openAchlDb(path);
    openAchlDb(path).close();
    const names = (db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all() as { name: string }[]).map((r) => r.name);
    for (const t of ACHL_TABLES) expect(names).toContain(t);
    expect(names).not.toContain("sessions");
    db.close();
  });

  it("opens a database created by the previous schema (dead tables, schema_version row, missing columns) and keeps its data", () => {
    const path = join(tempDir(), "old.sqlite");
    const old = new DatabaseSync(path);
    old.exec(`CREATE TABLE achl_check_code (check_id TEXT PRIMARY KEY, error_code TEXT NOT NULL, position INTEGER NOT NULL);
      CREATE TABLE achl_lesson (scope TEXT NOT NULL, item_ref TEXT NOT NULL, fixture_refs TEXT, PRIMARY KEY (scope, item_ref));
      CREATE TABLE achl_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
      CREATE TABLE achl_route (scope TEXT NOT NULL, provider_id TEXT NOT NULL, route_revision INTEGER NOT NULL, capabilities TEXT NOT NULL, local_only INTEGER NOT NULL, region TEXT, token_bound INTEGER NOT NULL, qualification TEXT NOT NULL, PRIMARY KEY (scope, provider_id, route_revision));
      INSERT INTO achl_meta(key, value) VALUES ('schema_version', '1'), ('keep', 'me');
      INSERT INTO achl_check_code VALUES ('c', 'C', 1);
      INSERT INTO achl_route VALUES ('local', 'p', 1, '[]', 0, 'local', 1, 'live-qualified');`);
    old.close();
    const db = openAchlDb(path);
    expect(db.prepare("SELECT value FROM achl_meta WHERE key = 'keep'").get()).toEqual({ value: "me" });
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_check_code").get()).toEqual({ n: 1 });
    expect(db.prepare("SELECT provider_id, model_id, context_window, max_output_tokens FROM achl_route").get()).toEqual({ provider_id: "p", model_id: null, context_window: null, max_output_tokens: null });
    openAchlDb(path).close(); // the ALTERs are idempotent
    for (const t of ACHL_TABLES) expect((db.prepare("SELECT name FROM sqlite_master WHERE name = ?").get(t) as unknown)).toBeTruthy();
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

describe("shared-file locking", () => {
  const key = Buffer.alloc(32, 7);
  const allowlist = { allowedBaseUrls: [], trustedLocalUrls: [] };

  // Another process holds a write transaction for ms; resolves once the lock is held. busy_timeout blocks the thread, so it must be out of process.
  function holdLock(path: string, ms: number): Promise<ChildProcess> {
    const code = `const {DatabaseSync}=require("node:sqlite");const d=new DatabaseSync(process.argv[1]);d.exec("PRAGMA busy_timeout=5000");d.exec("BEGIN IMMEDIATE");console.log("ready");setTimeout(()=>{d.exec("COMMIT");d.close()},${ms});`;
    const child = spawn(process.execPath, ["-e", code, path], { stdio: ["ignore", "pipe", "inherit"] });
    return new Promise((resolve, reject) => {
      child.stdout!.once("data", () => resolve(child));
      child.once("error", reject);
      child.once("exit", (c) => reject(new Error(`holder exited ${c}`))); // a helper that dies before locking must not hang the test
    });
  }
  const done = (c: ChildProcess) => new Promise((r) => c.once("exit", r));

  it("a lock holder that exits before it locks rejects instead of hanging", async () => {
    await expect(holdLock(join(tempDir(), "missing-dir", "x.sqlite"), 10)).rejects.toThrow("holder exited");
  });

  it("ProviderStore write waits for a held ACHL-side transaction", async () => {
    const path = join(tempDir(), "shared.sqlite");
    const store = new ProviderStore(path, key, allowlist);
    openAchlDb(path).close(); // file is now WAL
    const child = await holdLock(path, 400);
    expect(() => store.setAchlRun("ghost", "r")).toThrow("session_not_found"); // got the write lock after waiting
    await done(child);
    store.close();
  });

  it("openAchlDb succeeds while another connection holds a write transaction", async () => {
    const path = join(tempDir(), "shared2.sqlite");
    const store = new ProviderStore(path, key, allowlist);
    const child = await holdLock(path, 400);
    const db = openAchlDb(path);
    expect(db.prepare("PRAGMA journal_mode").get()).toEqual({ journal_mode: "wal" });
    await done(child);
    db.close();
    store.close();
  });
});

describe("schema guards", () => {
  const ins = (db: DatabaseSync, sql: string, ...a: (string | number)[]) => db.prepare(sql).run(...a);

  it("study natural key is unique even with empty parent, and one live study per cell", () => {
    const db = openAchlDb(":memory:");
    const q = "INSERT INTO achl_study(scope,id,cell,code,window_end,fixture_revision,status) VALUES ('s',?,'c','E1','w',1,?)";
    ins(db, q, "a", "done");
    expect(() => ins(db, q, "b", "done")).toThrow(/UNIQUE/);
    const q2 = "INSERT INTO achl_study(scope,id,cell,code,window_end,fixture_revision,status) VALUES ('s',?,'c',?,'w',1,?)";
    ins(db, q2, "c", "E2", "leased");
    expect(() => ins(db, q2, "d", "E3", "reproduced")).toThrow(/UNIQUE/);
    ins(db, q2, "e", "E4", "done");
    db.close();
  });

  it("evaluation natural key is unique", () => {
    const db = openAchlDb(":memory:");
    const q = "INSERT INTO achl_evaluation(scope,id,study_id,arm,fixture_id,seed,attempt,pinned_identities) VALUES ('s',?,'st','A','f',1,1,'{}')";
    ins(db, q, "e1");
    expect(() => ins(db, q, "e2")).toThrow(/UNIQUE/);
    db.close();
  });

  it("enum guards on feedback reason and bucket origin", () => {
    const db = openAchlDb(":memory:");
    ins(db, "INSERT INTO achl_feedback(scope,run_id,vote,reason,created_at) VALUES ('s','r1','up',NULL,1)");
    expect(() => ins(db, "INSERT INTO achl_feedback(scope,run_id,vote,reason,created_at) VALUES ('s','r2','down','free text',1)")).toThrow(/CHECK/);
    ins(db, "INSERT INTO achl_feedback_daily(scope,cell,release_digest,day,vote,reason) VALUES ('s','c','d','D','up','none')");
    expect(() => ins(db, "INSERT INTO achl_feedback_daily(scope,cell,release_digest,day,vote,reason) VALUES ('s','c','d','D','up','bogus')")).toThrow(/CHECK/);
    expect(() => ins(db, "INSERT INTO achl_bucket(scope,cell,release_digest,cohort,origin,day,code,outcome) VALUES ('s','c','d',1,'bogus','D','c','o')")).toThrow(/CHECK/);
    db.close();
  });

  it("achl_audit is append-only for UPDATE, DELETE allowed", () => {
    const db = openAchlDb(":memory:");
    ins(db, "INSERT INTO achl_audit(scope,actor,created_at) VALUES ('s','a',1)");
    expect(() => ins(db, "UPDATE achl_audit SET actor='x'")).toThrow(/append-only/);
    ins(db, "DELETE FROM achl_audit");
    db.close();
  });
});

describe("setAchlRun on a missing session", () => {
  it("throws session_not_found", () => {
    const store = new ProviderStore(join(tempDir(), "m.sqlite"), Buffer.alloc(32, 7), { allowedBaseUrls: [], trustedLocalUrls: [] });
    expect(() => store.setAchlRun("ghost", "r")).toThrow("session_not_found");
    store.close();
  });
});

describe("open failure", () => {
  const dirs: string[] = [];
  function tempDir(): string {
    const dir = mkdtempSync(join(tmpdir(), "achl-wp4-"));
    dirs.push(dir);
    return dir;
  }
  afterEach(() => {
    vi.restoreAllMocks();
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  });


  // ---- B19: a failing schema setup must not leak the open handle ------------------------------------------------------
  describe("B19 openAchlDb closes the handle when setup throws", () => {
    it("closes the connection once and rethrows", () => {
      const path = join(tempDir(), "view.sqlite");
      const raw = new DatabaseSync(path);
      raw.exec("CREATE VIEW achl_route AS SELECT 1 AS x"); // the CREATE TABLE of the same name fails
      raw.close();
      const close = vi.spyOn(DatabaseSync.prototype, "close");
      expect(() => openAchlDb(path)).toThrow();
      expect(close).toHaveBeenCalledTimes(1);
    });
  });
});
