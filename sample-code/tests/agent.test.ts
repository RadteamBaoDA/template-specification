import { EventEmitter } from "node:events";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { Express } from "express";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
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

  send(data: string): void {
    this.sent.push(JSON.parse(data) as Frame);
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

const settle = () => new Promise((resolve) => setTimeout(resolve, 10));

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
  async function start(h: ReturnType<typeof harness>, service: RunService = runs) {
    const sid = service.reserve(providerId, "make hello");
    const conn = new AgentConnection();
    await conn.connect(ENDPOINT, TRUST, TOKEN, { socketFactory: h.factory });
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

    expect(ofType(sid, "tool.finished").map((e) => e.data)).toEqual([
      { toolCallId: "c1", name: "read", summary: 'read: {"path":"notes.txt"}', isError: false },
      { toolCallId: "b1", name: "bash", summary: 'bash: {"command":"exit 1"}', isError: true },
      { toolCallId: "p1", name: "update_plan", summary: 'update_plan: {"items":[]}', isError: false },
      { toolCallId: "d1", name: "delegate_agent", summary: 'delegate_agent: {"agent":"reviewer","task":"check the diff"}', isError: false },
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
    await new Promise((resolve) => setTimeout(resolve, 60));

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
});
