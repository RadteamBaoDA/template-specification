import assert from "node:assert/strict";
import fs from "node:fs";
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

  nextMsg(timeoutMs = 30000) {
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

async function waitFor(ws, pred, timeoutMs = 45000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const msg = await ws.nextMsg(deadline - Date.now());
    if (pred(msg)) return msg;
  }
  throw new Error("Timed out waiting for matching WS message");
}

async function run() {
  const repoUrl = process.env.TARGET_REPO_URL || "https://github.com/ViePACS/front-end";
  const srv = createSandboxServer({ port: 0, bindHost: "127.0.0.1", sandboxMode: "local" });
  const { port } = await srv.listen();
  const baseUrl = `http://127.0.0.1:${port}`;
  const afetch = (u, o = {}) =>
    fetch(u, { ...o, headers: { ...o.headers, Authorization: `Bearer ${srv.token}` } });
  const ws = new TestWsClient(port, "127.0.0.1", srv.token);

  try {
    // 1. Check /api/config (.env settings) and HTML MCP + Graphify panels
    const cfgResp = await afetch(`${baseUrl}/api/config`);
    assert.equal(cfgResp.status, 200);
    const cfg = await cfgResp.json();
    assert.equal(cfg.targetRepoUrl, repoUrl);
    assert.equal("apiKey" in cfg, false, "Raw API key must never be exposed in /api/config");

    const htmlResp = await afetch(`${baseUrl}/`);
    assert.equal(htmlResp.status, 200);
    const html = await htmlResp.text();
    assert.ok(html.includes('id="mcpServersView"'));
    assert.ok(html.includes('id="repoUrl"'));
    assert.ok(html.includes("Test Graphify MCP"));

    // 2. Clone https://github.com/ViePACS/front-end + run Graphify code graph index
    console.log(`[e2e-graphify] Preparing & indexing ${repoUrl}...`);
    const prepResp = await afetch(`${baseUrl}/api/repo/prepare`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ repoUrl, indexWithGraphify: true }),
    });
    assert.equal(prepResp.status, 200, await prepResp.clone().text());
    const prep = await prepResp.json();
    assert.ok(fs.existsSync(prep.graphify.graphPath), "Expected graphify-out/graph.json on disk");
    assert.ok(prep.graphify.nodesCount > 0, `Expected >0 nodes, got ${prep.graphify.nodesCount}`);
    assert.ok(prep.graphify.edgesCount > 0, `Expected >0 edges, got ${prep.graphify.edgesCount}`);
    console.log(
      `[e2e-graphify] Indexed ${prep.workspaceDir}: ${prep.graphify.nodesCount} nodes, ${prep.graphify.edgesCount} edges (${prep.graphify.sizeBytes} B)`,
    );

    // 3. Start local agent sandbox pointed at cloned repo with Graphify MCP attached
    const startResp = await afetch(`${baseUrl}/api/sandbox/start`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        mode: "local",
        workspaceSource: "repo",
        repoUrl,
        indexWithGraphify: true,
        permissionMode: "bypass",
      }),
    });
    assert.equal(startResp.status, 200, await startResp.clone().text());
    const status = await startResp.json();
    assert.equal(status.active, true);
    assert.equal(status.graphify.indexed, true);

    await ws.connect();
    await waitFor(ws, (m) => m.type === "sandbox_status" && m.status?.active === true);

    // 4. Check MCP connection status + tools list via get_mcp_status RPC
    ws.sendJson({ type: "rpc", command: { id: "mcp1", type: "get_mcp_status" } });
    const mcpStatus = await waitFor(
      ws,
      (m) => m.type === "agent_rpc" && m.payload?.id === "mcp1",
      45000,
    );
    assert.equal(mcpStatus.payload.success, true, JSON.stringify(mcpStatus.payload));
    const servers = mcpStatus.payload.data.servers || [];
    const graphifySrv = servers.find((s) => s.name === "graphify");
    assert.ok(graphifySrv, `Missing graphify server in ${JSON.stringify(servers)}`);
    assert.equal(graphifySrv.connected, true, `Graphify MCP not connected: ${JSON.stringify(graphifySrv)}`);
    for (const expectedTool of ["query_graph", "graph_stats", "god_nodes"]) {
      assert.ok(
        graphifySrv.remoteTools.includes(expectedTool),
        `Missing Graphify tool ${expectedTool} in ${JSON.stringify(graphifySrv.remoteTools)}`,
      );
      assert.ok(
        graphifySrv.tools.includes(`mcp__graphify__${expectedTool}`),
        `Missing qualified tool mcp__graphify__${expectedTool}`,
      );
    }
    console.log(`[e2e-graphify] MCP connected! Tools (${graphifySrv.remoteTools.length}): ${graphifySrv.remoteTools.join(", ")}`);

    // 5. Execute real Graphify MCP calls (graph_stats & god_nodes) through the coding agent
    ws.sendJson({
      type: "rpc",
      command: { id: "p1", type: "prompt", message: "Query the Graphify code graph stats and god nodes" },
    });
    const toolResults = [];
    let finalReply = "";
    const deadline = Date.now() + 45000;
    while (Date.now() < deadline) {
      const msg = await ws.nextMsg(deadline - Date.now());
      if (msg.type !== "agent_rpc" || msg.payload?.type !== "event") continue;
      const ev = msg.payload.event;
      if (ev.type === "tool_execution_end") {
        assert.equal(ev.isError, false, `Tool ${ev.toolName} errored: ${JSON.stringify(ev.result)}`);
        toolResults.push({
          name: ev.toolName,
          text: (ev.result?.content || []).map((c) => c.text || "").join("\n"),
        });
      } else if (ev.type === "message_end" && ev.message?.role === "assistant") {
        for (const blk of ev.message.content || []) {
          if (blk.type === "text" && blk.text) finalReply = blk.text;
        }
      } else if (ev.type === "agent_end") {
        break;
      }
    }

    assert.ok(toolResults.some((t) => t.name === "mcp__graphify__graph_stats"));
    assert.ok(toolResults.some((t) => t.name === "mcp__graphify__god_nodes"));
    assert.ok(finalReply.includes("Graphify MCP query completed"));

    // 6. Read real repository code (package.json) without looping/errors
    ws.sendJson({
      type: "rpc",
      command: { id: "p2", type: "prompt", message: "Read package.json and summarize" },
    });
    const readTools = [];
    let readReply = "";
    const deadline2 = Date.now() + 30000;
    while (Date.now() < deadline2) {
      const msg = await ws.nextMsg(deadline2 - Date.now());
      if (msg.type !== "agent_rpc" || msg.payload?.type !== "event") continue;
      const ev = msg.payload.event;
      if (ev.type === "tool_execution_end") {
        assert.equal(ev.isError, false, `Tool ${ev.toolName} errored: ${JSON.stringify(ev.result)}`);
        readTools.push({
          name: ev.toolName,
          text: (ev.result?.content || []).map((c) => c.text || "").join("\n"),
        });
      } else if (ev.type === "message_end" && ev.message?.role === "assistant") {
        for (const blk of ev.message.content || []) {
          if (blk.type === "text" && blk.text) readReply = blk.text;
        }
      } else if (ev.type === "agent_end") {
        break;
      }
    }
    assert.equal(readTools.length, 1, `Expected 1 read tool call, got ${readTools.length}`);
    assert.equal(readTools[0].name, "read");
    assert.ok(readTools[0].text.includes('"name"'), "Expected real package.json JSON content");
    assert.ok(readReply.includes("inspected the real workspace files"));

    // 7. General overview prompt on ViePACS/front-end completes cleanly without missing-app.py loop
    ws.sendJson({
      type: "rpc",
      command: { id: "p3", type: "prompt", message: "Explain this repository" },
    });
    const overviewTools = [];
    const deadline3 = Date.now() + 30000;
    while (Date.now() < deadline3) {
      const msg = await ws.nextMsg(deadline3 - Date.now());
      if (msg.type !== "agent_rpc" || msg.payload?.type !== "event") continue;
      const ev = msg.payload.event;
      if (ev.type === "tool_execution_end") {
        assert.equal(ev.isError, false, `Overview tool errored: ${JSON.stringify(ev.result)}`);
        overviewTools.push(ev.toolName);
      } else if (ev.type === "agent_end") {
        break;
      }
    }
    assert.ok(overviewTools.includes("read"), `Expected real repo read, got ${overviewTools}`);

    // 8. Live abort cancels slow streaming turn cleanly & next prompt works
    ws.sendJson({
      type: "rpc",
      command: { id: "p_abort", type: "prompt", message: "test abort slow stream" },
    });
    await waitFor(
      ws,
      (m) =>
        m.type === "agent_rpc" &&
        m.payload?.type === "event" &&
        m.payload?.event?.type === "message_update",
      15000,
    );
    const tAbort = Date.now();
    ws.sendJson({ type: "rpc", command: { id: "ab1", type: "abort" } });
    const abResp = await waitFor(
      ws,
      (m) => m.type === "agent_rpc" && m.payload?.id === "ab1",
      10000,
    );
    assert.equal(abResp.payload.success, true);
    await waitFor(
      ws,
      (m) =>
        m.type === "agent_rpc" &&
        m.payload?.type === "event" &&
        (m.payload?.event?.type === "agent_end" || m.payload?.event?.type === "turn_error"),
      5000,
    );
    assert.ok(Date.now() - tAbort < 2500, "Abort should stop turn cleanly under 2.5s");

    // Verify session is idle and ready for follow-up prompt after abort
    ws.sendJson({
      type: "rpc",
      command: { id: "st_after_abort", type: "get_state" },
    });
    const stAfter = await waitFor(
      ws,
      (m) => m.type === "agent_rpc" && m.payload?.id === "st_after_abort",
      10000,
    );
    assert.equal(stAfter.payload.data.isStreaming, false);

    console.log(
      "[e2e-graphify] PASS: Cloned ViePACS/front-end, indexed with Graphify, connected MCP, read real code without error loops, and verified live abort!",
    );
  } finally {
    ws.close();
    await srv.close();
  }
}

run().catch((err) => {
  console.error("[e2e-graphify] FAIL:", err);
  process.exit(1);
});
