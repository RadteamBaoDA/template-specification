import { once } from "node:events";
import http from "node:http";
import express from "express";
import { startServers } from "../app/main.js";
import type { AddressInfo } from "node:net";
import type { Express } from "express";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createProxy, GrantStore } from "../app/proxy.js";
import { ALLOWED_URL, SYNTHETIC_KEY, makeFixture, type Fixture } from "./fixtures.js";

const RUN = "run-1";
const SANDBOX = "sbx-1";
const MODEL = "model-a";
const BODY = { model: MODEL, messages: [{ role: "user", content: "hi" }], stream: true };
const CHAT = "/v1/chat/completions";

interface Call {
  url: string;
  init: RequestInit;
}

// Controllable upstream: tests replace `respond` to script each reply.
const up: { calls: Call[]; respond: (c: Call) => Promise<Response> | Response } = {
  calls: [],
  respond: () => new Response('{"ok":true}', { status: 200, headers: { "content-type": "application/json" } }),
};

const fakeFetch = (async (url: string | URL, init?: RequestInit) => {
  const call = { url: String(url), init: init ?? {} };
  up.calls.push(call);
  return up.respond(call);
}) as typeof fetch;

// A web stream the test pushes into; aborting the signal errors it, as real fetch does.
function controlledStream(signal?: AbortSignal) {
  const enc = new TextEncoder();
  let ctrl!: ReadableStreamDefaultController<Uint8Array>;
  const stream = new ReadableStream<Uint8Array>({ start: (c) => void (ctrl = c) });
  signal?.addEventListener("abort", () => ctrl.error(new DOMException("aborted", "AbortError")));
  return {
    stream,
    push: (text: string) => ctrl.enqueue(enc.encode(text)),
    end: () => ctrl.close(),
  };
}

async function listen(app: Express): Promise<{ url: string; close: () => Promise<void> }> {
  const server = app.listen(0, "127.0.0.1");
  await once(server, "listening");
  const { port } = server.address() as AddressInfo;
  return {
    url: `http://127.0.0.1:${port}`,
    close: () =>
      new Promise((resolve) => {
        server.closeAllConnections();
        server.close(() => resolve());
      }),
  };
}

describe("scoped model proxy", () => {
  let fx: Fixture;
  let grants: GrantStore;
  let live: Set<string>;
  let proxy: Express;
  let providerId: string;

  beforeEach(() => {
    fx = makeFixture();
    providerId = fx.store.create({ name: "P", baseUrl: ALLOWED_URL, model: MODEL, apiKey: SYNTHETIC_KEY }).id;
    grants = new GrantStore();
    live = new Set([RUN]);
    up.calls = [];
    up.respond = () => new Response('{"ok":true}', { status: 200, headers: { "content-type": "application/json" } });
    proxy = createProxy({ store: fx.store, grants, isLive: (runId) => live.has(runId), fetch: fakeFetch });
  });

  afterEach(() => {
    vi.restoreAllMocks();
    fx.close();
  });

  function issue(expiresAt = Date.now() + 60_000): string {
    return grants.issue(RUN, SANDBOX, providerId, MODEL, expiresAt);
  }

  function chat(token: string) {
    return request(proxy).post(CHAT).set("Authorization", "Bearer " + token).send(BODY);
  }

  it("revokes access while cleanup is pending", async () => {
    const token = issue();
    expect((await chat(token)).status).toBe(200);
    grants.revoke(RUN);
    const retry = await chat(token);
    expect(retry.status).toBe(401);
    expect(up.calls).toHaveLength(1);
  });

  it("rejects a model other than the granted one with 403 and never calls upstream", async () => {
    const token = issue();
    const res = await request(proxy)
      .post(CHAT)
      .set("Authorization", "Bearer " + token)
      .send({ ...BODY, model: "other-model" });
    expect(res.status).toBe(403);
    expect(res.body).toEqual({ error: "model_not_allowed" });
    expect(up.calls).toHaveLength(0);
  });

  it("rejects an expired grant with 401", async () => {
    const token = issue(Date.now() - 1);
    expect((await chat(token)).status).toBe(401);
    expect(up.calls).toHaveLength(0);
  });

  it("rejects a grant whose run is no longer live with 401", async () => {
    const token = issue();
    live.delete(RUN);
    expect((await chat(token)).status).toBe(401);
    expect(up.calls).toHaveLength(0);
  });

  it("calls upstream with redirect:'error' and maps a rejected redirect to 502", async () => {
    const token = issue();
    up.respond = (c) => {
      if (c.init.redirect !== "error") throw new Error("redirect must be refused");
      return Promise.reject(new TypeError("redirect refused"));
    };
    const res = await chat(token);
    expect(res.status).toBe(502);
    expect(res.body).toEqual({ error: "provider_failed" });
    expect(up.calls[0].init.redirect).toBe("error");
  });

  it("maps an upstream 500 to a sanitized 502 that omits its body and the key", async () => {
    const token = issue();
    up.respond = () =>
      new Response(`upstream says Bearer ${SYNTHETIC_KEY} is bad`, {
        status: 500,
        headers: { "content-type": "text/plain", "x-upstream-secret": SYNTHETIC_KEY },
      });
    const res = await chat(token);
    expect(res.status).toBe(502);
    expect(res.body).toEqual({ error: "provider_failed" });
    expect(res.text).not.toContain(SYNTHETIC_KEY);
    expect(res.headers["x-upstream-secret"]).toBeUndefined();
  });

  it("replaces client headers: upstream sees only provider auth and the upstream URL", async () => {
    const token = issue();
    const res = await request(proxy)
      .post(CHAT)
      .set("Authorization", "Bearer " + token)
      .set("x-api-key", "client-supplied-key")
      .set("Cookie", "agent_session=stolen")
      .set("x-sandbox-id", "someone-else")
      .set("Accept", "application/json")
      .send(BODY);
    expect(res.status).toBe(200);

    const call = up.calls[0];
    expect(call.url).toBe(ALLOWED_URL + "/chat/completions");
    expect(call.init.method).toBe("POST");
    const headers = call.init.headers as Record<string, string>;
    expect(Object.keys(headers).map((k) => k.toLowerCase()).sort()).toEqual([
      "accept",
      "authorization",
      "content-type",
    ]);
    expect(headers.authorization).toBe("Bearer " + SYNTHETIC_KEY);
    expect(res.text).not.toContain(SYNTHETIC_KEY);
  });

  it("omits upstream Authorization when the provider has no key", async () => {
    const keyless = fx.store.create({ name: "NoKey", baseUrl: ALLOWED_URL, model: MODEL, apiKey: null }).id;
    const token = grants.issue(RUN, SANDBOX, keyless, MODEL, Date.now() + 60_000);
    expect((await chat(token)).status).toBe(200);
    expect(up.calls[0].init.headers).not.toHaveProperty("authorization");
  });

  it("ignores a spoofed sandbox id without a valid bearer", async () => {
    issue();
    const res = await request(proxy)
      .post(CHAT)
      .set("x-sandbox-id", SANDBOX)
      .set("Authorization", "Bearer not-a-real-token")
      .send(BODY);
    expect(res.status).toBe(401);
    const bare = await request(proxy).post(CHAT).set("x-sandbox-id", SANDBOX).send(BODY);
    expect(bare.status).toBe(401);
    expect(up.calls).toHaveLength(0);
  });

  it("forwards the first chunk before upstream releases the last one", async () => {
    const token = issue();
    const s = controlledStream();
    up.respond = () => new Response(s.stream, { status: 200, headers: { "content-type": "text/event-stream" } });
    const srv = await listen(proxy);
    try {
      const res = await fetch(srv.url + CHAT, {
        method: "POST",
        headers: { authorization: "Bearer " + token, "content-type": "application/json" },
        body: JSON.stringify(BODY),
      });
      expect(res.status).toBe(200);
      expect(res.headers.get("content-type")).toBe("text/event-stream");
      const reader = res.body!.getReader();
      s.push("data: one\n\n");
      const first = await reader.read();
      expect(new TextDecoder().decode(first.value)).toContain("one");
      s.push("data: two\n\n");
      s.end();
      let rest = "";
      for (let r = await reader.read(); !r.done; r = await reader.read()) rest += new TextDecoder().decode(r.value);
      expect(rest).toContain("two");
    } finally {
      await srv.close();
    }
  });

  it("aborts the upstream request when the downstream client disconnects", async () => {
    const token = issue();
    let signal: AbortSignal | undefined;
    up.respond = (c) => {
      signal = c.init.signal ?? undefined;
      const s = controlledStream(signal);
      s.push("data: one\n\n");
      return new Response(s.stream, { status: 200, headers: { "content-type": "text/event-stream" } });
    };
    const srv = await listen(proxy);
    try {
      const res = await fetch(srv.url + CHAT, {
        method: "POST",
        headers: { authorization: "Bearer " + token, "content-type": "application/json" },
        body: JSON.stringify(BODY),
      });
      const reader = res.body!.getReader();
      await reader.read();
      await reader.cancel();
      await vi.waitFor(() => expect(signal?.aborted).toBe(true));
    } finally {
      await srv.close();
    }
  });

  it("aborts an in-flight stream when the grant is revoked and sends no later chunk", async () => {
    const token = issue();
    let signal: AbortSignal | undefined;
    let handle: ReturnType<typeof controlledStream> | undefined;
    up.respond = (c) => {
      signal = c.init.signal ?? undefined;
      const s = controlledStream(signal);
      s.push("data: before\n\n");
      handle = s;
      return new Response(s.stream, { status: 200, headers: { "content-type": "text/event-stream" } });
    };
    const grant = grants.lookup(token)!;
    const srv = await listen(proxy);
    try {
      const res = await fetch(srv.url + CHAT, {
        method: "POST",
        headers: { authorization: "Bearer " + token, "content-type": "application/json" },
        body: JSON.stringify(BODY),
      });
      const reader = res.body!.getReader();
      const first = await reader.read();
      expect(new TextDecoder().decode(first.value)).toContain("before");
      grants.revoke(RUN);
      await vi.waitFor(() => expect(signal?.aborted).toBe(true));
      expect(() => handle!.push("data: after\n\n")).toThrow();
      let received = "";
      try {
        for (let r = await reader.read(); !r.done; r = await reader.read()) received += new TextDecoder().decode(r.value);
      } catch {
        // stream destroyed mid-flight is the expected outcome
      }
      expect(received).not.toContain("after");
      expect(grant.controllers.size).toBe(0);
    } finally {
      await srv.close();
    }
  });

  it("answers 404 for management routes and sets no cookie on the proxy listener", async () => {
    const providers = await request(proxy).get("/api/providers");
    const login = await request(proxy).post("/api/login").send({ token: fx.settings.operatorToken });
    const root = await request(proxy).get("/");
    const getChat = await request(proxy).get(CHAT);
    for (const res of [providers, login, root, getChat]) {
      expect(res.status).toBe(404);
      expect(res.headers["set-cookie"]).toBeUndefined();
      expect(res.text).not.toContain(SYNTHETIC_KEY);
    }
  });

  // --- review-fix tests ---
  function postMidBody(url: string, token: string, mutate: () => void | Promise<void>): Promise<number> {
    const u = new URL(url);
    const json = JSON.stringify(BODY);
    return new Promise((resolve, reject) => {
      const req = http.request(
        { host: u.hostname, port: u.port, path: CHAT, method: "POST", headers: { authorization: "Bearer " + token, "content-type": "application/json" } },
        (res) => {
          res.resume();
          res.on("end", () => resolve(res.statusCode ?? 0));
        },
      );
      req.on("error", reject);
      req.write(json.slice(0, 10));
      setTimeout(() => {
        void Promise.resolve(mutate()).then(() => req.end(json.slice(10)), reject);
      }, 50);
    });
  }

  it("401s without upstream call when the grant is revoked while the body is parsed", async () => {
    const token = issue();
    const srv = await listen(proxy);
    try {
      expect(await postMidBody(srv.url, token, () => grants.revoke(RUN))).toBe(401);
      expect(up.calls).toHaveLength(0);
    } finally {
      await srv.close();
    }
  });

  it("401s without upstream call when the run stops being live while the body is parsed", async () => {
    const token = issue();
    const srv = await listen(proxy);
    try {
      expect(await postMidBody(srv.url, token, () => void live.delete(RUN))).toBe(401);
      expect(up.calls).toHaveLength(0);
    } finally {
      await srv.close();
    }
  });

  it("401s without upstream call when the grant expires while the body is parsed", async () => {
    const token = issue(Date.now() + 150);
    const srv = await listen(proxy);
    try {
      expect(await postMidBody(srv.url, token, () => new Promise((r) => setTimeout(r, 300)))).toBe(401);
      expect(up.calls).toHaveLength(0);
    } finally {
      await srv.close();
    }
  });

  it("ends an in-flight stream and evicts the grant when it expires", async () => {
    const token = issue(Date.now() + 300);
    let signal: AbortSignal | undefined;
    up.respond = (c) => {
      signal = c.init.signal ?? undefined;
      const s = controlledStream(signal);
      s.push("data: before\n\n");
      return new Response(s.stream, { status: 200, headers: { "content-type": "text/event-stream" } });
    };
    const srv = await listen(proxy);
    try {
      const res = await fetch(srv.url + CHAT, {
        method: "POST",
        headers: { authorization: "Bearer " + token, "content-type": "application/json" },
        body: JSON.stringify(BODY),
      });
      const reader = res.body!.getReader();
      await reader.read();
      await vi.waitFor(() => expect(signal?.aborted).toBe(true), { timeout: 2000 });
      await reader.read().catch(() => undefined);
      expect(grants.lookup(token)).toBeUndefined();
    } finally {
      await srv.close();
    }
  });

  it("502s and aborts upstream when revoked before upstream headers arrive", async () => {
    const token = issue();
    let signal: AbortSignal | undefined;
    up.respond = (c) =>
      new Promise<Response>((_, reject) => {
        signal = c.init.signal ?? undefined;
        signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
      });
    const pending = chat(token).then((r) => r);
    await vi.waitFor(() => expect(up.calls).toHaveLength(1));
    grants.revoke(RUN);
    const res = await pending;
    expect(res.status).toBe(502);
    expect(signal?.aborted).toBe(true);
  });

  it("leaves no tracked controllers after a completed request", async () => {
    const token = issue();
    const grant = grants.lookup(token)!;
    expect((await chat(token)).status).toBe(200);
    expect(grant.controllers.size).toBe(0);
  });

  it("leaves no tracked controllers after the client aborts", async () => {
    const token = issue();
    const grant = grants.lookup(token)!;
    up.respond = (c) => {
      const s = controlledStream(c.init.signal ?? undefined);
      s.push("data: one\n\n");
      return new Response(s.stream, { status: 200, headers: { "content-type": "text/event-stream" } });
    };
    const srv = await listen(proxy);
    try {
      const res = await fetch(srv.url + CHAT, {
        method: "POST",
        headers: { authorization: "Bearer " + token, "content-type": "application/json" },
        body: JSON.stringify(BODY),
      });
      const reader = res.body!.getReader();
      await reader.read();
      expect(grant.controllers.size).toBe(1);
      await reader.cancel();
      await vi.waitFor(() => expect(grant.controllers.size).toBe(0));
    } finally {
      await srv.close();
    }
  });

  it("answers 500 JSON instead of crashing when the handler throws", async () => {
    const token = issue();
    vi.spyOn(fx.store, "resolve").mockReturnValue(undefined as never);
    const unhandled = vi.fn();
    process.on("unhandledRejection", unhandled);
    try {
      const res = await chat(token);
      expect(res.status).toBe(500);
      expect(res.body).toEqual({ error: "internal_error" });
      await new Promise((r) => setTimeout(r, 20));
      expect(unhandled).not.toHaveBeenCalled();
    } finally {
      process.off("unhandledRejection", unhandled);
    }
  });

  it("does not call upstream when the client disconnected before dispatch", async () => {
    const token = issue();
    let captured: express.Request | undefined;
    const outer = express();
    outer.use((req, _res, next) => {
      captured = req;
      next();
    });
    outer.use(proxy);
    vi.spyOn(fx.store, "resolve").mockImplementation(() => {
      captured!.socket.destroy();
      return { id: providerId, baseUrl: ALLOWED_URL, apiKey: null } as never;
    });
    const srv = await listen(outer);
    try {
      await fetch(srv.url + CHAT, {
        method: "POST",
        headers: { authorization: "Bearer " + token, "content-type": "application/json" },
        body: JSON.stringify(BODY),
      }).catch(() => undefined);
      await new Promise((r) => setTimeout(r, 50));
      expect(up.calls).toHaveLength(0);
    } finally {
      await srv.close();
    }
  });

  it("startServers wires both listeners with separate surfaces", async () => {
    const running = startServers({ ...fx.settings, mgmtPort: 0, proxyPort: 0 });
    try {
      await Promise.all(running.servers.map((s) => once(s, "listening")));
      const [mgmt, prox] = running.servers.map((s) => `http://127.0.0.1:${(s.address() as AddressInfo).port}`);
      const onProxy = await fetch(prox + "/api/providers");
      expect(onProxy.status).toBe(404);
      expect(await onProxy.json()).toEqual({ error: "not_found" });
      expect((await fetch(mgmt + "/api/providers")).status).toBe(401);
      expect((await fetch(mgmt + CHAT, { method: "POST" })).status).toBe(404);
    } finally {
      await running.close();
    }
    expect(running.servers.every((s) => !s.listening)).toBe(true);
  });
});

describe("loadSettings ports", () => {
  const base = {
    AGENT_OPERATOR_TOKEN: "x".repeat(32),
    AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"),
  };
  it("defaults the management port to 8787 and rejects invalid ports", async () => {
    const { loadSettings } = await import("../app/config.js");
    expect(loadSettings(base).mgmtPort).toBe(8787);
    expect(() => loadSettings({ ...base, AGENT_MGMT_PORT: "abc" })).toThrow(/AGENT_MGMT_PORT/);
    expect(() => loadSettings({ ...base, AGENT_PROXY_PORT: "70000" })).toThrow(/AGENT_PROXY_PORT/);
    expect(() => loadSettings({ ...base, AGENT_PROXY_PORT: "1.5" })).toThrow(/AGENT_PROXY_PORT/);
  });
});

describe("B3 GrantStore totals pruned after revoke", () => {
  it("drops totals 10 minutes after revoke", () => {
    vi.useFakeTimers();
    try {
      const g = new GrantStore();
      g.issue("r1", "s", "p", "m", Date.now() + 3_600_000);
      g.record({ runId: "r1" } as never, { input: 1, output: 1, known: true });
      g.revoke("r1");
      expect(g.usage("r1").known).toBe(true);
      vi.advanceTimersByTime(10 * 60_000 + 1);
      expect(g.usage("r1").known).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });
  it("does not drop totals of a re-issued run id", () => {
    vi.useFakeTimers();
    try {
      const g = new GrantStore();
      g.issue("r1", "s", "p", "m", Date.now() + 3_600_000);
      g.revoke("r1");
      g.issue("r1", "s", "p", "m", Date.now() + 3_600_000);
      g.record({ runId: "r1" } as never, { input: 1, output: 1, known: true });
      vi.advanceTimersByTime(10 * 60_000 + 1);
      expect(g.usage("r1").known).toBe(true);
      g.revoke("r1");
    } finally {
      vi.useRealTimers();
    }
  });
});
