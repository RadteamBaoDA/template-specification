import { EventEmitter } from "node:events";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { SocketOptions, SocketFactory } from "../app/agent.js";
import { createApp, type Settings } from "../app/main.js";
import { GrantStore } from "../app/proxy.js";
import { RunLifecycle, type RunService } from "../app/runs.js";
import { ProviderStore } from "../app/store.js";
import { AmbiguousCreateError, type ProvisionOptions, type RunSandbox, type SandboxClient } from "../app/sandbox.js";
import { ALLOWED_URL, makeFixture, type Fixture } from "./fixtures.js";

type Frame = Record<string, any>;

// Synthetic transport secrets only.
const TOKEN = "tok-synthetic-agent-bearer-lifecycle";
const CA = "SYNTHETIC-CA-PEM";
const TTL_MS = 20 * 60_000;
const GRACE_MS = 60_000;

const FIXTURES: { scenario: string; frame: Frame }[] = readFileSync(join(import.meta.dirname, "fixtures", "agent.jsonl"), "utf8")
  .split("\n")
  .filter((line) => line.trim() !== "")
  .map((line) => JSON.parse(line) as { scenario: string; frame: Frame });

function scenario(name: string): Frame[] {
  return FIXTURES.filter((f) => f.scenario === name).map((f) => f.frame);
}

// Scripted agent socket: opens on the next tick, records what the backend writes.
class FakeSocket extends EventEmitter {
  readonly sent: Frame[] = [];
  private closed = false;

  constructor(readonly options: SocketOptions) {
    super();
    setImmediate(() => this.emit("open"));
  }

  send(data: string, cb?: (err?: Error) => void): void {
    this.sent.push(JSON.parse(data) as Frame);
    cb?.();
  }

  terminate(): void {
    this.close();
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.emit("close");
  }

  receive(frame: object): void {
    this.emit("message", JSON.stringify(frame));
  }
}

// Fake OpenSandbox: label lookup, deletion and create outcomes are all scripted per test.
class FakeSandbox implements SandboxClient {
  // Server-side inventory: sandbox id -> run label.
  readonly live = new Map<string, string>();
  readonly creates: string[] = [];
  readonly provisions: { id: string; opts: ProvisionOptions }[] = [];
  readonly destroyCalls: string[] = [];
  readonly findCalls: string[] = [];
  destroyFailures = 0;
  findFails = false;
  seq = 0;

  createImpl: (runId: string, signal: AbortSignal) => Promise<{ id: string }> = async (runId) => {
    const id = `sbx-${this.seq++}`;
    this.live.set(id, runId);
    return { id };
  };

  provisionImpl: (id: string, opts: ProvisionOptions) => Promise<RunSandbox> = (id, opts) =>
    new Promise((resolve, reject) => {
      const timer = setTimeout(() => resolve(material(id)), 5);
      opts.signal.addEventListener("abort", () => {
        clearTimeout(timer);
        reject(new Error("aborted"));
      });
    });

  create(runId: string, signal: AbortSignal): Promise<{ id: string }> {
    this.creates.push(runId);
    return this.createImpl(runId, signal);
  }

  provision(id: string, opts: ProvisionOptions): Promise<RunSandbox> {
    this.provisions.push({ id, opts });
    return this.provisionImpl(id, opts);
  }

  async findByRun(runId: string): Promise<string[]> {
    this.findCalls.push(runId);
    if (this.findFails) throw new Error("server unreachable");
    return [...this.live].filter(([, label]) => label === runId).map(([id]) => id);
  }

  async destroy(id: string): Promise<void> {
    this.destroyCalls.push(id);
    if (this.destroyFailures > 0) {
      this.destroyFailures--;
      throw new Error("delete not confirmed");
    }
    this.live.delete(id);
  }
}

function material(id: string): RunSandbox {
  return { id, wssUrl: "wss://sbx.test:8443/stream", ca: CA, servername: "sbx.test", agentToken: TOKEN };
}

async function until(cond: () => boolean, ms = 2000): Promise<void> {
  const started = Date.now();
  while (!cond()) {
    if (Date.now() - started > ms) throw new Error("condition not reached");
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
}

describe("run lifecycle, cleanup and recovery", () => {
  let fx: Fixture;
  let providerId: string;
  let sandbox: FakeSandbox;
  let sockets: FakeSocket[];
  let socketFactory: SocketFactory;
  let grants: GrantStore;
  let now: number;
  let lifecycles: RunLifecycle[];
  let stores: ProviderStore[];

  beforeEach(() => {
    fx = makeFixture();
    providerId = fx.store.create({ name: "lifecycle-provider", baseUrl: ALLOWED_URL, model: "m-1", apiKey: null }).id;
    sandbox = new FakeSandbox();
    sockets = [];
    socketFactory = (_url, options) => {
      const s = new FakeSocket(options);
      sockets.push(s);
      return s;
    };
    grants = new GrantStore();
    now = Date.now();
    lifecycles = [];
    stores = [];
  });

  afterEach(() => {
    for (const l of lifecycles) l.dispose();
    for (const s of stores) {
      try {
        s.close();
      } catch {
        // already closed by the test
      }
    }
    fx.close();
  });

  const bearerHeader = () => ({ Authorization: "Bearer " + fx.settings.operatorToken });

  // One "process": a store on the shared database, an app, and a lifecycle wired to the fakes.
  function boot(store: ProviderStore = fx.store, extra: { startupMs?: number; totalMs?: number } = {}) {
    if (store !== fx.store) stores.push(store);
    let lifecycle!: RunLifecycle;
    const app = createApp(fx.settings as Settings, store, {
      startRun: (id) => lifecycle.startRun(id),
      stopRun: (id) => lifecycle.stop(id),
      interactionDeadlineMs: 60_000,
    });
    const runs = app.locals.runs as RunService;
    lifecycle = new RunLifecycle({
      store,
      runs,
      grants,
      sandbox,
      proxyBaseUrl: "http://sandbox-proxy.test:8788/v1",
      socketFactory,
      clock: () => now,
      retryMs: 1e9,
      startupMs: extra.startupMs ?? 5_000,
      totalMs: extra.totalMs ?? 5_000,
    });
    lifecycles.push(lifecycle);
    return { app, runs, lifecycle, store };
  }

  const statusOf = (store: ProviderStore, sid: string) => store.getSession(sid)!;

  it("cleans up a sandbox created after stop", async () => {
    let finishCreate!: (id: string) => void;
    sandbox.createImpl = (runId) =>
      new Promise<{ id: string }>((resolve) => {
        finishCreate = (id) => {
          sandbox.live.set(id, runId);
          resolve({ id });
        };
      });
    const { runs, lifecycle, store } = boot();
    const sid = runs.reserve(providerId, "make hello");
    await until(() => sandbox.creates.length === 1);

    lifecycle.stop(sid);
    finishCreate("late-id");
    await until(() => statusOf(store, sid).finishedAt !== null);

    expect(sockets).toEqual([]);
    expect(sandbox.provisions).toEqual([]);
    expect(sandbox.destroyCalls).toEqual(["late-id"]);
    expect(statusOf(store, sid)).toMatchObject({ status: "cancelled", outcome: "cancelled", cleanup: "done" });
  });

  it("cancels and destroys when stop arrives during provision", async () => {
    sandbox.provisionImpl = (_id, opts) => new Promise((_resolve, reject) => opts.signal.addEventListener("abort", () => reject(new Error("aborted"))));
    const { runs, lifecycle, store } = boot();
    const sid = runs.reserve(providerId, "make hello");
    await until(() => sandbox.provisions.length === 1);
    const bearer = sandbox.provisions[0].opts.bearer;
    expect(grants.lookup(bearer)).toBeDefined();

    lifecycle.stop(sid);
    await until(() => statusOf(store, sid).finishedAt !== null);

    expect(sockets).toEqual([]);
    expect(sandbox.destroyCalls).toEqual(["sbx-0"]);
    expect(grants.lookup(bearer)).toBeUndefined();
    expect(statusOf(store, sid)).toMatchObject({ outcome: "cancelled", cleanup: "done" });
  });

  it("cancels and destroys when stop arrives while waiting for permission", async () => {
    const { runs, lifecycle, store } = boot();
    const sid = runs.reserve(providerId, "make hello");
    await until(() => sockets.length === 1 && sockets[0].sent.some((f) => f.type === "prompt"));
    for (const f of scenario("permission").slice(0, 6)) sockets[0].receive(f);
    await until(() => statusOf(store, sid).status === "waiting");

    lifecycle.stop(sid);
    await until(() => statusOf(store, sid).finishedAt !== null);

    expect(sockets[0].sent.some((f) => f.type === "abort")).toBe(true);
    expect(sandbox.destroyCalls).toEqual(["sbx-0"]);
    expect(statusOf(store, sid)).toMatchObject({ outcome: "cancelled", cleanup: "done" });
  });

  it("keeps the slot busy after a failed delete until a restarted process confirms absence (AC-06)", async () => {
    const first = boot();
    sandbox.destroyFailures = 10;
    const sid = first.runs.reserve(providerId, "make hello");
    await until(() => sockets.length === 1 && sockets[0].sent.some((f) => f.type === "prompt"));
    first.lifecycle.stop(sid);
    await until(() => statusOf(fx.store, sid).finishedAt !== null);
    expect(statusOf(fx.store, sid)).toMatchObject({ outcome: "cancelled", cleanup: "pending" });

    const blocked = await request(first.app).post("/api/agent/sessions").set(bearerHeader()).send({ providerId, message: "again" });
    expect(blocked.status).toBe(409);

    // New process on the same database; the server now answers deletes.
    sandbox.destroyFailures = 0;
    const restarted = new ProviderStore(fx.settings.dbPath, fx.settings.masterKey, fx.settings);
    const second = boot(restarted);
    await second.lifecycle.recover();

    expect(statusOf(restarted, sid)).toMatchObject({ cleanup: "done" });
    expect(sandbox.live.size).toBe(0);
    const next = await request(second.app).post("/api/agent/sessions").set(bearerHeader()).send({ providerId, message: "again" });
    expect(next.status).toBe(202);
    second.lifecycle.stop(next.body.id);
  });

  it("marks an interrupted running session failed and releases the slot only after reconciled absence", async () => {
    const first = boot();
    const sid = first.runs.reserve(providerId, "make hello");
    await until(() => sockets.length === 1 && sockets[0].sent.some((f) => f.type === "prompt"));
    expect(sandbox.live.size).toBe(1);

    // Crash: the process disappears without finishing the run.
    first.lifecycle.dispose();

    const restarted = new ProviderStore(fx.settings.dbPath, fx.settings.masterKey, fx.settings);
    const second = boot(restarted);
    sandbox.destroyFailures = 1;
    await second.lifecycle.recover();
    // The first attempt could not confirm absence: the slot stays held.
    expect(statusOf(restarted, sid)).toMatchObject({ status: "failed", outcome: "failed", errorCode: "interrupted", cleanup: "pending" });
    const held = await request(second.app).post("/api/agent/sessions").set(bearerHeader()).send({ providerId, message: "again" });
    expect(held.status).toBe(409);

    await second.lifecycle.recover();
    expect(statusOf(restarted, sid)).toMatchObject({ errorCode: "interrupted", cleanup: "done" });
    expect(sandbox.live.size).toBe(0);
    const next = await request(second.app).post("/api/agent/sessions").set(bearerHeader()).send({ providerId, message: "again" });
    expect(next.status).toBe(202);
    second.lifecycle.stop(next.body.id);
  });

  it("holds the slot after an ambiguous create, never repeats create, and releases only after TTL plus grace", async () => {
    sandbox.createImpl = async () => {
      throw new AmbiguousCreateError("create outcome unknown");
    };
    const { runs, lifecycle, store, app } = boot();
    const sid = runs.reserve(providerId, "make hello");
    await until(() => statusOf(store, sid).finishedAt !== null);
    expect(statusOf(store, sid)).toMatchObject({ outcome: "failed", errorCode: "sandbox_create_ambiguous", cleanup: "pending" });

    // Immediate empty lookup is inconclusive.
    await lifecycle.recover();
    expect(statusOf(store, sid).cleanup).toBe("pending");
    const blocked = await request(app).post("/api/agent/sessions").set(bearerHeader()).send({ providerId, message: "again" });
    expect(blocked.status).toBe(409);

    now += TTL_MS + GRACE_MS + 1;
    await lifecycle.recover();
    expect(statusOf(store, sid).cleanup).toBe("done");
    expect(sandbox.creates).toEqual([sid]);
  });

  it("times out during startup, reports timeout and still cleans up", async () => {
    sandbox.provisionImpl = (_id, opts) => new Promise((_resolve, reject) => opts.signal.addEventListener("abort", () => reject(new Error("aborted"))));
    const { runs, store } = boot(fx.store, { startupMs: 40 });
    const sid = runs.reserve(providerId, "make hello");
    await until(() => statusOf(store, sid).finishedAt !== null);

    expect(statusOf(store, sid)).toMatchObject({ outcome: "failed", errorCode: "timeout", cleanup: "done" });
    expect(sandbox.destroyCalls).toEqual(["sbx-0"]);
    expect(sockets).toEqual([]);
  });

  it("times out at the total deadline while the agent never finishes", async () => {
    const { runs, store } = boot(fx.store, { totalMs: 60 });
    const sid = runs.reserve(providerId, "make hello");
    await until(() => sockets.length === 1 && sockets[0].sent.some((f) => f.type === "prompt"));
    await until(() => statusOf(store, sid).finishedAt !== null);

    expect(statusOf(store, sid)).toMatchObject({ outcome: "failed", errorCode: "timeout", cleanup: "done" });
    expect(sandbox.destroyCalls).toEqual(["sbx-0"]);
  });

  it("fails without any host fallback when the sandbox backend is missing", async () => {
    sandbox.createImpl = async () => {
      throw new Error("docker engine not reachable");
    };
    const { runs, store } = boot();
    const sid = runs.reserve(providerId, "make hello");
    await until(() => statusOf(store, sid).finishedAt !== null);

    expect(statusOf(store, sid)).toMatchObject({ outcome: "failed", errorCode: "sandbox_create_failed", cleanup: "done" });
    expect(sandbox.findCalls).toContain(sid);
    expect(sandbox.provisions).toEqual([]);
    expect(sockets).toEqual([]);
  });

  it("answers the first stop with 202, repeated stop with 200 after termination, unknown with 404", async () => {
    sandbox.provisionImpl = (_id, opts) => new Promise((_resolve, reject) => opts.signal.addEventListener("abort", () => reject(new Error("aborted"))));
    const { app, store } = boot();
    const created = await request(app).post("/api/agent/sessions").set(bearerHeader()).send({ providerId, message: "make hello" });
    expect(created.status).toBe(202);
    const sid = created.body.id as string;
    await until(() => sandbox.provisions.length === 1);

    const first = await request(app).post(`/api/agent/sessions/${sid}/stop`).set(bearerHeader());
    expect(first.status).toBe(202);
    await until(() => statusOf(store, sid).finishedAt !== null);

    const repeated = await request(app).post(`/api/agent/sessions/${sid}/stop`).set(bearerHeader());
    expect(repeated.status).toBe(200);
    const unknown = await request(app).post("/api/agent/sessions/no-such-run/stop").set(bearerHeader());
    expect(unknown.status).toBe(404);
  });

  it("completes a run, releases the slot, and revokes the proxy bearer", async () => {
    const { app, store } = boot();
    const created = await request(app).post("/api/agent/sessions").set(bearerHeader()).send({ providerId, message: "make hello" });
    expect(created.status).toBe(202);
    const sid = created.body.id as string;
    await until(() => sockets.length === 1 && sockets[0].sent.some((f) => f.type === "prompt"));
    const bearer = sandbox.provisions[0].opts.bearer;
    expect(sandbox.provisions[0].opts.model).toBe("m-1");
    expect(grants.lookup(bearer)).toBeDefined();

    for (const f of scenario("text")) sockets[0].receive(f);
    await until(() => statusOf(store, sid).finishedAt !== null);

    expect(statusOf(store, sid)).toMatchObject({ status: "completed", outcome: "completed", cleanup: "done", errorCode: null });
    expect(sandbox.destroyCalls).toEqual(["sbx-0"]);
    expect(grants.lookup(bearer)).toBeUndefined();
    const next = await request(app).post("/api/agent/sessions").set(bearerHeader()).send({ providerId, message: "again" });
    expect(next.status).toBe(202);
  });
});
