import request from "supertest";
import { describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { roleProvider, setRole } from "../../app/achl/model-roles.js";
import { enforce, judgeRoute, qualifyCell, type RouteFault } from "../../app/achl/routes-policy.js";
import { startServers } from "../../app/main.js";
import { createProxy, GrantStore } from "../../app/proxy.js";
import { ALLOWED_URL, SYNTHETIC_KEY, makeFixture } from "../fixtures.js";

const profile = { profileId: "openai-gpt-5" };
const TABLE: [RouteFault, string, string, string][] = [
  ["route_drift", "failed", "rejected", "ROUTE_DRIFT"],
  ["unauthorized_region", "blocked", "blocked", "UNAUTHORIZED_REGION"],
  ["interrupted_tool_stream", "failed", "failed", "INTERRUPTED_TOOL_STREAM"],
  ["quota_error", "blocked", "held", "QUOTA_EXHAUSTED"],
  ["unsupported_format", "blocked", "blocked", "UNSUPPORTED_FORMAT"],
  ["provider_managed_memory", "failed", "rejected", "PROVIDER_MANAGED_MEMORY"],
  ["usage_overlap", "blocked", "held", "MISSING_OR_OVERLAPPING_USAGE"],
];

describe("judgeRoute", () => {
  it.each(TABLE)("%s", (fault, status, disposition, reason) => {
    const r = judgeRoute({ profile, fault, billedCostUsd: 0.1 });
    expect([r.status, r.disposition, r.reasonCodes, r.modelUsed]).toEqual([status, disposition, [reason], "openai-gpt-5"]);
    if (fault === "quota_error" || fault === "usage_overlap") expect(r.observedCounters.billedCostUsd).toBeNull();
    else expect(Number.isFinite(r.observedCounters.billedCostUsd)).toBe(true);
  });
});

describe("qualifyCell", () => {
  const m = (over: object = {}, live = false) => ({ measure: () => ({ ttftMs: 5, p95Ms: 9, availableMemoryMb: 512, tokenBreakdown: { input: 100, output: 5, cached: 10, reasoning: 20 }, billedCostUsd: 0, live, ...over }) });
  it("mocked without live probe", () => {
    const r = qualifyCell(profile, "w", m());
    expect([r.status, r.disposition, r.reasonCodes]).toEqual(["mocked", "mocked_ok", ["NO_LIVE_PROBE"]]);
  });
  it("live-qualified with valid counters", () => expect(qualifyCell(profile, "w", m({}, true)).status).toBe("live-qualified"));
  it("refuses cached > input", () => {
    const r = qualifyCell(profile, "w", m({ tokenBreakdown: { input: 10, output: 1, cached: 11, reasoning: 0 } }, true));
    expect(r.status).toBe("blocked");
    expect(r.reasonCodes).toEqual(["MISSING_OR_OVERLAPPING_USAGE"]);
  });
  it("refuses cached + reasoning > input", () => {
    expect(qualifyCell(profile, "w", m({ tokenBreakdown: { input: 100, output: 1, cached: 60, reasoning: 60 } })).status).toBe("blocked");
  });
  it("refuses missing billed cost", () => expect(qualifyCell(profile, "w", m({ billedCostUsd: null })).status).toBe("blocked"));
});

describe("model roles and enforce", () => {
  it("roles round-trip and replace", () => {
    const db = openAchlDb(":memory:");
    db.exec("CREATE TABLE providers (id TEXT PRIMARY KEY); INSERT INTO providers VALUES ('p1'),('p2')");
    expect(roleProvider(db, "editor")).toBeNull();
    setRole(db, "editor", "p1");
    setRole(db, "editor", "p2");
    expect(roleProvider(db, "editor")).toBe("p2");
  });
  it("enforce checks route row, revision, region and format", () => {
    const db = openAchlDb(":memory:");
    const grant = { providerId: "p", model: "m", achl: { routeRevision: "1" } } as never;
    const body = { model: "m" };
    expect(enforce(db, grant, body)).toMatchObject({ ok: false, code: "route_not_qualified" });
    db.prepare("INSERT INTO achl_route(scope,provider_id,route_revision,capabilities,local_only,region,qualification) VALUES ('local','p',1,'[\"json_object\"]',0,'us','live-qualified')").run();
    expect(enforce(db, grant, body)).toEqual({ ok: true });
    expect(enforce(db, grant, { model: "x" })).toMatchObject({ ok: false, code: "model_not_allowed" });
    expect(enforce(db, grant, { model: "m", response_format: { type: "json_object" } })).toEqual({ ok: true });
    expect(enforce(db, grant, { model: "m", response_format: { type: "json_schema" } })).toMatchObject({ ok: false, code: "unsupported_format" });
    db.prepare("INSERT INTO achl_route(scope,provider_id,route_revision,local_only,region,qualification) VALUES ('local','p',2,1,'eu','live-qualified')").run();
    expect(enforce(db, grant, body)).toMatchObject({ ok: false, code: "route_drift" });
    expect(enforce(db, { ...(grant as object), achl: { routeRevision: "2" } } as never, body)).toMatchObject({ ok: false, code: "unauthorized_region" });
  });
});

describe("proxy usage meter", () => {
  const setup = (respond: (init: RequestInit) => Response) => {
    const fx = makeFixture();
    const providerId = fx.store.create({ name: "P", baseUrl: ALLOWED_URL, model: "m", apiKey: SYNTHETIC_KEY }).id;
    const grants = new GrantStore();
    const sent: unknown[] = [];
    const fetchFn = (async (_u: unknown, init?: RequestInit) => {
      sent.push(JSON.parse(String(init?.body)));
      return respond(init ?? {});
    }) as typeof fetch;
    const app = createProxy({ store: fx.store, grants, isLive: () => true, fetch: fetchFn });
    return { app, grants, providerId, sent };
  };
  const sseBody = (usageChunk: string) => `data: {"choices":[{"delta":{"content":"hi"}}]}\n\n${usageChunk}data: [DONE]\n\n`;
  const sseRes = (t: string) => new Response(t, { status: 200, headers: { "content-type": "text/event-stream" } });
  const call = async (app: ReturnType<typeof createProxy>, bearer: string, body: object) =>
    request(app).post("/v1/chat/completions").set("authorization", "Bearer " + bearer).send(body).buffer(true).parse((res, cb) => {
      let d = "";
      res.on("data", (c: Buffer) => (d += c.toString()));
      res.on("end", () => cb(null, d));
    });

  it("usage known from SSE tail, bytes untouched, include_usage added", async () => {
    const text = sseBody('data: {"choices":[],"usage":{"prompt_tokens":11,"completion_tokens":7}}\n\n');
    const { app, grants, providerId, sent } = setup(() => sseRes(text));
    const b = grants.issue("r", "s", providerId, "m", Date.now() + 60000);
    const res = await call(app, b, { model: "m", stream: true, messages: [] });
    expect(res.body).toBe(text);
    expect(sent[0]).toMatchObject({ stream_options: { include_usage: true } });
    expect(grants.usage("r")).toEqual({ input: 11, output: 7, known: true });
  });
  it("usage known from JSON body", async () => {
    const { app, grants, providerId } = setup(() => new Response('{"usage":{"prompt_tokens":3,"completion_tokens":2}}', { headers: { "content-type": "application/json" } }));
    const b = grants.issue("r", "s", providerId, "m", Date.now() + 60000);
    await call(app, b, { model: "m", messages: [] });
    expect(grants.usage("r")).toEqual({ input: 3, output: 2, known: true });
  });
  it("usage unknown when absent or malformed", async () => {
    for (const t of [sseBody(""), sseBody('data: {"usage":{"prompt_tokens":"x"}}\n\n'), sseBody('data: {"usage":\n\n')]) {
      const { app, grants, providerId } = setup(() => sseRes(t));
      const b = grants.issue("r", "s", providerId, "m", Date.now() + 60000);
      const res = await call(app, b, { model: "m", stream: true, messages: [] });
      expect(res.body).toBe(t);
      expect(grants.usage("r").known).toBe(false);
    }
  });
  it("editor grant charges editor", async () => {
    const { app, grants, providerId } = setup(() => sseRes(sseBody('data: {"usage":{"prompt_tokens":1,"completion_tokens":1}}\n\n')));
    const seen: string[] = [];
    grants.onUsage = (g) => void seen.push(g.purpose);
    const b = grants.issue("r", "s", providerId, "m", Date.now() + 60000, { purpose: "editor", studyId: "st", achl: { routeRevision: "1" } });
    await call(app, b, { model: "m", stream: true, messages: [] });
    expect(seen).toEqual(["editor"]);
  });
  it("default purpose is run; policy denial blocks forwarding", async () => {
    const fx = makeFixture();
    const providerId = fx.store.create({ name: "P", baseUrl: ALLOWED_URL, model: "m", apiKey: SYNTHETIC_KEY }).id;
    const grants = new GrantStore();
    let n = 0;
    const app = createProxy({ store: fx.store, grants, isLive: () => true, fetch: (async () => void n++) as never, policy: () => ({ ok: false, status: 403, code: "unsupported_format" }) });
    const b = grants.issue("r", "s", providerId, "m", Date.now() + 60000);
    expect(grants.lookup(b)?.purpose).toBe("run");
    const res = await request(app).post("/v1/chat/completions").set("authorization", "Bearer " + b).send({ model: "m" });
    expect([res.status, res.body, n]).toEqual([403, { error: "unsupported_format" }, 0]);
  });
});

describe("fix round 1", () => {
  const mkdb = () => {
    const db = openAchlDb(":memory:");
    db.prepare("INSERT INTO achl_route(scope,provider_id,route_revision,qualification) VALUES ('local','p',1,?)").run("live-qualified");
    return db;
  };
  it("judgeRoute no-fault with null cost is held, not promotable", () => {
    const r = judgeRoute({ profile, billedCostUsd: null });
    expect([r.status, r.disposition, r.reasonCodes]).toEqual(["blocked", "held", ["MISSING_OR_OVERLAPPING_USAGE"]]);
    expect(r.observedCounters.billedCostUsd).toBeNull();
    expect(judgeRoute({ profile }).disposition).toBe("held");
    expect(judgeRoute({ profile, billedCostUsd: 0.5 }).disposition).toBe("eligible");
  });
  it("eval/editor grants must carry achl binding", () => {
    const g = new GrantStore();
    expect(() => g.issue("r", "s", "p", "m", Date.now() + 1000, { purpose: "eval" })).toThrow();
    expect(() => g.issue("r", "s", "p", "m", Date.now() + 1000, { purpose: "editor" })).toThrow();
    expect(typeof g.issue("r", "s", "p", "m", Date.now() + 1000, { purpose: "eval", achl: { routeRevision: "1" } })).toBe("string");
    expect(typeof g.issue("r2", "s", "p", "m", Date.now() + 1000)).toBe("string");
  });
  it("enforce: unbound grant denied, achl grant always drift-checked", () => {
    const db = mkdb();
    expect(enforce(db, { providerId: "p", model: "m" } as never, { model: "m" })).toMatchObject({ ok: false, code: "route_not_bound" });
    expect(enforce(db, { providerId: "p", model: "m", achl: { routeRevision: "9" } } as never, { model: "m" })).toMatchObject({ ok: false, code: "route_drift" });
    expect(enforce(db, { providerId: "p", model: "m", achl: { routeRevision: "1" } } as never, { model: "m" })).toEqual({ ok: true });
  });
  it("enforce denies unqualified route states", () => {
    for (const q of ["failed", "blocked", null, "weird"]) {
      const db = mkdb();
      db.prepare("UPDATE achl_route SET qualification = ?").run(q);
      expect(enforce(db, { providerId: "p", model: "m", achl: { routeRevision: "1" } } as never, { model: "m" })).toMatchObject({ ok: false, code: "route_not_qualified" });
    }
    const db = mkdb();
    db.prepare("UPDATE achl_route SET qualification = 'mocked'").run();
    expect(enforce(db, { providerId: "p", model: "m", achl: { routeRevision: "1" } } as never, { model: "m" })).toEqual({ ok: true });
  });
  it("setRole rejects unknown provider", () => {
    const db = openAchlDb(":memory:");
    db.exec("CREATE TABLE providers (id TEXT PRIMARY KEY)");
    expect(() => setRole(db, "editor", "nope")).toThrowError(expect.objectContaining({ status: 404, code: "provider_not_found" }));
    expect(roleProvider(db, "editor")).toBeNull();
  });
  it("dispatched call with no usage evidence turns usage unknown", async () => {
    for (const mode of ["throw", "notok"]) {
      const fx = makeFixture();
      const providerId = fx.store.create({ name: "P", baseUrl: ALLOWED_URL, model: "m", apiKey: SYNTHETIC_KEY }).id;
      const grants = new GrantStore();
      const seen: boolean[] = [];
      grants.onUsage = (_g, u) => void seen.push(u.known);
      const fetchFn = (async () => {
        if (mode === "throw") throw new Error("abort");
        return new Response("no", { status: 500 });
      }) as typeof fetch;
      const app = createProxy({ store: fx.store, grants, isLive: () => true, fetch: fetchFn });
      const b = grants.issue("r", "s", providerId, "m", Date.now() + 60000);
      await request(app).post("/v1/chat/completions").set("authorization", "Bearer " + b).send({ model: "m" });
      expect(grants.usage("r")).toEqual({ input: 0, output: 0, known: false });
      expect(seen).toEqual([false]);
    }
  });
  it("production wiring: startServers enforces policy on achl grants, legacy untouched", async () => {
    for (const enabled of [true, false]) {
      const fx = makeFixture();
      const providerId = fx.store.create({ name: "P", baseUrl: ALLOWED_URL, model: "m", apiKey: SYNTHETIC_KEY }).id;
      const grants = new GrantStore();
      const running = startServers({ ...fx.settings, achlEnabled: enabled }, grants, () => true);
      try {
        await new Promise((r) => (running.servers[1].listening ? r(0) : running.servers[1].once("listening", () => r(0))));
        const port = (running.servers[1].address() as { port: number }).port;
        const post = (b: string) => fetch(`http://127.0.0.1:${port}/v1/chat/completions`, { method: "POST", headers: { authorization: "Bearer " + b, "content-type": "application/json" }, body: JSON.stringify({ model: "m" }) });
        const b = grants.issue("r", "s", providerId, "m", Date.now() + 60000, { purpose: "eval", achl: { routeRevision: "1" } });
        const res = await post(b);
        expect([res.status, ((await res.json()) as { error: string }).error]).toEqual([403, enabled ? "route_not_qualified" : "achl_disabled"]);
        const legacy = grants.issue("r2", "s", providerId, "m", Date.now() + 60000);
        expect((await post(legacy)).status).not.toBe(403);
      } finally {
        await running.close();
        fx.close();
      }
    }
  });
});

describe("B39 fault-path cost validation", () => {
  const profile = { profileId: "p" } as never;
  it.each([-1, NaN, Infinity])("billedCostUsd %s becomes null", (c) => {
    expect(judgeRoute({ profile, fault: "route_drift", billedCostUsd: c }).observedCounters.billedCostUsd).toBeNull();
  });
  it.each([-1, NaN, Infinity])("no-fault billedCostUsd %s is held", (c) => {
    expect(judgeRoute({ profile, billedCostUsd: c })).toMatchObject({ disposition: "held", reasonCodes: ["MISSING_OR_OVERLAPPING_USAGE"] });
  });
  it("keeps a valid cost", () => {
    expect(judgeRoute({ profile, fault: "route_drift", billedCostUsd: 0.5 }).observedCounters.billedCostUsd).toBe(0.5);
  });
});
