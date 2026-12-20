import { expect, it } from "vitest";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Settings } from "../../app/config.js";
import { ProviderStore } from "../../app/store.js";
import { LOCAL_PROVIDER_NAME, buildSteps, main, pricedRoutes, runSteps, seedLocal, type Step } from "../../scripts/achl-live-loop.js";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { fileURLToPath } from "node:url";
import { vi } from "vitest";

import { describe } from "vitest";
import { readFileSync } from "node:fs";
const LOCAL_URL = "http://127.0.0.1:8799/v1";
const ok = (n: number): Step => ({ n, name: `s${n}`, run: async () => "fine" });

it("stops at the first failing step, runs its fallback, and exits non-zero", async () => {
  const lines: string[] = [];
  const ran: number[] = [];
  const steps: Step[] = [
    { ...ok(1), run: async () => (ran.push(1), "x") },
    { n: 2, name: "s2", run: async () => { throw new Error("boom"); }, onFail: { n: 7, name: "fallback", run: async () => "R2 waits" } },
    { ...ok(3), run: async () => (ran.push(3), "x") },
  ];
  expect(await runSteps(steps, (l) => lines.push(l))).toBe(1);
  expect(lines).toEqual(["PASS 1 s1: x", "FAIL 2 s2: boom", "PASS 7 fallback: R2 waits"]);
  expect(ran).toEqual([1]);
  expect(await runSteps([ok(1), ok(2)], () => undefined)).toBe(0);
});

it("BLOCKED (exit 2) without opening the DB: no file and no ACHL schema is left behind", async () => {
  const dir = mkdtempSync(join(tmpdir(), "achl-live-"));
  const dbPath = join(dir, "none.sqlite");
  try {
    const env = { AGENT_OPERATOR_TOKEN: "o".repeat(40), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"), AGENT_DB_PATH: dbPath, ACHL_ENABLED: "1" } as NodeJS.ProcessEnv;
    expect(await main(env)).toBe(2);
    expect(existsSync(dbPath)).toBe(false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

const seedSettings = (dir: string): Settings => ({
  operatorToken: "o".repeat(40), masterKey: Buffer.alloc(32, 1), dbPath: join(dir, "app.sqlite"), allowedBaseUrls: [], trustedLocalUrls: [LOCAL_URL], proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [],
  openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http", sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: null,
  thresholdProfile: "local", achlImage: "achl-img", checkerImage: "chk", dataDir: dir,
});
function seedDb() {
  const dir = mkdtempSync(join(tmpdir(), "achl-live-"));
  const settings = seedSettings(dir);
  new ProviderStore(settings.dbPath, settings.masterKey, settings).close(); // the app creates its providers table first
  const db = openAchlDb(settings.dbPath);
  seedAchl(db, fileURLToPath(new URL("../../achl-seed/", import.meta.url)));
  return { dir, settings, db };
}
const count = (db: ReturnType<typeof seedDb>["db"], sql: string) => (db.prepare(sql).get() as { n: number }).n;

it("--local seeds the scripted provider as an env model: priced qualified route, editor role, budget; idempotent", () => {
  const { dir, settings, db } = seedDb();
  try {
    const lines: string[] = [];
    const id = seedLocal(db, settings, (l) => lines.push(l));
    expect(lines).toEqual(["env model scripted (local) seeded"]);
    expect(db.prepare("SELECT name, base_url, env_managed FROM providers WHERE id = ?").get(id)).toMatchObject({ name: LOCAL_PROVIDER_NAME, base_url: LOCAL_URL, env_managed: 1 });
    expect(pricedRoutes(db).map((r) => r.providerId)).toEqual([id]);
    expect(db.prepare("SELECT input_usd_per_mtok AS i, output_usd_per_mtok AS o FROM achl_route_price WHERE provider_id = ?").get(id)).toMatchObject({ i: 3, o: 15 });
    expect(db.prepare("SELECT provider_id FROM achl_model_role WHERE role = 'editor'").get()).toMatchObject({ provider_id: id });
    expect(db.prepare("SELECT ceiling_micro AS c FROM achl_budget WHERE kind = 'study'").get()).toMatchObject({ c: 1_000_000 });
    const before = count(db, "SELECT COUNT(*) AS n FROM achl_audit");
    expect(seedLocal(db, settings, () => undefined)).toBe(id);
    expect(count(db, "SELECT COUNT(*) AS n FROM providers")).toBe(1);
    expect(count(db, "SELECT COUNT(*) AS n FROM achl_audit")).toBe(before);
  } finally {
    db.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

it("I-5: --local refuses with zero writes next to a real qualified route (mocked too) or a different budget", () => {
  for (const q of ["live-qualified", "mocked", "mocked_ok"]) {
    const { dir, settings, db } = seedDb();
    try {
      db.prepare("INSERT INTO providers(id, name, base_url, model) VALUES ('real', 'real', 'https://api.example.com/v1', 'm')").run();
      db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', 'real', 1, '[]', 0, 'remote', 1, ?)").run(q);
      expect(() => seedLocal(db, settings, () => undefined)).toThrow(/qualified route other than the scripted provider/);
      expect(count(db, "SELECT COUNT(*) AS n FROM providers")).toBe(1);
      expect(count(db, "SELECT COUNT(*) AS n FROM achl_budget")).toBe(0);
    } finally {
      db.close();
      rmSync(dir, { recursive: true, force: true });
    }
  }
  const { dir, settings, db } = seedDb();
  try {
    db.prepare("INSERT INTO achl_budget(scope, kind, ceiling_micro) VALUES ('local', 'study', 25000000)").run();
    expect(() => seedLocal(db, settings, () => undefined)).toThrow(/already set/);
    expect(count(db, "SELECT COUNT(*) AS n FROM providers")).toBe(0);
  } finally {
    db.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

it("--local refuses a same-named provider that is not env-managed", () => {
  const { dir, settings, db } = seedDb();
  try {
    db.prepare("INSERT INTO providers(id, name, base_url, model, env_managed) VALUES ('x', 'scripted', 'https://api.example.com/v1', 'm', 0)").run();
    expect(() => seedLocal(db, settings, () => undefined)).toThrow(/not env-managed/);
  } finally {
    db.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

function liveDb() {
  const dir = mkdtempSync(join(tmpdir(), "achl-live-"));
  const dbPath = join(dir, "app.sqlite");
  const db = openAchlDb(dbPath);
  db.exec("CREATE TABLE IF NOT EXISTS providers (id TEXT PRIMARY KEY, name TEXT, base_url TEXT, model TEXT)");
  return { dir, dbPath, db };
}

it("m-3: main --local refuses with exit 1 when the editor role belongs to another provider, before any API call", async () => {
  const { dir, dbPath, db } = liveDb();
  const err = vi.spyOn(console, "error").mockImplementation(() => undefined);
  const fetchSpy = vi.spyOn(globalThis, "fetch");
  try {
    db.prepare("INSERT INTO providers(id, name, base_url, model) VALUES ('real', 'my real provider', 'u', 'm')").run();
    db.prepare("INSERT INTO achl_model_role(scope, role, provider_id) VALUES ('local', 'editor', 'real')").run();
    db.close();
    const env = { AGENT_OPERATOR_TOKEN: "o".repeat(40), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"), AGENT_DB_PATH: dbPath, ACHL_ENABLED: "1", AGENT_LEARNER_TOKEN: "l".repeat(40), ACHL_THRESHOLD_PROFILE: "local" } as NodeJS.ProcessEnv;
    expect(await main(env, ["--local"])).toBe(1);
    expect(String(err.mock.calls.at(-1)?.[0])).toMatch(/editor role is already assigned to "my real provider"/);
    expect(fetchSpy).not.toHaveBeenCalled();
  } finally {
    err.mockRestore();
    fetchSpy.mockRestore();
    rmSync(dir, { recursive: true, force: true });
  }
});

it("m-3: buildSteps(only) pins the loop: a priced route of another provider is not used, a priced pinned one is", () => {
  const { dir, db } = liveDb();
  try {
    seedAchl(db, fileURLToPath(new URL("../../achl-seed/", import.meta.url)));
    for (const id of ["p1", "p2"]) {
      db.prepare("INSERT INTO providers(id, name, base_url, model) VALUES (?, ?, 'u', 'm')").run(id, id);
      db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(id);
    }
    db.prepare("INSERT INTO achl_route_price(scope, provider_id, route_revision, input_usd_per_mtok, output_usd_per_mtok) VALUES ('local', 'p1', 1, 3, 15)").run();
    expect(pricedRoutes(db).map((r) => r.providerId)).toEqual(["p1"]);
    expect(pricedRoutes(db, "p1").map((r) => r.providerId)).toEqual(["p1"]);
    expect(pricedRoutes(db, "p2")).toEqual([]);
    const api = async () => ({ status: 200, json: {} });
    const env = { AGENT_OPERATOR_TOKEN: "o".repeat(40), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64") } as NodeJS.ProcessEnv;
    expect(() => buildSteps(db, api, env, "p2")).toThrow(); // pinned to an unpriced provider: never falls back to p1
    expect(buildSteps(db, api, env, "p1").length).toBeGreaterThan(0);
  } finally {
    db.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

it("N-9b: a qualified route without a price is BLOCKED on Q-1 (exit 2) and names the price", async () => {
  const dir = mkdtempSync(join(tmpdir(), "achl-live-"));
  const dbPath = join(dir, "app.sqlite");
  const err = vi.spyOn(console, "error").mockImplementation(() => undefined);
  try {
    const db = openAchlDb(dbPath);
    db.exec("CREATE TABLE IF NOT EXISTS providers (id TEXT PRIMARY KEY, name TEXT, base_url TEXT, model TEXT)"); // the app's own table, which the app creates first
    db.prepare("INSERT INTO providers(id, name, base_url, model) VALUES ('p1', 'p', 'u', 'm')").run();
    db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', 'p1', 1, '[]', 0, 'local', 1, 'live-qualified')").run();
    db.close();
    const env = { AGENT_OPERATOR_TOKEN: "o".repeat(40), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"), AGENT_DB_PATH: dbPath, ACHL_ENABLED: "1", AGENT_LEARNER_TOKEN: "l".repeat(40) } as NodeJS.ProcessEnv;
    expect(await main(env, [])).toBe(2);
    expect(String(err.mock.calls[0]?.[0])).toMatch(/BLOCKED on Q-1.*a priced provider with a qualified route/);
  } finally {
    err.mockRestore();
    rmSync(dir, { recursive: true, force: true });
  }
});

it("--model: unknown name and --local combination exit 1; a model missing from the database is BLOCKED on Q-1 (exit 2) naming it", async () => {
  const dir = mkdtempSync(join(tmpdir(), "achl-live-"));
  const dbPath = join(dir, "app.sqlite");
  const err = vi.spyOn(console, "error").mockImplementation(() => undefined);
  try {
    openAchlDb(dbPath).close();
    const env = {
      AGENT_OPERATOR_TOKEN: "o".repeat(40), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"), AGENT_DB_PATH: dbPath, ACHL_ENABLED: "1", AGENT_LEARNER_TOKEN: "l".repeat(40),
      AGENT_MODELS: "local", AGENT_MODEL_LOCAL_KIND: "local", AGENT_MODEL_LOCAL_BASE_URL: "http://127.0.0.1:8000/v1", AGENT_MODEL_LOCAL_MODEL: "m",
    } as NodeJS.ProcessEnv;
    expect(await main(env, ["--model", "nope"])).toBe(1);
    expect(String(err.mock.calls.at(-1)?.[0])).toMatch(/unknown model nope/);
    expect(await main(env, ["--model", "local", "--local"])).toBe(1);
    err.mockClear();
    const db = openAchlDb(dbPath);
    db.exec("CREATE TABLE IF NOT EXISTS providers(id TEXT PRIMARY KEY, name TEXT, model TEXT, env_managed INTEGER NOT NULL DEFAULT 0)");
    db.close();
    expect(await main(env, ["--model", "local"])).toBe(2);
    expect(String(err.mock.calls[0]?.[0])).toMatch(/BLOCKED on Q-1.*model local in the database/);
  } finally {
    err.mockRestore();
    rmSync(dir, { recursive: true, force: true });
  }
});

// ---- B27: the live-loop step 9 name says what it checks ------------------------------------------------------------
describe("B27 live-loop step 9 name", () => {
  it("names the registered-provider and metered-spend check", () => {
    const src = readFileSync(join(fileURLToPath(new URL("../../scripts/", import.meta.url)), "achl-live-loop.ts"), "utf8");
    expect(src).toContain('name: "every loop run names a registered provider; study spend is metered"');
  });
});
