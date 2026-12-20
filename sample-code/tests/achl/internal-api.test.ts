import { randomBytes } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createApp, startServers, type Settings } from "../../app/main.js";
import { EventHub } from "../../app/events.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { setBudget, setRoutePrice, wireGrantUsage } from "../../app/achl/budget.js";
import { createInternalApi } from "../../app/achl/internal-api.js";
import { acquire, cancelHolder, release, SLOT_LEASE_MS } from "../../app/achl/learning-slot.js";
import { setRole } from "../../app/achl/model-roles.js";
import { OneShot } from "../../app/achl/oneshot.js";
import { casDeployment, cellKey, routeProfile, seedBaselineReleases, seedCellIdentity } from "../../app/achl/releases.js";
import { loadTemplates } from "../../app/achl/suggest.js";
import { readTar } from "../../app/achl/tarpack.js";
import { ALLOWED_URL, SYNTHETIC_KEY } from "../fixtures.js";
import { END, FakeChecker, ScriptedBridge, checkerOut, fakeSandbox, type FakeSandbox, type Turn } from "./scripted-bridge.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const TOKEN = "t".repeat(48);
const CODE = "OFFICE_COVERAGE";
const DAY = 86_400_000;
const PASS = { "office.safety": "pass", "office.coverage": "pass" } as const;
const turn = (files: Record<string, string>): Turn => ({ lines: [END], files });

interface Item {
  id: string;
  kind: string;
  text: string;
  sha256?: string;
}
interface StudyReply {
  studyId: string;
  family: string;
  profile: string;
  devFixtureIds: string[];
  holdoutFixtureIds: string[];
  parentRelease: { digest: string; items: Item[] };
  budgetUsd: number;
}

let dir: string;
let settings: Settings;
let store: ProviderStore;
let db: DatabaseSync;
let sandbox: FakeSandbox;
let grants: GrantStore;
let providerId: string;
let cell: string;
let bridges: ScriptedBridge[];
let checkers: FakeChecker;
let oneshot: OneShot;
let api: ReturnType<typeof createInternalApi>;
let seen: unknown[];

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "achl-internal-"));
  settings = {
    operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
    proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
    sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: TOKEN,
    thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
  };
  store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
  db = openAchlDb(settings.dbPath);
  seedAchl(db, SEED_ROOT);
  providerId = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY }).id;
  db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(providerId);
  seedBaselineReleases(db, dir, { image: settings.achlImage, thresholdProfile: "local" }); // every qualified route's cells
  const tpl = loadTemplates(db).find((t) => t.family === "workbuddy_office")!;
  cell = cellKey(seedCellIdentity(tpl, { image: settings.achlImage, profile: routeProfile(providerId, "m1", 1) }));
  sandbox = fakeSandbox();
  grants = new GrantStore();
  wireGrantUsage(db, grants);
  bridges = [];
  checkers = new FakeChecker([]);
  oneshot = new OneShot({
    db, store, hub: new EventHub(store, 60_000), grants, sandbox, checker: checkers, settings, retryMs: 5,
    bridgeFactory: () => bridges.shift() ?? new ScriptedBridge([]),
  });
  api = createInternalApi({ db, settings, oneshot });
  seen = [];
});
afterEach(() => {
  release(db, "x");
  db.close();
  store.close();
  rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

const auth = { Authorization: `Bearer ${TOKEN}` };
async function call(method: "get" | "post" | "patch", path: string, body?: unknown, headers: Record<string, string> = auth) {
  let r = request(api)[method](path).set(headers);
  if (body !== undefined) r = r.send(body as object);
  const res = await r;
  seen.push(res.body);
  return res;
}
const pushChecker = (o: ReturnType<typeof checkerOut>): void => void (checkers as unknown as { outs: unknown[] }).outs.push(o);
const count = (table: string, where = "1=1") => (db.prepare(`SELECT COUNT(*) AS n FROM ${table} WHERE ${where}`).get() as { n: number }).n;

function failures(): void {
  const day = new Date(Date.now() - DAY).toISOString().slice(0, 10);
  const rel = (db.prepare("SELECT stable_digest FROM achl_deployment WHERE cell = ?").get(cell) as { stable_digest: string }).stable_digest;
  const ins = db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('local', ?, ?, 0, 'user', ?, ?, ?, ?)");
  ins.run(cell, rel, day, "NONE", "verified", 20);
  ins.run(cell, rel, day, CODE, "failed", 5);
}

async function startStudy(): Promise<StudyReply> {
  failures();
  setBudget(db, "local", 5);
  const t = await call("get", "/internal/achl/triggers");
  expect(t.status).toBe(200);
  const key = (t.body as { studyKey: string }[])[0]!.studyKey;
  const s = await call("post", "/internal/achl/studies", { studyKey: key });
  expect(s.status).toBe(200);
  return s.body as StudyReply;
}

const textOf = (s: StudyReply, id: string): Item => s.parentRelease.items.find((i) => i.id === id)!;
const seedText = (file: string): string => readFileSync(join(SEED_ROOT, "catalog", "workbuddy_office", file), "utf8");
const ELIGIBLE = { decision: "eligible", policyValid: true, evidenceSource: "internal_only", reasonCodes: ["SCOPED_INTERNAL_ONLY_ELIGIBLE"] };
const SUITES = { L0: "PASS", L1: "PASS", L2: "PASS", L3: "UNSUPPORTED_DOMAIN" };

let bridgeTurn = 0;
// A BE-run parent rollout on a dev fixture tagged with the study code that returns the code (the reproduction evidence).
const parentFailure = async (s: StudyReply) => {
  const fid = s.devFixtureIds.find((id) => (JSON.parse((db.prepare("SELECT codes FROM achl_fixture WHERE id = ?").get(id) as { codes: string }).codes) as string[]).includes(CODE))!;
  bridges.push(new ScriptedBridge([turn({ "report.md": `r${bridgeTurn++}\n` })]));
  pushChecker(checkerOut({ "office.safety": "pass", "office.coverage": "fail" }));
  return call("post", "/internal/achl/rollouts", { studyId: s.studyId, fixtureId: fid, releaseDigest: s.parentRelease.digest });
};
const reproduce = async (s: StudyReply) => {
  if ((db.prepare("SELECT status FROM achl_study WHERE id = ?").get(s.studyId) as { status: string }).status === "leased") expect((await parentFailure(s)).status).toBe(200);
  return call("patch", `/internal/achl/studies/${s.studyId}`, { status: "reproduced" });
};
const rollout = async (s: StudyReply, fid: string, pkg: object) => {
  bridges.push(new ScriptedBridge([turn({ "report.md": `x${bridgeTurn++}\n` })]));
  pushChecker(checkerOut(PASS));
  return call("post", "/internal/achl/rollouts", { studyId: s.studyId, fixtureId: fid, ...pkg });
};
// Baseline and candidate on every holdout fixture, run by the BE. Returns the candidate package digest.
async function runHoldouts(s: StudyReply, items: Item[], extra: { lesson?: object; manifest?: object } = {}): Promise<string> {
  let digest = "";
  for (const fid of s.holdoutFixtureIds) {
    expect((await rollout(s, fid, { releaseDigest: s.parentRelease.digest })).status).toBe(200);
    const r = await rollout(s, fid, { packageDraft: { items, manifest: extra.manifest ?? {}, ...(extra.lesson ? { lesson: extra.lesson } : {}) } });
    expect(r.status).toBe(200);
    digest = r.body.packageDigest;
  }
  return digest;
}

async function evaluate(s: StudyReply, id: string, packageDigest: string, over: Record<string, unknown> = {}) {
  await reproduce(s);
  return call("post", "/internal/achl/evaluations", {
    studyId: s.studyId, evaluationId: id, packageDigest, parentDigest: s.parentRelease.digest, scoreStatus: "UNSUPPORTED_DOMAIN",
    verdicts: s.holdoutFixtureIds.map((fixtureId) => ({ fixtureId, baseline: true, candidate: true })), costs: { usd: 0 }, ...over,
  });
}

// Runs the holdouts, evaluates, then submits the candidate (rollouts:false submits without any BE-run evidence).
async function candidate(s: StudyReply, items: Item[], extra: Record<string, unknown> = {}, evidence: object = ELIGIBLE, o: { rollouts?: boolean; lesson?: object; manifest?: object } = {}) {
  await reproduce(s);
  let evaluationId = "eval-none";
  if (o.rollouts !== false) {
    const digest = await runHoldouts(s, items, o);
    evaluationId = "eval-1";
    expect([200, 409]).toContain((await evaluate(s, evaluationId, digest)).status);
  }
  return call("post", "/internal/achl/candidates", {
    studyId: s.studyId, items, manifest: o.manifest ?? {}, evaluationId, evidence, suiteResults: SUITES, ...(o.lesson ? { lesson: o.lesson } : {}), ...extra,
  });
}

const unchanged = (s: StudyReply): Item[] => s.parentRelease.items.map(({ id, kind, text, sha256 }) => ({ id, kind, text, sha256 }));

describe("internal API auth and audit", () => {
  it("rejects missing or wrong token", async () => {
    expect((await call("get", "/internal/achl/triggers", undefined, {})).status).toBe(401);
    expect((await call("get", "/internal/achl/triggers", undefined, { Authorization: `Bearer ${"x".repeat(48)}` })).status).toBe(401);
    expect((await call("get", "/internal/achl/triggers", undefined, { Authorization: "Bearer short" })).status).toBe(401); // length mismatch: no throw
    expect((await call("get", "/internal/achl/triggers", undefined, { Authorization: TOKEN })).status).toBe(401);
    expect((await call("post", "/internal/achl/studies", { studyKey: "k" }, { Authorization: "Bearer " })).status).toBe(401);
    expect((await call("get", "/internal/achl/triggers")).status).toBe(200);
    expect(count("achl_audit", "actor = 'learner' AND reasons = '[\"auth_failed\"]'")).toBe(5);
    expect(count("achl_audit", "actor = 'learner' AND reasons = '[\"triggers\"]'")).toBe(1);
  });

  it("audits every request with opaque ids only", async () => {
    const s = await startStudy();
    const rows = db.prepare("SELECT actor, reasons, digests FROM achl_audit WHERE reasons = '[\"study_create\"]'").all() as { actor: string; digests: string }[];
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({ actor: "learner", digests: JSON.stringify([s.studyId]) });
    expect(JSON.stringify(db.prepare("SELECT * FROM achl_audit").all())).not.toContain(cell);
  });

  it("limits the JSON body to 8 MB", async () => {
    const res = await request(api).post("/internal/achl/editor-sessions").set(auth).set("Content-Type", "application/json").send(JSON.stringify({ x: "a".repeat(9 * 1024 * 1024) }));
    expect(res.status).toBe(413);
    expect(res.body).toEqual({ error: "payload_too_large" });
  });
});

describe("triggers and studies", () => {
  it("leases a study with its fixtures, parent items and budget", async () => {
    const s = await startStudy();
    expect(s).toMatchObject({ family: "workbuddy_office", profile: "local", budgetUsd: 5 });
    expect(s.devFixtureIds.length).toBeGreaterThan(0);
    expect(s.holdoutFixtureIds.length).toBeGreaterThan(0);
    expect(s.parentRelease.items.map((i) => i.id).sort()).toEqual(["workbook-enumerate@1", "workbuddy_office-base@1"]);
    expect(textOf(s, "workbook-enumerate@1").text).toBe(seedText("skill-enumerate.md"));
    expect(count("achl_study", "status = 'leased'")).toBe(1);
  });

  it("leases the family's other approved skill (cheap arm) and the parent's tool lists, approved refs only", async () => {
    const s = (await startStudy()) as StudyReply & { alternateItems: Item[]; parentRelease: { tools: { active: string[]; deferred: string[] } } };
    expect(s.alternateItems.map((i) => i.id)).toEqual(["workbook-reconcile@1"]); // never the parent's own skill or the prompt
    expect(s.alternateItems[0]).toMatchObject({ kind: "skill", text: seedText("skill-reconcile.md") });
    expect(s.alternateItems[0]!.sha256).toMatch(/^[0-9a-f]{64}$/);
    expect(s.parentRelease.tools.active.length).toBeGreaterThan(0);
    expect(s.parentRelease.tools.deferred).toEqual([]);
  });

  it("never offers an alternate that is revoked, pending, or whose blob is missing or corrupt", async () => {
    failures();
    setBudget(db, "local", 5);
    const key = ((await call("get", "/internal/achl/triggers")).body as { studyKey: string }[])[0]!.studyKey;
    const offered = async (): Promise<string[]> => {
      db.prepare("UPDATE achl_study SET lease_expires_at = ? WHERE status NOT IN ('done', 'failed', 'unreproduced')").run(Date.now() - 1000); // lapse, then re-lease
      const r = await call("post", "/internal/achl/studies", { studyKey: key });
      expect(r.status).toBe(200);
      return (r.body as { alternateItems: Item[] }).alternateItems.map((i) => i.id);
    };
    const sha = (db.prepare("SELECT sha256 FROM achl_catalog_item WHERE item_ref = 'workbook-reconcile@1'").get() as { sha256: string }).sha256;
    const blob = join(dir, "catalog", sha);
    const good = readFileSync(blob);
    expect(await offered()).toEqual(["workbook-reconcile@1"]);
    writeFileSync(blob, "tampered");
    expect(await offered()).toEqual([]); // corrupt
    rmSync(blob);
    expect(await offered()).toEqual([]); // missing
    writeFileSync(blob, good);
    for (const status of ["revoked", "pending"]) {
      db.prepare("UPDATE achl_catalog_item SET status = ? WHERE item_ref = 'workbook-reconcile@1'").run(status);
      expect(await offered(), status).toEqual([]);
    }
  });

  it("refuses a second study (409) and an unbudgeted one (402)", async () => {
    failures();
    const key = ((await call("get", "/internal/achl/triggers")).body as { studyKey: string }[])[0]!.studyKey;
    expect((await call("post", "/internal/achl/studies", { studyKey: key })).status).toBe(402);
    setBudget(db, "local", 5);
    expect((await call("post", "/internal/achl/studies", { studyKey: key })).status).toBe(200);
    expect((await call("post", "/internal/achl/studies", { studyKey: key })).status).toBe(409);
    expect((await call("post", "/internal/achl/studies", { studyKey: "local:nope" })).status).toBe(409);
    expect(((await call("get", "/internal/achl/triggers")).body as unknown[]).length).toBe(0); // the live study hides its trigger
  });

  it("heartbeat extends the lease; a lapsed lease can be re-leased", async () => {
    const s = await startStudy();
    const expiry = () => (db.prepare("SELECT lease_expires_at AS e FROM achl_study WHERE id = ?").get(s.studyId) as { e: number }).e;
    db.prepare("UPDATE achl_study SET lease_expires_at = ? WHERE id = ?").run(Date.now() + 1000, s.studyId);
    expect((await call("patch", `/internal/achl/studies/${s.studyId}`, { heartbeat: true })).status).toBe(200);
    expect(expiry()).toBeGreaterThan(Date.now() + 60_000);
    // lapsed: visible again and leased again under the same study id
    db.prepare("UPDATE achl_study SET lease_expires_at = ? WHERE id = ?").run(Date.now() - 1000, s.studyId);
    const t = (await call("get", "/internal/achl/triggers")).body as { studyKey: string }[];
    expect(t).toHaveLength(1);
    const again = await call("post", "/internal/achl/studies", { studyKey: t[0]!.studyKey });
    expect(again.status).toBe(200);
    expect((again.body as StudyReply).studyId).toBe(s.studyId);
    expect(expiry()).toBeGreaterThan(Date.now());
    expect(count("achl_study")).toBe(1);
  });

  it("moves a study to its end states and then refuses more", async () => {
    const s = await startStudy();
    const p = (status: string) => call("patch", `/internal/achl/studies/${s.studyId}`, { status });
    expect((await p("bogus")).status).toBe(400);
    expect((await reproduce(s)).status).toBe(200);
    expect((await p("done")).status).toBe(200);
    expect((await p("done")).status).toBe(200); // idempotent
    expect((await p("failed")).status).toBe(409);
    expect((await call("patch", "/internal/achl/studies/missing", { status: "done" })).status).toBe(404);
  });
});

describe("fixtures", () => {
  it("holdout fixtures hide expected properties", async () => {
    const hold = (await call("get", "/internal/achl/fixtures?split=holdout&family=workbuddy_office")).body as Record<string, unknown>[];
    expect(hold.length).toBeGreaterThan(0);
    for (const f of hold) {
      expect(f.group).toEqual(expect.any(String));
      for (const k of ["checkTemplate", "requiredChecks", "reference", "prompt", "inputs", "wrongs"]) expect(f).not.toHaveProperty(k);
    }
    const dev = (await call("get", "/internal/achl/fixtures?split=dev&family=workbuddy_office")).body as Record<string, unknown>[];
    expect(dev.length).toBeGreaterThan(0);
    for (const f of dev) expect(f).toMatchObject({ split: "dev", prompt: expect.any(String), inputs: expect.any(Object), checkTemplate: expect.anything() });
    expect((await call("get", "/internal/achl/fixtures?split=all")).status).toBe(400);
  });
});

describe("rollouts and editor sessions", () => {
  it("runs a rollout on the learning slot with an eval grant and charges the study", async () => {
    const s = await startStudy();
    setRoutePrice(db, "local", providerId, 1, 2, 0);
    let grantSeen: { purpose: string; studyId?: string } | undefined;
    let slotHolder: string | null = null;
    sandbox.onProvision = (_id, files) => {
      const env = JSON.parse(String(files.find((f) => f.path === "/home/agent/.achl-secret/env.json")!.data)) as { ACHL_GRANT: string };
      const g = grants.lookup(env.ACHL_GRANT)!;
      grantSeen = g;
      slotHolder = (db.prepare("SELECT holder FROM learning_slot WHERE id = 1").get() as { holder: string | null }).holder;
      grants.record(g, { input: 1_000_000, output: 0, known: true }); // what the proxy reports for the run
    };
    bridges.push(new ScriptedBridge([turn({ "report.md": "x\n" })]));
    pushChecker(checkerOut(PASS));
    const res = await call("post", "/internal/achl/rollouts", { studyId: s.studyId, fixtureId: s.devFixtureIds[0], releaseDigest: s.parentRelease.digest });
    expect(res.status).toBe(200);
    expect(res.body).toMatchObject({ code: "OK", verdicts: expect.any(Array), deliverables: expect.any(Object) });
    expect(grantSeen).toMatchObject({ purpose: "eval", studyId: s.studyId });
    expect(slotHolder).toMatch(/^oneshot-/);
    expect((db.prepare("SELECT holder FROM learning_slot WHERE id = 1").get() as { holder: string | null }).holder).toBeNull();
    expect((db.prepare("SELECT spend_micro AS n FROM achl_study WHERE id = ?").get(s.studyId) as { n: number }).n).toBe(2_000_000);
  });

  it("runs a draft rollout whose manifest inherits the parent's tool lists", async () => {
    const s = await startStudy();
    bridges.push(new ScriptedBridge([turn({ "report.md": "x\n" })]));
    pushChecker(checkerOut(PASS));
    const items = unchanged(s).map((i) => (i.kind === "prompt" ? { ...i, id: "workbuddy_office-new-12345678", text: "A different prompt\n", sha256: undefined } : i));
    const res = await call("post", "/internal/achl/rollouts", { studyId: s.studyId, fixtureId: s.devFixtureIds[0], packageDraft: { items, manifest: {} } });
    expect(res.status).toBe(200);
    const asg = JSON.parse(String(sandbox.provisioned[0]!.files.find((f) => f.path === "/achl/assignment.json")!.data)) as { allowedTools: string[] };
    expect(asg.allowedTools).toEqual(["read", "write", "edit", "grep", "find", "ls"]); // absent lists = the parent's, not empty
  });

  it("refuses rollouts over budget (402), for another family's fixtures (404) and for a bad body (400)", async () => {
    const s = await startStudy();
    const body = { studyId: s.studyId, fixtureId: s.devFixtureIds[0], releaseDigest: s.parentRelease.digest };
    expect((await call("post", "/internal/achl/rollouts", { ...body, fixtureId: "jobbench_professional-1" })).status).toBe(404);
    expect((await call("post", "/internal/achl/rollouts", { ...body, releaseDigest: undefined })).status).toBe(400);
    expect((await call("post", "/internal/achl/rollouts", { ...body, cell: "general" })).status).toBe(400);
    db.prepare("INSERT INTO achl_charge(scope, study_id, kind, amount_micro, created_at) VALUES ('local', ?, 'solver', 5000000, 1)").run(s.studyId);
    expect((await call("post", "/internal/achl/rollouts", body)).status).toBe(402);
    expect(sandbox.created).toHaveLength(0);
  });

  it("editor session: 412 without an editor role, then returns the harness tree without its prefix", async () => {
    const s = await startStudy();
    const ctx = Buffer.from(
      (await import("./scripted-bridge.js")).bridgeTar({ "harness/systemprompt.md": "old\n", "notes.md": "n\n" }),
    ).toString("base64");
    const body = { studyId: s.studyId, mission: "improve the prompt", contextTarB64: ctx };
    const none = await call("post", "/internal/achl/editor-sessions", body);
    expect(none.status).toBe(412);
    expect(none.body).toEqual({ error: "editor_role_unset" });
    setRole(db, "editor", providerId);
    bridges.push(new ScriptedBridge([turn({ "harness/systemprompt.md": "edited\n", "scratch.txt": "s\n" })], { usage: { input: 10, output: 5 } }));
    const ok = await call("post", "/internal/achl/editor-sessions", body);
    expect(ok.status).toBe(200);
    expect([...readTar(Buffer.from(ok.body.treeTarB64, "base64")).keys()]).toEqual(["systemprompt.md"]);
    expect(bridges).toHaveLength(0);
    expect(sandbox.provisioned[0]!.files.some((f) => f.path === "/workspace/harness/systemprompt.md")).toBe(true);
    expect((await call("post", "/internal/achl/editor-sessions", { ...body, contextTarB64: "not base64!" })).status).toBe(400);
  });

  it("user run while editor session holds learning slot", async () => {
    const s = await startStudy();
    setRole(db, "editor", providerId);
    bridges.push(new ScriptedBridge([{ lines: [], hold: true }]));
    const ctx = (await import("./scripted-bridge.js")).bridgeTar({ "harness/systemprompt.md": "old\n" }).toString("base64");
    const editor = call("post", "/internal/achl/editor-sessions", { studyId: s.studyId, mission: "m", contextTarB64: ctx });
    for (let i = 0; i < 200 && sandbox.created.length === 0; i++) await new Promise((r) => setTimeout(r, 10));
    expect(sandbox.created).toHaveLength(1);
    expect((db.prepare("SELECT holder FROM learning_slot WHERE id = 1").get() as { holder: string | null }).holder).toMatch(/^oneshot-/);

    // a user run is accepted while the slot is held, and a second learning job cannot take it
    const started: unknown[] = [];
    const userApp = createApp(settings, store, { achl: { db, start: async (i) => void started.push(i) } });
    const run = await request(userApp)
      .post("/api/achl/runs")
      .set({ Authorization: `Bearer ${settings.operatorToken}` })
      .send({ conversationId: "conv-1", templateId: "workbuddy_office", providerId, params: { task: "t" }, fileIds: [] });
    expect(run.status).toBe(202);
    expect(started).toHaveLength(1);
    expect(acquire(db, "other", 60_000)).toBe(false);

    cancelHolder(db); // emergency switch: the editor run stops and the slot is free
    expect((await editor).status).toBe(502);
    expect(acquire(db, "other", 60_000)).toBe(true);
    release(db, "other");
  });

  it("learning slot: lease takeover, owner-only release, FIFO queue", async () => {
    expect(acquire(db, "a", 60_000)).toBe(true);
    expect(acquire(db, "b", 60_000)).toBe(false);
    release(db, "b"); // not the holder: no effect
    expect(acquire(db, "b", 60_000)).toBe(false);
    db.prepare("UPDATE learning_slot SET acquired_at = acquired_at - 120000").run();
    expect(acquire(db, "b", 60_000)).toBe(true); // a's lease lapsed
    release(db, "b");
    const { queue } = await import("../../app/achl/learning-slot.js");
    const order: number[] = [];
    await Promise.all([1, 2, 3].map((n) => queue(async () => { await new Promise((r) => setTimeout(r, 30 - n * 10)); order.push(n); }, db)));
    expect(order).toEqual([1, 2, 3]);
  });

  it("retries a failed cleanup of an eval run before moving on", async () => {
    const s = await startStudy();
    bridges.push(new ScriptedBridge([turn({ "report.md": "x\n" })]));
    pushChecker(checkerOut(PASS));
    const destroy = sandbox.destroy.bind(sandbox);
    let tries = 0;
    sandbox.destroy = async (id) => {
      if (++tries <= 2) throw new Error("unreachable"); // the sandbox service recovers on the third try
      return destroy(id);
    };
    const res = await call("post", "/internal/achl/rollouts", { studyId: s.studyId, fixtureId: s.devFixtureIds[0], releaseDigest: s.parentRelease.digest });
    expect(res.status).toBe(200);
    expect(tries).toBe(3);
    expect(sandbox.destroyed).toEqual(["sbx-1"]); // confirmed by a retry, not left behind
  });
});

describe("candidates", () => {
  it("candidate with novel text → R2 review", async () => {
    const s = await startStudy();
    const items = unchanged(s).map((i) => (i.kind === "skill" ? { id: "office-novel-1234abcd", kind: "skill", text: "Check every sheet.\n" } : i));
    const r = await candidate(s, items);
    expect(r.status).toBe(200);
    expect(r.body).toMatchObject({ status: "review", riskClass: "R2", digest: expect.stringMatching(/^[0-9a-f]{64}$/) });
    const row = db.prepare("SELECT status, risk_class, parent, cell, study_id, evaluation_id FROM achl_release WHERE digest = ?").get(r.body.digest) as Record<string, string>;
    expect(row).toMatchObject({ status: "review", risk_class: "R2", parent: s.parentRelease.digest, cell, study_id: s.studyId, evaluation_id: "eval-1" });
    expect(count("achl_suite_result", "suite = 'L3' AND status = 'UNSUPPORTED_DOMAIN'")).toBe(1);
    expect(count("achl_audit", "actor = 'learner' AND reasons LIKE '%SCOPED_INTERNAL_ONLY_ELIGIBLE%'")).toBe(1);
  });

  it("candidate switching approved skill → R1 eligible", async () => {
    const s = await startStudy();
    const items = unchanged(s).map((i) => (i.kind === "skill" ? { id: "workbook-reconcile@1", kind: "skill", text: seedText("skill-reconcile.md") } : i));
    const r = await candidate(s, items);
    expect(r.body).toMatchObject({ status: "candidate", riskClass: "R1" });
    expect((db.prepare("SELECT manifest FROM achl_release WHERE digest = ?").get(r.body.digest) as { manifest: string }).manifest).toContain('"skill":"workbook-reconcile@1"');
    // submitting the same candidate again is the same release
    const again = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items, manifest: {}, evaluationId: "eval-1", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(again.body).toMatchObject({ digest: r.body.digest, status: "candidate", riskClass: "R1" });
    expect(count("achl_release", "status = 'candidate'")).toBe(1);
  });

  it("candidate with scripts/ → rejected R3", async () => {
    const s = await startStudy();
    const items = [...unchanged(s), { id: "scripts/run.sh", kind: "code", text: "#!/bin/sh\necho hi\n" }];
    const before = count("achl_release");
    const r = await candidate(s, items, { diff: [{ path: "scripts/run.sh", kind: "code" }] }, ELIGIBLE, { rollouts: false });
    expect(r.body).toMatchObject({ status: "rejected", riskClass: "R3" });
    expect(count("achl_release")).toBe(before); // never packaged
    // a learner report of code with no code item is enough
    const r2 = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items: unchanged(s), manifest: {}, diff: [{ path: "plugin/x.js", kind: "code" }], evaluationId: "eval-none", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(r2.body).toMatchObject({ status: "rejected", riskClass: "R3" });
    const r3 = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items: unchanged(s), manifest: {}, diff: [{ path: "notes.txt", kind: "unknown" }], evaluationId: "eval-none", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(r3.body).toMatchObject({ status: "held", riskClass: "UNKNOWN" });
  });

  it("stale parent → held", async () => {
    const s = await startStudy();
    const items = unchanged(s).map((i) => (i.kind === "skill" ? { id: "workbook-reconcile@1", kind: "skill", text: seedText("skill-reconcile.md") } : i));
    await evaluate(s, "eval-1", await runHoldouts(s, items));
    casDeployment(db, cell, 1, { stableDigest: "f".repeat(64) }); // the cell moved on while the study ran
    const r = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items, manifest: {}, evaluationId: "eval-1", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(r.body).toMatchObject({ status: "held" });
    expect(count("achl_audit", "reasons LIKE '%STALE_PARENT_RELEASE%'")).toBe(1);
  });

  it("holds without an evaluation for this study and rejects a failed gate", async () => {
    const s = await startStudy();
    const items = unchanged(s).map((i) => (i.kind === "skill" ? { id: "workbook-reconcile@1", kind: "skill", text: seedText("skill-reconcile.md") } : i));
    await reproduce(s);
    const body = { studyId: s.studyId, items, manifest: {}, evaluationId: "eval-missing", evidence: ELIGIBLE, suiteResults: SUITES };
    expect((await call("post", "/internal/achl/candidates", body)).body).toMatchObject({ status: "held" });
    expect(count("achl_audit", "reasons LIKE '%EVALUATION_MISSING%'")).toBe(1);
    await evaluate(s, "eval-2", await runHoldouts(s, items));
    const failed = await call("post", "/internal/achl/candidates", { ...body, evaluationId: "eval-2", suiteResults: { ...SUITES, L1: "FAIL" } });
    expect(failed.body).toMatchObject({ status: "rejected" }); // B16: a held release takes the verdict of its new evidence
  });

  it("a failed gate rejects an otherwise eligible candidate", async () => {
    const s = await startStudy();
    const items = unchanged(s).map((i) => (i.kind === "skill" ? { id: "workbook-reconcile@1", kind: "skill", text: seedText("skill-reconcile.md") } : i));
    const r = await candidate(s, items, { suiteResults: { ...SUITES, L1: "FAIL" } });
    expect(r.body).toMatchObject({ status: "rejected", riskClass: "R1" });
  });

  it("never accepts a learner-chosen cell, risk class, parent or status", async () => {
    const s = await startStudy();
    const before = count("achl_release");
    for (const extra of [{ cell: "general" }, { riskClass: "R0" }, { parent: "x" }, { status: "stable" }]) {
      expect((await candidate(s, unchanged(s), extra)).status).toBe(400);
    }
    const evaluationId = "eval-9";
    await evaluate(s, evaluationId, await runHoldouts(s, unchanged(s)));
    const post = (manifest: object) => call("post", "/internal/achl/candidates", { studyId: s.studyId, items: unchanged(s), manifest, evaluationId, evidence: ELIGIBLE, suiteResults: SUITES });
    for (const m of [{ riskClass: "R0" }, { limits: { turns: 999 } }, { family: "x" }, { active: ["Bash"] }]) expect((await post(m)).status).toBe(400);
    expect(count("achl_release")).toBe(before);
    // a tool the parent never had is an expansion: held, not eligible
    const wider = await post({ active: ["read", "write", "edit", "grep", "find", "ls", "update_plan"] });
    expect(wider.body).toMatchObject({ status: "held", riskClass: "UNKNOWN" });
  });
});

describe("review round 1: evaluation binding, gates, atomic decisions", () => {
  const reconcile = (s: StudyReply): Item[] => unchanged(s).map((i) => (i.kind === "skill" ? { id: "workbook-reconcile@1", kind: "skill", text: seedText("skill-reconcile.md") } : i));
  const LESSON = { cue: "sheet totals", lesson: "Sum every sheet before reporting.", evidence: "dev-1 failed", confidence: "high" };
  const reasonsOf = (): string => (db.prepare("SELECT group_concat(reasons) AS r FROM achl_audit WHERE actor = 'learner'").get() as { r: string }).r;

  it("I-1: a candidate that cites another digest's evaluation is held", async () => {
    const s = await startStudy();
    const a = reconcile(s);
    const evalA = "eval-a";
    await evaluate(s, evalA, await runHoldouts(s, a));
    const b = unchanged(s).map((i) => (i.kind === "skill" ? { id: "office-novel-1234abcd", kind: "skill", text: "Check every sheet.\n" } : i));
    const r = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items: b, manifest: {}, evaluationId: evalA, evidence: ELIGIBLE, suiteResults: SUITES });
    expect(r.body).toMatchObject({ status: "held" });
    expect(reasonsOf()).toContain("EVALUATION_MISMATCH");
    expect(reasonsOf()).toContain("EVIDENCE_INCOMPLETE");
  });

  it("I-1: a digest never run on holdout by the BE cannot qualify", async () => {
    const s = await startStudy();
    await reproduce(s);
    const r = await call("post", "/internal/achl/evaluations", {
      studyId: s.studyId, evaluationId: "eval-x", packageDigest: "a".repeat(64), parentDigest: s.parentRelease.digest, scoreStatus: "UNSUPPORTED_DOMAIN",
      verdicts: s.holdoutFixtureIds.map((fixtureId) => ({ fixtureId, baseline: true, candidate: true })), costs: { usd: 0 },
    });
    expect(r.status).toBe(409);
    expect(count("achl_evaluation", "id = 'eval-x'")).toBe(0);
    const c = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items: reconcile(s), manifest: {}, evaluationId: "eval-x", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(c.body).toMatchObject({ status: "held" });
    expect(reasonsOf()).toContain("EVIDENCE_INCOMPLETE");
  });

  it("I-1: learner-forged verdicts, parent or costs never become evidence", async () => {
    const s = await startStudy();
    const items = reconcile(s);
    const digest = await runHoldouts(s, items);
    const forged = s.holdoutFixtureIds.map((fixtureId) => ({ fixtureId, baseline: false, candidate: true }));
    expect((await evaluate(s, "eval-f", digest, { verdicts: forged })).status).toBe(409);
    expect((await evaluate(s, "eval-f", digest, { parentDigest: "b".repeat(64) })).status).toBe(409);
    expect(count("achl_evaluation", "id = 'eval-f'")).toBe(0);
    expect((await evaluate(s, "eval-g", digest, { costs: { usd: 99 } })).status).toBe(200);
    const row = db.prepare("SELECT arm, cost_micro, accepted, pinned_identities, verdicts FROM achl_evaluation WHERE id = 'eval-g'").get() as Record<string, string | number>;
    expect(row).toMatchObject({ arm: "paired", cost_micro: 0, accepted: 1 });
    expect(JSON.parse(String(row.pinned_identities))).toMatchObject({ parentDigest: s.parentRelease.digest, packageDigest: digest });
    expect(JSON.parse(String(row.verdicts))).toEqual(s.holdoutFixtureIds.map((fixtureId) => ({ fixtureId, baseline: true, candidate: true })));
  });

  it("I-1: every BE-run rollout is recorded server-side with study, fixture, digest, code and charge", async () => {
    const s = await startStudy();
    setRoutePrice(db, "local", providerId, 1, 2, 0);
    sandbox.onProvision = (_id, files) => {
      const env = JSON.parse(String(files.find((f) => f.path === "/home/agent/.achl-secret/env.json")!.data)) as { ACHL_GRANT: string };
      grants.record(grants.lookup(env.ACHL_GRANT)!, { input: 100_000, output: 0, known: true });
    };
    const res = await rollout(s, s.holdoutFixtureIds[0]!, { releaseDigest: s.parentRelease.digest });
    expect(res.status).toBe(200);
    const row = db.prepare("SELECT study_id, arm, fixture_id, cost_micro, pinned_identities FROM achl_evaluation WHERE study_id = ?").get(s.studyId) as Record<string, string | number>;
    expect(row).toMatchObject({ study_id: s.studyId, arm: "parent", fixture_id: s.holdoutFixtureIds[0], cost_micro: Math.round(res.body.chargeUsd * 1_000_000) });
    expect(JSON.parse(String(row.pinned_identities))).toMatchObject({ packageDigest: s.parentRelease.digest, split: "holdout", code: "OK" });
  });

  it("I-1: a lesson-bearing package is what runs on holdout and what becomes the candidate", async () => {
    const s = await startStudy();
    const items = unchanged(s);
    const r = await candidate(s, items, {}, ELIGIBLE, { lesson: LESSON });
    expect(r.status).toBe(200);
    const ran = (db.prepare("SELECT pinned_identities FROM achl_evaluation WHERE arm LIKE 'cand:%' LIMIT 1").get() as { pinned_identities: string }).pinned_identities;
    expect(JSON.parse(ran).packageDigest).toBe(r.body.digest);
    expect((db.prepare("SELECT item_ids FROM achl_release WHERE digest = ?").get(r.body.digest) as { item_ids: string }).item_ids).toContain("lesson-");
    expect(r.body.status).not.toBe("held");
    // the same items without the lesson are a different package: they cannot ride on the lesson's evaluation
    const plain = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items, manifest: {}, evaluationId: "eval-1", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(plain.body).toMatchObject({ status: "held" });
    expect(plain.body.digest).not.toBe(r.body.digest);
  });

  it("I-2: every one of L0, L1 and L2 must be PASS", async () => {
    const s = await startStudy();
    const items = reconcile(s);
    expect((await candidate(s, items, { suiteResults: {} })).body).toMatchObject({ status: "held" });
    expect(reasonsOf()).toContain("EVIDENCE_INCOMPLETE");
    const s2 = { ...SUITES } as Record<string, string>;
    delete s2.L2;
    expect(count("achl_release", "status = 'candidate'")).toBe(0);
    // another package, so the first hold does not decide: L2 missing, then L1 blocked
    const other = unchanged(s).map((i) => (i.kind === "skill" ? { id: "office-novel-1234abcd", kind: "skill", text: "Check every sheet.\n" } : i));
    const digest = await runHoldouts(s, other);
    await evaluate(s, "eval-2", digest);
    for (const suites of [s2, { ...SUITES, L1: "BLOCKED_INFRA" }]) {
      const r = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items: other, manifest: {}, evaluationId: "eval-2", evidence: ELIGIBLE, suiteResults: suites });
      expect(r.body.status).not.toBe("candidate");
    }
    expect(count("achl_release", "status = 'candidate'")).toBe(0);
  });

  it("I-3: the release and its decision commit together; every decision is audited with the profile", async () => {
    const s = await startStudy();
    const r = await candidate(s, reconcile(s));
    expect(r.body).toMatchObject({ status: "candidate", riskClass: "R1" });
    const rows = db.prepare("SELECT policy, reasons, digests FROM achl_audit WHERE reasons LIKE '%DECISION_%'").all() as { policy: string; reasons: string; digests: string }[];
    expect(rows).toHaveLength(1);
    expect(rows[0]!.policy).toBe("local");
    expect(JSON.parse(rows[0]!.reasons)).toEqual(expect.arrayContaining(["DECISION_ELIGIBLE", "RISK_R1", "SCOPED_INTERNAL_ONLY_ELIGIBLE"]));
    expect(rows[0]!.digests).toContain(r.body.digest);
    // a review, a hold and a reject are recorded the same way
    const novel = unchanged(s).map((i) => (i.kind === "skill" ? { id: "office-novel-1234abcd", kind: "skill", text: "Check every sheet.\n" } : i));
    await candidate(s, novel, {}, ELIGIBLE, { rollouts: false });
    expect(count("achl_audit", "reasons LIKE '%DECISION_HOLD%'")).toBe(1);
    expect(count("achl_audit", "reasons LIKE '%DECISION_REJECT%'")).toBe(0);
  });

  it("I-3: a failure while recording the decision leaves no canary-ready release", async () => {
    const s = await startStudy();
    const items = reconcile(s);
    const digest = await runHoldouts(s, items);
    await evaluate(s, "eval-1", digest);
    db.exec("CREATE TRIGGER boom BEFORE INSERT ON achl_audit WHEN NEW.reasons LIKE '%DECISION_%' BEGIN SELECT RAISE(ABORT, 'boom'); END;");
    const before = count("achl_release");
    const r = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items, manifest: {}, evaluationId: "eval-1", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(r.status).toBeGreaterThanOrEqual(400);
    expect(count("achl_release")).toBe(before);
    expect(count("achl_release", "status = 'candidate' AND study_id IS NOT NULL")).toBe(0);
    db.exec("DROP TRIGGER boom");
  });

  it("I-4: boot never rewrites an existing deployment's threshold profile", async () => {
    casDeployment(db, cell, 1, { thresholdProfile: "production" });
    const on = startServers({ ...settings }, new GrantStore(), undefined, { sandbox: fakeSandbox() });
    await on.close();
    expect((db.prepare("SELECT threshold_profile AS p FROM achl_deployment WHERE cell = ?").get(cell) as { p: string }).p).toBe("production");
    // a new deployment row is seeded from the settings
    const fresh = openAchlDb(join(dir, "fresh.sqlite"));
    seedAchl(fresh, SEED_ROOT);
    seedBaselineReleases(fresh, join(dir, "fresh-data"), { image: settings.achlImage, thresholdProfile: "local", profile: routeProfile(providerId, "m1", 1) });
    expect((fresh.prepare("SELECT threshold_profile AS p FROM achl_deployment WHERE cell = ?").get(cell) as { p: string }).p).toBe("local");
    fresh.close();
  });

  it("I-5: the solver is the cell's pinned profile; several qualified providers are fine, an un-qualified or revised route pins nothing", async () => {
    const s = await startStudy();
    const other = store.create({ name: "q", baseUrl: ALLOWED_URL, model: "m2", apiKey: SYNTHETIC_KEY }).id;
    db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(other);
    expect((await rollout(s, s.devFixtureIds[0]!, { releaseDigest: s.parentRelease.digest })).status).toBe(200); // a second solver does not unpin this cell
    db.prepare("UPDATE achl_route SET qualification = 'unqualified' WHERE provider_id = ?").run(providerId);
    const gone = await rollout(s, s.devFixtureIds[0]!, { releaseDigest: s.parentRelease.digest });
    expect(gone.status).toBe(412);
    expect(gone.body).toEqual({ error: "solver_unpinned" });
    db.prepare("UPDATE achl_route SET qualification = 'live-qualified' WHERE provider_id = ?").run(providerId);
    db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 2, '[]', 0, 'local', 1, 'live-qualified')").run(providerId);
    expect((await rollout(s, s.devFixtureIds[0]!, { releaseDigest: s.parentRelease.digest })).status).toBe(412); // revised route: the cell's profile is the old revision
  });

  it("B: the budget is re-checked inside the slot, so a request queued behind the one that spent it never runs", async () => {
    const s = await startStudy();
    bridges.push(new ScriptedBridge([{ lines: [], hold: true }]));
    bridges.push(new ScriptedBridge([turn({ "report.md": "x\n" })]));
    pushChecker(checkerOut(PASS));
    const body = { studyId: s.studyId, fixtureId: s.devFixtureIds[0], releaseDigest: s.parentRelease.digest };
    const first = call("post", "/internal/achl/rollouts", body);
    for (let i = 0; i < 200 && sandbox.created.length === 0; i++) await new Promise((r) => setTimeout(r, 10));
    const second = call("post", "/internal/achl/rollouts", body); // passes the request-time check: nothing is spent yet
    await new Promise((r) => setTimeout(r, 50));
    db.prepare("INSERT INTO achl_charge(scope, study_id, kind, amount_micro, created_at) VALUES ('local', ?, 'solver', 5000000, 1)").run(s.studyId); // the first run spends it all
    cancelHolder(db);
    const out = await Promise.all([first, second]);
    expect(out[1].status).toBe(402);
    expect(sandbox.created).toHaveLength(1);
  });

  it("B: at most two requests per study wait for the slot (429 study_queue_full)", async () => {
    const s = await startStudy();
    bridges.push(new ScriptedBridge([{ lines: [], hold: true }]));
    bridges.push(new ScriptedBridge([turn({ "report.md": "x\n" })]));
    pushChecker(checkerOut(PASS));
    const body = { studyId: s.studyId, fixtureId: s.devFixtureIds[0], releaseDigest: s.parentRelease.digest };
    const first = call("post", "/internal/achl/rollouts", body);
    for (let i = 0; i < 200 && sandbox.created.length === 0; i++) await new Promise((r) => setTimeout(r, 10));
    const second = call("post", "/internal/achl/rollouts", body);
    const inflight = api.locals.achlInflight as Map<string, number>;
    await vi.waitFor(() => expect(inflight.get(s.studyId)).toBe(2), { timeout: 4000 });
    const third = await call("post", "/internal/achl/rollouts", body);
    expect(third.status).toBe(429);
    expect(third.body).toEqual({ error: "study_queue_full" });
    cancelHolder(db);
    await Promise.all([first, second]);
  });

  it("M-3: evaluations and candidates need a reproduced study", async () => {
    const s = await startStudy(); // leased
    const ev = await call("post", "/internal/achl/evaluations", { studyId: s.studyId, evaluationId: "e1", packageDigest: "a".repeat(64), parentDigest: s.parentRelease.digest, scoreStatus: "UNSUPPORTED_DOMAIN", verdicts: [], costs: { usd: 0 } });
    expect(ev.status).toBe(409);
    const c = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items: reconcile(s), manifest: {}, evaluationId: "e1", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(c.status).toBe(409);
    expect(count("achl_release", "study_id IS NOT NULL")).toBe(0);
  });

  it("M-4: reason codes and score status must come from the fixed sets", async () => {
    const s = await startStudy();
    const items = reconcile(s);
    const digest = await runHoldouts(s, items);
    expect((await evaluate(s, "eval-s", digest, { scoreStatus: "free text here" })).status).toBe(400);
    expect((await evaluate(s, "eval-s", digest, { scoreStatus: "SOMETHING_NEW" })).status).toBe(400);
    await evaluate(s, "eval-1", digest);
    const post = (reasonCodes: string[]) =>
      call("post", "/internal/achl/candidates", { studyId: s.studyId, items, manifest: {}, evaluationId: "eval-1", evidence: { ...ELIGIBLE, reasonCodes }, suiteResults: SUITES });
    expect((await post(["MADE_UP_BY_LEARNER"])).status).toBe(400);
    expect((await post(["EXTERNAL_BLOCKED_THING"])).status).toBe(200); // EXTERNAL_<status> is a fixed family
    expect(reasonsOf()).not.toContain("MADE_UP_BY_LEARNER");
  });

  it("M-5: a general-cell trigger is never studied", async () => {
    failures();
    setBudget(db, "local", 5);
    const digest = (db.prepare("SELECT stable_digest AS d FROM achl_deployment WHERE cell = ?").get(cell) as { d: string }).d;
    const day = new Date(Date.now() - DAY).toISOString().slice(0, 10);
    const ins = db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('local', 'general', ?, 0, 'user', ?, ?, ?, ?)");
    ins.run(digest, day, "NONE", "verified", 20);
    ins.run(digest, day, CODE, "failed", 5);
    for (const t of (await call("get", "/internal/achl/triggers")).body as { studyKey: string }[]) {
      const r = await call("post", "/internal/achl/studies", { studyKey: t.studyKey });
      if (r.status !== 200) expect(r.body.error).not.toBe("parent_not_live");
    }
    expect(count("achl_study", "cell = 'general'")).toBe(0);
  });

  it("M-7: a learning slot held by a dead process is cleared at startup", async () => {
    expect(acquire(db, "dead-process", SLOT_LEASE_MS)).toBe(true);
    const on = startServers({ ...settings }, new GrantStore(), undefined, { sandbox: fakeSandbox() });
    await on.close();
    expect((db.prepare("SELECT holder FROM learning_slot WHERE id = 1").get() as { holder: string | null }).holder).toBeNull();
  });

  it("M-13: holdout rollouts return only code, verdicts, numeric metrics and charge; dev rollouts are unchanged", async () => {
    const s = await startStudy();
    const hold = await rollout(s, s.holdoutFixtureIds[0]!, { releaseDigest: s.parentRelease.digest });
    expect(hold.status).toBe(200);
    expect(Object.keys(hold.body).sort()).toEqual(["chargeUsd", "code", "metrics", "packageDigest", "verdicts"]);
    expect(hold.body.verdicts).toEqual(expect.any(Array));
    const dev = await rollout(s, s.devFixtureIds[0]!, { releaseDigest: s.parentRelease.digest });
    expect(dev.body).toHaveProperty("deliverables");
    expect(dev.body).toHaveProperty("trajectory");
  });
});

describe("no leakage", () => {
  it("no response contains scope or runId", async () => {
    const s = await startStudy();
    setRole(db, "editor", providerId);
    await call("get", "/internal/achl/fixtures?split=dev&family=workbuddy_office");
    await call("get", "/internal/achl/fixtures?split=holdout&family=workbuddy_office");
    bridges.push(new ScriptedBridge([turn({ "report.md": "x\n" })]));
    pushChecker(checkerOut(PASS));
    await call("post", "/internal/achl/rollouts", { studyId: s.studyId, fixtureId: s.devFixtureIds[0], releaseDigest: s.parentRelease.digest });
    bridges.push(new ScriptedBridge([turn({ "harness/systemprompt.md": "e\n" })]));
    const ctx = (await import("./scripted-bridge.js")).bridgeTar({ "harness/systemprompt.md": "old\n" }).toString("base64");
    await call("post", "/internal/achl/editor-sessions", { studyId: s.studyId, mission: "m", contextTarB64: ctx });
    await call("post", "/internal/achl/rollouts", { studyId: "nope", fixtureId: "x", releaseDigest: "y" });
    await candidate(s, unchanged(s).map((i) => (i.kind === "skill" ? { id: "workbook-reconcile@1", kind: "skill", text: seedText("skill-reconcile.md") } : i)));
    await call("patch", `/internal/achl/studies/${s.studyId}`, { status: "done" });
    expect(seen.length).toBeGreaterThan(8);

    const keys = new Set<string>();
    const strings: string[] = [];
    const walk = (v: unknown): void => {
      if (typeof v === "string") strings.push(v);
      else if (Array.isArray(v)) v.forEach(walk);
      else if (v && typeof v === "object") for (const [k, x] of Object.entries(v)) (keys.add(k), walk(x));
    };
    seen.forEach(walk);
    for (const k of keys) expect(k).not.toMatch(/^(scope|runId|run_id|receipt|receipts|userId|cell|conversationId|sessionId|sandboxId)$/i);
    const blob = strings.join("\n");
    expect(blob).not.toContain(cell);
    expect(blob).not.toMatch(/\b(fx|ed)-[0-9a-f]{8}-/); // run ids
    expect(blob).not.toMatch(/sbx-\d/);
    expect(blob).not.toContain(settings.dataDir);
  });
});

describe("listener", () => {
  it("listener is loopback only", async () => {
    const on = startServers({ ...settings, learnerPort: 0 }, new GrantStore(), undefined, { sandbox: fakeSandbox() });
    try {
      await Promise.all(on.servers.map((sv) => (sv.listening ? undefined : new Promise((r) => sv.once("listening", r)))));
      expect(on.servers).toHaveLength(3);
      const addr = on.servers[2]!.address() as AddressInfo;
      expect(addr.address).toBe("127.0.0.1");
      const hit = await request(`http://127.0.0.1:${addr.port}`).get("/internal/achl/triggers");
      expect(hit.status).toBe(401);
    } finally {
      await on.close();
    }
    for (const off of [{ learnerToken: null }, { achlEnabled: false }]) {
      const s = { ...settings, ...off, dbPath: join(dir, "off.sqlite") } as Settings;
      const r = startServers(s, new GrantStore(), undefined, { sandbox: fakeSandbox() });
      try {
        expect(r.servers).toHaveLength(2);
      } finally {
        await r.close();
      }
    }
  });
});

describe("OW2 integrity: reproduction evidence and holdout aggregation", () => {
  const reconcile = (s: StudyReply): Item[] => unchanged(s).map((i) => (i.kind === "skill" ? { id: "workbook-reconcile@1", kind: "skill", text: seedText("skill-reconcile.md") } : i));
  it("4a: the learner cannot claim reproduced without a BE-recorded parent failure carrying the study code", async () => {
    const s = await startStudy();
    const p = () => call("patch", `/internal/achl/studies/${s.studyId}`, { status: "reproduced" });
    expect((await p()).body).toEqual({ error: "reproduction_unverified" });
    // a parent rollout that passed (code OK) is not a reproduction either
    expect((await rollout(s, s.devFixtureIds[0]!, { releaseDigest: s.parentRelease.digest })).status).toBe(200);
    expect((await p()).status).toBe(409);
    expect((await parentFailure(s)).status).toBe(200);
    expect((await p()).status).toBe(200);
  });

  describe("4a negatives (M-4)", () => {
    const tagged = (s: StudyReply) => s.devFixtureIds.find((id) => (JSON.parse((db.prepare("SELECT codes FROM achl_fixture WHERE id = ?").get(id) as { codes: string }).codes) as string[]).includes(CODE))!;
    const failRun = async (s: StudyReply, fid: string, pkg: object, checks: Record<string, string>) => {
      bridges.push(new ScriptedBridge([turn({ "report.md": `r${bridgeTurn++}\n` })]));
      pushChecker(checkerOut(checks as never));
      return call("post", "/internal/achl/rollouts", { studyId: s.studyId, fixtureId: fid, ...pkg });
    };
    const refused = async (s: StudyReply) => {
      const r = await call("patch", `/internal/achl/studies/${s.studyId}`, { status: "reproduced" });
      expect(r.status).toBe(409);
      expect(r.body).toEqual({ error: "reproduction_unverified" });
    };
    it("a candidate-arm failure that returns the study code is not a reproduction", async () => {
      const s = await startStudy();
      expect((await failRun(s, tagged(s), { packageDraft: { items: reconcile(s), manifest: {} } }, { "office.safety": "pass", "office.coverage": "fail" })).status).toBe(200);
      await refused(s);
    });
    it("a parent failure on a fixture not tagged with the code is not a reproduction", async () => {
      const s = await startStudy();
      const fid = tagged(s);
      const row = db.prepare("SELECT body FROM achl_fixture WHERE id = ?").get(fid) as { body: string };
      db.prepare("UPDATE achl_fixture SET codes = '[]', body = ? WHERE id = ?").run(JSON.stringify({ ...JSON.parse(row.body), codes: [] }), fid);
      expect((await failRun(s, fid, { releaseDigest: s.parentRelease.digest }, { "office.safety": "pass", "office.coverage": "fail" })).status).toBe(200);
      await refused(s);
    });
    it("a parent failure returning a different code is not a reproduction", async () => {
      const s = await startStudy();
      expect((await failRun(s, tagged(s), { releaseDigest: s.parentRelease.digest }, { "office.safety": "fail", "office.coverage": "pass" })).status).toBe(200);
      await refused(s);
    });
  });

  it("4b: a candidate failure in any attempt is a regression; eligible is refused with server_regression", async () => {
    const s = await startStudy();
    const items = reconcile(s);
    await reproduce(s);
    const fid = s.holdoutFixtureIds[0]!;
    const digest = await runHoldouts(s, items);
    // a second, failing candidate attempt on the same fixture: the latest attempt fails, an earlier one passed
    bridges.push(new ScriptedBridge([turn({ "report.md": "again\n" })]));
    pushChecker(checkerOut({ "office.safety": "pass", "office.coverage": "fail" }));
    expect((await call("post", "/internal/achl/rollouts", { studyId: s.studyId, fixtureId: fid, packageDraft: { items, manifest: {} } })).status).toBe(200);
    const ev = await call("post", "/internal/achl/evaluations", {
      studyId: s.studyId, evaluationId: "eval-r", packageDigest: digest, parentDigest: s.parentRelease.digest, scoreStatus: "UNSUPPORTED_DOMAIN",
      verdicts: s.holdoutFixtureIds.map((fixtureId) => ({ fixtureId, baseline: true, candidate: fixtureId !== fid })), costs: { usd: 0 },
    });
    expect(ev.status).toBe(200);
    const r = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items, manifest: {}, evaluationId: "eval-r", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(r.status).toBe(409);
    expect(r.body).toEqual({ error: "server_regression" });
  });

  it("4b: an earlier failing attempt cannot be hidden by a later passing one", async () => {
    const s = await startStudy();
    const items = reconcile(s);
    await reproduce(s);
    const fid = s.holdoutFixtureIds[0]!;
    expect((await rollout(s, fid, { releaseDigest: s.parentRelease.digest })).status).toBe(200);
    bridges.push(new ScriptedBridge([turn({ "report.md": "f\n" })]));
    pushChecker(checkerOut({ "office.safety": "pass", "office.coverage": "fail" }));
    const first = await call("post", "/internal/achl/rollouts", { studyId: s.studyId, fixtureId: fid, packageDraft: { items, manifest: {} } });
    const digest = first.body.packageDigest as string;
    expect((await rollout(s, fid, { packageDraft: { items, manifest: {} } })).status).toBe(200); // later attempt passes
    for (const other of s.holdoutFixtureIds.filter((f) => f !== fid)) {
      await rollout(s, other, { releaseDigest: s.parentRelease.digest });
      await rollout(s, other, { packageDraft: { items, manifest: {} } });
    }
    const ev = await call("post", "/internal/achl/evaluations", {
      studyId: s.studyId, evaluationId: "eval-h", packageDigest: digest, parentDigest: s.parentRelease.digest, scoreStatus: "UNSUPPORTED_DOMAIN",
      verdicts: s.holdoutFixtureIds.map((fixtureId) => ({ fixtureId, baseline: true, candidate: fixtureId !== fid })), costs: { usd: 0 },
    });
    expect(ev.status).toBe(200);
  });

  it("M-3: a candidate attempt that ended in an infrastructure error is not a quality failure", async () => {
    const s = await startStudy();
    const items = reconcile(s);
    await reproduce(s);
    const digest = await runHoldouts(s, items);
    const fid = s.holdoutFixtureIds[0]!;
    db.prepare(
      "INSERT INTO achl_evaluation(scope, id, study_id, arm, fixture_id, seed, attempt, pinned_identities, verdicts, cost_micro, score_status, accepted) VALUES ('local', 'ro-infra', ?, ?, ?, 0, 99, ?, '[]', 0, NULL, 0)",
    ).run(s.studyId, `cand:${digest}`, fid, JSON.stringify({ code: "CAPACITY" }));
    const ev = await call("post", "/internal/achl/evaluations", {
      studyId: s.studyId, evaluationId: "eval-m3", packageDigest: digest, parentDigest: s.parentRelease.digest, scoreStatus: "UNSUPPORTED_DOMAIN",
      verdicts: s.holdoutFixtureIds.map((fixtureId) => ({ fixtureId, baseline: true, candidate: true })), costs: { usd: 0 },
    });
    expect(ev.status).toBe(200);
  });

  it("M-1: a rollout refused during shutdown is a transient 503, not run_failed", async () => {
    const s = await startStudy();
    await oneshot.shutdown(50);
    const r = await call("post", "/internal/achl/rollouts", { studyId: s.studyId, fixtureId: s.devFixtureIds[0]!, releaseDigest: s.parentRelease.digest });
    expect(r.status).toBe(503);
    expect(r.body).toEqual({ error: "shutting_down" });
  });
});

describe("WP-2 defects", () => {
  const patch = (s: StudyReply, b: object) => call("patch", `/internal/achl/studies/${s.studyId}`, b);
  const expiry = (s: StudyReply) => (db.prepare("SELECT lease_expires_at AS e FROM achl_study WHERE id = ?").get(s.studyId) as { e: number }).e;

  it("B13: a lapsed study is not re-leased while its cell is in canary", async () => {
    const s = await startStudy();
    db.prepare("UPDATE achl_study SET lease_expires_at = ? WHERE id = ?").run(Date.now() - 1000, s.studyId);
    const key = ((await call("get", "/internal/achl/triggers")).body as { studyKey: string }[])[0]!.studyKey;
    db.prepare("UPDATE achl_deployment SET candidate_digest = stable_digest WHERE cell = ?").run(cell);
    const r = await call("post", "/internal/achl/studies", { studyKey: key });
    expect(r.status).toBe(409);
    expect(r.body).toEqual({ error: "CELL_IN_CANARY" });
  });

  it("B14: a heartbeat flag on a same-status PATCH still extends the lease", async () => {
    const s = await startStudy();
    expect((await reproduce(s)).status).toBe(200);
    db.prepare("UPDATE achl_study SET lease_expires_at = ? WHERE id = ?").run(Date.now() + 1000, s.studyId);
    expect((await patch(s, { status: "reproduced", heartbeat: true })).status).toBe(200);
    expect(expiry(s)).toBeGreaterThan(Date.now() + 60_000);
  });

  it("B15: unknown paths, oversized and malformed bodies are audited", async () => {
    const n = () => count("achl_audit", "actor = 'learner'");
    const before = n();
    expect((await call("get", "/internal/achl/nope")).status).toBe(404);
    expect(n()).toBe(before + 1);
    const bad = await request(api).post("/internal/achl/studies").set(auth).set("Content-Type", "application/json").send("{nope");
    expect(bad.status).toBe(400);
    expect(n()).toBe(before + 2);
    const big = await request(api).post("/internal/achl/studies").set(auth).set("Content-Type", "application/json").send(JSON.stringify({ x: "y".repeat(9 * 1024 * 1024) }));
    expect(big.status).toBe(413);
    expect(n()).toBe(before + 3);
    expect(count("achl_audit", "reasons IN ('[\"not_found\"]', '[\"invalid_json\"]', '[\"payload_too_large\"]')")).toBe(3);
  });

  it("B16: a held release never goes back to candidate: re-posting the same digest is refused, state and audit unchanged", async () => {
    const s = await startStudy();
    const items = unchanged(s).map((i) => (i.kind === "skill" ? { id: "workbook-reconcile@1", kind: "skill", text: seedText("skill-reconcile.md") } : i));
    await reproduce(s);
    const body = { studyId: s.studyId, items, manifest: {}, evaluationId: "eval-missing", evidence: ELIGIBLE, suiteResults: SUITES };
    const first = await call("post", "/internal/achl/candidates", body);
    expect(first.body).toMatchObject({ status: "held" });
    await evaluate(s, "eval-2", await runHoldouts(s, items));
    const decisionRows = () => count("achl_audit", "reasons LIKE '%DECISION_%' OR reasons LIKE '%STATUS_%'");
    const auditBefore = decisionRows();
    const again = await call("post", "/internal/achl/candidates", { ...body, evaluationId: "eval-2" });
    expect(again.status).toBe(409);
    expect(again.body).toEqual({ error: "release_held" });
    expect((db.prepare("SELECT status FROM achl_release WHERE digest = ?").get(first.body.digest) as { status: string }).status).toBe("held");
    expect(decisionRows()).toBe(auditBefore); // the refused request leaves no decision or transition row
  });
});
