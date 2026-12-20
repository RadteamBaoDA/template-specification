import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createApp, type Settings } from "../../app/main.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { charge } from "../../app/achl/budget.js";
import { cellKey, qualifiedRoutes, routeProfile, seedBaselineReleases, seedCellIdentity } from "../../app/achl/releases.js";
import { loadTemplates } from "../../app/achl/suggest.js";
import { achlPolicy } from "../../app/achl/routes-policy.js";
import { ALLOWED_URL, SYNTHETIC_KEY } from "../fixtures.js";

// Admin router: qualify/price/reconcile, revoke, resume, admin audit and the emergency write lock.
const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const TOKEN = randomBytes(24).toString("hex");
const AUTH = { Authorization: `Bearer ${TOKEN}` };
let dir: string;
let store: ProviderStore;
let db: DatabaseSync;
let app: ReturnType<typeof createApp>;
let providerId: string;
let cell: string;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "achl-final-"));
  const settings: Settings = {
    operatorToken: TOKEN, masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
    proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
    sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: null,
    thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
  };
  store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
  db = openAchlDb(settings.dbPath);
  seedAchl(db, SEED_ROOT);
  providerId = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY }).id;
  const profile = routeProfile(providerId, "m1", 1);
  seedBaselineReleases(db, dir, { image: settings.achlImage, thresholdProfile: "local", profile });
  const tpl = loadTemplates(db).find((t) => t.family === "workbuddy_office")!;
  cell = cellKey(seedCellIdentity(tpl, { image: settings.achlImage, profile }));
  app = createApp(settings, store, { staticDir: false, achl: { db, start: async () => undefined } });
});
afterEach(() => {
  store.close();
  db.close();
  rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

const put = (path: string, body: unknown, role?: string) => {
  const r = request(app).put(`/api/achl/admin${path}`).set(AUTH);
  return (role ? r.set("x-achl-role", role) : r).send(body as object);
};
const post = (path: string, body: unknown, role?: string) => {
  const r = request(app).post(`/api/achl/admin${path}`).set(AUTH);
  return (role ? r.set("x-achl-role", role) : r).send(body as object);
};

describe("A-I3 / B-I4: qualify, price and reconcile without SQL", () => {
  it("PUT /routes qualifies and prices; a viewer is refused; a qualified route needs prices", async () => {
    expect((await put(`/routes/${providerId}`, { qualified: true, inputUsdPerMtok: 1, outputUsdPerMtok: 2 }, "viewer")).status).toBe(403);
    expect((await put(`/routes/${providerId}`, { qualified: true })).status).toBe(422);
    expect((await put("/routes/nope", { qualified: true, inputUsdPerMtok: 1, outputUsdPerMtok: 2 })).status).toBe(404);
    const ok = await put(`/routes/${providerId}`, { qualified: true, inputUsdPerMtok: 1, outputUsdPerMtok: 2 });
    expect(ok.status).toBe(200);
    const list = await request(app).get("/api/achl/admin/routes").set(AUTH);
    expect(list.body).toEqual([{ providerId, routeRevision: 1, qualification: "live-qualified", capabilities: [], localOnly: false, region: "local", inputUsdPerMtok: 1, outputUsdPerMtok: 2, contextWindow: null, maxOutputTokens: null }]);
    const grant = { providerId, model: "m1", achl: { routeRevision: "1" } } as never;
    expect(achlPolicy(db)(grant, { model: "m1" })).toEqual({ ok: true });
    await put(`/routes/${providerId}`, { qualified: false });
    expect(achlPolicy(db)(grant, { model: "m1" })).toMatchObject({ ok: false, code: "route_not_qualified" });
  });

  it("per-route contextWindow / maxOutputTokens: stored, merged, validated; a change opens a new revision; null clears", async () => {
    const route = async () => ((await request(app).get("/api/achl/admin/routes").set(AUTH)).body as Record<string, unknown>[])[0];
    const base = { qualified: true, inputUsdPerMtok: 1, outputUsdPerMtok: 2 };
    for (const bad of [{ contextWindow: 0 }, { contextWindow: -5 }, { contextWindow: 1.5 }, { contextWindow: "big" }, { maxOutputTokens: 0 }, { maxOutputTokens: 200_000 }, { contextWindow: 4096, maxOutputTokens: 4096 }, { contextWindow: 4096, maxOutputTokens: 8000 }]) {
      expect((await put(`/routes/${providerId}`, { ...base, ...bad })).status, JSON.stringify(bad)).toBe(422);
    }
    expect(db.prepare("SELECT COUNT(*) AS n FROM achl_route WHERE provider_id = ?").get(providerId)).toEqual({ n: 0 }); // nothing written by the refused calls
    expect((await put(`/routes/${providerId}`, { ...base, contextWindow: 32_768, maxOutputTokens: 2048 })).body).toMatchObject({ routeRevision: 1 });
    expect(await route()).toMatchObject({ contextWindow: 32_768, maxOutputTokens: 2048 });
    expect((await put(`/routes/${providerId}`, { qualified: true })).body).toMatchObject({ routeRevision: 1 }); // omitted: merged
    expect((await put(`/routes/${providerId}`, { qualified: true, contextWindow: 65_536 })).body).toMatchObject({ routeRevision: 2 });
    expect(await route()).toMatchObject({ routeRevision: 2, contextWindow: 65_536, maxOutputTokens: 2048 });
    expect((await put(`/routes/${providerId}`, { qualified: true, maxOutputTokens: 65_536 })).status).toBe(422); // must stay below the stored window
    expect((await put(`/routes/${providerId}`, { qualified: true, contextWindow: null, maxOutputTokens: null })).body).toMatchObject({ routeRevision: 3 });
    expect(await route()).toMatchObject({ contextWindow: null, maxOutputTokens: null });
  });

  it("N-5: omitted fields merge, term changes open a new revision, a qualification toggle edits in place, several providers qualify, bad input is 422", async () => {
    const rows = () => db.prepare("SELECT route_revision AS r, qualification AS q FROM achl_route WHERE provider_id = ? ORDER BY r").all(providerId);
    const first = await put(`/routes/${providerId}`, { qualified: true, inputUsdPerMtok: 1, outputUsdPerMtok: 2, capabilities: ["json_object"], region: "eu", localOnly: true });
    expect(first.body).toMatchObject({ routeRevision: 1, profile: `${providerId}/m1@1` });
    const toggle = await put(`/routes/${providerId}`, { qualified: false });
    expect(toggle.body).toMatchObject({ routeRevision: 1 }); // toggle: in place, nothing else reset
    const list = (await request(app).get("/api/achl/admin/routes").set(AUTH)).body as Record<string, unknown>[];
    expect(list[0]).toMatchObject({ capabilities: ["json_object"], region: "eu", localOnly: true, inputUsdPerMtok: 1, outputUsdPerMtok: 2, qualification: "unqualified" });
    const price = await put(`/routes/${providerId}`, { qualified: true, inputUsdPerMtok: 3 }); // price change: new revision, other fields merged
    expect(price.body).toMatchObject({ routeRevision: 2, profile: `${providerId}/m1@2` });
    expect(((await request(app).get("/api/achl/admin/routes").set(AUTH)).body as Record<string, unknown>[])[0]).toMatchObject({ routeRevision: 2, capabilities: ["json_object"], region: "eu", localOnly: true, inputUsdPerMtok: 3, outputUsdPerMtok: 2 });
    expect(rows()).toEqual([{ r: 1, q: "unqualified" }, { r: 2, q: "live-qualified" }]);
    const cells = (profile: string) => (db.prepare("SELECT COUNT(*) AS n FROM achl_meta WHERE key LIKE 'cell:%' AND value LIKE ?").get(`%"profile":"${profile}"%`) as { n: number }).n;
    expect(cells(`${providerId}/m1@2`)).toBeGreaterThan(0); // the new profile has its own cells
    const other = store.create({ name: "q", baseUrl: ALLOWED_URL, model: "m2", apiKey: SYNTHETIC_KEY }).id;
    expect((await put(`/routes/${other}`, { qualified: true, inputUsdPerMtok: 1, outputUsdPerMtok: 1 })).status).toBe(200); // a second solver is allowed
    expect(cells(`${other}/m2@1`)).toBeGreaterThan(0);
    expect((await put(`/routes/${providerId}`, { qualified: false, inputUsdPerMtok: -1 })).status).toBe(422); // invalid price, even unqualified
    expect((await put(`/routes/${providerId}`, { qualified: false, capabilities: Array.from({ length: 33 }, () => "x") })).status).toBe(422);
  });

  it("I-2: a provider model edit after qualification un-qualifies the profile until the next PUT opens a new revision", async () => {
    await put(`/routes/${providerId}`, { qualified: true, inputUsdPerMtok: 1, outputUsdPerMtok: 2 });
    expect(qualifiedRoutes(db).map((r) => r.profile)).toEqual([`${providerId}/m1@1`]);
    db.prepare("UPDATE providers SET model = 'm9' WHERE id = ?").run(providerId);
    expect(qualifiedRoutes(db)).toEqual([]); // the attested model no longer matches
    const again = await put(`/routes/${providerId}`, { qualified: true });
    expect(again.body).toMatchObject({ routeRevision: 2, profile: `${providerId}/m9@2` });
    expect(qualifiedRoutes(db).map((r) => r.profile)).toEqual([`${providerId}/m9@2`]);
  });

  it("a priced route lets a study charge; an unknown charge is listed and POST /studies/:id/reconcile clears it", async () => {
    db.prepare("INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status) VALUES ('local', 'st1', ?, '', 'OFFICE_COVERAGE', '2026-12-19', 1, 'leased')").run(cell);
    expect((await put("/budget", { limitUsd: 5 })).status).toBe(200);
    charge(db, "st1", "solver", null);
    const before = await request(app).get("/api/achl/admin/budget").set(AUTH);
    expect(before.body).toEqual({ limitUsd: 5, spentUsd: 0, unreconciled: [{ studyId: "st1", n: 1 }] });
    expect((await post("/studies/st1/reconcile", { usd: 0.5 }, "viewer")).status).toBe(403);
    expect((await post("/studies/missing/reconcile", { usd: 0.5 })).status).toBe(404);
    expect((await post("/studies/st1/reconcile", { usd: -1 })).status).toBe(422);
    const r = await post("/studies/st1/reconcile", { usd: 0.5 });
    expect(r.body).toEqual({ id: "st1", reconciled: 1 });
    const after = await request(app).get("/api/achl/admin/budget").set(AUTH);
    expect(after.body).toEqual({ limitUsd: 5, spentUsd: 0.5, unreconciled: [] });
  });
});

describe("A-M2 / A-M3: revoke an item, resume a paused canary", () => {
  it("POST /items/:id/revoke suspends the release and reverts the stable pointer", async () => {
    const dep = () => db.prepare("SELECT stable_digest FROM achl_deployment WHERE scope = 'local' AND cell = ?").get(cell) as { stable_digest: string | null };
    expect(dep().stable_digest).not.toBeNull();
    const item = (db.prepare("SELECT item_ids FROM achl_release WHERE digest = ?").get(dep().stable_digest) as { item_ids: string }).item_ids;
    const id = (JSON.parse(item) as string[])[0]!;
    expect((await post(`/items/${id}/revoke`, {}, "operator")).status).toBe(403);
    expect((await post("/items/nope/revoke", {})).status).toBe(404);
    expect((await post(`/items/${id}/revoke`, {})).status).toBe(200);
    expect(dep().stable_digest).toBeNull();
  });

  it("POST /cells/:cell/resume restarts a paused canary and refuses a running one", async () => {
    const rev = () => (db.prepare("SELECT revision FROM achl_deployment WHERE scope = 'local' AND cell = ?").get(cell) as { revision: number }).revision;
    expect((await post(`/cells/${cell}/resume`, { expectedRevision: rev() })).status).toBe(409); // no candidate
    const cand = (db.prepare("SELECT digest FROM achl_release WHERE cell = ? LIMIT 1").get(cell) as { digest: string }).digest;
    db.prepare("UPDATE achl_deployment SET candidate_digest = ?, percent = 0 WHERE scope = 'local' AND cell = ?").run(cand, cell);
    const r = await post(`/cells/${cell}/resume`, { expectedRevision: rev() });
    expect(r.status).toBe(200);
    expect(r.body).toMatchObject({ percent: 5 });
    expect((await post(`/cells/${cell}/resume`, { expectedRevision: rev() })).body).toEqual({ error: "not_paused" });
  });
});

describe("OW2: admin audit, reconcile bound and emergency write lock (N-6, N-7, O-2)", () => {
  const audits = (reason: string) => db.prepare("SELECT actor, digests FROM achl_audit WHERE reasons = ?").all(JSON.stringify([reason])) as { actor: string; digests: string }[];
  it("N-6: an item revocation leaves an admin audit row naming the item", async () => {
    const stable = (db.prepare("SELECT stable_digest FROM achl_deployment WHERE scope = 'local' AND cell = ?").get(cell) as { stable_digest: string }).stable_digest;
    const id = (JSON.parse((db.prepare("SELECT item_ids FROM achl_release WHERE digest = ?").get(stable) as { item_ids: string }).item_ids) as string[])[0]!;
    expect((await post(`/items/${id}/revoke`, {})).status).toBe(200);
    expect(audits("ITEM_REVOKED")).toContainEqual({ actor: "admin", digests: JSON.stringify([id]) });
  });

  it("N-7: reconcile caps usd and audits in the same transaction as the write", async () => {
    db.prepare("INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status) VALUES ('local', 'st1', ?, '', 'OFFICE_COVERAGE', '2026-12-19', 1, 'leased')").run(cell);
    charge(db, "st1", "solver", null);
    expect((await post("/studies/st1/reconcile", { usd: 10_001 })).status).toBe(422);
    expect(audits("CHARGE_RECONCILED")).toHaveLength(0);
    expect((await post("/studies/st1/reconcile", { usd: 10_000 })).status).toBe(200);
    expect(audits("CHARGE_RECONCILED")).toEqual([{ actor: "admin", digests: JSON.stringify(["st1"]) }]);
    expect((await post("/studies/missing/reconcile", { usd: 1 })).status).toBe(404);
    expect(audits("CHARGE_RECONCILED")).toHaveLength(1);
  });

  it("O-2: under the emergency switch admin writes answer 423 except re-enable, rollback and revoke", async () => {
    expect((await post("/emergency", { enabled: false })).status).toBe(200);
    expect((await put("/budget", { limitUsd: 5 })).status).toBe(423);
    expect((await put(`/routes/${providerId}`, { qualified: false })).status).toBe(423);
    expect((await post(`/cells/${cell}/pause`, { expectedRevision: 0 })).status).toBe(423);
    expect((await post("/studies/x/reconcile", { usd: 1 })).status).toBe(423);
    expect((await request(app).get("/api/achl/admin/audit").set(AUTH)).status).toBe(200);
    expect((await post(`/cells/${cell}/rollback`, { expectedRevision: 0 })).status).not.toBe(423);
    expect((await post("/items/nope/revoke", {})).status).toBe(404);
    expect((await post("/emergency", { enabled: true })).status).toBe(200);
    expect((await put("/budget", { limitUsd: 5 })).status).toBe(200);
  });
});
