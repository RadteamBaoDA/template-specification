import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import { loadSettings } from "../app/config.js";
import { isNonPublicHost, isPrivateHost, parseEnvModels } from "../app/env-models.js";
import { seedEnvModels } from "../app/env-seed.js";
import { openAchlDb } from "../app/achl/db.js";
import { roleProvider, setRole } from "../app/achl/model-roles.js";
import { applyRoute } from "../app/achl/admin.js";
import { setBudget } from "../app/achl/budget.js";
import { ProviderStore } from "../app/store.js";
import { parseModelArgs, playwrightEnv, selectModels } from "../scripts/model-args.js";

const KEY = "sk-placeholder-not-a-real-key";
const base = {
  AGENT_OPERATOR_TOKEN: "x".repeat(32),
  AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"),
};
const three = {
  AGENT_MODELS: "frontier,open-weight,local",
  AGENT_MODEL_FRONTIER_KIND: "frontier",
  AGENT_MODEL_FRONTIER_BASE_URL: "https://api.frontier.example/v1",
  AGENT_MODEL_FRONTIER_MODEL: "big-1",
  AGENT_MODEL_FRONTIER_API_KEY: KEY,
  AGENT_MODEL_FRONTIER_PRICE_IN_USD_PER_MTOK: "3",
  AGENT_MODEL_FRONTIER_PRICE_OUT_USD_PER_MTOK: "15",
  AGENT_MODEL_OPEN_WEIGHT_KIND: "frontier",
  AGENT_MODEL_OPEN_WEIGHT_BASE_URL: "https://api.ow.example/v1",
  AGENT_MODEL_OPEN_WEIGHT_MODEL: "ow-1",
  AGENT_MODEL_OPEN_WEIGHT_API_KEY: KEY,
  AGENT_MODEL_OPEN_WEIGHT_PRICE_IN_USD_PER_MTOK: "0.5",
  AGENT_MODEL_OPEN_WEIGHT_PRICE_OUT_USD_PER_MTOK: "1",
  AGENT_MODEL_LOCAL_KIND: "local",
  AGENT_MODEL_LOCAL_BASE_URL: "http://192.168.1.20:8000/v1",
  AGENT_MODEL_LOCAL_MODEL: "gguf-1",
  ACHL_EDITOR_MODEL: "frontier",
  ACHL_BUDGET_USD: "5",
} as NodeJS.ProcessEnv;

const bad = (patch: Record<string, string | undefined>) => () => parseEnvModels({ ...three, ...patch });

describe("parseEnvModels", () => {
  it("parses three models in order with kind rules and defaults", () => {
    const c = parseEnvModels(three);
    expect(c.models.map((m) => [m.name, m.kind])).toEqual([["frontier", "frontier"], ["open-weight", "frontier"], ["local", "local"]]);
    expect(c.models[2]).toMatchObject({ priceInUsdPerMtok: 0, priceOutUsdPerMtok: 0, apiKey: null });
    expect(c).toMatchObject({ editorModel: "frontier", budgetUsd: 5 });
  });

  it("parses optional per-model CONTEXT_WINDOW and MAX_OUTPUT_TOKENS (absent = null)", () => {
    const c = parseEnvModels({ ...three, AGENT_MODEL_FRONTIER_CONTEXT_WINDOW: "200000", AGENT_MODEL_FRONTIER_MAX_OUTPUT_TOKENS: "16000" });
    expect(c.models[0]).toMatchObject({ contextWindow: 200_000, maxOutputTokens: 16_000 });
    expect(c.models[1]).toMatchObject({ contextWindow: null, maxOutputTokens: null });
    for (const patch of [{ AGENT_MODEL_FRONTIER_CONTEXT_WINDOW: "0" }, { AGENT_MODEL_FRONTIER_CONTEXT_WINDOW: "1e5" }, { AGENT_MODEL_FRONTIER_MAX_OUTPUT_TOKENS: "-1" }, { AGENT_MODEL_FRONTIER_CONTEXT_WINDOW: "4096", AGENT_MODEL_FRONTIER_MAX_OUTPUT_TOKENS: "4096" }])
      expect(bad(patch), JSON.stringify(patch)).toThrow(/AGENT_MODEL_FRONTIER_(CONTEXT_WINDOW|MAX_OUTPUT_TOKENS)/);
  });

  it("keeps the key out of JSON and spreads", () => {
    const m = parseEnvModels(three).models[0]!;
    expect(m.apiKey).toBe(KEY);
    expect(JSON.stringify(m)).not.toContain(KEY);
    expect(JSON.stringify({ ...m })).not.toContain(KEY);
  });

  it("is empty without AGENT_MODELS", () => {
    expect(parseEnvModels({})).toEqual({ models: [], editorModel: null, budgetUsd: null });
  });

  it.each([
    [{ AGENT_MODEL_FRONTIER_KIND: "cloud" }, /AGENT_MODEL_FRONTIER_KIND/],
    [{ AGENT_MODEL_FRONTIER_BASE_URL: "http://api.frontier.example/v1" }, /AGENT_MODEL_FRONTIER_BASE_URL.*https/],
    [{ AGENT_MODEL_FRONTIER_BASE_URL: "not a url" }, /AGENT_MODEL_FRONTIER_BASE_URL/],
    [{ AGENT_MODEL_FRONTIER_BASE_URL: `https://u:${KEY}@api.frontier.example/v1` }, /AGENT_MODEL_FRONTIER_BASE_URL/],
    [{ AGENT_MODEL_FRONTIER_API_KEY: undefined }, /AGENT_MODEL_FRONTIER_API_KEY/],
    [{ AGENT_MODEL_FRONTIER_API_KEY: "has space" }, /AGENT_MODEL_FRONTIER_API_KEY/],
    [{ AGENT_MODEL_FRONTIER_PRICE_IN_USD_PER_MTOK: undefined }, /AGENT_MODEL_FRONTIER_PRICE_IN_USD_PER_MTOK/],
    [{ AGENT_MODEL_FRONTIER_PRICE_OUT_USD_PER_MTOK: "-1" }, /AGENT_MODEL_FRONTIER_PRICE_OUT_USD_PER_MTOK/],
    [{ AGENT_MODEL_FRONTIER_PRICE_OUT_USD_PER_MTOK: "abc" }, /AGENT_MODEL_FRONTIER_PRICE_OUT_USD_PER_MTOK/],
    [{ AGENT_MODEL_FRONTIER_MODEL: "" }, /AGENT_MODEL_FRONTIER_MODEL/],
    [{ AGENT_MODEL_LOCAL_BASE_URL: "http://api.public.example/v1" }, /AGENT_MODEL_LOCAL_BASE_URL.*private/],
    [{ AGENT_MODEL_LOCAL_BASE_URL: "https://api.public.example/v1" }, /AGENT_MODEL_LOCAL_BASE_URL.*private/],
    [{ AGENT_MODEL_LOCAL_BASE_URL: "ftp://127.0.0.1/v1" }, /AGENT_MODEL_LOCAL_BASE_URL/],
    [{ AGENT_MODELS: "Frontier" }, /AGENT_MODELS/],
    [{ AGENT_MODELS: "a,b,c,d,e,f,g,h,i,j,k,l,m,n,o,p,q,r,s,t,u,v,w,x,y,z,a1,a2,a3,a4,a5,a6,a7" }, /more than 32/],
    [{ AGENT_MODELS: "local,local" }, /twice/],
    [{ ACHL_EDITOR_MODEL: "nope" }, /ACHL_EDITOR_MODEL/],
    [{ ACHL_BUDGET_USD: "-2" }, /ACHL_BUDGET_USD/],
    [{ ACHL_BUDGET_USD: "0x10" }, /ACHL_BUDGET_USD/],
    [{ ACHL_BUDGET_USD: "1e3" }, /ACHL_BUDGET_USD/],
    [{ ACHL_BUDGET_USD: "2000000" }, /ACHL_BUDGET_USD/],
    [{ AGENT_MODEL_FRONTIER_PRICE_IN_USD_PER_MTOK: "0x10" }, /AGENT_MODEL_FRONTIER_PRICE_IN_USD_PER_MTOK/],
    [{ AGENT_MODEL_FRONTIER_PRICE_IN_USD_PER_MTOK: "1e3" }, /AGENT_MODEL_FRONTIER_PRICE_IN_USD_PER_MTOK/],
    [{ AGENT_MODEL_FRONTIER_BASE_URL: "https://169.254.169.254/latest" }, /AGENT_MODEL_FRONTIER_BASE_URL.*public/],
    [{ AGENT_MODEL_FRONTIER_BASE_URL: "https://127.0.0.1/v1" }, /AGENT_MODEL_FRONTIER_BASE_URL.*public/],
    [{ AGENT_MODEL_FRONTIER_BASE_URL: "https://[::ffff:127.0.0.1]/v1" }, /AGENT_MODEL_FRONTIER_BASE_URL.*public/],
    [{ AGENT_MODEL_FRONTIER_BASE_URL: "https://10.0.0.5/v1" }, /AGENT_MODEL_FRONTIER_BASE_URL.*public/],
    [{ AGENT_MODEL_FRONTIER_BASE_URL: "https://0.0.0.0/v1" }, /AGENT_MODEL_FRONTIER_BASE_URL.*public/],
    [{ AGENT_MODEL_FRONTIER_BASE_URL: "https://[fe80::1]/v1" }, /AGENT_MODEL_FRONTIER_BASE_URL.*public/],
  ])("rejects %j naming the variable and never echoing the key", (patch, re) => {
    let msg = "";
    try {
      bad(patch as Record<string, string | undefined>)();
    } catch (e) {
      msg = (e as Error).message;
    }
    expect(msg).toMatch(re);
    expect(msg).not.toContain(KEY);
  });

  it("accepts private hosts for local and rejects lookalikes", () => {
    for (const h of ["127.0.0.1", "localhost", "[::1]", "10.1.2.3", "172.16.0.1", "172.31.255.1", "192.168.0.9", "host.docker.internal"]) expect(isPrivateHost(h)).toBe(true);
    for (const h of ["172.32.0.1", "172.15.0.1", "8.8.8.8", "192.169.0.1", "localhost.evil.example", "10.0.0.1.evil.example"]) expect(isPrivateHost(h)).toBe(false);
  });
});

describe("hosts and URL forms", () => {
  it("isPrivateHost regression: dangerous forms stay rejected, normalised private forms accepted", () => {
    for (const h of ["0.0.0.0", "169.254.169.254", "[::ffff:7f00:1]", "[::ffff:a9fe:a9fe]", "fe80::1", "fc00::1", "100.64.0.1", "localhost.", "host.docker.internal.evil.example"]) expect(isPrivateHost(h)).toBe(false);
    for (const h of ["2130706433", "0177.0.0.1"]) expect(isPrivateHost(new URL(`http://${h}/`).hostname)).toBe(true); // WHATWG normalises to 127.0.0.1
  });
  it("isNonPublicHost covers metadata, 0/8, CGNAT, mapped, link-local and unique-local", () => {
    for (const h of ["169.254.169.254", "0.0.0.0", "100.64.0.1", "127.0.0.1", "10.0.0.1", "[::ffff:7f00:1]", "[fe80::1]", "[fc00::1]", "[::]", "[::1]", "localhost", "x.", "[::7f00:1]", "[::a9fe:a9fe]", "[64:ff9b::a9fe:a9fe]", "[2002:a9fe:a9fe::1]", "[fec0::1]", "[ff02::1]", "foo.localhost", "224.0.0.1", "255.255.255.255", "198.18.0.1", "198.19.255.255", "240.0.0.1"]) expect(isNonPublicHost(h)).toBe(true);
    for (const h of ["api.frontier.example", "8.8.8.8", "[2606:4700::1111]", "198.17.0.1", "198.20.0.1", "223.255.255.254"]) expect(isNonPublicHost(h)).toBe(false);
  });
  it("stores a normalised URL (origin + path, no trailing slash)", () => {
    const c = parseEnvModels({ ...three, AGENT_MODEL_FRONTIER_BASE_URL: "https://API.Frontier.example:443/v1/", AGENT_MODEL_LOCAL_BASE_URL: "http://0177.0.0.1:8000/v1" });
    expect(c.models[0]!.baseUrl).toBe("https://api.frontier.example/v1");
    expect(c.models[2]!.baseUrl).toBe("http://127.0.0.1:8000/v1");
  });
});

describe("loadSettings", () => {
  it("adds env endpoints to the allowlists; frontier https only, local trusted", () => {
    const s = loadSettings({ ...base, ...three, AGENT_PROVIDER_ALLOWLIST: "https://other.example/v1" });
    expect(s.allowedBaseUrls).toEqual(["https://other.example/v1", "https://api.frontier.example/v1", "https://api.ow.example/v1"]);
    expect(s.trustedLocalUrls).toEqual(["http://192.168.1.20:8000/v1"]);
    expect(JSON.stringify(s)).not.toContain(KEY);
  });

  it("fails boot with the variable name", () => {
    expect(() => loadSettings({ ...base, ...three, AGENT_MODEL_LOCAL_KIND: "x" })).toThrow(/AGENT_MODEL_LOCAL_KIND/);
  });
});

describe("seedEnvModels", () => {
  const dirs: string[] = [];
  afterEach(() => {
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
    vi.restoreAllMocks();
  });
  const open = (env: NodeJS.ProcessEnv = three) => {
    const dir = mkdtempSync(join(tmpdir(), "env-seed-"));
    dirs.push(dir);
    const settings = loadSettings({ ...base, ...env, AGENT_DB_PATH: join(dir, "a.sqlite"), ACHL_ENABLED: "1" });
    const store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
    return { settings, store, db: openAchlDb(settings.dbPath), dir };
  };

  it("seeds providers, routes (frontier remote / local localOnly), editor role and budget; idempotent; key encrypted and never logged", () => {
    const { settings, store, db } = open();
    const lines: string[] = [];
    const ids = seedEnvModels(store, db, settings, (l) => lines.push(l));
    const again = seedEnvModels(store, db, settings, (l) => lines.push(l));
    expect([...again]).toEqual([...ids]);
    expect(store.listPublic().map((p) => p.name)).toEqual(["frontier", "open-weight", "local"]);
    expect(store.resolve(ids.get("frontier")!).apiKey).toBe(KEY);
    expect(store.resolve(ids.get("local")!).apiKey).toBeNull();
    const routes = db.prepare("SELECT provider_id, route_revision, region, local_only, qualification FROM achl_route ORDER BY region").all() as Record<string, unknown>[];
    expect(routes).toHaveLength(3); // no second revision after the re-seed
    expect(routes.find((r) => r.provider_id === ids.get("local"))).toMatchObject({ region: "local", local_only: 1, qualification: "live-qualified", route_revision: 1 });
    expect(routes.find((r) => r.provider_id === ids.get("frontier"))).toMatchObject({ region: "remote", local_only: 0, route_revision: 1 });
    const price = db.prepare("SELECT input_usd_per_mtok AS i, output_usd_per_mtok AS o FROM achl_route_price WHERE provider_id = ?").get(ids.get("frontier")!) as { i: number; o: number };
    expect(price).toEqual({ i: 3, o: 15 });
    expect(roleProvider(db, "editor")).toBe(ids.get("frontier"));
    expect((db.prepare("SELECT ceiling_micro AS c FROM achl_budget WHERE kind = 'study'").get() as { c: number }).c).toBe(5_000_000);
    expect(lines.join("\n")).not.toContain(KEY);
    expect(lines.join("\n")).not.toContain("https://");
    // the stored column is ciphertext
    const raw = (db.prepare("SELECT api_key_ct AS ct FROM providers WHERE name = 'frontier'").get() as { ct: Uint8Array }).ct;
    expect(Buffer.from(raw).toString("utf8")).not.toContain(KEY);
    db.close();
    store.close();
  });

  it("a changed price opens a new route revision (OW3 rules); a changed key or URL refreshes the provider", () => {
    const { settings, store, db } = open();
    const ids = seedEnvModels(store, db, settings, () => undefined);
    const s2 = loadSettings({ ...base, ...three, AGENT_DB_PATH: settings.dbPath, ACHL_ENABLED: "1", AGENT_MODEL_FRONTIER_PRICE_OUT_USD_PER_MTOK: "20", AGENT_MODEL_FRONTIER_API_KEY: "sk-placeholder-rotated" });
    seedEnvModels(store, db, s2, () => undefined);
    expect((db.prepare("SELECT MAX(route_revision) AS r FROM achl_route WHERE provider_id = ?").get(ids.get("frontier")!) as { r: number }).r).toBe(2);
    expect(store.resolve(ids.get("frontier")!).apiKey).toBe("sk-placeholder-rotated");
    db.close();
    store.close();
  });

  it("seeds the per-model context window and max output tokens into the route; a change opens a new revision", () => {
    const { settings, store, db } = open({ ...three, AGENT_MODEL_FRONTIER_CONTEXT_WINDOW: "200000", AGENT_MODEL_FRONTIER_MAX_OUTPUT_TOKENS: "16000" });
    const ids = seedEnvModels(store, db, settings, () => undefined);
    const row = () => db.prepare("SELECT route_revision AS r, context_window AS c, max_output_tokens AS m FROM achl_route WHERE provider_id = ? ORDER BY r DESC").get(ids.get("frontier")!);
    expect(row()).toEqual({ r: 1, c: 200_000, m: 16_000 });
    seedEnvModels(store, db, loadSettings({ ...base, ...three, AGENT_DB_PATH: settings.dbPath, ACHL_ENABLED: "1", AGENT_MODEL_FRONTIER_CONTEXT_WINDOW: "100000", AGENT_MODEL_FRONTIER_MAX_OUTPUT_TOKENS: "16000" }), () => undefined);
    expect(row()).toEqual({ r: 2, c: 100_000, m: 16_000 });
    db.close();
    store.close();
  });

  it("refuses to overwrite a provider created another way, without echoing values", () => {
    const { settings, store, db } = open();
    store.create({ name: "frontier", baseUrl: "http://192.168.1.20:8000/v1", model: "m", apiKey: KEY });
    let msg = "";
    try {
      seedEnvModels(store, db, settings, () => undefined);
    } catch (e) {
      msg = (e as Error).message;
    }
    expect(msg).toMatch(/frontier.*not env-managed/);
    expect(msg).not.toContain(KEY);
    db.close();
    store.close();
  });

  it("env removal keeps the row and logs once per boot", () => {
    const { settings, store, db } = open();
    seedEnvModels(store, db, settings, () => undefined);
    const lines: string[] = [];
    const two = loadSettings({ ...base, ...three, AGENT_MODELS: "frontier", AGENT_DB_PATH: settings.dbPath, ACHL_ENABLED: "1" });
    seedEnvModels(store, db, two, (l) => lines.push(l));
    expect(lines.filter((l) => /no longer env-managed/.test(l)).map((l) => l.split(" ")[1])).toEqual(["open-weight", "local"]);
    expect(store.listPublic()).toHaveLength(3);
    db.close();
    store.close();
  });

  it("a restart never undoes admin changes; changed env re-applies; seeds audited as env-seed", () => {
    const { settings, store, db } = open();
    const ids = seedEnvModels(store, db, settings, () => undefined);
    const f = ids.get("frontier")!;
    applyRoute(db, settings, f, { qualified: false }); // admin un-qualifies
    setBudget(db, "local", 0); // admin stops spend
    setRole(db, "editor", ids.get("local")!); // admin moves the role
    seedEnvModels(store, db, settings, () => undefined);
    expect(db.prepare("SELECT qualification FROM achl_route WHERE provider_id = ?").get(f)).toEqual({ qualification: "unqualified" });
    expect((db.prepare("SELECT ceiling_micro AS c FROM achl_budget WHERE kind = 'study'").get() as { c: number }).c).toBe(0);
    expect(roleProvider(db, "editor")).toBe(ids.get("local"));
    // changed env values do re-apply
    const s2 = loadSettings({ ...base, ...three, AGENT_DB_PATH: settings.dbPath, ACHL_ENABLED: "1", ACHL_BUDGET_USD: "7", ACHL_EDITOR_MODEL: "open-weight" });
    seedEnvModels(store, db, s2, () => undefined);
    expect((db.prepare("SELECT ceiling_micro AS c FROM achl_budget WHERE kind = 'study'").get() as { c: number }).c).toBe(7_000_000);
    expect(roleProvider(db, "editor")).toBe(ids.get("open-weight"));
    const actors = db.prepare("SELECT DISTINCT actor FROM achl_audit WHERE reasons LIKE '%ROLE_SET%' OR reasons LIKE '%BUDGET_SET%' OR reasons LIKE '%ROUTE_QUALIFIED%'").all() as { actor: string }[];
    expect(actors.map((a) => a.actor)).toEqual(["env-seed"]);
    db.close();
    store.close();
  });

  it("env-managed providers refuse UI edit and delete; name conflict is checkable before boot", () => {
    const { settings, store, db } = open();
    const ids = seedEnvModels(store, db, settings, () => undefined);
    const id = ids.get("local")!;
    expect(() => store.update(id, { name: "renamed" })).toThrow(/env_managed/);
    expect(() => store.delete(id)).toThrow(/env_managed/);
    expect(() => store.assertEnvNamesFree(["local", "frontier"])).not.toThrow();
    store.create({ name: "mine", baseUrl: "http://192.168.1.20:8000/v1", model: "m", apiKey: null });
    expect(() => store.assertEnvNamesFree(["mine"])).toThrow(/mine.*not env-managed/);
    db.close();
    store.close();
  });

  it("providers only when ACHL is not given", () => {
    const { settings, store, db } = open();
    seedEnvModels(store, null, settings, () => undefined);
    expect(store.listPublic()).toHaveLength(3);
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_route").get()).toEqual({ n: 0 });
    db.close();
    store.close();
  });
});

describe("model arguments", () => {
  const cfg = parseEnvModels(three);
  it("parses --model, --model= and --all-models", () => {
    expect(parseModelArgs(["--live-sandbox", "--model", "local"])).toEqual({ model: "local", allModels: false });
    expect(parseModelArgs(["--model=local"])).toEqual({ model: "local", allModels: false });
    expect(parseModelArgs(["--all-models"])).toEqual({ model: null, allModels: true });
    expect(parseModelArgs([])).toEqual({ model: null, allModels: false });
  });
  it("rejects unknown --model* / --all-model* options instead of ignoring them", () => {
    expect(() => parseModelArgs(["--models", "x"])).toThrow(/unknown option --models/);
    expect(() => parseModelArgs(["--all-model"])).toThrow(/unknown option/);
    expect(() => parseModelArgs(["--model-x=1"])).toThrow(/unknown option/);
  });
  it("rejects a missing value, a repeat and the combination", () => {
    expect(() => parseModelArgs(["--model"])).toThrow(/needs a model name/);
    expect(() => parseModelArgs(["--model", "--all-models"])).toThrow(/needs a model name/);
    expect(() => parseModelArgs(["--model", "a", "--model", "b"])).toThrow(/twice/);
    expect(() => parseModelArgs(["--model", "a", "--all-models"])).toThrow(/mutually exclusive/);
  });
  it("selects in AGENT_MODELS order, one model, or errors explicitly", () => {
    expect(selectModels(cfg, { model: null, allModels: true }).map((m) => m.name)).toEqual(["frontier", "open-weight", "local"]);
    expect(selectModels(cfg, { model: "local", allModels: false }).map((m) => m.kind)).toEqual(["local"]);
    expect(selectModels(cfg, { model: null, allModels: false })).toEqual([]);
    expect(() => selectModels(cfg, { model: "x", allModels: false })).toThrow(/unknown model x.*frontier, open-weight, local/);
    expect(() => selectModels(undefined, { model: "x", allModels: false })).toThrow(/AGENT_MODELS/);
  });
});

it("playwrightEnv strips operator credentials and model keys, keeps the rest", () => {
  const out = playwrightEnv({ AGENT_MASTER_KEY_B64: "a", AGENT_OPERATOR_TOKEN: "b", AGENT_LEARNER_TOKEN: "c", AGENT_MODEL_FRONTIER_API_KEY: "d", AGENT_MODEL_MY_LOCAL_API_KEY: "e", AGENT_MODEL_FRONTIER_MODEL: "m", PATH: "p" });
  expect(out).toEqual({ AGENT_MODEL_FRONTIER_MODEL: "m", PATH: "p" });
});
