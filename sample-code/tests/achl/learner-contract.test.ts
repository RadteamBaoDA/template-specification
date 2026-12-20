// Real BE <-> learner contract: a real createInternalApi (real SQLite) on a real port, one real Python learner cycle
// (worker.run_cycle) against it. Only the sandbox/bridge/checker are scripted; there is no model. Skips when python or
// harness2 is missing (ACHL_HARNESS2, default: the pinned clone next to this repo).
import { spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import type { Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { delimiter, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { Settings } from "../../app/main.js";
import { EventHub } from "../../app/events.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { setBudget, wireGrantUsage } from "../../app/achl/budget.js";
import { createInternalApi } from "../../app/achl/internal-api.js";
import { OneShot } from "../../app/achl/oneshot.js";
import { cellKey, routeProfile, seedBaselineReleases, seedCellIdentity } from "../../app/achl/releases.js";
import { loadTemplates } from "../../app/achl/suggest.js";
import { ALLOWED_URL, SYNTHETIC_KEY } from "../fixtures.js";
import { END, ScriptedBridge, checkerOut, fakeSandbox } from "./scripted-bridge.js";
import type { CheckerSandbox } from "../../app/achl/checker.js";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const HARNESS2 = process.env.ACHL_HARNESS2 ?? "D:/Project/AIProject/template-specification/harness2";
const PYTHON = process.env.PYTHON ?? "python";
const pyOk = spawnSync(PYTHON, ["--version"]).status === 0;
const skip = !pyOk ? "python not available" : !existsSync(HARNESS2) ? `harness2 not found at ${HARNESS2}` : "";
if (skip) console.warn(`learner-contract skipped: ${skip}`);

const CODE = "OFFICE_COVERAGE";
const DAY = 86_400_000;
const TOKEN = "t".repeat(48);
const PASS = { "office.safety": "pass", "office.coverage": "pass" } as const;

let dir: string;
let store: ProviderStore;
let db: ReturnType<typeof openAchlDb>;
let server: Server;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "achl-contract-"));
});
afterEach(async () => {
  await new Promise((r) => (server ? server.close(r) : r(null)));
  db?.close();
  store?.close();
  rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

describe.skipIf(skip !== "")("BE <-> real learner process", () => {
  it("one cycle: trigger -> study -> rollouts -> evaluation -> candidate, all over real HTTP", async () => {
    const settings: Settings = {
      operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
      proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
      sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: TOKEN,
      thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
    };
    store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
    db = openAchlDb(settings.dbPath);
    seedAchl(db, resolve(ROOT, "achl-seed"));
    const providerId = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY }).id;
    db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(providerId);
    seedBaselineReleases(db, dir, { image: settings.achlImage, thresholdProfile: "local" });
    const tpl = loadTemplates(db).find((t) => t.family === "workbuddy_office")!;
    const cell = cellKey(seedCellIdentity(tpl, { image: settings.achlImage, profile: routeProfile(providerId, "m1", 1) }));
    const parent = (db.prepare("SELECT stable_digest FROM achl_deployment WHERE cell = ?").get(cell) as { stable_digest: string }).stable_digest;
    const day = new Date(Date.now() - DAY).toISOString().slice(0, 10);
    const ins = db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('local', ?, ?, 0, 'user', ?, ?, ?, ?)");
    ins.run(cell, parent, day, "NONE", "verified", 20);
    ins.run(cell, parent, day, CODE, "failed", 5);
    setBudget(db, "local", 5);

    // The checker: the learner's baseline pass runs the dev fixtures in order; those tagged with the trigger code fail it,
    // everything after (cheap-arm edit, holdouts) passes, so the first cheap arm resolves and a candidate is submitted.
    let calls = 0;
    let devTagged: boolean[] = [];
    const checker: CheckerSandbox = {
      async run() {
        const fails = calls++ < devTagged.length && devTagged[calls - 1];
        return checkerOut({ "office.safety": "pass", "office.coverage": fails ? "fail" : "pass" });
      },
    };
    const oneshot = new OneShot({
      db, store, hub: new EventHub(store, 60_000), grants: (() => { const g = new GrantStore(); wireGrantUsage(db, g); return g; })(), sandbox: fakeSandbox(), checker, settings, retryMs: 5,
      bridgeFactory: () => new ScriptedBridge([{ lines: [END], files: { "report.md": `r${Math.random()}\n` } }]),
    });
    const api = createInternalApi({ db, settings, oneshot });
    server = api.listen(0, "127.0.0.1");
    await new Promise((r) => server.once("listening", r));
    const url = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
    const get = async (path: string) => (await fetch(url + path, { headers: { Authorization: `Bearer ${TOKEN}` } })).json() as Promise<any>;

    const dev = (await get("/internal/achl/fixtures?split=dev&family=workbuddy_office")) as { id: string }[];
    devTagged = dev.map((f) => (JSON.parse((db.prepare("SELECT codes FROM achl_fixture WHERE id = ?").get(f.id) as { codes: string }).codes) as string[]).includes(CODE));
    expect(devTagged.some(Boolean)).toBe(true);

    const driver = "import sys; from achl_learner import worker; from achl_learner.beclient import BeClient; print('OUTCOME=' + str(worker.run_cycle(BeClient(sys.argv[1], sys.argv[2]), sys.argv[3])))";
    const out = await new Promise<{ code: number | null; stdout: string; stderr: string }>((res) => {
      const p = spawn(PYTHON, ["-c", driver, url, TOKEN, join(dir, "learner")], {
        cwd: ROOT, env: { ...process.env, PYTHONPATH: [join(ROOT, "learner"), HARNESS2].join(delimiter), PYTHONIOENCODING: "utf-8" },
      });
      let stdout = "", stderr = "";
      p.stdout.on("data", (d) => (stdout += d));
      p.stderr.on("data", (d) => (stderr += d));
      p.on("close", (code) => res({ code, stdout, stderr }));
    });
    expect(out.code, out.stderr).toBe(0);
    const outcome = /OUTCOME=(.*)/.exec(out.stdout)?.[1];

    const study = db.prepare("SELECT status FROM achl_study").all() as { status: string }[];
    expect(study).toHaveLength(1);
    expect(study[0]!.status).toBe("done"); // closed, not left leased/failed
    const studyId = (db.prepare("SELECT id FROM achl_study").get() as { id: string }).id;
    expect((db.prepare("SELECT COUNT(*) AS n FROM achl_evaluation WHERE study_id = ?").get(studyId) as { n: number }).n).toBeGreaterThan(0);
    const rel = db.prepare("SELECT status, evaluation_id FROM achl_release WHERE study_id = ?").all(studyId) as { status: string; evaluation_id: string | null }[];
    expect(rel).toHaveLength(1); // the candidate the learner submitted
    expect(rel[0]!.evaluation_id).toBeTruthy();
    expect(outcome, out.stderr).toBe(rel[0]!.status); // the learner reports the status the BE assigned
  }, 240_000);
});
