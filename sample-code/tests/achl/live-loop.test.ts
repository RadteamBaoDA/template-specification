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
    if (path.endsWith("/routes")) return { status: 200, json: [] };
    if (path.endsWith("/budget")) return { status: 200, json: { limitUsd: null } };
    if (method === "GET") return { status: 200, json: calls.filter((c) => c.startsWith("POST /api/providers")).length ? [{ id: "p1", name: LOCAL_PROVIDER_NAME }] : [] };
    if (method === "POST") return { status: 201, json: { id: "p1" } };
    return { status: 200, json: {} };
  };
  const lines: string[] = [];
  expect(await seedLocal(api, {} as NodeJS.ProcessEnv, (l) => lines.push(l))).toBe("p1");
  expect(calls[3]).toContain(`"name":"${LOCAL_PROVIDER_NAME}"`);
  expect(calls.slice(4)).toEqual([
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

it("I-5: --local refuses with zero writes next to a real qualified route or a different budget", async () => {
  const run = async (routes: unknown[], budget: number | null) => {
    const writes: string[] = [];
    const api = async (method: string, path: string) => {
      if (method !== "GET") writes.push(`${method} ${path}`);
      if (path.endsWith("/routes")) return { status: 200, json: routes };
      if (path.endsWith("/budget")) return { status: 200, json: { limitUsd: budget } };
      return { status: 200, json: [{ id: "p1", name: LOCAL_PROVIDER_NAME }] };
    };
    return { err: await seedLocal(api, {} as NodeJS.ProcessEnv, () => undefined).then(() => null, (e: Error) => e.message), writes };
  };
  const real = await run([{ providerId: "real", qualification: "live-qualified" }], null);
  expect(real.err).toMatch(/qualified route other than the scripted provider/);
  expect(real.writes).toEqual([]);
  const budget = await run([{ providerId: "p1", qualification: "live-qualified" }], 25);
  expect(budget.err).toMatch(/already set/);
  expect(budget.writes).toEqual([]);
  expect((await run([{ providerId: "p1", qualification: "live-qualified" }], 1)).err).toBeNull(); // own route and same budget: idempotent re-run
});

it("--local reports a refused call instead of continuing", async () => {
  const api = async (method: string, path = "") => (method === "GET" ? { status: 200, json: path.endsWith("/budget") ? { limitUsd: null } : [] } : { status: 400, json: { error: "url_not_allowed" } });
  await expect(seedLocal(api, {} as NodeJS.ProcessEnv, () => undefined)).rejects.toThrow(/AGENT_TRUSTED_LOCAL_URLS/);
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
