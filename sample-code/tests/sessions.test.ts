import { once } from "node:events";
import type { Server } from "node:http";
import type { AddressInfo } from "node:net";
import type { Express } from "express";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createApp, type AppOptions } from "../app/main.js";
import { isLiveRun, type RunService } from "../app/runs.js";
import { ProviderStore } from "../app/store.js";
import { ALLOWED_URL, SYNTHETIC_KEY, makeFixture, type Fixture } from "./fixtures.js";

interface Ev {
  seq: number;
  type: string;
  data: unknown;
}

// Minimal SSE reader over fetch(); comment blocks (heartbeats) are visible via block().
class SseReader {
  private buffer = "";
  private readonly decoder = new TextDecoder();
  private readonly reader: ReadableStreamDefaultReader<Uint8Array>;

  constructor(body: ReadableStream<Uint8Array>) {
    this.reader = body.getReader();
  }

  async block(): Promise<string | null> {
    for (;;) {
      const end = this.buffer.indexOf("\n\n");
      if (end >= 0) {
        const block = this.buffer.slice(0, end);
        this.buffer = this.buffer.slice(end + 2);
        return block;
      }
      const { value, done } = await this.reader.read();
      if (done) return null;
      this.buffer += this.decoder.decode(value, { stream: true });
    }
  }

  async event(): Promise<Ev | null> {
    for (;;) {
      const block = await this.block();
      if (block === null) return null;
      if (block.startsWith(":")) continue;
      const line = block.split("\n").find((l) => l.startsWith("data: "));
      return JSON.parse(line!.slice("data: ".length)) as Ev;
    }
  }

  async readAll(): Promise<number[]> {
    const seqs: number[] = [];
    for (let ev = await this.event(); ev !== null; ev = await this.event()) seqs.push(ev.seq);
    return seqs;
  }
}

describe("agent sessions and SSE events", () => {
  let fx: Fixture;
  let app: Express;
  let providerId: string;
  let server: Server | undefined;
  let base = "";

  const bearer = () => ({ Authorization: "Bearer " + fx.settings.operatorToken });

  // The run is paused: startRun records nothing and does nothing.
  function build(options: AppOptions = {}): Express {
    return createApp(fx.settings, fx.store, { startRun: () => undefined, ...options });
  }

  function runs(): RunService {
    return app.locals.runs as RunService;
  }

  function send(message: string) {
    return request(app).post("/api/agent/sessions").set(bearer()).send({ providerId, message });
  }

  function finishDone(id: string) {
    runs().finish(id, { outcome: "completed", cleanup: "done", errorCode: null });
  }

  // Reserves one session through the service and appends `count` deltas to it.
  function sessionWithEvents(count: number): string {
    const id = runs().reserve(providerId, "prompt");
    for (let i = 0; i < count; i++) runs().append(id, "message.delta", { i });
    return id;
  }

  async function listen(target: Express): Promise<void> {
    server = target.listen(0, "127.0.0.1");
    await once(server, "listening");
    base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  }

  async function stream(sessionId: string, opts: { after?: string; lastEventId?: string } = {}) {
    const query = opts.after !== undefined ? `?after=${opts.after}` : "";
    const headers: Record<string, string> = { ...bearer() };
    if (opts.lastEventId !== undefined) headers["Last-Event-ID"] = opts.lastEventId;
    const controller = new AbortController();
    const res = await fetch(`${base}/api/agent/sessions/${sessionId}/events${query}`, {
      headers,
      signal: controller.signal,
    });
    return { res, reader: new SseReader(res.body!), abort: () => controller.abort() };
  }

  beforeEach(() => {
    fx = makeFixture();
    providerId = fx.store.create({ name: "Primary", baseUrl: ALLOWED_URL, model: "model-a", apiKey: SYNTHETIC_KEY }).id;
    app = build();
  });

  afterEach(async () => {
    if (server) {
      server.closeAllConnections();
      await new Promise<void>((resolve) => server!.close(() => resolve()));
      server = undefined;
    }
    fx.close();
  });

  it("accepts exactly one of two concurrent sends", async () => {
    const replies = await Promise.all([send("one"), send("two")]);
    expect(replies.map((r) => r.status).sort()).toEqual([202, 409]);
    const busy = replies.find((r) => r.status === 409)!;
    expect(busy.body).toEqual({ error: "slot_busy" });
  });

  it("rejects a blank message without holding the slot", async () => {
    const blank = await send("   ");
    expect(blank.status).toBe(422);
    expect(blank.body).toEqual({ error: "invalid_message" });
    expect((await send("ok")).status).toBe(202);
  });

  it("blocks deleting a reserved provider until the slot is released", async () => {
    const sent = await send("work");
    expect(sent.status).toBe(202);

    const busy = await request(app).delete(`/api/providers/${providerId}`).set(bearer());
    expect(busy.status).toBe(409);
    expect(busy.body).toEqual({ error: "provider_in_use" });

    finishDone(sent.body.id);
    const free = await request(app).delete(`/api/providers/${providerId}`).set(bearer());
    expect(free.status).toBe(204);
  });

  it("resumes from the higher cursor", async () => {
    const id = sessionWithEvents(4);
    await listen(app);

    const s = await stream(id, { after: "1", lastEventId: "2" });
    expect(s.res.status).toBe(200);
    expect(s.res.headers.get("content-type")).toContain("text/event-stream");
    expect(s.res.headers.get("cache-control")).toBe("no-cache");

    const ids: number[] = [];
    for (let i = 0; i < 2; i++) ids.push((await s.reader.event())!.seq);
    s.abort();
    expect(ids).toEqual([3, 4]);
  });

  it("delivers tailing events to two subscribers", async () => {
    const id = sessionWithEvents(0);
    await listen(app);

    const a = await stream(id);
    const b = await stream(id);
    runs().append(id, "message.delta", { text: "first" });
    expect((await a.reader.event())!.seq).toBe(1);
    expect((await b.reader.event())!.seq).toBe(1);

    runs().append(id, "message.delta", { text: "second" });
    finishDone(id);
    expect(await a.reader.readAll()).toEqual([2, 3]);
    expect(await b.reader.readAll()).toEqual([2, 3]);
  });

  it("replays a 201-event backlog in order across pages, then ends after run.finished", async () => {
    const id = sessionWithEvents(200);
    finishDone(id);
    await listen(app);

    const s = await stream(id, { after: "0" });
    const seqs = await s.reader.readAll();
    expect(seqs).toEqual(Array.from({ length: 201 }, (_, i) => i + 1));
  });

  it("sends a heartbeat while idle", async () => {
    const id = sessionWithEvents(0);
    app = build({ heartbeatMs: 20 });
    await listen(app);

    const s = await stream(id);
    expect(await s.reader.block()).toBe(": hb");
    s.abort();
  });

  it("client disconnect releases only its subscription", async () => {
    const id = sessionWithEvents(0);
    await listen(app);

    const s = await stream(id);
    runs().append(id, "message.delta", { text: "a" });
    expect((await s.reader.event())!.seq).toBe(1);
    s.abort();
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(runs().append(id, "message.delta", { text: "b" })).toBe(2);
    expect(runs().append(id, "message.delta", { text: "c" })).toBe(3);
    expect(isLiveRun(fx.store, id)).toBe(true);
    expect(runs().finish(id, { outcome: "completed", cleanup: "done", errorCode: null })).toBe(4);
  });

  it("lists newest first and replays events after a restart", async () => {
    const first = sessionWithEvents(2);
    finishDone(first);
    const second = sessionWithEvents(1);

    const store2 = new ProviderStore(fx.settings.dbPath, fx.settings.masterKey, fx.settings);
    try {
      const restarted = createApp(fx.settings, store2);
      await listen(restarted);

      const list = await request(restarted).get("/api/agent/sessions").set(bearer());
      expect(list.status).toBe(200);
      expect(list.body.map((s: { id: string }) => s.id)).toEqual([second, first]);

      const s = await stream(first);
      expect(await s.reader.readAll()).toEqual([1, 2, 3]);
    } finally {
      store2.close();
    }
  });

  it("keeps the slot busy after a pending cleanup until it is confirmed", async () => {
    const sent = await send("work");
    const id: string = sent.body.id;
    runs().finish(id, { outcome: "failed", cleanup: "pending", errorCode: "timeout" });
    expect(isLiveRun(fx.store, id)).toBe(false);

    const detail = await request(app).get(`/api/agent/sessions/${id}`).set(bearer());
    expect(detail.body).toMatchObject({ status: "failed", outcome: "failed", cleanup: "pending", errorCode: "timeout" });
    expect((await send("again")).status).toBe(409);

    runs().confirmCleanup(id);
    expect((await send("again")).status).toBe(202);
  });

  it("keeps the model label after the provider is deleted", async () => {
    const sent = await send("work");
    const id: string = sent.body.id;
    finishDone(id);

    const del = await request(app).delete(`/api/providers/${providerId}`).set(bearer());
    expect(del.status).toBe(204);

    const detail = await request(app).get(`/api/agent/sessions/${id}`).set(bearer());
    expect(detail.status).toBe(200);
    expect(detail.body.modelLabel).toBe("Primary / model-a");
  });

  it("returns 404 for unknown sessions and their event streams", async () => {
    expect((await request(app).get("/api/agent/sessions/missing").set(bearer())).status).toBe(404);
    expect((await request(app).get("/api/agent/sessions/missing/events").set(bearer())).status).toBe(404);
  });
});
