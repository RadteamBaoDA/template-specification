import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import net from "node:net";
import crypto from "node:crypto";
import { createSandboxServer } from "./server.mjs";

class TestWsClient {
  constructor(port, host = "127.0.0.1", token = "") {
    this.token = token;
    this.port = port;
    this.host = host;
    this.queue = [];
    this.waiters = [];
    this.buf = Buffer.alloc(0);
    this.socket = null;
  }

  connect() {
    return new Promise((resolve, reject) => {
      const key = crypto.randomBytes(16).toString("base64");
      const sock = net.createConnection({ host: this.host, port: this.port }, () => {
        sock.write(
          [
            `GET /ws?token=${encodeURIComponent(this.token)} HTTP/1.1`,
            `Host: ${this.host}:${this.port}`,
            "Upgrade: websocket",
            "Connection: Upgrade",
            `Sec-WebSocket-Key: ${key}`,
            "Sec-WebSocket-Version: 13",
            "",
            "",
          ].join("\r\n"),
        );
      });
      this.socket = sock;
      sock.once("error", reject);

      const onHead = (chunk) => {
        this.buf = Buffer.concat([this.buf, chunk]);
        const idx = this.buf.indexOf("\r\n\r\n");
        if (idx === -1) return;
        const head = this.buf.subarray(0, idx).toString("utf8");
        const rest = this.buf.subarray(idx + 4);
        this.buf = Buffer.alloc(0);
        sock.removeListener("data", onHead);
        if (!head.includes("101")) {
          reject(new Error(`WS upgrade failed: ${head}`));
          return;
        }
        sock.on("data", (d) => this._onData(d));
        if (rest.length > 0) this._onData(rest);
        resolve();
      };
      sock.on("data", onHead);
    });
  }

  _onData(chunk) {
    this.buf = Buffer.concat([this.buf, chunk]);
    while (this.buf.length >= 2) {
      const b0 = this.buf[0];
      const b1 = this.buf[1];
      let len = b1 & 0x7f;
      let offset = 2;
      if (len === 126) {
        if (this.buf.length < 4) return;
        len = this.buf.readUInt16BE(2);
        offset = 4;
      } else if (len === 127) {
        if (this.buf.length < 10) return;
        len = this.buf.readUInt32BE(2) * 2 ** 32 + this.buf.readUInt32BE(6);
        offset = 10;
      }
      if (this.buf.length < offset + len) return;
      const payload = this.buf.subarray(offset, offset + len);
      this.buf = this.buf.subarray(offset + len);
      const op = b0 & 0x0f;
      if (op === 0x1) {
        const msg = JSON.parse(payload.toString("utf8"));
        const waiter = this.waiters.shift();
        if (waiter) waiter(msg);
        else this.queue.push(msg);
      }
    }
  }

  sendJson(obj) {
    const payload = Buffer.from(JSON.stringify(obj), "utf8");
    const len = payload.length;
    const header =
      len < 126
        ? Buffer.from([0x81, 0x80 | len])
        : (() => {
            const h = Buffer.alloc(4);
            h[0] = 0x81;
            h[1] = 0x80 | 126;
            h.writeUInt16BE(len, 2);
            return h;
          })();
    const mask = crypto.randomBytes(4);
    const masked = Buffer.from(payload);
    for (let i = 0; i < masked.length; i += 1) masked[i] ^= mask[i % 4];
    this.socket.write(Buffer.concat([header, mask, masked]));
  }

  nextMsg(timeoutMs = 15000) {
    if (this.queue.length > 0) return Promise.resolve(this.queue.shift());
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("Timed out waiting for WS message")), timeoutMs);
      this.waiters.push((msg) => {
        clearTimeout(timer);
        resolve(msg);
      });
    });
  }

  drainQueue() {
    this.queue.length = 0;
  }

  close() {
    if (this.socket) this.socket.destroy();
  }
}

async function waitFor(ws, pred, timeoutMs = 20000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const msg = await ws.nextMsg(deadline - Date.now());
    if (pred(msg)) return msg;
  }
  throw new Error("Timed out waiting for matching WS message");
}

async function runInteractiveTurn(ws, onInteractionRequest, timeoutMs = 25000) {
  const interactionRequests = [];
  const toolEnds = [];
  let finalText = "";
  const deadline = Date.now() + timeoutMs;

  while (Date.now() < deadline) {
    const msg = await ws.nextMsg(deadline - Date.now());
    if (msg.type !== "agent_rpc") continue;
    const p = msg.payload;
    if (p.type === "interaction_request") {
      interactionRequests.push(p.request);
      if (onInteractionRequest) {
        await onInteractionRequest(p.request);
      }
      continue;
    }
    if (p.type !== "event") continue;
    const ev = p.event;
    if (ev.type === "tool_execution_end") {
      toolEnds.push({
        name: ev.toolName,
        isError: ev.isError,
        text: (ev.result?.content || []).map((c) => c.text || "").join("\n"),
      });
    } else if (ev.type === "message_end" && ev.message?.role === "assistant") {
      for (const blk of ev.message.content || []) {
        if (blk.type === "text" && blk.text) finalText = blk.text;
      }
    } else if (ev.type === "agent_end") {
      return { interactionRequests, toolEnds, finalText };
    }
  }
  throw new Error("Timed out waiting for agent_end");
}

async function run() {
  const mode = process.env.SANDBOX_MODE || "local";
  const srv = createSandboxServer({ port: 0, bindHost: "127.0.0.1", sandboxMode: mode });
  const { port } = await srv.listen();
  const baseUrl = `http://127.0.0.1:${port}`;
  const afetch = (u, o = {}) =>
    fetch(u, { ...o, headers: { ...o.headers, Authorization: `Bearer ${srv.token}` } });
  const ws = new TestWsClient(port, "127.0.0.1", srv.token);

  try {
    // 1. HTML FE exposes Permission Mode selector, Interaction Panel & test controls
    const htmlResp = await afetch(`${baseUrl}/`);
    assert.equal(htmlResp.status, 200);
    const html = await htmlResp.text();
    assert.ok(html.includes("id=\"permissionMode\""));
    assert.ok(html.includes("id=\"interactionsHost\""));
    assert.ok(html.includes("Test Permission Gate"));
    assert.ok(html.includes("Test Ask User"));

    // 2. Bypass mode: runs write + bash with ZERO interaction_request prompts
    const start1 = await afetch(`${baseUrl}/api/sandbox/start`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ mode, permissionMode: "bypass", projectTrust: "always", noMcp: true }),
    });
    assert.equal(start1.status, 200, await start1.clone().text());
    const st1 = await start1.json();
    assert.equal(st1.active, true);
    assert.ok(st1.workspaceDir);

    await ws.connect();
    await waitFor(ws, (m) => m.type === "sandbox_status" && m.status?.active === true);

    ws.sendJson({ type: "rpc", command: { id: "perm0", type: "get_permission_state" } });
    const perm0 = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "perm0");
    assert.equal(perm0.payload.data.mode, "bypass");
    assert.equal(perm0.payload.data.bypassPermissions, true);

    ws.sendJson({ type: "rpc", command: { id: "p1", type: "prompt", message: "Run test permission check" } });
    const t1 = await runInteractiveTurn(ws, () => {
      throw new Error("Bypass mode must not emit interaction_request");
    });
    assert.equal(t1.interactionRequests.length, 0);
    assert.ok(t1.finalText.includes("SANDBOX_EXEC_OK"), `Unexpected reply: ${t1.finalText}`);
    assert.equal(fs.readFileSync(path.join(st1.workspaceDir, "sandbox_check.txt"), "utf8"), "sandbox ok\n");

    // 3. Switch live via RPC to ask mode, remove sandbox_check.txt, send permission check -> deny BOTH
    fs.unlinkSync(path.join(st1.workspaceDir, "sandbox_check.txt"));
    ws.sendJson({ type: "rpc", command: { id: "pm_ask", type: "set_permission_mode", mode: "ask" } });
    const pmAskResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "pm_ask");
    assert.equal(pmAskResp.payload.data.mode, "ask");
    assert.equal(pmAskResp.payload.data.bypassPermissions, false);

    let seq = 1;
    ws.sendJson({ type: "rpc", command: { id: "p2", type: "prompt", message: "Run test permission check" } });
    const t2 = await runInteractiveTurn(ws, (req) => {
      assert.equal(req.kind, "permission");
      ws.sendJson({
        type: "rpc",
        command: {
          id: `ir_deny_${seq++}`,
          type: "interaction_response",
          requestId: req.requestId,
          decision: "deny",
          text: "user rejected action",
        },
      });
    });
    assert.ok(t2.interactionRequests.length >= 1);
    assert.ok(!fs.existsSync(path.join(st1.workspaceDir, "sandbox_check.txt")), "Denied write must not create file");
    assert.ok(t2.finalText.includes("denied"), `Expected denial summary, got: ${t2.finalText}`);

    // 4. In ask mode, approve write with allow_once, approve bash with allow_all -> switches live back to bypass
    ws.sendJson({ type: "rpc", command: { id: "p3", type: "prompt", message: "Run test permission check" } });
    const t3 = await runInteractiveTurn(ws, (req) => {
      assert.equal(req.kind, "permission");
      const decision = req.toolName === "bash" ? "allow_all" : "allow_once";
      ws.sendJson({
        type: "rpc",
        command: {
          id: `ir_allow_${seq++}`,
          type: "interaction_response",
          requestId: req.requestId,
          decision,
        },
      });
    });
    assert.ok(t3.interactionRequests.some((r) => r.toolName === "write"));
    assert.ok(t3.interactionRequests.some((r) => r.toolName === "bash"));
    assert.ok(t3.finalText.includes("SANDBOX_EXEC_OK"));
    assert.equal(fs.readFileSync(path.join(st1.workspaceDir, "sandbox_check.txt"), "utf8"), "sandbox ok\n");

    ws.sendJson({ type: "rpc", command: { id: "perm_after", type: "get_permission_state" } });
    const permAfter = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "perm_after");
    assert.equal(permAfter.payload.data.mode, "bypass");

    // 5. While in bypass mode, ask_user STILL returns interactive question to FE, then write+bash auto-execute!
    ws.sendJson({
      type: "rpc",
      command: { id: "p4", type: "prompt", message: "Ask me which strategy to use for sum_positive" },
    });
    const t4 = await runInteractiveTurn(ws, (req) => {
      assert.equal(req.kind, "question");
      assert.equal(req.toolName, "ask_user");
      assert.ok(req.options.some((o) => o.id === "strict_positive"));
      ws.sendJson({
        type: "rpc",
        command: {
          id: `ir_q_${seq++}`,
          type: "interaction_response",
          requestId: req.requestId,
          decision: "submit",
          selected: ["strict_positive"],
          text: "also log warnings",
        },
      });
    });
    assert.equal(t4.interactionRequests.length, 1, "Only ask_user should prompt; write/bash run under bypass");
    assert.ok(t4.finalText.includes("APPLIED_STRATEGY_OK"), `Got: ${t4.finalText}`);
    const strat = fs.readFileSync(path.join(st1.workspaceDir, "strategy_decision.txt"), "utf8");
    assert.ok(strat.includes("Strict positive (n > 0) (strict_positive)"));
    assert.ok(strat.includes("also log warnings"));

    // 6. Restart in permissionMode=ask + projectTrust=ask -> verify FE trust prompt & approval flow
    ws.drainQueue();
    const start2 = await afetch(`${baseUrl}/api/sandbox/start`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ mode, permissionMode: "ask", projectTrust: "ask", noMcp: true }),
    });
    assert.equal(start2.status, 200);
    await waitFor(ws, (m) => m.type === "sandbox_status" && m.status?.active === true);

    ws.sendJson({ type: "rpc", command: { id: "p5", type: "prompt", message: "Run test permission check" } });
    const p5Resp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "p5");
    assert.equal(p5Resp.payload.data.disposition, "awaiting_trust");

    const t5 = await runInteractiveTurn(ws, (req) => {
      const decision = req.kind === "trust" ? "allow_once" : "allow_all";
      ws.sendJson({
        type: "rpc",
        command: {
          id: `ir_t5_${seq++}`,
          type: "interaction_response",
          requestId: req.requestId,
          decision,
        },
      });
    });
    assert.equal(t5.interactionRequests[0].kind, "trust");
    assert.ok(t5.finalText.includes("SANDBOX_EXEC_OK"));

    ws.sendJson({ type: "rpc", command: { id: "tr_after", type: "get_project_trust" } });
    const trAfter = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "tr_after");
    assert.equal(trAfter.payload.data.trusted, true);

    console.log(
      `[e2e-interactions] PASS (${mode}): Verified bypass-all sandbox, ask deny/allow_once/allow_all, ask_user FE Q&A, and FE project-trust approval!`,
    );
  } finally {
    ws.close();
    await srv.close();
  }
}

run().catch((err) => {
  console.error("[e2e-interactions] FAIL:", err);
  process.exit(1);
});
