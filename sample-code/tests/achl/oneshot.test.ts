import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { Settings } from "../../app/config.js";
import { EventHub } from "../../app/events.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb } from "../../app/achl/db.js";
import { storeUpload } from "../../app/achl/files.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { recordFeedback } from "../../app/achl/feedback.js";
import { NAMES_NOT_CHECKED, OneShot } from "../../app/achl/oneshot.js";
import { ACHL_POLICY, cellKey, routeProfile, casDeployment, seedBaselineReleases, seedCellIdentity } from "../../app/achl/releases.js";
import { readTar } from "../../app/achl/tarpack.js";
import { loadTemplate } from "../../app/achl/suggest.js";
import { ALLOWED_URL, SYNTHETIC_KEY } from "../fixtures.js";
import { END, FakeChecker, GOOD_METRICS, ScriptedBridge, checkerOut, cleanScan, fakeSandbox, type FakeSandbox, type Turn } from "./scripted-bridge.js";

import { vi } from "vitest";
import { cancelHolder } from "../../app/achl/learning-slot.js";
const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const PASS = { "prof.artifacts": "pass", "prof.totals": "pass" } as const;
const TOTALS_FAIL = { "prof.artifacts": "pass", "prof.totals": "fail" } as const;
const ARTIFACTS_FAIL = { "prof.artifacts": "fail", "prof.totals": "pass" } as const;
const OUT_V1 = { "report.md": "TOTAL: 99\n", "appendix.csv": "quarter,amount\nq1,1\ntotal,1\n" };
const OUT_V2 = { "report.md": "TOTAL: 1\n", "appendix.csv": "quarter,amount\nq1,1\ntotal,1\n" };
const turn = (files: Record<string, string>): Turn => ({ lines: [END], files });

interface H {
  dir: string;
  settings: Settings;
  store: ProviderStore;
  db: DatabaseSync;
  hub: EventHub;
  grants: GrantStore;
  sandbox: FakeSandbox;
  providerId: string;
  fileId: string;
  oneshot: (bridge: ScriptedBridge, checker: FakeChecker, over?: { totalMs?: number; achlEnabled?: boolean }) => OneShot;
  run: (oneshot: OneShot) => Promise<string>;
  events: (id: string) => { type: string; data: any }[];
  count: (table: string, where?: string) => number;
}

let h: H;

function setup(): H {
  const dir = mkdtempSync(join(tmpdir(), "achl-oneshot-"));
  const settings: Settings = {
    operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
    proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
    sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: null,
    thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
  };
  const store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
  const db = openAchlDb(settings.dbPath);
  seedAchl(db, SEED_ROOT);
  const provider = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY });
  db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(provider.id);
  seedBaselineReleases(db, dir, { image: settings.achlImage });
  const hub = new EventHub(store, 60_000);
  const grants = new GrantStore();
  const sandbox = fakeSandbox();
  const file = storeUpload(db, dir, { name: "ledger.csv", bytes: Buffer.from("quarter,amount\nq1,1\n"), templateId: "jobbench_professional" });
  const self: H = {
    dir, settings, store, db, hub, grants, sandbox, providerId: provider.id, fileId: file.id,
    oneshot: (bridge, checker, over = {}) =>
      new OneShot({ db, store, hub, grants, sandbox, checker, settings: { ...settings, achlEnabled: over.achlEnabled ?? true }, bridgeFactory: () => bridge, totalMs: over.totalMs }),
    run: async (oneshot) => {
      const id = store.reserveSession(provider.id, "Verified run: jobbench_professional");
      store.setAchlRun(id, id);
      await oneshot.startUserRun({ sessionId: id, templateId: "jobbench_professional", params: { task: "Summarise the ledger" }, fileIds: [file.id], providerId: provider.id, conversationId: "conv-1" });
      return id;
    },
    events: (id) => store.readEvents(id, 0, 1000) as { type: string; data: any }[],
    count: (table, where = "1=1") => (db.prepare(`SELECT COUNT(*) AS n FROM ${table} WHERE ${where}`).get() as { n: number }).n,
  };
  return self;
}

beforeEach(() => {
  h = setup();
});
afterEach(() => {
  h.db.close();
  h.store.close();
  rmSync(h.dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

const receipt = (id: string) => h.db.prepare("SELECT * FROM achl_receipt WHERE run_id = ?").get(id) as { outcome: string; code: string; first_code: string | null; projection: string | null } | undefined;
const outputs = (id: string) =>
  Object.fromEntries((h.db.prepare("SELECT name, scan_status FROM achl_file WHERE run_id = ? AND role = 'output' ORDER BY name").all(id) as { name: string; scan_status: string }[]).map((r) => [r.name, r.scan_status]));

describe("OneShot user run", () => {
  it("the route's stored context_window / max_output_tokens reach the launch RouteBinding", async () => {
    h.db.prepare("UPDATE achl_route SET context_window = 32768, max_output_tokens = 2048").run();
    const bridge = new ScriptedBridge([turn(OUT_V1)], { inputs: { "in/ledger.csv": "quarter,amount\nq1,1\n" } });
    const checker = new FakeChecker([checkerOut(PASS, { scan: cleanScan(["report.md", "appendix.csv", "in/ledger.csv"]) })]);
    await h.run(h.oneshot(bridge, checker));
    const asg = JSON.parse(String(h.sandbox.provisioned[0]!.files.find((f) => f.path === "/achl/assignment.json")!.data));
    expect(asg.route).toMatchObject({ contextWindow: 32_768, maxTokens: 2048 });
  });

  it("verified run writes one receipt and releases the slot", async () => {
    let grantSeen: { purpose: string; achl?: { routeRevision: string } } | undefined;
    let seededBeforeDispatch = false;
    h.sandbox.onProvision = (_id, files) => {
      const env = JSON.parse(String(files.find((f) => f.path === "/home/agent/.achl-secret/env.json")!.data)) as { ACHL_GRANT: string };
      grantSeen = h.grants.lookup(env.ACHL_GRANT);
      seededBeforeDispatch = h.count("achl_run", "scope = 'local'") === 1 && h.count("achl_assignment", "scope = 'local'") === 1;
    };
    const bridge = new ScriptedBridge([turn(OUT_V1)], { inputs: { "in/ledger.csv": "quarter,amount\nq1,1\n" } });
    const checker = new FakeChecker([checkerOut(PASS, { scan: cleanScan(["report.md", "appendix.csv", "in/ledger.csv"]) })]);
    const id = await h.run(h.oneshot(bridge, checker));

    // one receipt, one assignment, one achl_run, projected into a bucket
    expect(h.count("achl_receipt")).toBe(1);
    expect(receipt(id)).toMatchObject({ outcome: "verified", code: "OK", first_code: null });
    expect(JSON.parse(receipt(id)!.projection!)).toMatchObject({ turns: 3, repairs: 0, usageKnown: true });
    expect(h.count("achl_assignment", "scope = 'local' AND origin = 'user'")).toBe(1);
    expect(h.count("achl_bucket", "scope = 'local' AND outcome = 'verified'")).toBe(1);
    expect(seededBeforeDispatch).toBe(true);

    // slot released and session completed
    const s = h.store.getSession(id)!;
    expect(s).toMatchObject({ status: "completed", outcome: "completed", cleanup: "done", profile: "achl" });
    expect(() => h.store.reserveSession(h.providerId, "next")).not.toThrow();

    // ACHL-bound run grant; revoked afterwards
    expect(grantSeen).toMatchObject({ purpose: "run", achl: { routeRevision: "1" } });
    const env = h.sandbox.provisioned[0]!.files.find((f) => f.path === "/home/agent/.achl-secret/env.json")!;
    expect(h.grants.lookup((JSON.parse(String(env.data)) as { ACHL_GRANT: string }).ACHL_GRANT)).toBeUndefined();
    expect(h.sandbox.destroyed).toEqual(["sbx-1"]);

    // upload layout: no /achl/env.json; package, assignment, inputs where the sandbox contract wants them
    const paths = h.sandbox.provisioned[0]!.files.map((f) => f.path);
    expect(paths).not.toContain("/achl/env.json");
    expect(paths).toEqual(expect.arrayContaining(["/achl/package/manifest.json", "/achl/assignment.json", "/workspace/in/ledger.csv"]));
    const asg = JSON.parse(String(h.sandbox.provisioned[0]!.files.find((f) => f.path === "/achl/assignment.json")!.data));
    expect(asg.route).toMatchObject({ profileId: routeProfile(h.providerId, "m1", 1), policy: ACHL_POLICY, scopedGrantEnv: "ACHL_GRANT", contextWindow: 128_000, maxTokens: 8192 }); // no stored window: the named defaults
    expect(asg.image).toBe("agent-sample-achl:local");
    expect(asg.limits).toMatchObject({ maxRepairs: 1, maxDelegates: 0 });
    expect(bridge.launched?.mode).toBe("achl");
    expect(bridge.prompts[0]!.id).toBe(`${id}:primary`);

    // stage events and the result card
    const ev = h.events(id);
    expect(ev.filter((e) => e.type === "achl.stage").map((e) => e.data.stage)).toEqual(["provisioning", "agent", "checks", "done"]);
    const result = ev.find((e) => e.type === "achl.result")!.data;
    expect(result).toMatchObject({ status: "verified", releaseId: expect.any(String), checks: [{ checkId: "prof.artifacts", verdict: "pass" }] });
    expect(result.limitations).toEqual(expect.arrayContaining(["NOT_CHECKED:prof.totals"])); // no expected values on a user run (I4)
    expect(result.conversationId).toBe("conv-1"); // the card downloads with the run's own conversation id (T17 I-1)
    expect(result.files.map((f: any) => [f.name, f.scanStatus])).toEqual([["appendix.csv", "clean"], ["report.md", "clean"]]);
    expect(outputs(id)).toEqual({ "appendix.csv": "clean", "report.md": "clean" });

    // the checker saw the FULL workspace (inputs included) as a clean tar: no "./" entry, files only
    const tar = checker.calls[0]!.snapshotTar;
    expect([...readTar(tar).keys()].sort()).toEqual(["appendix.csv", "in/ledger.csv", "report.md"]);
    expect(tar.subarray(0, 100).toString("utf8")).not.toMatch(/^\.\/?\0/);
  });

  it("repair accepted only when v2 passes all checks", async () => {
    const bridge = new ScriptedBridge([turn(OUT_V1), turn(OUT_V2)]);
    const checker = new FakeChecker([checkerOut(ARTIFACTS_FAIL, { scan: cleanScan(["report.md"]) }), checkerOut(PASS, { scan: cleanScan(["report.md", "appendix.csv"]) })]);
    const id = await h.run(h.oneshot(bridge, checker));

    expect(bridge.prompts.map((p) => p.id)).toEqual([`${id}:primary`, `${id}:repair:1`]);
    expect(bridge.prompts[1]!.message).toContain("prof.artifacts: PROF_MISSING_OUTPUT");
    expect(bridge.prompts[1]!.message).not.toContain("Summarise the ledger");
    expect(checker.calls).toHaveLength(2); // every mandatory check ran again on v2
    expect(receipt(id)).toMatchObject({ outcome: "verified", code: "OK", first_code: "PROF_MISSING_OUTPUT" });
    expect(JSON.parse(receipt(id)!.projection!).repairs).toBe(1);
    const stages = h.events(id).filter((e) => e.type === "achl.stage").map((e) => e.data.stage);
    expect(stages).toEqual(["provisioning", "agent", "checks", "repair", "recheck", "done"]);
    expect(h.events(id).find((e) => e.type === "achl.result")!.data.status).toBe("verified");
  });

  it("failed repair returns v1 incomplete", async () => {
    // v2 still fails the mandatory check: not accepted
    const bridge = new ScriptedBridge([turn(OUT_V1), turn(OUT_V2)]);
    const checker = new FakeChecker([checkerOut(ARTIFACTS_FAIL, { scan: cleanScan(["report.md", "appendix.csv"]) }), checkerOut(ARTIFACTS_FAIL, { scan: cleanScan(["report.md"]) })]);
    const id = await h.run(h.oneshot(bridge, checker));

    expect(receipt(id)).toMatchObject({ outcome: "incomplete", code: "PROF_MISSING_OUTPUT", first_code: "PROF_MISSING_OUTPUT" });
    expect(h.store.getSession(id)).toMatchObject({ status: "completed", cleanup: "done" });
    const result = h.events(id).find((e) => e.type === "achl.result")!.data;
    expect(result.status).toBe("incomplete");
    expect(result.checks).toEqual([{ checkId: "prof.artifacts", verdict: "fail" }]); // v1's verdicts
    expect(h.count("achl_receipt")).toBe(1);
    expect(h.count("achl_file", "role = 'output'")).toBe(2); // v1's files only
  });

  it("kill during agent stops grant and deletes sandbox without upload", async () => {
    const bridge = new ScriptedBridge([{ lines: [], hold: true }]);
    const checker = new FakeChecker([]);
    const oneshot = h.oneshot(bridge, checker);
    const done = h.run(oneshot);
    for (let i = 0; i < 200 && bridge.prompts.length === 0; i++) await new Promise((r) => setTimeout(r, 5));
    expect(bridge.prompts).toHaveLength(1);
    const id = (h.db.prepare("SELECT run_id FROM achl_run").get() as { run_id: string }).run_id;
    const env = h.sandbox.provisioned[0]!.files.find((f) => f.path === "/home/agent/.achl-secret/env.json")!;
    const bearer = (JSON.parse(String(env.data)) as { ACHL_GRANT: string }).ACHL_GRANT;
    expect(h.grants.lookup(bearer)).toBeDefined();
    oneshot.stop(id, "killed");
    expect(h.store.getSession(id)!.status).toBe("cleaning"); // M5: visible at once, like RunLifecycle.stop
    expect(h.grants.lookup(bearer)).toBeUndefined(); // access ends immediately
    await done;

    expect(bridge.snapshots).toBe(0);
    expect(checker.calls).toHaveLength(0);
    expect(h.sandbox.destroyed).toEqual(["sbx-1"]);
    expect(h.count("achl_receipt")).toBe(0); // KILLED_BEFORE_UPLOAD writes nothing
    expect(h.count("achl_file", "role = 'output'")).toBe(0);
    expect(h.store.getSession(id)).toMatchObject({ status: "cancelled", outcome: "cancelled", cleanup: "done" });
    expect(h.events(id).find((e) => e.type === "achl.result")!.data).toMatchObject({ status: "cancelled", files: [] });
  });

  it("projection invalid still returns user result", async () => {
    const bridge = new ScriptedBridge([turn(OUT_V1)], { metrics: { ...GOOD_METRICS, turns: -1 } });
    const checker = new FakeChecker([checkerOut(PASS, { scan: cleanScan(["report.md", "appendix.csv"]) })]);
    const id = await h.run(h.oneshot(bridge, checker));

    expect(receipt(id)).toMatchObject({ outcome: "verified", projection: null });
    expect(h.count("achl_gap", "reason_code = 'PROJECTION_REJECTED_GAP'")).toBe(1);
    expect(h.events(id).find((e) => e.type === "achl.result")!.data.status).toBe("verified");
    expect(h.store.getSession(id)).toMatchObject({ outcome: "completed" });
  });

  it("a blocked scan keeps a verified run from reporting a deliverable success", async () => {
    const scan = cleanScan(["report.md", "appendix.csv"]);
    scan.status = "secret_blocked";
    scan.files[0]!.status = "secret_blocked";
    scan.files[0]!.findings = [{ type: "aws_key", count: 1, ranges: [[0, 4]], lang: "en" }];
    const bridge = new ScriptedBridge([turn(OUT_V1)]);
    const id = await h.run(h.oneshot(bridge, new FakeChecker([checkerOut(PASS, { scan })])));

    expect(receipt(id)).toMatchObject({ outcome: "verified" }); // the scan never changes the verdict
    const result = h.events(id).find((e) => e.type === "achl.result")!.data;
    expect(result.status).toBe("incomplete");
    expect(result.checks.every((c: any) => c.verdict === "pass")).toBe(true); // both states are shown
    expect(outputs(id)).toEqual({ "appendix.csv": "clean", "report.md": "secret_blocked" });
    const row = h.db.prepare("SELECT scan_findings FROM achl_file WHERE run_id = ? AND name = 'report.md'").get(id) as { scan_findings: string };
    expect(JSON.parse(row.scan_findings)).toEqual([{ type: "aws_key", count: 1, ranges: [[0, 4]], lang: "en" }]);
  });

  const moveRelease = (times: number) => {
    const t = loadTemplate(h.db, "jobbench_professional")!;
    const cell = cellKey(seedCellIdentity(t, { image: h.settings.achlImage, profile: routeProfile(h.providerId, "m1", 1) }));
    let moved = 0;
    h.sandbox.onProvision = () => {
      if (moved >= times) return;
      moved += 1;
      const rev = (h.db.prepare("SELECT revision FROM achl_deployment WHERE cell = ?").get(cell) as { revision: number }).revision;
      expect(casDeployment(h.db, cell, rev, { percent: 0 }).ok).toBe(true);
    };
  };

  it("a release that moves once during provisioning is re-resolved and verified on the new release", async () => {
    moveRelease(1);
    const bridge = new ScriptedBridge([turn(OUT_V1)]);
    const checker = new FakeChecker([checkerOut(PASS, { scan: cleanScan(["report.md", "appendix.csv"]) })]);
    const id = await h.run(h.oneshot(bridge, checker));
    expect(h.sandbox.provisioned).toHaveLength(2);
    expect(h.sandbox.destroyed).toEqual(["sbx-1", "sbx-2"]); // the first sandbox is gone before the second launch result
    expect(bridge.launched).not.toBeNull();
    expect(receipt(id)).toMatchObject({ outcome: "verified" });
    expect(h.count("achl_receipt")).toBe(1);
    expect(h.count("achl_assignment", `run_id = '${id}'`)).toBe(1);
    expect(h.store.getSession(id)).toMatchObject({ outcome: "completed", cleanup: "done" });
  });

  it("a release that moves twice fails the run with no receipt and no outbox row", async () => {
    moveRelease(2);
    const bridge = new ScriptedBridge([turn(OUT_V1)]);
    const id = await h.run(h.oneshot(bridge, new FakeChecker([])));
    expect(bridge.launched).toBeNull();
    expect(h.store.getSession(id)).toMatchObject({ outcome: "failed", errorCode: "release_moved" });
    expect(h.sandbox.destroyed).toEqual(["sbx-1", "sbx-2"]);
    expect(h.count("achl_receipt")).toBe(0);
    expect(h.count("achl_outbox")).toBe(0);
    expect(h.count("achl_bucket")).toBe(0);
    expect(h.events(id).find((e) => e.type === "achl.result")!.data.status).toBe("failed");
  });

  it("a user run without expected values verifies on the remaining mandatory checks and lists the rest as limitations", async () => {
    const bridge = new ScriptedBridge([turn(OUT_V1)]);
    const checker = new FakeChecker([checkerOut({ "prof.artifacts": "pass" }, { scan: cleanScan(["report.md", "appendix.csv"]) })]);
    const id = await h.run(h.oneshot(bridge, checker));
    expect(checker.calls[0]!.requiredChecks).toEqual(["prof.artifacts"]);
    expect(receipt(id)).toMatchObject({ outcome: "verified", code: "OK" });
    const result = h.events(id).find((e) => e.type === "achl.result")!.data;
    expect(result.status).toBe("verified");
    expect(result.limitations).toEqual(["NOT_CHECKED:prof.totals", NAMES_NOT_CHECKED]);
  });

  it.each([
    ["lab_legal", ["legal.pinpoint_inputs"], ["NOT_CHECKED:legal.pinpoint"], { "memo.json": "{}" }],
    ["workbuddy_web", ["web.load"], ["NOT_CHECKED:web.action"], { "index.html": "<html></html>" }],
    ["workbuddy_code", ["code.tests_workspace"], ["NOT_CHECKED:code.boundary", "NOT_CHECKED:code.tests"], { "a.mjs": "1" }],
  ])("user run of %s can reach verified on its user-side checks", async (templateId, userChecks, notChecked, files) => {
    const bridge = new ScriptedBridge([turn(files)]);
    const checker = new FakeChecker([checkerOut(Object.fromEntries(userChecks.map((c) => [c, "pass"])), { scan: cleanScan(Object.keys(files)) })]);
    const o = h.oneshot(bridge, checker);
    const id = h.store.reserveSession(h.providerId, `Verified run: ${templateId}`);
    h.store.setAchlRun(id, id);
    await o.startUserRun({ sessionId: id, templateId, params: { task: "t" }, fileIds: [h.fileId], providerId: h.providerId, conversationId: "conv-1" });
    expect(checker.calls[0]!.requiredChecks).toEqual(userChecks);
    expect(receipt(id)).toMatchObject({ outcome: "verified", code: "OK" });
    const result = h.events(id).find((e) => e.type === "achl.result")!.data;
    expect(result.status).toBe("verified");
    expect(result.limitations).toEqual([...notChecked, NAMES_NOT_CHECKED]);
  });

  it("a failed user-side check fails the run with the family code", async () => {
    const bridge = new ScriptedBridge([turn({ "index.html": "x" })]);
    const checker = new FakeChecker([checkerOut({ "web.load": "fail" }, { scan: cleanScan(["index.html"]) })]);
    const o = h.oneshot(bridge, checker);
    const id = h.store.reserveSession(h.providerId, "Verified run: workbuddy_web");
    h.store.setAchlRun(id, id);
    await o.startUserRun({ sessionId: id, templateId: "workbuddy_web", params: { task: "t" }, fileIds: [h.fileId], providerId: h.providerId, conversationId: "conv-1" });
    const result = h.events(id).find((e) => e.type === "achl.result")!.data;
    expect(result.status).toBe("incomplete");
    expect(receipt(id)).toMatchObject({ outcome: "incomplete", code: "WEB_ACTION" });
  });

  it("the checker only ever sees the original inputs under in/ (agent edits, deletions and additions are dropped)", async () => {
    const bridge = new ScriptedBridge([turn({ "in/ledger.csv": "tampered\n", "in/extra.txt": "Clause 9 invented", "memo.json": "{}" })]);
    const checker = new FakeChecker([checkerOut({ "legal.pinpoint_inputs": "pass" }, { scan: cleanScan(["memo.json"]) })]);
    const o = h.oneshot(bridge, checker);
    const id = h.store.reserveSession(h.providerId, "Verified run: lab_legal");
    h.store.setAchlRun(id, id);
    await o.startUserRun({ sessionId: id, templateId: "lab_legal", params: { task: "t" }, fileIds: [h.fileId], providerId: h.providerId, conversationId: "conv-1" });
    const sent = readTar(checker.calls[0]!.snapshotTar);
    expect([...sent.keys()].filter((k) => k.startsWith("in/"))).toEqual(["in/ledger.csv"]);
    expect(sent.get("in/ledger.csv")!.toString()).toBe("quarter,amount\nq1,1\n");
    expect(sent.get("memo.json")!.toString()).toBe("{}");
    expect(h.sandbox.provisioned.flatMap((p) => p.files).find((f) => f.path === "/workspace/in/ledger.csv")!.mode).toBe(444);
  });

  it("a replaced in/ (a file named in) cannot break restaging; the user-run message carries the run contract", async () => {
    const bridge = new ScriptedBridge([turn({ in: "not a directory", "tests/helper.mjs": "x", "memo.json": "{}" })]);
    const checker = new FakeChecker([checkerOut({ "legal.pinpoint_inputs": "pass" }, { scan: cleanScan(["memo.json", "tests/helper.mjs"]) })]);
    const o = h.oneshot(bridge, checker);
    const id = h.store.reserveSession(h.providerId, "Verified run: lab_legal");
    h.store.setAchlRun(id, id);
    await o.startUserRun({ sessionId: id, templateId: "lab_legal", params: { task: "t" }, fileIds: [h.fileId], providerId: h.providerId, conversationId: "conv-1" });
    const sent = readTar(checker.calls[0]!.snapshotTar);
    expect(sent.has("in")).toBe(false);
    expect(sent.get("in/ledger.csv")!.toString()).toBe("quarter,amount\nq1,1\n");
    expect(bridge.prompts[0]!.message).toContain("read-only originals");
    expect(bridge.prompts[0]!.message).not.toContain("need not be copied"); // lab_legal's check does not lay inputs in
  });

  it("a code run whose inputs hold no test file ends incomplete with CODE_NO_TESTS, not a quality failure", async () => {
    const bridge = new ScriptedBridge([turn({ "a.mjs": "1" })]);
    const checker = new FakeChecker([checkerOut({}, { results: [{ checkId: "code.tests_workspace", verdict: "fail", errorCode: "CODE_NO_TESTS" }], scan: cleanScan(["a.mjs"]) })]);
    const o = h.oneshot(bridge, checker);
    const id = h.store.reserveSession(h.providerId, "Verified run: workbuddy_code");
    h.store.setAchlRun(id, id);
    await o.startUserRun({ sessionId: id, templateId: "workbuddy_code", params: { task: "t" }, fileIds: [h.fileId], providerId: h.providerId, conversationId: "conv-1" });
    expect(h.events(id).find((e) => e.type === "achl.result")!.data.status).toBe("incomplete");
    expect(receipt(id)).toMatchObject({ code: "CODE_NO_TESTS" });
    expect(bridge.prompts[0]!.message).toContain("Unchanged inputs need not be copied."); // tests_workspace lays inputs in
  });

  it("a file the scanner did not list is scan_failed, a pii_warn file stays pii_warn", async () => {
    const scan = cleanScan(["report.md"]); // appendix.csv is not listed
    scan.status = "pii_warn";
    scan.files[0]!.status = "pii_warn";
    const id = await h.run(h.oneshot(new ScriptedBridge([turn(OUT_V1)]), new FakeChecker([checkerOut(PASS, { scan })])));
    expect(outputs(id)).toEqual({ "appendix.csv": "scan_failed", "report.md": "pii_warn" });
  });

  it("every achl_* row of verified, failed, feedback and upload paths sits in scope local", async () => {
    const ok = await h.run(h.oneshot(new ScriptedBridge([turn(OUT_V1)]), new FakeChecker([checkerOut(PASS, { scan: cleanScan(["report.md", "appendix.csv"]) })])));
    await h.run(h.oneshot(new ScriptedBridge([{ lines: [JSON.stringify({ type: "event", event: { type: "turn_error", error: "x" } })] }]), new FakeChecker([])));
    recordFeedback(h.db, ok, "up", null);
    storeUpload(h.db, h.dir, { name: "b.csv", bytes: Buffer.from("a\n1\n") });
    h.db.prepare("INSERT INTO achl_gap(scope, cell, reason_code, created_at) VALUES ('local','c','X',0)").run(); // sanity: the sweep sees every table
    expect(h.count("achl_bucket")).toBeGreaterThan(0);
    const tables = (h.db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'achl_%'").all() as { name: string }[]).map((r) => r.name);
    const bad: string[] = [];
    for (const t of tables) {
      const cols = (h.db.prepare(`PRAGMA table_info(${t})`).all() as { name: string }[]).map((c) => c.name);
      if (cols.includes("scope") && h.count(t, "scope <> 'local'") > 0) bad.push(t);
    }
    expect(bad).toEqual([]);
    expect(h.count("achl_receipt", "scope = 'local'")).toBe(2);
    expect(h.count("achl_run", "scope = 'local'")).toBe(2);
  });

  it("ACHL disabled finishes the session without any sandbox call", async () => {
    const bridge = new ScriptedBridge([]);
    const id = await h.run(h.oneshot(bridge, new FakeChecker([]), { achlEnabled: false }));
    expect(h.sandbox.created).toEqual([]);
    expect(h.store.getSession(id)).toMatchObject({ outcome: "failed", errorCode: "achl_disabled", cleanup: "done" });
    expect(h.count("achl_run")).toBe(0);
  });

  it("a destroy that cannot be confirmed keeps the slot pending and asks for a retry", async () => {
    h.sandbox.failDestroy = true;
    const retried: string[] = [];
    const bridge = new ScriptedBridge([turn(OUT_V1)]);
    const checker = new FakeChecker([checkerOut(PASS, { scan: cleanScan(["report.md", "appendix.csv"]) })]);
    const o = new OneShot({ db: h.db, store: h.store, hub: h.hub, grants: h.grants, sandbox: h.sandbox, checker, settings: h.settings, bridgeFactory: () => bridge, retryCleanup: async (id) => void retried.push(id) });
    const id = await h.run(o);
    expect(h.store.getSession(id)).toMatchObject({ cleanup: "pending", cleanupReason: "destroy_unconfirmed" });
    expect(retried).toEqual([id]);
    expect(() => h.store.reserveSession(h.providerId, "x")).toThrow(/slot_busy/);
  });

  it("the total deadline stops the run as expired", async () => {
    const bridge = new ScriptedBridge([{ lines: [], hold: true }]);
    const id = await h.run(h.oneshot(bridge, new FakeChecker([]), { totalMs: 60 }));
    expect(h.store.getSession(id)).toMatchObject({ outcome: "failed", errorCode: "timeout", cleanup: "done" });
    expect(receipt(id)).toMatchObject({ outcome: "expired", code: "TIMEOUT" });
  });
});

describe("OneShot fixture rollout", () => {
  it("runs a fixture under an eval grant and returns bounded evidence", async () => {
    const fx = h.db.prepare("SELECT id FROM achl_fixture WHERE family = 'jobbench_professional' LIMIT 1").get() as { id: string };
    const digest = (h.db.prepare("SELECT digest FROM achl_release LIMIT 1").get() as { digest: string }).digest;
    let seen: { purpose: string; studyId?: string; achl?: unknown } | undefined;
    h.sandbox.onProvision = (_id, files) => {
      seen = h.grants.lookup((JSON.parse(String(files.find((f) => f.path.endsWith("env.json"))!.data)) as { ACHL_GRANT: string }).ACHL_GRANT);
    };
    const bridge = new ScriptedBridge([
      {
        lines: [
          JSON.stringify({ type: "event", event: { type: "tool_execution_start", toolName: "write", args: { path: "report.md" } } }),
          JSON.stringify({ type: "event", event: { type: "tool_execution_end", toolName: "write", result: { content: [{ type: "text", text: "ok" }] } } }),
          END,
        ],
        files: OUT_V1,
      },
    ]);
    const checker = new FakeChecker([checkerOut(PASS)]);
    const r = await h.oneshot(bridge, checker).runFixture({ fixtureId: fx.id, packageDigest: digest, profile: { profileId: routeProfile(h.providerId, "m1", 1), provider: h.providerId }, origin: "eval", studyId: "st1" });
    expect(seen).toMatchObject({ purpose: "eval", studyId: "st1", achl: { routeRevision: "1" } });
    expect(r.code).toBe("OK");
    expect(r.verdicts).toEqual([{ checkId: "prof.artifacts", verdict: "pass" }, { checkId: "prof.totals", verdict: "pass" }]);
    expect(r.deliverables["report.md"]).toContain("TOTAL: 99");
    expect(r.trajectory).toContain("[ACTION] write");
    expect(r.trajectory).toContain("[OBSERVATION] ok");
    expect(r.metrics).toMatchObject({ turns: 3 });
    expect(h.count("achl_assignment", "scope = 'local' AND origin = 'eval'")).toBe(1);
    expect(h.count("achl_receipt")).toBe(1);
    expect(h.sandbox.destroyed).toHaveLength(1);
    // fixture inputs sit at the workspace root where the fixture's checks look for them
    expect(h.sandbox.provisioned[0]!.files.some((f) => f.path === "/workspace/ledger.csv")).toBe(true);
    expect(r.omittedDeliverables).toBe(0);
  });

  it("a fixture run does not restage: files the agent adds under in/ reach the checker", async () => {
    const fx = h.db.prepare("SELECT id FROM achl_fixture WHERE family = 'jobbench_professional' LIMIT 1").get() as { id: string };
    const digest = (h.db.prepare("SELECT digest FROM achl_release LIMIT 1").get() as { digest: string }).digest;
    const checker = new FakeChecker([checkerOut(PASS)]);
    await h.oneshot(new ScriptedBridge([turn({ ...OUT_V1, "in/extra.txt": "x" })]), checker).runFixture({ fixtureId: fx.id, packageDigest: digest, profile: { profileId: routeProfile(h.providerId, "m1", 1), provider: h.providerId }, origin: "eval", studyId: "st1" });
    expect(readTar(checker.calls[0]!.snapshotTar).has("in/extra.txt")).toBe(true);
  });

  it("deliverables keep valid UTF-8 files only and count the rest", async () => {
    const fx = h.db.prepare("SELECT id FROM achl_fixture WHERE family = 'jobbench_professional' LIMIT 1").get() as { id: string };
    const digest = (h.db.prepare("SELECT digest FROM achl_release LIMIT 1").get() as { digest: string }).digest;
    const bridge = new ScriptedBridge([{ lines: [END], files: { ...OUT_V1, "blob.bin": Buffer.from([0xff, 0xfe, 0x00, 0x80]) } }]);
    const r = await h.oneshot(bridge, new FakeChecker([checkerOut(PASS)])).runFixture({ fixtureId: fx.id, packageDigest: digest, profile: { profileId: routeProfile(h.providerId, "m1", 1), provider: h.providerId }, origin: "eval", studyId: "st1" });
    expect(Object.keys(r.deliverables).sort()).toEqual(["appendix.csv", "report.md"]);
    expect(r.omittedDeliverables).toBe(1);
  });
});

describe("N-2 shutdown", () => {
  it("work that starts after shutdown began is refused", async () => {
    const fx = h.db.prepare("SELECT id FROM achl_fixture WHERE family = 'jobbench_professional' LIMIT 1").get() as { id: string };
    const digest = (h.db.prepare("SELECT digest FROM achl_release LIMIT 1").get() as { digest: string }).digest;
    const os = h.oneshot(new ScriptedBridge([]), new FakeChecker([]));
    await os.shutdown(50);
    await expect(os.runFixture({ fixtureId: fx.id, packageDigest: digest, profile: { profileId: "m1", provider: h.providerId }, origin: "eval", studyId: "st1" })).rejects.toThrow("shutting_down");
  });
});

describe("one-shot deliverables and shutdown", () => {
  const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
  const PASS = { "prof.artifacts": "pass", "prof.totals": "pass" } as const;

  const dirs: string[] = [];
  function tempDir(): string {
    const dir = mkdtempSync(join(tmpdir(), "achl-wp4-"));
    dirs.push(dir);
    return dir;
  }
  afterEach(() => {
    vi.restoreAllMocks();
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  });


  // ---- B21 / B22: one-shot run deliverables and shutdown --------------------------------------------------------------
  interface H {
    dir: string;
    settings: Settings;
    store: ProviderStore;
    db: DatabaseSync;
    hub: EventHub;
    grants: GrantStore;
    sandbox: FakeSandbox;
    providerId: string;
    oneshot: (bridge: ScriptedBridge, checker: FakeChecker) => OneShot;
  }
  let h: H;
  function setup(): H {
    const dir = tempDir();
    const settings: Settings = {
      operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
      proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
      sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: null,
      thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
    };
    const store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
    const db = openAchlDb(settings.dbPath);
    seedAchl(db, SEED_ROOT);
    const provider = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY });
    db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(provider.id);
    seedBaselineReleases(db, dir, { image: settings.achlImage });
    const hub = new EventHub(store, 60_000);
    const grants = new GrantStore();
    const sandbox = fakeSandbox();
    storeUpload(db, dir, { name: "ledger.csv", bytes: Buffer.from("quarter,amount\nq1,1\n"), templateId: "jobbench_professional" });
    return {
      dir, settings, store, db, hub, grants, sandbox, providerId: provider.id,
      oneshot: (bridge, checker) => new OneShot({ db, store, hub, grants, sandbox, checker, settings, bridgeFactory: () => bridge }),
    };
  }
  beforeEach(() => {
    h = setup();
  });
  afterEach(() => {
    h.db.close();
    h.store.close();
  });

  describe("B21 one-shot deliverables", () => {
    it("a binary file ahead of a text file in sort order does not hide the text file or the cap", async () => {
      const fx = h.db.prepare("SELECT id FROM achl_fixture WHERE family = 'jobbench_professional' LIMIT 1").get() as { id: string };
      const digest = (h.db.prepare("SELECT digest FROM achl_release LIMIT 1").get() as { digest: string }).digest;
      const big = Buffer.alloc(2 * 1024 * 1024, 0xff); // binary, over the 1 MiB deliverable cap
      const bridge = new ScriptedBridge([{ lines: [END], files: { "a.bin": big, "b.txt": "hello\n" } }]);
      const r = await h.oneshot(bridge, new FakeChecker([checkerOut(PASS)])).runFixture({
        fixtureId: fx.id, packageDigest: digest, profile: { profileId: routeProfile(h.providerId, "m1", 1), provider: h.providerId }, origin: "eval", studyId: "st1",
      });
      expect(Object.keys(r.deliverables)).toEqual(["b.txt"]);
      expect(r.omittedDeliverables).toBe(1);
    });
  });

  describe("B21 over-cap deliverable", () => {
    it("a text file over the cap is counted as omitted and later files are still delivered", async () => {
      const fx = h.db.prepare("SELECT id FROM achl_fixture WHERE family = 'jobbench_professional' LIMIT 1").get() as { id: string };
      const digest = (h.db.prepare("SELECT digest FROM achl_release LIMIT 1").get() as { digest: string }).digest;
      const huge = Buffer.from("x".repeat(1024 * 1024 + 1), "utf8"); // valid UTF-8, one byte over the 1 MiB cap
      const bridge = new ScriptedBridge([{ lines: [END], files: { "a.txt": huge, "b.txt": "hello\n" } }]);
      const r = await h.oneshot(bridge, new FakeChecker([checkerOut(PASS)])).runFixture({
        fixtureId: fx.id, packageDigest: digest, profile: { profileId: routeProfile(h.providerId, "m1", 1), provider: h.providerId }, origin: "eval", studyId: "st1",
      });
      expect(Object.keys(r.deliverables)).toEqual(["b.txt"]);
      expect(r.omittedDeliverables).toBe(1);
    });
  });

  describe("B22 shutdown releases the emergency-switch hook", () => {
    it("a stopped instance is not stopped again by cancelHolder", async () => {
      const o = h.oneshot(new ScriptedBridge([]), new FakeChecker([]));
      const stop = vi.spyOn(OneShot.prototype, "stop");
      (o as unknown as { slotRun: string | null }).slotRun = "run-x";
      await o.shutdown(50);
      cancelHolder();
      expect(stop).not.toHaveBeenCalled();
    });
  });
});
