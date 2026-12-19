import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "../../app/config.js";
import { EventHub } from "../../app/events.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb } from "../../app/achl/db.js";
import { storeUpload } from "../../app/achl/files.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { setBudget, wireGrantUsage } from "../../app/achl/budget.js";
import { createInternalApi } from "../../app/achl/internal-api.js";
import { OneShot } from "../../app/achl/oneshot.js";
import { drain } from "../../app/achl/projector.js";
import { cellKey, seedBaselineReleases, seedCellIdentity } from "../../app/achl/releases.js";
import { loadTemplates } from "../../app/achl/suggest.js";
import { enforce } from "../../app/achl/retention.js";
import { findTriggers } from "../../app/achl/triggers.js";
import { ALLOWED_URL, SYNTHETIC_KEY } from "../fixtures.js";
import { END, FakeChecker, ScriptedBridge, checkerOut, cleanScan, fakeSandbox } from "./scripted-bridge.js";

// AC-06: user content never leaves the user's own transcript and file rows.
const MARK = "ZZ-PRIVATE-7781";
const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const TOKEN = "t".repeat(48);
const DAY = 86_400_000;
const PASS = { "prof.artifacts": "pass", "prof.totals": "pass" } as const;
const OFFICE_PASS = { "office.safety": "pass", "office.coverage": "pass" } as const;

let dir: string;
let db: DatabaseSync;
let store: ProviderStore;
const logs: string[] = [];
const restore: (() => void)[] = [];

function captureLogs(): void {
  for (const m of ["log", "info", "warn", "error", "debug"] as const) {
    const spy = vi.spyOn(console, m).mockImplementation((...a: unknown[]) => void logs.push(a.map(String).join(" ")));
    restore.push(() => spy.mockRestore());
  }
  for (const s of [process.stdout, process.stderr]) {
    const orig = s.write;
    s.write = ((chunk: unknown) => (logs.push(String(chunk)), true)) as typeof s.write;
    restore.push(() => void (s.write = orig));
  }
}

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "achl-privacy-"));
  logs.length = 0;
});
afterEach(() => {
  restore.splice(0).forEach((r) => r());
  db?.close();
  store?.close();
  rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

describe("AC-06 privacy: the marker stays in the user's own transcript and file rows", () => {
  it("is absent from every achl_* table except achl_file, the outbox, gaps, buckets, internal API replies and logs", async () => {
    const settings: Settings = {
      operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
      proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
      sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: TOKEN,
      thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
    };
    store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
    db = openAchlDb(settings.dbPath);
    seedAchl(db, SEED_ROOT);
    seedBaselineReleases(db, dir, { image: settings.achlImage, thresholdProfile: "local" });
    const provider = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY });
    db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(provider.id);
    const grants = new GrantStore();
    wireGrantUsage(db, grants);
    const bridges: ScriptedBridge[] = [];
    const checker = new FakeChecker([]);
    const outs = (checker as unknown as { outs: unknown[] }).outs;
    const oneshot = new OneShot({
      db, store, hub: new EventHub(store, 60_000), grants, sandbox: fakeSandbox(), checker, settings, retryMs: 5,
      bridgeFactory: () => bridges.shift() ?? new ScriptedBridge([]),
    });
    captureLogs();

    // 1. Scripted user runs carrying the marker in prompt, upload name, upload content, tool output and an error string.
    const toolOut = JSON.stringify({ type: "event", event: { type: "tool_execution_end", toolName: "bash", result: `${MARK} tool output` } });
    const file = storeUpload(db, dir, { name: `${MARK}-ledger.csv`, bytes: Buffer.from(`quarter,amount\n${MARK},1\n`), templateId: "jobbench_professional" });
    const run = async (): Promise<string> => {
      const id = store.reserveSession(provider.id, "Verified run: jobbench_professional");
      store.setAchlRun(id, id);
      await oneshot.startUserRun({ sessionId: id, templateId: "jobbench_professional", params: { task: `Summarise ${MARK}` }, fileIds: [file.id], providerId: provider.id, conversationId: "conv-1" });
      return id;
    };
    bridges.push(new ScriptedBridge([{ lines: [toolOut, END], files: { "report.md": `TOTAL: 1 ${MARK}\n` } }], { inputs: { [`in/${MARK}-ledger.csv`]: `quarter,amount\n${MARK},1\n` } }));
    outs.push(checkerOut(PASS, { scan: cleanScan(["report.md"]) }));
    const okRun = await run();
    bridges.push(new ScriptedBridge([{ lines: [toolOut, END], files: { "report.md": `TOTAL: 1 ${MARK}\n` } }]));
    outs.push(new Error(`checker exploded on ${MARK}`)); // the error string
    await run();

    // 2. Drain the projector, enforce retention, evaluate triggers.
    drain(db);
    enforce(db, Date.now());
    findTriggers(db, "local", Date.now());

    // 3. One scripted study through the internal API with a fake learner.
    const replies: unknown[] = [];
    const api = createInternalApi({ db, settings, oneshot });
    const auth = { Authorization: `Bearer ${TOKEN}` };
    const tpl = loadTemplates(db).find((t) => t.family === "workbuddy_office")!;
    const cell = cellKey(seedCellIdentity(tpl, { image: settings.achlImage }));
    const day = new Date(Date.now() - DAY).toISOString().slice(0, 10);
    const rel = (db.prepare("SELECT stable_digest FROM achl_deployment WHERE cell = ?").get(cell) as { stable_digest: string }).stable_digest;
    const ins = db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('local', ?, ?, 0, 'user', ?, ?, ?, ?)");
    ins.run(cell, rel, day, "NONE", "verified", 20);
    ins.run(cell, rel, day, "OFFICE_COVERAGE", "failed", 5);
    setBudget(db, "local", 5);
    const get = async (path: string) => (replies.push((await request(api).get(path).set(auth)).body), replies.at(-1) as never);
    const triggers = (await get("/internal/achl/triggers")) as { studyKey: string }[];
    const leased = await request(api).post("/internal/achl/studies").set(auth).send({ studyKey: triggers[0]!.studyKey });
    expect(leased.status).toBe(200);
    replies.push(leased.body);
    const study = leased.body as { studyId: string; devFixtureIds: string[]; parentRelease: { digest: string } };
    replies.push((await request(api).patch(`/internal/achl/studies/${study.studyId}`).set(auth).send({ status: "reproduced" })).body);
    bridges.push(new ScriptedBridge([{ lines: [END], files: { "report.md": "x\n" } }]));
    outs.push(checkerOut(OFFICE_PASS));
    const rolled = await request(api).post("/internal/achl/rollouts").set(auth).send({ studyId: study.studyId, fixtureId: study.devFixtureIds[0], releaseDigest: study.parentRelease.digest });
    expect(rolled.status).toBe(200);
    replies.push(rolled.body);
    await get("/internal/achl/fixtures?split=dev&family=workbuddy_office");
    drain(db);

    // 4. The marker is in the user's own rows (the check is not vacuous) and nowhere else.
    const dump = (table: string): string => JSON.stringify(db.prepare(`SELECT * FROM ${table}`).all());
    const tables = (db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'achl\\_%' ESCAPE '\\'").all() as { name: string }[]).map((t) => t.name);
    expect(tables).toEqual(expect.arrayContaining(["achl_outbox", "achl_gap", "achl_bucket", "achl_audit", "achl_receipt"]));
    expect((db.prepare("SELECT COUNT(*) AS n FROM achl_receipt WHERE run_id = ?").get(okRun) as { n: number }).n).toBe(1); // the runs really happened
    expect(dump("achl_file")).toContain(MARK);
    for (const t of tables.filter((n) => n !== "achl_file")) expect(dump(t), t).not.toContain(MARK);
    expect(JSON.stringify(replies)).not.toContain(MARK);
    expect(logs.join("\n")).not.toContain(MARK);
  });
});
