import { randomBytes } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createApp, startServers, type Settings } from "../../app/main.js";
import { EventHub } from "../../app/events.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { setBudget, setRoutePrice, wireGrantUsage } from "../../app/achl/budget.js";
import { createInternalApi } from "../../app/achl/internal-api.js";
import { acquire, cancelHolder, release } from "../../app/achl/learning-slot.js";
import { setRole } from "../../app/achl/model-roles.js";
import { OneShot } from "../../app/achl/oneshot.js";
import { casDeployment, cellKey, seedBaselineReleases, seedCellIdentity } from "../../app/achl/releases.js";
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
  seedBaselineReleases(db, dir, { image: settings.achlImage });
  db.prepare("UPDATE achl_deployment SET threshold_profile = 'local'").run();
  providerId = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY }).id;
  db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(providerId);
  const tpl = loadTemplates(db).find((t) => t.family === "workbuddy_office")!;
  cell = cellKey(seedCellIdentity(tpl, { image: settings.achlImage }));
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

async function evaluate(s: StudyReply, id = "eval-1", parentDigest = s.parentRelease.digest): Promise<string> {
  const r = await call("post", "/internal/achl/evaluations", {
    studyId: s.studyId, evaluationId: id, parentDigest, scoreStatus: "UNSUPPORTED_DOMAIN",
    verdicts: [{ fixtureId: s.holdoutFixtureIds[0], baseline: false, candidate: true }], costs: { usd: 0.01 },
  });
  expect([200, 409]).toContain(r.status); // 409: the same evaluation was already submitted
  return id;
}

async function candidate(s: StudyReply, items: Item[], extra: Record<string, unknown> = {}, evidence: object = ELIGIBLE) {
  const evaluationId = await evaluate(s);
  return call("post", "/internal/achl/candidates", { studyId: s.studyId, items, manifest: {}, evaluationId, evidence, suiteResults: SUITES, ...extra });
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
    expect((await p("reproduced")).status).toBe(200);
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
    const r = await candidate(s, items, { diff: [{ path: "scripts/run.sh", kind: "code" }] });
    expect(r.body).toMatchObject({ status: "rejected", riskClass: "R3" });
    expect(count("achl_release")).toBe(before); // never packaged
    // a learner report of code with no code item is enough
    const r2 = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items: unchanged(s), manifest: {}, diff: [{ path: "plugin/x.js", kind: "code" }], evaluationId: "eval-1", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(r2.body).toMatchObject({ status: "rejected", riskClass: "R3" });
    const r3 = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items: unchanged(s), manifest: {}, diff: [{ path: "notes.txt", kind: "unknown" }], evaluationId: "eval-1", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(r3.body).toMatchObject({ status: "held", riskClass: "UNKNOWN" });
  });

  it("stale parent → held", async () => {
    const s = await startStudy();
    await evaluate(s);
    casDeployment(db, cell, 1, { stableDigest: "f".repeat(64) }); // the cell moved on while the study ran
    const items = unchanged(s).map((i) => (i.kind === "skill" ? { id: "workbook-reconcile@1", kind: "skill", text: seedText("skill-reconcile.md") } : i));
    const r = await call("post", "/internal/achl/candidates", { studyId: s.studyId, items, manifest: {}, evaluationId: "eval-1", evidence: ELIGIBLE, suiteResults: SUITES });
    expect(r.body).toMatchObject({ status: "held" });
    expect(count("achl_audit", "reasons LIKE '%STALE_PARENT_RELEASE%'")).toBe(1);
  });

  it("holds without an evaluation for this study and rejects a failed gate", async () => {
    const s = await startStudy();
    const items = unchanged(s).map((i) => (i.kind === "skill" ? { id: "workbook-reconcile@1", kind: "skill", text: seedText("skill-reconcile.md") } : i));
    const body = { studyId: s.studyId, items, manifest: {}, evaluationId: "eval-missing", evidence: ELIGIBLE, suiteResults: SUITES };
    expect((await call("post", "/internal/achl/candidates", body)).body).toMatchObject({ status: "held" });
    expect(count("achl_audit", "reasons LIKE '%EVALUATION_MISSING%'")).toBe(1);
    await evaluate(s, "eval-2");
    const failed = await call("post", "/internal/achl/candidates", { ...body, evaluationId: "eval-2", suiteResults: { ...SUITES, L1: "FAIL" } });
    expect(failed.body).toMatchObject({ status: "held" }); // already a release (same digest): its first verdict stands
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
    const evaluationId = await evaluate(s, "eval-9");
    const post = (manifest: object) => call("post", "/internal/achl/candidates", { studyId: s.studyId, items: unchanged(s), manifest, evaluationId, evidence: ELIGIBLE, suiteResults: SUITES });
    for (const m of [{ riskClass: "R0" }, { limits: { turns: 999 } }, { family: "x" }, { active: ["Bash"] }]) expect((await post(m)).status).toBe(400);
    expect(count("achl_release")).toBe(before);
    // a tool the parent never had is an expansion: held, not eligible
    const wider = await post({ active: ["read", "write", "edit", "grep", "find", "ls", "update_plan"] });
    expect(wider.body).toMatchObject({ status: "held", riskClass: "UNKNOWN" });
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
