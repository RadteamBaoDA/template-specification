import { EventEmitter } from "node:events";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { readFileSync as readFile } from "node:fs";
import { createServer } from "node:https";
import { DatabaseSync } from "node:sqlite";
import type { Express } from "express";
import request from "supertest";
import { WebSocketServer } from "ws";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AgentConnection, type SocketFactory, type SocketOptions } from "../app/agent.js";
import { createApp } from "../app/main.js";
import type { RunService } from "../app/runs.js";
import { ALLOWED_URL, makeFixture, type Fixture } from "./fixtures.js";

type Frame = Record<string, any>;

// Synthetic transport secrets. They must never reach persisted rows.
const TOKEN = "tok-synthetic-agent-bearer-0001";
const ENDPOINT = "wss://agent.test:8443/stream";
const TRUST = { ca: "SYNTHETIC-CA-PEM" };

// tests/fixtures/agent.jsonl: one scripted frame per line, grouped by scenario.
const FIXTURES: { scenario: string; frame: Frame }[] = readFileSync(
  join(import.meta.dirname, "fixtures", "agent.jsonl"),
  "utf8",
)
  .split("\n")
  .filter((line) => line.trim() !== "")
  .map((line) => JSON.parse(line) as { scenario: string; frame: Frame });

function scenario(name: string): Frame[] {
  return FIXTURES.filter((f) => f.scenario === name).map((f) => f.frame);
}

// Scripted stand-in for a ws WebSocket: opens (or refuses) on the next tick, records sent frames.
class FakeSocket extends EventEmitter {
  readonly sent: Frame[] = [];
  closed = false;

  constructor(
    readonly options: SocketOptions,
    refuse: boolean,
  ) {
    super();
    setImmediate(() => {
      if (refuse) this.emit("error", new Error("self-signed certificate in chain"));
      else this.emit("open");
    });
  }

  sendError: Error | undefined;

  send(data: string, cb?: (err?: Error) => void): void {
    this.sent.push(JSON.parse(data) as Frame);
    cb?.(this.sendError);
  }

  terminate(): void {
    this.drop();
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.emit("close");
  }

  receive(frame: object): void {
    this.emit("message", JSON.stringify(frame));
  }

  // Unexpected transport drop, not a close we initiated.
  drop(): void {
    this.closed = true;
    this.emit("close");
  }
}

function harness(refusals: boolean[] = []) {
  const sockets: FakeSocket[] = [];
  const factory: SocketFactory = (_url, options) => {
    const socket = new FakeSocket(options, refusals[sockets.length] ?? false);
    sockets.push(socket);
    return socket;
  };
  return { sockets, factory };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 50));

describe("agent transport and interactions", () => {
  let fx: Fixture;
  let app: Express;
  let runs: RunService;
  let providerId: string;

  beforeEach(() => {
    fx = makeFixture();
    providerId = fx.store.create({ name: "agent-provider", baseUrl: ALLOWED_URL, model: "m", apiKey: null }).id;
    app = createApp(fx.settings, fx.store, { startRun: () => undefined, interactionDeadlineMs: 60_000 });
    runs = app.locals.runs as RunService;
  });

  afterEach(() => {
    fx.close();
  });

  const bearer = () => ({ Authorization: "Bearer " + fx.settings.operatorToken });

  // Reserves a session, connects, prompts once and starts driving events.
  async function start(h: ReturnType<typeof harness>, service: RunService = runs, opts: { livenessMs?: number; backoffMs?: number } = {}) {
    const sid = service.reserve(providerId, "make hello");
    const conn = new AgentConnection();
    await conn.connect(ENDPOINT, TRUST, TOKEN, { socketFactory: h.factory, backoffMs: 1, ...opts });
    conn.prompt("make hello");
    const done = service.drive(sid, conn);
    return { sid, conn, done };
  }

  function persisted(sid: string) {
    return fx.store.readEvents(sid, 0, 1000);
  }

  function ofType(sid: string, type: string) {
    return persisted(sid).filter((e) => e.type === type);
  }

  it("assembles text from deltas, keeps one copy of each, and resumes without duplicates", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    const frames = scenario("text");

    const first = h.sockets[0];
    for (const f of frames.slice(0, 9)) first.receive(f);
    first.drop();
    await settle();

    const second = h.sockets[1];
    expect(second.sent[0]).toEqual({
      type: "resume",
      id: "resume",
      resumeToken: "0123456789abcdef0123456789abcdef",
      afterSeq: 9,
    });
    second.receive(scenario("resume_ok")[0]);
    // Replay from seq 8: seq 8 and 9 are duplicates and must be discarded.
    for (const f of frames.slice(7)) second.receive(f);

    expect(await done).toEqual({ outcome: "completed", errorCode: null });
    expect(ofType(sid, "message.delta").map((e) => (e.data as Frame).delta)).toEqual(["hel", "lo"]);
    expect(ofType(sid, "message.completed").map((e) => e.data)).toEqual([
      { messageId: "m1", contentIndex: 1, text: "hello" },
    ]);
    expect(ofType(sid, "usage.updated").map((e) => e.data)).toEqual([{ inputTokens: 40, outputTokens: 12 }]);
    expect(h.sockets.flatMap((s) => s.sent).filter((f) => f.type === "prompt")).toHaveLength(1);
  });

  it("never persists reasoning, the bearer token or the resume token", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    for (const f of scenario("text")) h.sockets[0].receive(f);
    expect(await done).toEqual({ outcome: "completed", errorCode: null });

    const db = new DatabaseSync(fx.settings.dbPath);
    const rows = JSON.stringify([
      db.prepare("SELECT * FROM events").all(),
      db.prepare("SELECT * FROM sessions").all(),
      db.prepare("SELECT * FROM pending_interactions").all(),
    ]);
    db.close();
    expect(rows).not.toContain("secret reasoning");
    expect(rows).not.toContain("0123456789abcdef");
    expect(rows).not.toContain(TOKEN);
    expect(persisted(sid).length).toBeGreaterThan(0);
  });

  it("maps tool, plan and subagent output without raw results", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    for (const f of scenario("tools")) h.sockets[0].receive(f);
    expect(await done).toEqual({ outcome: "completed", errorCode: null });

    expect(ofType(sid, "tool.finished").map((e) => e.data)).toMatchObject([
      { toolCallId: "c1", name: "read", summary: "read: notes.txt", isError: false },
      { toolCallId: "b1", name: "bash", summary: "bash: exit 1", isError: true },
      { toolCallId: "p1", name: "update_plan", summary: "update_plan", isError: false },
      { toolCallId: "d1", name: "delegate_agent", summary: "delegate_agent: reviewer", isError: false },
    ]);
    expect(ofType(sid, "plan.updated").map((e) => e.data)).toEqual([{ id: "plan", status: "active", summary: "Two steps" }]);
    expect(ofType(sid, "subagent.updated").map((e) => e.data).at(-1)).toEqual({
      id: "d1",
      status: "completed",
      summary: "reviewer, 3 turns",
    });
    const dump = JSON.stringify(persisted(sid));
    expect(dump).not.toContain("SECRET");
  });

  it("keeps usage null when the provider sent none", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    for (const f of scenario("no_usage")) h.sockets[0].receive(f);
    expect(await done).toEqual({ outcome: "completed", errorCode: null });
    expect(ofType(sid, "usage.updated").map((e) => e.data)).toEqual([{ inputTokens: null, outputTokens: null }]);
  });

  it("sends the prompt exactly once across a reconnect and resumes as the first frame", async () => {
    const h = harness();
    const { done } = await start(h);
    const frames = scenario("text");
    for (const f of frames.slice(0, 5)) h.sockets[0].receive(f);
    h.sockets[0].drop();
    await settle();
    h.sockets[1].receive(scenario("resume_ok")[0]);
    for (const f of frames.slice(4)) h.sockets[1].receive(f);
    await done;

    const sent = h.sockets.flatMap((s) => s.sent);
    expect(sent.filter((f) => f.type === "prompt")).toHaveLength(1);
    expect(h.sockets[1].sent[0]).toMatchObject({ type: "resume", afterSeq: 5 });
  });

  it("fails with agent_replay_gap when the resume reports a gap", async () => {
    const h = harness();
    const { done } = await start(h);
    h.sockets[0].receive(scenario("text")[0]);
    h.sockets[0].drop();
    await settle();
    h.sockets[1].receive(scenario("resume_gap")[0]);
    expect(await done).toEqual({ outcome: "failed", errorCode: "agent_replay_gap" });
  });

  it("fails with agent_replay_gap when the resume token is rejected", async () => {
    const h = harness();
    const { done } = await start(h);
    h.sockets[0].receive(scenario("text")[0]);
    h.sockets[0].drop();
    await settle();
    h.sockets[1].receive(scenario("resume_rejected")[0]);
    expect(await done).toEqual({ outcome: "failed", errorCode: "agent_replay_gap" });
  });

  it("retains the length error when adaptive checks end the turn early", async () => {
    const h = harness();
    const {done} = await start(h);
    h.sockets[0].receive({seq:1,type:"event",event:{type:"message_end",message:{role:"assistant",stopReason:"length"}}});
    h.sockets[0].receive({seq:2,type:"event",event:{type:"turn_error",error:"incomplete: response truncated"}});
    expect(await done).toEqual({outcome:"failed",errorCode:"output_truncated"});
  });

  it("keeps only public workflow labels and counters in replay", async () => {
    const h = harness();
    const {sid,done} = await start(h);
    const events = [
      {type:"adaptive_progress", family:"office", stage:"selected", lesson:"PRIVATE"},
      {type:"adaptive_selection", active:4, deferred:2, analysis:"PRIVATE", steps:["PRIVATE"]},
      {type:"adaptive_progress", family:"office", stage:"PRIVATE"},
      {type:"adaptive_progress", family:"office", stage:"semantic_check"},
      {type:"adaptive_progress", family:"general", stage:"analyzing"},
      {type:"adaptive_metrics", requests:2, toolCalls:1, toolErrors:0, checks:1, repairs:0, semantic:{semanticVerified:false,verificationCalls:2,quote:"PRIVATE"}, raw:"PRIVATE"},
      {type:"message_end",message:{role:"assistant",stopReason:"stop"}},
      {type:"agent_end"},
    ];
    events.forEach((event,i) => h.sockets[0].receive({seq:i+1,type:"event",event}));
    await done;
    expect(ofType(sid,"adaptive.progress")).toHaveLength(3);
    expect(ofType(sid,"adaptive.metrics")[0].data).toMatchObject({calls:1,errors:0,semanticVerified:false,verificationCalls:2});
    expect(JSON.stringify(persisted(sid))).not.toContain("PRIVATE");
  });

  it("fails on turn_error", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    for (const f of scenario("turn_error")) h.sockets[0].receive(f);
    expect(await done).toEqual({ outcome: "failed", errorCode: "agent_error" });
    expect(JSON.stringify(persisted(sid))).not.toContain("SECRET-TURN-ERROR");
  });

  it("fails with provider_failed on an assistant error stop reason", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    for (const f of scenario("provider_error")) h.sockets[0].receive(f);
    expect(await done).toEqual({ outcome: "failed", errorCode: "provider_failed" });
    expect(JSON.stringify(persisted(sid))).not.toContain("upstream 500 detail");
  });

  it("reports cancelled when the agent ends after an abort", async () => {
    const h = harness();
    const { done, conn } = await start(h);
    conn.abort();
    expect(h.sockets[0].sent.at(-1)).toEqual({ type: "abort", id: "abort" });
    for (const f of scenario("aborted")) h.sockets[0].receive(f);
    expect(await done).toEqual({ outcome: "cancelled", errorCode: null });
  });

  it("rejects connect when the certificate is not trusted", async () => {
    const conn = new AgentConnection();
    await expect(conn.connect(ENDPOINT, TRUST, TOKEN, { socketFactory: harness([true]).factory })).rejects.toThrow();
  });

  it("forwards one decision, rejects invalid, duplicate and unknown replies", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    const first = h.sockets[0];
    const frames = scenario("permission");
    for (const f of frames.slice(0, 6)) first.receive(f);
    await settle();
    expect(fx.store.getSession(sid)?.status).toBe("waiting");

    const post = (body: object) =>
      request(app).post(`/api/agent/sessions/${sid}/interactions`).set(bearer()).send(body);
    expect((await post({ requestId: "int-0", decision: "bogus" })).status).toBe(422);
    expect((await post({ requestId: "int-404", decision: "allow_once" })).status).toBe(409);
    expect((await post({ requestId: "int-0", decision: "allow_once" })).status).toBe(202);
    expect((await post({ requestId: "int-0", decision: "allow_once" })).status).toBe(409);
    expect(first.sent.filter((f) => f.type === "interaction_response")).toEqual([
      { type: "interaction_response", id: "resp-int-0", requestId: "int-0", decision: "allow_once", text: null, selected: [], remember: false },
    ]);

    for (const f of frames.slice(6)) first.receive(f);
    expect(await done).toEqual({ outcome: "completed", errorCode: null });
    expect(ofType(sid, "interaction.requested")).toHaveLength(1);
    expect(ofType(sid, "interaction.resolved").map((e) => e.data)).toEqual([
      { requestId: "int-0", kind: "permission", status: "answered", decision: "allow_once" },
    ]);
  });

  it("validates question selections against offered choices", async () => {
    const h = harness();
    const { sid } = await start(h);
    for (const f of scenario("question")) h.sockets[0].receive(f);
    await settle();
    expect(ofType(sid, "interaction.requested")[0].data).toMatchObject({
      requestId: "int-1",
      kind: "question",
      decisions: ["submit", "cancel"],
      choices: [
        { id: "a", label: "Alpha" },
        { id: "b", label: "Beta" },
      ],
    });
    const post = (body: object) =>
      request(app).post(`/api/agent/sessions/${sid}/interactions`).set(bearer()).send(body);
    expect((await post({ requestId: "int-1", decision: "submit", selected: ["zzz"] })).status).toBe(422);
    expect((await post({ requestId: "int-1", decision: "submit", selected: ["b"], text: "ok" })).status).toBe(202);
    expect(h.sockets[0].sent.find((f) => f.type === "interaction_response")).toMatchObject({
      requestId: "int-1",
      decision: "submit",
      selected: ["b"],
      text: "ok",
    });
  });

  it("denies an unanswered request at the deadline and ignores the late agent echo", async () => {
    const quick = createApp(fx.settings, fx.store, { startRun: () => undefined, interactionDeadlineMs: 20 })
      .locals.runs as RunService;
    const h = harness();
    const { sid, done } = await start(h, quick);
    const first = h.sockets[0];
    for (const f of scenario("permission").slice(0, 6)) first.receive(f);
    // Wait for the deadline to fire rather than sleeping: drive() schedules the expiry timer
    // asynchronously, so a fixed sleep can start before the 20ms timer exists and lose the race.
    await vi.waitFor(() => expect(first.sent.some((f) => f.type === "interaction_response")).toBe(true));

    expect(first.sent.filter((f) => f.type === "interaction_response")).toEqual([
      expect.objectContaining({ requestId: "int-0", decision: "deny" }),
    ]);
    first.receive(scenario("permission")[6]);
    for (const f of scenario("permission").slice(7)) first.receive(f);
    expect(await done).toEqual({ outcome: "completed", errorCode: null });
    expect(ofType(sid, "interaction.resolved").map((e) => e.data)).toEqual([
      { requestId: "int-0", kind: "permission", status: "expired", decision: "deny" },
    ]);
  });
  const post = (sid: string, body: object) =>
    request(app).post(`/api/agent/sessions/${sid}/interactions`).set(bearer()).send(body);
  const resumeOk = (seq: number) => ({ type: "response", command: "resume", success: true, id: "resume", data: { seq } });
  const P = scenario("permission");
  const T = scenario("text");

  it("F1 cancels when an abort lands during a pending interaction", async () => {
    const h = harness();
    const { done, conn } = await start(h);
    for (const f of P.slice(0, 6)) h.sockets[0].receive(f);
    conn.abort();
    h.sockets[0].receive({ seq: 7, type: "event", event: { type: "tool_execution_end", toolCallId: "b1", toolName: "bash", result: { content: [], details: {} }, isError: true } });
    h.sockets[0].receive({ seq: 8, type: "event", event: { type: "message_end", message: { role: "assistant", content: [], stopReason: "toolUse" } } });
    h.sockets[0].receive({ seq: 9, type: "event", event: { type: "agent_end", messages: [] } });
    expect(await done).toEqual({ outcome: "cancelled", errorCode: null });
  });

  it("F2 persists only allowlisted tool arguments", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    const s0 = h.sockets[0];
    s0.receive(T[0]);
    s0.receive({ seq: 2, type: "event", event: { type: "tool_execution_start", toolCallId: "w1", toolName: "write", args: { path: "a.txt", content: "SECRET-CONTENT" } } });
    s0.receive({ seq: 3, type: "event", event: { type: "tool_execution_start", toolCallId: "x1", toolName: "custom_tool", args: { token: "SECRET-CONTENT" } } });
    s0.receive({ seq: 4, type: "event", event: { type: "agent_end", messages: [] } });
    await done;
    expect(ofType(sid, "tool.started").map((e) => (e.data as Frame).summary)).toEqual(["write: a.txt", "custom_tool"]);
    const db = new DatabaseSync(fx.settings.dbPath);
    const rows = JSON.stringify([db.prepare("SELECT * FROM events").all(), db.prepare("SELECT * FROM pending_interactions").all()]);
    db.close();
    expect(rows).not.toContain("SECRET-CONTENT");
  });

  it("F3 summarizes title and description and forwards interaction flags", async () => {
    const h = harness();
    const { sid } = await start(h);
    for (const f of P.slice(0, 6)) h.sockets[0].receive(f);
    await settle();
    expect(ofType(sid, "interaction.requested")[0].data).toMatchObject({
      summary: "Allow bash?: Run shell command: echo hi",
      multiSelect: false,
      allowFreeText: true,
    });
  });

  it("F3 enforces multiSelect and allowFreeText on replies", async () => {
    const h = harness();
    const { sid } = await start(h);
    const s0 = h.sockets[0];
    const req = (requestId: string, kind: string, multiSelect: boolean, allowFreeText: boolean, seq: number) => ({
      seq, type: "interaction_request",
      request: { requestId, kind, title: "t", options: [{ id: "a", label: "A" }, { id: "b", label: "B" }], multiSelect, allowFreeText },
    });
    s0.receive(T[0]);
    s0.receive(req("q-single", "question", false, false, 2));
    s0.receive(req("p-notext", "permission", false, false, 3));
    await settle();
    expect((await post(sid, { requestId: "q-single", decision: "submit", selected: ["a", "b"] })).status).toBe(422);
    expect((await post(sid, { requestId: "p-notext", decision: "allow_once", text: "hello" })).status).toBe(422);
    expect((await post(sid, { requestId: "q-single", decision: "submit", selected: ["a"], text: "x" })).status).toBe(422);
    expect((await post(sid, { requestId: "q-single", decision: "submit" })).status).toBe(422);
    expect((await post(sid, { requestId: "q-single", decision: "submit", selected: ["a"] })).status).toBe(202);
  });

  it("F4 fails the run when a sent reply is never acknowledged after resume", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    for (const f of P.slice(0, 6)) h.sockets[0].receive(f);
    await settle();
    expect((await post(sid, { requestId: "int-0", decision: "allow_once" })).status).toBe(202);
    h.sockets[0].drop();
    await settle();
    h.sockets[1].receive(resumeOk(7));
    h.sockets[1].receive({ ...P[6], seq: 7 });
    expect(await done).toEqual({ outcome: "failed", errorCode: "agent_error" });
    expect(h.sockets[1].sent.filter((f) => f.type === "interaction_response" || f.type === "prompt")).toEqual([]);
  });

  it("F4 keeps the run when the replay contains the acknowledgement", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    for (const f of P.slice(0, 6)) h.sockets[0].receive(f);
    await settle();
    expect((await post(sid, { requestId: "int-0", decision: "allow_once" })).status).toBe(202);
    h.sockets[0].drop();
    await settle();
    h.sockets[1].receive(resumeOk(9));
    h.sockets[1].receive({ seq: 7, type: "response", command: "interaction_response", success: true, id: "resp-int-0", data: {} });
    h.sockets[1].receive({ ...P[6], seq: 8 });
    h.sockets[1].receive({ ...P[7], seq: 9 });
    expect(await done).toEqual({ outcome: "completed", errorCode: null });
  });

  it("F4 fails when the send callback reports an error", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    for (const f of P.slice(0, 6)) h.sockets[0].receive(f);
    await settle();
    h.sockets[0].sendError = new Error("socket closing");
    await post(sid, { requestId: "int-0", decision: "allow_once" });
    expect(await done).toEqual({ outcome: "failed", errorCode: "agent_error" });
  });

  it("F5 terminates a silent socket and reconnects; activity resets the timer", async () => {
    const h = harness();
    const { conn, done } = await start(h, runs, { livenessMs: 40 });
    h.sockets[0].receive(T[0]);
    for (let i = 0; i < 5; i++) {
      await new Promise((resolve) => setTimeout(resolve, 15));
      h.sockets[0].emit("ping");
    }
    expect(h.sockets).toHaveLength(1);
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(h.sockets.length).toBeGreaterThanOrEqual(2);
    expect(h.sockets[1].sent[0]).toMatchObject({ type: "resume" });
    conn.fail("agent_error");
    await done;
  });

  it("F6 backs off exponentially between reconnect attempts", async () => {
    const h = harness([false, true, true, true]);
    const { done } = await start(h, runs, { backoffMs: 20 });
    h.sockets[0].receive(T[0]);
    const t0 = Date.now();
    h.sockets[0].drop();
    expect(await done).toEqual({ outcome: "failed", errorCode: "agent_disconnected" });
    expect(Date.now() - t0).toBeGreaterThanOrEqual(130);
  });

  it("F7 answers 409 agent_reconnecting while the socket is down and succeeds afterwards", async () => {
    const h = harness();
    const { sid } = await start(h);
    for (const f of P.slice(0, 6)) h.sockets[0].receive(f);
    await settle();
    h.sockets[0].drop();
    const res = await post(sid, { requestId: "int-0", decision: "allow_once" });
    expect(res.status).toBe(409);
    expect(res.body).toEqual({ error: "agent_reconnecting" });
    expect(fx.store.getInteraction(sid, "int-0")?.status).toBe("pending");
    expect(fx.store.getSession(sid)?.status).toBe("waiting");
    await settle();
    expect((await post(sid, { requestId: "int-0", decision: "allow_once" })).status).toBe(202);
  });

  it("F7 retries the deadline denial after a reconnect", async () => {
    const quick = createApp(fx.settings, fx.store, { startRun: () => undefined, interactionDeadlineMs: 20 }).locals.runs as RunService;
    const h = harness();
    const { sid } = await start(h, quick, { backoffMs: 50 });
    for (const f of P.slice(0, 6)) h.sockets[0].receive(f);
    h.sockets[0].drop();
    await new Promise((resolve) => setTimeout(resolve, 200));
    expect(fx.store.getSession(sid)?.status).not.toBe("failed");
    expect(h.sockets[1].sent.filter((f) => f.type === "interaction_response")).toEqual([
      expect.objectContaining({ requestId: "int-0", decision: "deny" }),
    ]);
  });

  it("F8 passes strict TLS options and the bearer header to the socket factory", async () => {
    const h = harness();
    const conn = new AgentConnection();
    await conn.connect(ENDPOINT, { ca: "CA-PEM", servername: "agent.internal" }, TOKEN, { socketFactory: h.factory });
    expect(h.sockets[0].options).toEqual({
      ca: "CA-PEM",
      servername: "agent.internal",
      rejectUnauthorized: true,
      headers: { authorization: `Bearer ${TOKEN}` },
    });
  });

  describe("real ws transport", () => {
    const certs = join(import.meta.dirname, "fixtures", "certs");
    const read = (name: string) => readFile(join(certs, name));
    let server: ReturnType<typeof createServer>;
    let url = "";
    let seenAuth: (string | undefined)[] = [];

    beforeEach(async () => {
      seenAuth = [];
      server = createServer({ key: read("server.key"), cert: read("server.pem") });
      const wss = new WebSocketServer({
        server,
        verifyClient: (info, cb) => {
          seenAuth.push(info.req.headers.authorization);
          if (info.req.headers.authorization === `Bearer ${TOKEN}`) cb(true);
          else cb(false, 401, "unauthorized");
        },
      });
      wss.on("connection", (ws) => {
        ws.send(JSON.stringify(T[0]));
        ws.on("message", () => ws.send(JSON.stringify({ seq: 2, type: "event", event: { type: "agent_end", messages: [] } })));
      });
      await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
      url = `wss://127.0.0.1:${(server.address() as { port: number }).port}/stream`;
    });

    afterEach(async () => {
      server.closeAllConnections();
      await new Promise((resolve) => server.close(resolve));
    });

    it("rejects a server certificate signed by an untrusted CA", async () => {
      await expect(new AgentConnection().connect(url, { ca: read("ca2.pem"), servername: "localhost" }, TOKEN)).rejects.toThrow();
    });

    it("rejects when the server answers 401 on upgrade", async () => {
      await expect(new AgentConnection().connect(url, { ca: read("ca1.pem"), servername: "localhost" }, "wrong-token")).rejects.toThrow();
      expect(seenAuth).toEqual(["Bearer wrong-token"]);
    });

    it("connects with the right CA and token and receives session_started", async () => {
      const conn = new AgentConnection();
      await conn.connect(url, { ca: read("ca1.pem"), servername: "localhost" }, TOKEN);
      const first = await conn.outputs().next();
      expect(first.value).toEqual({ kind: "terminal", outcome: "failed", errorCode: "missing_final_answer" });
      expect(seenAuth).toEqual([`Bearer ${TOKEN}`]);
      expect((conn as unknown as { resumeToken: string }).resumeToken).toBe("0123456789abcdef0123456789abcdef");
    });
  });

  it("F9 releases a request whose answer the agent rejected", async () => {
    const h = harness();
    const { sid } = await start(h);
    for (const f of P.slice(0, 6)) h.sockets[0].receive(f);
    await settle();
    await post(sid, { requestId: "int-0", decision: "allow_once" });
    h.sockets[0].receive({ seq: 7, type: "response", command: "interaction_response", success: false, id: "resp-int-0", error: "No pending interaction found" });
    await settle();
    expect(ofType(sid, "interaction.resolved").map((e) => e.data)).toEqual([{ requestId: "int-0", kind: "permission", status: "failed" }]);
    expect(fx.store.getInteraction(sid, "int-0")?.status).toBe("resolved");
    expect(fx.store.getSession(sid)?.status).toBe("running");
  });

  it.each([["length","output_truncated"], ["toolUse","unfinished_tool_turn"], ["pending","missing_final_answer"]])("rejects terminal %s", async (stopReason,errorCode) => {
    const h = harness();
    const {done} = await start(h);
    h.sockets[0].receive({seq:1,type:"event",event:{type:"message_end",message:{role:"assistant",stopReason}}});
    h.sockets[0].receive({seq:2,type:"event",event:{type:"agent_end"}});
    expect(await done).toEqual({outcome:"failed",errorCode});
  });

  it("emits changed progress and bounded shell metrics without raw output", async () => {
    const h = harness();
    const {sid,done} = await start(h);
    const tool = {toolName:"bash",toolCallId:"c"};
    for (const [i,text] of ["hello","hello","hello SECRET"].entries()) {
      h.sockets[0].receive({seq:i+1,type:"event",event:{...tool,type:"tool_execution_update",partialResult:{content:[{type:"text",text}]}}});
    }
    h.sockets[0].receive({seq:4,type:"event",event:{...tool,type:"tool_execution_end",durationMs:32,result:{details:{exitCode:0},content:[{type:"text",text:"SECRET"}]}}});
    h.sockets[0].receive({seq:5,type:"event",event:{type:"agent_end"}});
    await done;
    expect(ofType(sid,"tool.updated")).toHaveLength(2);
    expect(ofType(sid,"tool.finished")[0].data).toMatchObject({durationMs:32,exitCode:0,outputBytes:6});
    expect(JSON.stringify(persisted(sid))).not.toContain("SECRET");
  });

  it("coalesces identical tool updates", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    for (const f of scenario("tools").slice(0, 5)) h.sockets[0].receive(f);
    const upd = (seq: number) => ({ seq, type: "event", event: { type: "tool_execution_update", toolCallId: "c1", toolName: "read", args: { path: "notes.txt" }, partialResult: {} } });
    h.sockets[0].receive(upd(6));
    h.sockets[0].receive(upd(7));
    h.sockets[0].receive({ seq: 8, type: "event", event: { type: "agent_end", messages: [] } });
    await done;
    expect(ofType(sid, "tool.updated")).toHaveLength(1);
  });

  it("F11 reports agent_disconnected when the socket drops before session_started", async () => {
    const h = harness();
    const { done } = await start(h);
    h.sockets[0].drop();
    expect(await done).toEqual({ outcome: "failed", errorCode: "agent_disconnected" });
  });

  it("F12 survives two reconnects with repeated frames without duplicating output", async () => {
    const h = harness();
    const { sid, done } = await start(h);
    for (const f of T.slice(0, 9)) h.sockets[0].receive(f);
    h.sockets[0].drop();
    await settle();
    h.sockets[1].receive(resumeOk(10));
    for (const f of T.slice(7, 10)) h.sockets[1].receive(f);
    h.sockets[1].drop();
    await settle();
    h.sockets[2].receive(resumeOk(T.length));
    for (const f of T.slice(8)) h.sockets[2].receive(f);
    expect(await done).toEqual({ outcome: "completed", errorCode: null });
    expect(ofType(sid, "message.delta").map((e) => (e.data as Frame).delta)).toEqual(["hel", "lo"]);
    expect(ofType(sid, "message.completed")).toHaveLength(1);
    expect(h.sockets.flatMap((s) => s.sent).filter((f) => f.type === "prompt")).toHaveLength(1);
  });

  it("F13 fails with prompt_rejected when the agent rejects the prompt", async () => {
    const h = harness();
    const { done } = await start(h);
    h.sockets[0].receive({ seq: 1, type: "response", command: "prompt", success: false, id: "prompt", error: "Agent is already streaming" });
    expect(await done).toEqual({ outcome: "failed", errorCode: "prompt_rejected" });
  });

});
