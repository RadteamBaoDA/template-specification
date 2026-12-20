import { randomBytes } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "../../app/config.js";
import { EventHub } from "../../app/events.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb } from "../../app/achl/db.js";
import { getFile, storeUpload } from "../../app/achl/files.js";
import { recordFeedback } from "../../app/achl/feedback.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { setBudget, wireGrantUsage } from "../../app/achl/budget.js";
import { createInternalApi } from "../../app/achl/internal-api.js";
import { OneShot } from "../../app/achl/oneshot.js";
import { drain } from "../../app/achl/projector.js";
import { cellKey, routeProfile, seedBaselineReleases, seedCellIdentity } from "../../app/achl/releases.js";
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
    const provider = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY });
    db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(provider.id);
    seedBaselineReleases(db, dir, { image: settings.achlImage, thresholdProfile: "local" });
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

    // 1. Scripted user runs on the STUDIED cell (workbuddy_office), carrying the marker in prompt, upload name, upload content,
    //    tool output, output content and an error string.
    const tpl = loadTemplates(db).find((t) => t.family === "workbuddy_office")!;
    const cell = cellKey(seedCellIdentity(tpl, { image: settings.achlImage, profile: routeProfile(provider.id, "m1", 1) }));
    const toolOut = JSON.stringify({ type: "event", event: { type: "tool_execution_end", toolName: "bash", result: `${MARK} tool output` } });
    const upBytes = Buffer.from(`quarter,amount\n${MARK},1\n`);
    const file = storeUpload(db, dir, { name: `${MARK}-ledger.csv`, bytes: upBytes, templateId: "workbuddy_office" });
    const outText = `{"note":"${MARK}"}\n`;
    const run = async (): Promise<string> => {
      const id = store.reserveSession(provider.id, "Verified run: workbuddy_office");
      store.setAchlRun(id, id);
      await oneshot.startUserRun({ sessionId: id, templateId: "workbuddy_office", params: { task: `Summarise ${MARK}` }, fileIds: [file.id], providerId: provider.id, conversationId: "conv-1" });
      return id;
    };
    const scripted = (): ScriptedBridge => new ScriptedBridge([{ lines: [toolOut, END], files: { "workbook.json": outText } }], { inputs: { [`in/${MARK}-ledger.csv`]: upBytes.toString() } });
    bridges.push(scripted());
    outs.push(checkerOut(OFFICE_PASS, { scan: cleanScan(["workbook.json"]) }));
    const okRun = await run();
    bridges.push(scripted());
    outs.push(new Error(`checker exploded on ${MARK}`)); // the error string
    await run();
    bridges.push(scripted());
    outs.push(checkerOut(OFFICE_PASS, { scan: cleanScan(["workbook.json"]) }));
    const gapRun = await run();
    const assigned = (id: string) => db.prepare("SELECT cell, release_digest FROM achl_assignment WHERE run_id = ?").get(id) as { cell: string; release_digest: string };
    expect(assigned(okRun).cell).toBe(cell); // the marker runs sit on the studied cell
    const rel = assigned(okRun).release_digest;

    // 2. Feedback on the marker run; one forced gap (an unprojected row whose raw projection expires); projector; trigger volume on the SAME cell.
    recordFeedback(db, okRun, "down", "wrong_result");
    const old = Date.now() - 8 * DAY;
    db.prepare("UPDATE achl_outbox SET processed_at = NULL, created_at = ? WHERE receipt_run_id = ?").run(old, gapRun);
    db.prepare("UPDATE achl_receipt SET created_at = ? WHERE run_id = ?").run(old, gapRun);
    enforce(db, Date.now());
    drain(db);
    const day = new Date(Date.now() - DAY).toISOString().slice(0, 10);
    const ins = db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('local', ?, ?, 0, 'user', ?, ?, ?, ?)");
    ins.run(cell, rel, day, "NONE", "verified", 20);
    ins.run(cell, rel, day, "OFFICE_COVERAGE", "failed", 5);
    findTriggers(db, "local", Date.now());

    // 3. One scripted study through the internal API with a fake learner.
    const replies: unknown[] = [];
    const api = createInternalApi({ db, settings, oneshot });
    const auth = { Authorization: `Bearer ${TOKEN}` };
    setBudget(db, "local", 5);
    const get = async (path: string) => (replies.push((await request(api).get(path).set(auth)).body), replies.at(-1) as never);
    const triggers = (await get("/internal/achl/triggers")) as { studyKey: string }[];
    expect(triggers.length).toBeGreaterThan(0);
    const leased = await request(api).post("/internal/achl/studies").set(auth).send({ studyKey: triggers[0]!.studyKey });
    expect(leased.status).toBe(200);
    replies.push(leased.body);
    const study = leased.body as { studyId: string; devFixtureIds: string[]; parentRelease: { digest: string } };
    replies.push((await request(api).patch(`/internal/achl/studies/${study.studyId}`).set(auth).send({ status: "reproduced" })).body);
    bridges.push(new ScriptedBridge([{ lines: [END], files: { "workbook.json": "{}\n" } }]));
    outs.push(checkerOut(OFFICE_PASS));
    const rolled = await request(api).post("/internal/achl/rollouts").set(auth).send({ studyId: study.studyId, fixtureId: study.devFixtureIds[0], releaseDigest: study.parentRelease.digest });
    expect(rolled.status).toBe(200);
    replies.push(rolled.body);
    await get("/internal/achl/fixtures?split=dev&family=workbuddy_office");
    drain(db);

    // 4. The marker is in the user's own rows and nowhere else; each surface scanned is provably non-empty.
    const dump = (table: string): string => JSON.stringify(db.prepare(`SELECT * FROM ${table}`).all());
    const n = (table: string): number => (db.prepare(`SELECT COUNT(*) AS n FROM ${table}`).get() as { n: number }).n;
    const tables = (db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'achl\\_%' ESCAPE '\\'").all() as { name: string }[]).map((t) => t.name);
    expect(tables).toEqual(expect.arrayContaining(["achl_outbox", "achl_gap", "achl_bucket", "achl_audit", "achl_receipt", "achl_feedback_daily"]));
    for (const t of ["achl_outbox", "achl_bucket", "achl_feedback_daily", "achl_feedback", "achl_gap", "achl_receipt"]) expect(n(t), `${t} is empty: the scan would be vacuous`).toBeGreaterThan(0);
    expect(n("achl_bucket")).toBeGreaterThan(2); // hand-inserted rows are 2: the projector added the marker runs' own
    expect((db.prepare("SELECT COUNT(*) AS n FROM achl_receipt WHERE run_id = ?").get(okRun) as { n: number }).n).toBe(1); // the runs really happened
    expect(dump("achl_file")).toContain(MARK);

    // content hashes of the uploaded and the produced bytes
    const outFile = db.prepare("SELECT sha256 FROM achl_file WHERE role = 'output' AND run_id = ?").get(okRun) as { sha256: string } | undefined;
    expect(outFile, "the output file row exists").toBeDefined();
    const hashes = [getFile(db, file.id)!.sha256, outFile!.sha256];
    expect(hashes.every((h) => /^[0-9a-f]{64}$/.test(h))).toBe(true);

    const everywhere = (needle: string, label: string): void => {
      for (const t of tables.filter((x) => x !== "achl_file")) expect(dump(t), `${label} in ${t}`).not.toContain(needle);
      expect(JSON.stringify(replies), `${label} in replies`).not.toContain(needle);
      expect(logs.join("\n"), `${label} in logs`).not.toContain(needle);
    };
    everywhere(MARK, "marker");
    for (const h of hashes) everywhere(h, "content hash");

    // caches: nothing under dataDir outside files/ (the sqlite files aside) carries the marker or a hash, by content or by name
    const walk = (d: string): string[] => readdirSync(d).flatMap((f) => (statSync(join(d, f)).isDirectory() ? walk(join(d, f)) : [join(d, f)]));
    const outside = walk(dir).filter((f) => !relative(dir, f).startsWith("files") && !/\.sqlite/.test(f));
    expect(outside.length, "dataDir has non-file content to scan (catalog, packages)").toBeGreaterThan(0);
    for (const f of outside) {
      const text = readFileSync(f).toString("latin1") + f;
      for (const needle of [MARK, ...hashes]) expect(text, `${needle} in ${relative(dir, f)}`).not.toContain(needle);
    }
    expect(existsSync(join(dir, "files"))).toBe(true);
  });
});
