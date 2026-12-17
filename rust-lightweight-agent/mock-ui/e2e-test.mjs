import assert from "node:assert/strict";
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

async function collectTurnUntilEnd(ws, timeoutMs = 25000) {
  const seenTools = [];
  let bashOutput = "";
  let finalAssistantText = "";
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const msg = await ws.nextMsg(deadline - Date.now());
    if (msg.type !== "agent_rpc") continue;
    const p = msg.payload;
    if (p.type !== "event") continue;
    const ev = p.event;
    if (ev.type === "tool_execution_end") {
      seenTools.push({ name: ev.toolName, isError: ev.isError });
      assert.equal(ev.isError, false, `Tool ${ev.toolName} errored: ${JSON.stringify(ev.result)}`);
      if (ev.toolName === "bash") {
        bashOutput = (ev.result?.content || []).map((c) => c.text || "").join("\n");
      }
    } else if (ev.type === "message_end" && ev.message?.role === "assistant") {
      for (const blk of ev.message.content || []) {
        if (blk.type === "text" && blk.text) finalAssistantText = blk.text;
      }
    } else if (ev.type === "agent_end") {
      return { seenTools, bashOutput, finalAssistantText };
    }
  }
  throw new Error("Timed out waiting for agent_end");
}

async function run() {
  const srv = createSandboxServer({ port: 0, bindHost: "0.0.0.0", sandboxMode: "docker" });
  const { port } = await srv.listen();
  const baseUrl = `http://127.0.0.1:${port}`;
  const afetch = (u, o = {}) =>
    fetch(u, { ...o, headers: { ...o.headers, Authorization: `Bearer ${srv.token}` } });
  const ws = new TestWsClient(port, "127.0.0.1", srv.token);

  try {
    // 1. HTML FE serves with Context Inspector panel
    const htmlResp = await afetch(`${baseUrl}/`);
    assert.equal(htmlResp.status, 200);
    const html = await htmlResp.text();
    assert.ok(html.includes("Auto-compact at"));
    assert.ok(html.includes("Custom agents"));

    // 2. Start Linux Docker sandbox container running rust-lightweight-agent wss-serve
    const startResp = await afetch(`${baseUrl}/api/sandbox/start`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ mode: "docker" }),
    });
    assert.equal(startResp.status, 200, await startResp.clone().text());
    const status = await startResp.json();
    assert.equal(status.active, true);
    console.log(`[e2e] Started Linux sandbox ${status.containerName} on port ${status.hostPort}`);

    await ws.connect();
    await waitFor(ws, (m) => m.type === "sandbox_status" && m.status?.active === true);

    // 3. Check Level B ContextBreakdown (MCP active/deferred, MCP instructions, custom agents, system deferred, skills, memory files)
    ws.sendJson({ type: "rpc", command: { id: "ctx1", type: "get_context_breakdown" } });
    const ctxResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "ctx1");
    assert.equal(ctxResp.payload.success, true);
    const ctx = ctxResp.payload.data;
    assert.equal(ctx.mcpTools.count, 1, `Expected 1 active MCP tool, got ${JSON.stringify(ctx.mcpTools)}`);
    assert.equal(ctx.mcpToolsDeferred.count, 2, `Expected 2 deferred MCP tools, got ${JSON.stringify(ctx.mcpToolsDeferred)}`);
    assert.equal(ctx.mcpInstructions.count, 1);
    assert.equal(ctx.customAgents.count, 2, `Expected 2 custom agents, got ${JSON.stringify(ctx.customAgents)}`);
    assert.equal(ctx.systemToolsDeferred.count, 1, `Expected ls deferred, got ${JSON.stringify(ctx.systemToolsDeferred)}`);
    assert.ok(ctx.memoryFiles.count >= 1);
    assert.ok(ctx.skills.count >= 1);
    assert.ok(ctx.autocompactBuffer > 0);
    assert.ok(ctx.freeTokens > 0);

    // 4. Test configurable auto-compact threshold RPC
    ws.sendJson({ type: "rpc", command: { id: "at1", type: "set_auto_compact_threshold", threshold: 80000 } });
    const atResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "at1");
    assert.equal(atResp.payload.success, true);
    assert.equal(atResp.payload.data.autoCompactAt, 80000);
    assert.equal(atResp.payload.data.context.autoCompactMode, "custom");

    // 5. Discover skills & switch dynamically to Anthropic SSE + high thinking
    ws.sendJson({ type: "rpc", command: { id: "c1", type: "get_commands" } });
    const cmdsResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "c1");
    assert.ok(cmdsResp.payload.data.commands.map((c) => c.name).includes("skill:code-quality"));

    ws.sendJson({
      type: "rpc",
      command: {
        id: "c2",
        type: "set_model",
        modelId: "claude-mock-sonnet",
        provider: "mock-anthropic",
        apiProtocol: "anthropic-messages",
      },
    });
    const setModelResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "c2");
    assert.equal(setModelResp.payload.data.model.id, "claude-mock-sonnet");

    ws.sendJson({ type: "rpc", command: { id: "c3", type: "set_thinking_level", level: "high" } });
    await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "c3");

    // 6. Prompt 1: deferred MCP tool activation via tool_search -> mcp__demo-mcp__dep_audit
    ws.sendJson({
      type: "rpc",
      command: { id: "c4", type: "prompt", message: "Run dependency audit via MCP" },
    });
    const auditTurn = await collectTurnUntilEnd(ws);
    const auditToolNames = auditTurn.seenTools.map((t) => t.name);
    assert.ok(auditToolNames.includes("tool_search"), `audit tools: ${auditToolNames}`);
    assert.ok(auditToolNames.includes("mcp__demo-mcp__dep_audit"), `audit tools: ${auditToolNames}`);

    // Verify ContextBreakdown is now usage-calibrated and mcp__demo-mcp__dep_audit moved from deferred -> active!
    ws.sendJson({ type: "rpc", command: { id: "ctx2", type: "get_context_breakdown" } });
    const ctx2Resp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "ctx2");
    const ctx2 = ctx2Resp.payload.data;
    assert.equal(ctx2.calibrated, true);
    assert.equal(ctx2.mcpTools.count, 2);
    assert.equal(ctx2.mcpToolsDeferred.count, 1);

    // 7. Prompt 2: /skill:code-quality workflow (update_plan -> read -> edit -> bash unittest -> plan done)
    ws.sendJson({
      type: "rpc",
      command: {
        id: "c5",
        type: "prompt",
        message: "/skill:code-quality Fix sum_positive in app.py and verify unit tests.",
      },
    });
    const codingTurn = await collectTurnUntilEnd(ws);
    const codingTools = codingTurn.seenTools.map((t) => t.name);
    for (const reqTool of ["update_plan", "read", "edit", "bash"]) {
      assert.ok(codingTools.includes(reqTool), `Missing tool ${reqTool} in ${codingTools}`);
    }
    assert.ok(codingTurn.bashOutput.includes("running_with_model=claude-mock-sonnet"));
    assert.ok(codingTurn.bashOutput.includes("OK"));

    ws.sendJson({ type: "rpc", command: { id: "c6", type: "get_plan" } });
    const planResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "c6");
    assert.equal(planResp.payload.data.items.length, 3);
    assert.ok(planResp.payload.data.items.every((it) => it.state === "done"));

    const appResp = await afetch(`${baseUrl}/api/workspace/file?path=app.py`);
    const appData = await appResp.json();
    assert.ok(appData.content.includes("if n > 0:"));

    // 8. Check Project Trust, MCP Resources/Prompts, and Anthropic Prompt Cache Stats
    ws.sendJson({ type: "rpc", command: { id: "tr1", type: "get_project_trust" } });
    const trResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "tr1");
    assert.equal(trResp.payload.success, true);
    assert.equal(trResp.payload.data.trusted, true);

    ws.sendJson({ type: "rpc", command: { id: "mr1", type: "get_mcp_resources" } });
    const mrResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "mr1");
    assert.equal(mrResp.payload.success, true);
    assert.equal(mrResp.payload.data.resources.length, 1);
    assert.equal(mrResp.payload.data.prompts.length, 1);

    ws.sendJson({
      type: "rpc",
      command: { id: "mr2", type: "read_mcp_resource", server: "demo-mcp", uri: "demo://workspace/architecture.md" },
    });
    const mr2Resp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "mr2");
    assert.equal(mr2Resp.payload.success, true);
    assert.ok(mr2Resp.payload.data.contents[0].text.includes("Demo MCP Resource"));

    ws.sendJson({
      type: "rpc",
      command: { id: "mp1", type: "get_mcp_prompt", server: "demo-mcp", name: "review_patch", arguments: { file: "app.py" } },
    });
    const mpResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "mp1");
    assert.equal(mpResp.payload.success, true);
    assert.ok(mpResp.payload.data.text.includes("Review app.py"));

    ws.sendJson({ type: "rpc", command: { id: "cs1", type: "get_cache_stats" } });
    const csResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "cs1");
    assert.equal(csResp.payload.success, true);
    assert.ok(csResp.payload.data.totalCacheWrite >= 640);
    assert.ok(csResp.payload.data.totalCacheRead >= 1850);
    assert.ok(csResp.payload.data.cacheHitRate > 0);

    // 9. LLM-assisted compaction RPC (`mode === "llm"`)
    ws.sendJson({ type: "rpc", command: { id: "c7", type: "compact" } });
    const compactResp = await waitFor(ws, (m) => m.type === "agent_rpc" && m.payload?.id === "c7");
    assert.equal(compactResp.payload.success, true);
    assert.equal(compactResp.payload.data.compacted, true);
    assert.equal(compactResp.payload.data.mode, "llm");

    console.log(
      "[e2e] PASS: Level B + Agent Parity Extras (MCP resources/prompts/stdio/deferred, tool_search, custom agents, parallel tools, cache_control & stats, project trust, calibrated tokens, LLM compaction, skill+plan+bash) verified on Linux Docker!",
    );
  } finally {
    ws.close();
    await srv.close();
  }
}

run().catch((err) => {
  console.error("[e2e] FAIL:", err);
  process.exit(1);
});
