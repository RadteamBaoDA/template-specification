import { expect, it } from "vitest";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { LOCAL_PROVIDER_NAME, main, runSteps, seedLocal, type Step } from "../../scripts/achl-live-loop.js";
import { openAchlDb } from "../../app/achl/db.js";
import { vi } from "vitest";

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

it("--local seeds provider, priced route, editor role and budget through the operator API, idempotently", async () => {
  const calls: string[] = [];
  const api = async (method: string, path: string, body?: unknown) => {
    calls.push(`${method} ${path} ${JSON.stringify(body ?? null)}`);
    if (method === "GET") return { status: 200, json: calls.filter((c) => c.startsWith("POST /api/providers")).length ? [{ id: "p1", name: LOCAL_PROVIDER_NAME }] : [] };
    if (method === "POST") return { status: 201, json: { id: "p1" } };
    return { status: 200, json: {} };
  };
  const lines: string[] = [];
  expect(await seedLocal(api, {} as NodeJS.ProcessEnv, (l) => lines.push(l))).toBe("p1");
  expect(calls[1]).toContain(`"name":"${LOCAL_PROVIDER_NAME}"`);
  expect(calls.slice(2)).toEqual([
    'PUT /api/achl/admin/routes/p1 {"qualified":true,"inputUsdPerMtok":3,"outputUsdPerMtok":15}',
    'PUT /api/achl/admin/roles/editor {"providerId":"p1"}',
    'PUT /api/achl/admin/budget {"limitUsd":1}',
  ]);
  expect(lines).toHaveLength(4);
  // second run: the provider exists, so it is reused and not created again
  const again = calls.length;
  await seedLocal(api, {} as NodeJS.ProcessEnv, () => undefined);
  expect(calls.slice(again).some((c) => c.startsWith("POST"))).toBe(false);
});

it("--local reports a refused call instead of continuing", async () => {
  const api = async (method: string) => (method === "GET" ? { status: 200, json: [] } : { status: 400, json: { error: "url_not_allowed" } });
  await expect(seedLocal(api, {} as NodeJS.ProcessEnv, () => undefined)).rejects.toThrow(/AGENT_TRUSTED_LOCAL_URLS/);
});

it("N-9b: a qualified route without a price is BLOCKED on Q-1 (exit 2) and names the price", async () => {
  const dir = mkdtempSync(join(tmpdir(), "achl-live-"));
  const dbPath = join(dir, "app.sqlite");
  const err = vi.spyOn(console, "error").mockImplementation(() => undefined);
  try {
    const db = openAchlDb(dbPath);
    db.exec("CREATE TABLE IF NOT EXISTS providers(id TEXT PRIMARY KEY, model TEXT)");
    db.prepare("INSERT INTO providers(id, model) VALUES ('p1', 'm')").run();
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
