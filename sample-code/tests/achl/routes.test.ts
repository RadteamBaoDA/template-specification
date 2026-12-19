import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import type { Express } from "express";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createApp, type Settings } from "../../app/main.js";
import { openAchlDb } from "../../app/achl/db.js";
import { storeOutput, storeUpload } from "../../app/achl/files.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { OneShot, type UserRunInput } from "../../app/achl/oneshot.js";
import { renderUserResult } from "../../app/achl/routes.js";
import { recordAssignment } from "../../app/achl/resolve.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { EventHub } from "../../app/events.js";
import { ALLOWED_URL, SYNTHETIC_KEY } from "../fixtures.js";
import { FakeChecker, ScriptedBridge, fakeSandbox, type FakeSandbox } from "./scripted-bridge.js";
import { xlsx, zip } from "./zip.js";

let dir: string;
let settings: Settings;
let store: ProviderStore;
let db: DatabaseSync;
let app: Express;
let sandbox: FakeSandbox;
let started: UserRunInput[];
let providerId: string;
let passive = false; // true: the run is recorded but never driven, so its slot stays taken

function build(achlEnabled: boolean): void {
  dir = mkdtempSync(join(tmpdir(), "achl-routes-"));
  settings = {
    operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
    proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
    sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled, learnerPort: 0, learnerToken: null,
    thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
  };
  store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
  db = openAchlDb(settings.dbPath);
  seedAchl(db, fileURLToPath(new URL("../../achl-seed/", import.meta.url)));
  providerId = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY }).id;
  sandbox = fakeSandbox();
  started = [];
  passive = false;
  // A real one-shot over the fake sandbox: anything that reached it would show up as a sandbox.create.
  const oneshot = new OneShot({ db, store, hub: new EventHub(store, 60_000), grants: new GrantStore(), sandbox, checker: new FakeChecker([]), settings, bridgeFactory: () => new ScriptedBridge([]) });
  app = createApp(settings, store, { achl: { db, start: (i) => (started.push(i), passive ? Promise.resolve() : oneshot.startUserRun(i)) } });
}
const auth = () => ({ Authorization: `Bearer ${settings.operatorToken}` });
const upload = (name: string, body: Buffer, extra: Record<string, string> = {}) =>
  request(app).post("/api/achl/files").set(auth()).set("Content-Type", "application/octet-stream").set("x-file-name", name).set(extra).send(body);
const count = (table: string) => (db.prepare(`SELECT COUNT(*) AS n FROM ${table}`).get() as { n: number }).n;

beforeEach(() => build(true));
afterEach(() => {
  db.close();
  store.close();
  rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

describe("POST /api/achl/runs", () => {
  const body = (over: Record<string, unknown> = {}) => ({ conversationId: "c1", templateId: "jobbench_professional", params: { task: "go" }, fileIds: [] as string[], providerId, ...over });

  it("ACHL disabled → 503 and no sandbox", async () => {
    db.close();
    store.close();
    rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
    build(false);
    const r = await request(app).post("/api/achl/runs").set(auth()).send(body());
    expect(r.status).toBe(503);
    expect(r.body).toEqual({ error: "achl_disabled" });
    expect(started).toEqual([]);
    expect(sandbox.created).toEqual([]);
    expect(store.listSessions()).toEqual([]);
  });

  it("starts a verified run: 202 {id}, an ACHL-profile session, 409 slot_busy for the user slot only", async () => {
    passive = true;
    const f = await upload("ledger.csv", Buffer.from("a,b\n1,2\n"), { "x-template-id": "jobbench_professional", "x-conversation-id": "c1" });
    expect(f.status).toBe(201);
    const r = await request(app).post("/api/achl/runs").set(auth()).send(body({ fileIds: [f.body.id] }));
    expect(r.status).toBe(202);
    expect(started[0]).toMatchObject({ sessionId: r.body.id, templateId: "jobbench_professional", fileIds: [f.body.id], providerId, conversationId: "c1" });
    expect(store.getSession(r.body.id)).toMatchObject({ profile: "achl", achlRunId: r.body.id });
    const busy = await request(app).post("/api/achl/runs").set(auth()).send(body());
    expect(busy.status).toBe(409);
    expect(busy.body).toEqual({ error: "slot_busy" });
  });

  it("origin synthetic_traffic (traffic job) is passed on; any other origin is refused", async () => {
    passive = true;
    const bad = await request(app).post("/api/achl/runs").set(auth()).send(body({ origin: "user" }));
    expect(bad.status).toBe(422);
    expect(bad.body).toEqual({ error: "invalid_origin" });
    expect(started).toEqual([]);
    const r = await request(app).post("/api/achl/runs").set(auth()).send(body({ origin: "synthetic_traffic" }));
    expect(r.status).toBe(202);
    expect(started[0]).toMatchObject({ sessionId: r.body.id, origin: "synthetic_traffic" });
  });

  it("validates the body, the template and each file against the template's permitted sources", async () => {
    const post = (b: unknown) => request(app).post("/api/achl/runs").set(auth()).send(b as object);
    expect((await post(body({ templateId: "nope" }))).status).toBe(422);
    expect((await post(body({ params: { task: 1 } }))).status).toBe(422);
    expect((await post(body({ fileIds: ["missing"] }))).status).toBe(422);
    expect((await post(body({ fileIds: Array.from({ length: 11 }, (_, i) => `f${i}`) }))).body).toEqual({ error: "too_many_files" });
    const csv = storeUpload(db, dir, { name: "a.csv", bytes: Buffer.from("x"), conversationId: "c1" });
    const r = await post(body({ templateId: "lab_legal", fileIds: [csv.id] }));
    expect(r.status).toBe(422);
    expect(r.body).toEqual({ error: "file_type_not_permitted" });
    expect(started).toEqual([]);
    expect(store.listSessions()).toEqual([]);
  });

  it("requires the operator credential", async () => {
    expect((await request(app).post("/api/achl/runs").send(body())).status).toBe(401);
  });
});

describe("files", () => {
  it("hostile uploads refused before dispatch", async () => {
    const cases: [string, Buffer][] = [
      ["renamed.xlsx", xlsx({ "xl/vbaProject.bin": "x" })], // an xlsm renamed .xlsx
      ["traversal.xlsx", xlsx({ "../evil.txt": "x" })],
      ["empty.csv", Buffer.alloc(0)],
      ["big.csv", Buffer.alloc(21 * 1024 * 1024, 65)],
    ];
    for (const [name, bytes] of cases) {
      const r = await upload(name, bytes);
      expect(r.status, name).toBe(422);
    }
    expect(count("achl_file")).toBe(0);
    expect(started).toEqual([]);
    expect(sandbox.created).toEqual([]);
    const ok = await upload("good.xlsx", xlsx());
    expect(ok.status).toBe(201);
    expect(ok.body).toEqual({ id: expect.any(String), scanStatus: "clean" });
  });

  it("an admin release turns a blocked download from 403 into 200 (secret_blocked and scan_failed), and nothing else is releasable", async () => {
    const mk = (scanStatus: any) => storeOutput(db, dir, { runId: "r1", name: "o.txt", bytes: Buffer.from("payload"), scanStatus, findings: [], versions: null }).id;
    const get = (id: string) => request(app).get(`/api/achl/files/${id}`).set(auth());
    const release = (id: string) => request(app).post(`/api/achl/admin/files/${id}/release`).set(auth());
    for (const status of ["secret_blocked", "scan_failed"]) {
      const id = mk(status);
      expect((await get(id)).status).toBe(403);
      expect((await release(id)).status).toBe(200);
      const after = await get(id);
      expect([after.status, Buffer.from(after.body).toString()]).toEqual([200, "payload"]);
    }
    expect((await release(mk("clean"))).status).toBe(404); // only blocked uploads are releasable
  });

  it("download refused while pending or blocked, with no finding values in the body", async () => {
    const mk = (scanStatus: any, findings: unknown = []) =>
      storeOutput(db, dir, { runId: "r1", name: "o.txt", bytes: Buffer.from("payload"), scanStatus, findings, versions: null }).id;
    const get = (id: string, q = "") => request(app).get(`/api/achl/files/${id}${q}`).set(auth());
    const pending = await get(mk("pending"));
    expect([pending.status, pending.body]).toEqual([409, { error: "scan_pending" }]);
    const blocked = await get(mk("secret_blocked", [{ type: "AKIAIOSFODNN7EXAMPLE", count: 1, ranges: [[0, 4]], lang: "en" }]));
    expect([blocked.status, blocked.body]).toEqual([403, { error: "scan_blocked" }]);
    expect(JSON.stringify(blocked.body) + blocked.text).not.toContain("AKIA");
    expect((await get(mk("scan_failed"))).status).toBe(403);
    const pii = mk("pii_warn");
    expect([(await get(pii)).status, (await get(pii)).body]).toEqual([409, { error: "pii_confirmation_required" }]);
    const confirmed = await get(pii, "?confirmPii=1");
    expect(confirmed.status).toBe(200);
    const clean = await get(mk("clean"));
    expect(clean.status).toBe(200);
    expect(clean.headers["content-type"]).toContain("application/octet-stream");
    expect(clean.headers["content-disposition"]).toBe('attachment; filename="o.txt"');
    expect(clean.headers["x-content-type-options"]).toBe("nosniff");
    expect((await get("unknown")).status).toBe(404);
  });
});

describe("file binding to the conversation", () => {
  const get = (id: string, conv?: string) => {
    const r = request(app).get(`/api/achl/files/${id}`).set(auth());
    return conv === undefined ? r : r.set("x-conversation-id", conv);
  };
  const clean = (conversationId?: string) => storeOutput(db, dir, { runId: "r1", conversationId, name: "o.txt", bytes: Buffer.from("p"), scanStatus: "clean", findings: [], versions: null }).id;

  it("a file is downloadable only from its own conversation", async () => {
    const id = clean("c1");
    expect((await get(id, "c1")).status).toBe(200);
    expect((await get(id, "c2")).status).toBe(404);
    expect((await get(id)).status).toBe(404);
    expect((await get(id, "bad id!")).status).toBe(404);
  });

  it("POST /runs refuses file ids from another conversation", async () => {
    passive = true;
    const mine = (await upload("a.csv", Buffer.from("a\n1\n"), { "x-template-id": "jobbench_professional", "x-conversation-id": "c1" })).body.id;
    const other = (await upload("b.csv", Buffer.from("a\n1\n"), { "x-template-id": "jobbench_professional", "x-conversation-id": "c2" })).body.id;
    const post = (ids: string[]) => request(app).post("/api/achl/runs").set(auth()).send({ conversationId: "c1", templateId: "jobbench_professional", params: { task: "go" }, fileIds: ids, providerId });
    const bad = await post([other]);
    expect([bad.status, bad.body]).toEqual([422, { error: "invalid_fileIds" }]);
    expect(started).toEqual([]);
    expect((await post([mine])).status).toBe(202);
  });

  it("an upload with a malformed conversation id is refused", async () => {
    const r = await upload("a.csv", Buffer.from("a\n1\n"), { "x-conversation-id": "bad id!" });
    expect([r.status, r.body]).toEqual([422, { error: "invalid_conversationId" }]);
    expect(count("achl_file")).toBe(0);
  });
});

describe("templates and suggestion", () => {
  it("lists templates without their keyword rules", async () => {
    const r = await request(app).get("/api/achl/templates").set(auth());
    expect(r.status).toBe(200);
    expect(r.body.map((t: any) => t.id).sort()).toEqual(["jobbench_professional", "lab_legal", "workbuddy_code", "workbuddy_office", "workbuddy_web"]);
    expect(JSON.stringify(r.body)).not.toContain("keywords");
  });

  it("suggest returns null on tie", async () => {
    const post = (b: object) => request(app).post("/api/achl/suggest").set(auth()).send(b);
    expect((await post({ message: "hello", fileTypes: ["md"] })).body).toEqual({});
    expect((await post({ message: "please cite the citation", fileTypes: ["txt"] })).body).toEqual({ templateId: "lab_legal" });
    expect((await post({ message: "x", fileTypes: "txt" })).status).toBe(422);
  });
});

describe("feedback", () => {
  const tables = ["achl_bucket", "achl_receipt", "achl_outbox", "achl_study", "achl_gap", "achl_audit", "achl_assignment"];
  const post = (id: string, b: object) => request(app).post(`/api/achl/runs/${id}/feedback`).set(auth()).send(b);
  const daily = () => db.prepare("SELECT vote, reason, n FROM achl_feedback_daily ORDER BY vote, reason").all();

  const finish = (runId: string) =>
    db.prepare("INSERT INTO achl_receipt(scope, run_id, accepted_attempt, outcome, idempotency_key, created_at) VALUES ('local', ?, 1, 'verified', 'k', 0)").run(runId);

  it("feedback on a run that has not finished is 409", async () => {
    recordAssignment(db, { runId: "run-1", cell: "cell-a", digest: "d1", arm: "stable", bucket: 3, origin: "user" });
    const r = await post("run-1", { vote: "up" });
    expect([r.status, r.body]).toEqual([409, { error: "run_not_finished" }]);
    expect(count("achl_feedback_daily")).toBe(0);
  });

  it("feedback changes only the counter", async () => {
    recordAssignment(db, { runId: "run-1", cell: "cell-a", digest: "d1", arm: "stable", bucket: 3, origin: "user" });
    finish("run-1");
    const before = tables.map(count);
    expect((await post("run-1", { vote: "down", reason: "wrong_result" })).status).toBe(204);
    expect(daily()).toEqual([{ vote: "down", reason: "wrong_result", n: 1 }]);
    expect(tables.map(count)).toEqual(before);
    // a changed vote moves the counter rather than adding to it
    expect((await post("run-1", { vote: "up" })).status).toBe(204);
    expect(daily()).toEqual([{ vote: "down", reason: "wrong_result", n: 0 }, { vote: "up", reason: "none", n: 1 }]);
    expect(count("achl_feedback")).toBe(1);
    expect(tables.map(count)).toEqual(before);
  });

  it("rejects free text, unknown reasons and unknown runs", async () => {
    recordAssignment(db, { runId: "run-1", cell: "cell-a", digest: "d1", arm: "stable", bucket: 3, origin: "user" });
    finish("run-1");
    expect((await post("run-1", { vote: "sideways" })).status).toBe(422);
    expect((await post("run-1", { vote: "down", reason: "my secret text" })).status).toBe(422);
    expect((await post("nope", { vote: "up" })).status).toBe(404);
    expect(count("achl_feedback_daily")).toBe(0);
  });
});

describe("A-M1 emergency keeps downloads readable", () => {
  it("a file already stored downloads while ACHL is off; run creation stays 503", async () => {
    const up = await upload("a.csv", Buffer.from("x,y\n1,2\n"));
    expect(up.status).toBe(201);
    settings.achlEnabled = false;
    const dl = await request(app).get(`/api/achl/files/${up.body.id}`).set(auth());
    expect(dl.status).toBe(200);
    expect((await request(app).get("/api/achl/templates").set(auth())).status).toBe(503);
    expect((await request(app).post("/api/achl/runs").set(auth()).send({})).status).toBe(503);
  });
});

describe("free-text chat", () => {
  it("free-text chat creates no receipt", async () => {
    const r = await request(app).post("/api/agent/sessions").set(auth()).send({ providerId, message: "hello there" });
    expect(r.status).toBe(202);
    for (const t of ["achl_run", "achl_assignment", "achl_receipt", "achl_outbox", "achl_file", "achl_bucket", "achl_gap", "achl_feedback"]) expect(count(t), t).toBe(0);
    expect(store.getSession(r.body.id)).toMatchObject({ profile: "chat", achlRunId: null });
  });
});

describe("renderUserResult", () => {
  it("defaults to incomplete and never claims legal validity", () => {
    expect(renderUserResult({ status: "verified", findings: [], limitations: ["l"] })).toEqual({ userStatus: "verified", findingsCount: 0, hasLimitations: true, claimsLegalValidity: false });
    expect(renderUserResult({ status: "weird", findings: ["a", "b"], limitations: [] })).toEqual({ userStatus: "incomplete", findingsCount: 2, hasLimitations: false, claimsLegalValidity: false });
    expect(renderUserResult({ status: "failed", findings: [], limitations: [] }).userStatus).toBe("failed");
  });
});
