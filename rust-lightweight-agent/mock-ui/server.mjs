import http from "node:http";
import tls from "node:tls";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DEMO_WORKSPACE_DIR = path.join(__dirname, "demo-workspace");
const INDEX_HTML_PATH = path.join(__dirname, "index.html");

const PORT = Number(process.env.PORT ?? 3456);
const HOST = process.env.BIND_HOST ?? "0.0.0.0";
const DEFAULT_SANDBOX_MODE = process.env.SANDBOX_MODE ?? "docker";
const DEFAULT_SANDBOX_IMAGE = process.env.SANDBOX_IMAGE ?? "rust-lightweight-agent:sandbox";
const OPENSANDBOX_URL = (process.env.OPENSANDBOX_URL ?? "http://127.0.0.1:8080/v1").replace(/\/+$/, "");
const OPENSANDBOX_API_KEY = process.env.OPENSANDBOX_API_KEY ?? "";

const WS_MAGIC = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

function execFileAsync(cmd, args, opts = {}) {
  return new Promise((resolve, reject) => {
    execFile(cmd, args, { encoding: "utf8", ...opts }, (err, stdout, stderr) => {
      if (err) {
        const msg = `${cmd} ${args.join(" ")} failed: ${stderr || err.message}`;
        reject(new Error(msg));
        return;
      }
      resolve({ stdout: stdout.trim(), stderr: stderr.trim() });
    });
  });
}

// ---------------------------------------------------------------------------
// Minimal RFC 6455 WebSocket wrapper (zero external deps, client + server)
// ---------------------------------------------------------------------------
class FrameWebSocket {
  constructor(socket, { isClient }) {
    this.socket = socket;
    this.isClient = isClient;
    this.buffer = Buffer.alloc(0);
    this.fragOpcode = 0;
    this.fragChunks = [];
    this.closed = false;
    this.onText = () => {};
    this.onClose = () => {};
    this.onError = () => {};

    socket.on("data", (chunk) => this._onData(chunk));
    socket.on("close", () => {
      if (!this.closed) {
        this.closed = true;
        this.onClose();
      }
    });
    socket.on("error", (err) => {
      this.onError(err);
    });
  }

  _onData(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    while (this.buffer.length >= 2) {
      const b0 = this.buffer[0];
      const b1 = this.buffer[1];
      const fin = (b0 & 0x80) !== 0;
      const opcode = b0 & 0x0f;
      const masked = (b1 & 0x80) !== 0;
      let len = b1 & 0x7f;
      let offset = 2;

      if (len === 126) {
        if (this.buffer.length < offset + 2) return;
        len = this.buffer.readUInt16BE(offset);
        offset += 2;
      } else if (len === 127) {
        if (this.buffer.length < offset + 8) return;
        const hi = this.buffer.readUInt32BE(offset);
        const lo = this.buffer.readUInt32BE(offset + 4);
        len = hi * 2 ** 32 + lo;
        offset += 8;
      }

      let maskKey = null;
      if (masked) {
        if (this.buffer.length < offset + 4) return;
        maskKey = this.buffer.subarray(offset, offset + 4);
        offset += 4;
      }

      if (this.buffer.length < offset + len) return;
      let payload = Buffer.from(this.buffer.subarray(offset, offset + len));
      this.buffer = this.buffer.subarray(offset + len);

      if (maskKey) {
        for (let i = 0; i < payload.length; i += 1) {
          payload[i] ^= maskKey[i % 4];
        }
      }

      if (opcode === 0x8) {
        this.close();
        return;
      }
      if (opcode === 0x9) {
        this._sendFrame(0x0a, payload);
        continue;
      }
      if (opcode === 0x0a) {
        continue;
      }
      if (opcode === 0x1 || opcode === 0x2) {
        if (fin) {
          if (opcode === 0x1) this.onText(payload.toString("utf8"));
        } else {
          this.fragOpcode = opcode;
          this.fragChunks = [payload];
        }
      } else if (opcode === 0x0) {
        this.fragChunks.push(payload);
        if (fin) {
          const joined = Buffer.concat(this.fragChunks);
          const op = this.fragOpcode;
          this.fragChunks = [];
          this.fragOpcode = 0;
          if (op === 0x1) this.onText(joined.toString("utf8"));
        }
      }
    }
  }

  _sendFrame(opcode, payloadBuf) {
    if (this.closed || this.socket.destroyed) return;
    const len = payloadBuf.length;
    const headerParts = [];
    const firstByte = 0x80 | opcode;
    const maskBit = this.isClient ? 0x80 : 0x00;

    if (len < 126) {
      headerParts.push(Buffer.from([firstByte, maskBit | len]));
    } else if (len <= 0xffff) {
      const h = Buffer.alloc(4);
      h[0] = firstByte;
      h[1] = maskBit | 126;
      h.writeUInt16BE(len, 2);
      headerParts.push(h);
    } else {
      const h = Buffer.alloc(10);
      h[0] = firstByte;
      h[1] = maskBit | 127;
      h.writeUInt32BE(Math.floor(len / 2 ** 32), 2);
      h.writeUInt32BE(len >>> 0, 6);
      headerParts.push(h);
    }

    let body = payloadBuf;
    if (this.isClient) {
      const maskKey = crypto.randomBytes(4);
      headerParts.push(maskKey);
      body = Buffer.from(payloadBuf);
      for (let i = 0; i < body.length; i += 1) {
        body[i] ^= maskKey[i % 4];
      }
    }

    this.socket.write(Buffer.concat([...headerParts, body]));
  }

  sendText(text) {
    this._sendFrame(0x1, Buffer.from(text, "utf8"));
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    try {
      this._sendFrame(0x8, Buffer.alloc(0));
      this.socket.end();
    } catch {
      // ignore
    }
    this.onClose();
  }
}

function acceptServerWs(req, socket) {
  const key = req.headers["sec-websocket-key"];
  if (!key) {
    socket.destroy();
    return null;
  }
  const accept = crypto.createHash("sha1").update(key + WS_MAGIC).digest("base64");
  const lines = [
    "HTTP/1.1 101 Switching Protocols",
    "Upgrade: websocket",
    "Connection: Upgrade",
    `Sec-WebSocket-Accept: ${accept}`,
    "",
    "",
  ];
  socket.write(lines.join("\r\n"));
  return new FrameWebSocket(socket, { isClient: false });
}

function connectAgentTlsWs({ host, port, token, subprotocol = "cw.agent.v1" }) {
  return new Promise((resolve, reject) => {
    const wsKey = crypto.randomBytes(16).toString("base64");
    const socket = tls.connect(
      {
        host,
        port,
        servername: "localhost",
        rejectUnauthorized: false,
      },
      () => {
        const reqLines = [
          "GET / HTTP/1.1",
          `Host: ${host}:${port}`,
          "Upgrade: websocket",
          "Connection: Upgrade",
          `Authorization: Bearer ${token}`,
          `Sec-WebSocket-Key: ${wsKey}`,
          "Sec-WebSocket-Version: 13",
          `Sec-WebSocket-Protocol: ${subprotocol}`,
          "",
          "",
        ];
        socket.write(reqLines.join("\r\n"));
      },
    );

    let handshakeDone = false;
    let buf = Buffer.alloc(0);

    const onError = (err) => {
      if (!handshakeDone) {
        socket.destroy();
        reject(err);
      }
    };
    socket.once("error", onError);

    const onData = (chunk) => {
      buf = Buffer.concat([buf, chunk]);
      const sepIdx = buf.indexOf("\r\n\r\n");
      if (sepIdx === -1) return;

      const head = buf.subarray(0, sepIdx).toString("utf8");
      const rest = buf.subarray(sepIdx + 4);
      socket.removeListener("data", onData);
      socket.removeListener("error", onError);

      const statusLine = head.split("\r\n")[0] || "";
      if (!statusLine.includes("101")) {
        socket.destroy();
        reject(new Error(`Agent WSS upgrade failed: ${statusLine}`));
        return;
      }

      handshakeDone = true;
      const ws = new FrameWebSocket(socket, { isClient: true });
      if (rest.length > 0) {
        ws._onData(rest);
      }
      resolve(ws);
    };
    socket.on("data", onData);
  });
}

// ---------------------------------------------------------------------------
// Built-in Mock Coding LLM (OpenAI + Anthropic SSE) + Optional Proxy
// ---------------------------------------------------------------------------
function extractMockState(body, isAnthropic) {
  const msgs = Array.isArray(body.messages) ? body.messages : [];
  let hasPlanRev1 = false;
  let hasReadChecklist = false;
  let hasReadAppPy = false;
  let hasEditedAppPy = false;
  let hasBashPassed = false;
  let hasPlanDone = false;
  let hasToolSearchDepAudit = false;
  let hasMcpDepAuditDone = false;
  let lastUserPrompt = "";

  for (const m of msgs) {
    if (m.role === "user") {
      if (typeof m.content === "string") {
        if (!m.content.startsWith("<compaction_summary")) {
          lastUserPrompt = m.content;
        }
      } else if (Array.isArray(m.content)) {
        for (const blk of m.content) {
          if (blk.type === "text" && blk.text && !blk.text.startsWith("<compaction_summary")) {
            lastUserPrompt = blk.text;
          }
          if (blk.type === "tool_result") {
            const txt = typeof blk.content === "string" ? blk.content : "";
            if (txt.includes("Plan rev 1")) hasPlanRev1 = true;
            if (txt.includes("Skip negative numbers")) hasReadChecklist = true;
            if (txt.includes("def sum_positive")) hasReadAppPy = true;
            if (txt.includes("Successfully replaced text in") && txt.includes("app.py")) {
              hasEditedAppPy = true;
            }
            if (txt.includes("OK") && txt.includes("Ran 3 tests")) hasBashPassed = true;
            if (txt.includes("Plan rev 4") || (txt.includes("[x] p3:") && hasBashPassed)) {
              hasPlanDone = true;
            }
            if (txt.includes("mcp__demo-mcp__dep_audit")) hasToolSearchDepAudit = true;
            if (txt.includes("dep_audit clean:")) hasMcpDepAuditDone = true;
          }
        }
      }
    }
    if (!isAnthropic && m.role === "tool") {
      const txt = typeof m.content === "string" ? m.content : "";
      if (txt.includes("Plan rev 1")) hasPlanRev1 = true;
      if (txt.includes("Skip negative numbers")) hasReadChecklist = true;
      if (txt.includes("def sum_positive")) hasReadAppPy = true;
      if (txt.includes("Successfully replaced text in") && txt.includes("app.py")) {
        hasEditedAppPy = true;
      }
      if (txt.includes("OK") && txt.includes("Ran 3 tests")) hasBashPassed = true;
      if (txt.includes("[x] p3:") && hasBashPassed) hasPlanDone = true;
      if (txt.includes("mcp__demo-mcp__dep_audit")) hasToolSearchDepAudit = true;
      if (txt.includes("dep_audit clean:")) hasMcpDepAuditDone = true;
    }
  }

  return {
    model: body.model || "mock-coder-v1",
    hasPlanRev1,
    hasReadChecklist,
    hasReadAppPy,
    hasEditedAppPy,
    hasBashPassed,
    hasPlanDone,
    hasToolSearchDepAudit,
    hasMcpDepAuditDone,
    lastUserPrompt,
  };
}

function decideMockTurn(state) {
  if (state.lastUserPrompt.includes("Summarize the earlier conversation")) {
    return {
      text: "LLM Compaction Summary: Audited workspace via MCP dep_audit, read code-quality checklist, fixed sum_positive in app.py, and verified python3 -m unittest (3 tests OK).",
    };
  }

  if (state.lastUserPrompt.toLowerCase().includes("audit")) {
    if (!state.hasToolSearchDepAudit) {
      return {
        reasoning: "dep_audit is a deferred MCP tool; activating via tool_search first.",
        toolCalls: [
          {
            id: "tc_search_audit",
            name: "tool_search",
            args: { query: "dep_audit" },
          },
        ],
      };
    }
    if (!state.hasMcpDepAuditDone) {
      return {
        reasoning: "Executing newly activated MCP tool mcp__demo-mcp__dep_audit.",
        toolCalls: [
          {
            id: "tc_mcp_audit",
            name: "mcp__demo-mcp__dep_audit",
            args: { target: "." },
          },
        ],
      };
    }
    if (!state.lastUserPrompt.includes("sum_positive") && !state.lastUserPrompt.includes("code-quality")) {
      return {
        text: `Ran deferred MCP tool \`mcp__demo-mcp__dep_audit\` with model \`${state.model}\`: dep_audit clean (zero external Python packages).`,
      };
    }
  }

  if (!state.hasPlanRev1) {
    return {
      reasoning: "Planning multi-step fix for sum_positive with update_plan.",
      toolCalls: [
        {
          id: "tc_plan_1",
          name: "update_plan",
          args: {
            summary: "Fix sum_positive bug using code-quality checklist and verify in Linux bash",
            items: [
              {
                id: "p1",
                title: "Read code-quality checklist & app.py",
                dependencies: [],
                state: "active",
              },
              {
                id: "p2",
                title: "Edit sum_positive to skip non-positive ints",
                dependencies: ["p1"],
                state: "pending",
              },
              {
                id: "p3",
                title: "Run unittest suite via bash",
                dependencies: ["p2"],
                state: "pending",
              },
            ],
          },
        },
      ],
    };
  }

  if (!state.hasReadChecklist || !state.hasReadAppPy) {
    return {
      reasoning: "Inspecting skill references/checklist.md and workspace app.py.",
      toolCalls: [
        {
          id: "tc_read_ref",
          name: "read",
          args: { path: ".agents/skills/code-quality/references/checklist.md" },
        },
        {
          id: "tc_read_app",
          name: "read",
          args: { path: "app.py" },
        },
      ],
    };
  }

  if (!state.hasEditedAppPy) {
    return {
      reasoning: "Checklist read complete. Marking p1 done, p2 active, and patching app.py.",
      toolCalls: [
        {
          id: "tc_plan_2",
          name: "update_plan",
          args: {
            summary: "Fix sum_positive bug using code-quality checklist and verify in Linux bash",
            items: [
              {
                id: "p1",
                title: "Read code-quality checklist & app.py",
                dependencies: [],
                state: "done",
                note: "inspected app.py & checklist",
              },
              {
                id: "p2",
                title: "Edit sum_positive to skip non-positive ints",
                dependencies: ["p1"],
                state: "active",
              },
              {
                id: "p3",
                title: "Run unittest suite via bash",
                dependencies: ["p2"],
                state: "pending",
              },
            ],
          },
        },
        {
          id: "tc_edit_app",
          name: "edit",
          args: {
            path: "app.py",
            edits: [
              {
                oldText: "    for n in nums:\n        total += n",
                newText: "    for n in nums:\n        if n > 0:\n            total += n",
              },
            ],
          },
        },
      ],
    };
  }

  if (!state.hasBashPassed) {
    return {
      reasoning: "app.py patched. Advancing plan to p3 and running unittest inside Linux sandbox.",
      toolCalls: [
        {
          id: "tc_plan_3",
          name: "update_plan",
          args: {
            summary: "Fix sum_positive bug using code-quality checklist and verify in Linux bash",
            items: [
              {
                id: "p1",
                title: "Read code-quality checklist & app.py",
                dependencies: [],
                state: "done",
                note: "inspected app.py & checklist",
              },
              {
                id: "p2",
                title: "Edit sum_positive to skip non-positive ints",
                dependencies: ["p1"],
                state: "done",
                note: "app.py updated",
              },
              {
                id: "p3",
                title: "Run unittest suite via bash",
                dependencies: ["p2"],
                state: "active",
              },
            ],
          },
        },
        {
          id: "tc_bash_test",
          name: "bash",
          args: {
            command:
              "echo \"running_with_model=$AGENT_MODEL thinking=$AGENT_REASONING_LEVEL\" && python3 -m unittest -v test_app.py",
          },
        },
      ],
    };
  }

  if (!state.hasPlanDone) {
    return {
      reasoning: "All tests passed. Marking final plan item done.",
      toolCalls: [
        {
          id: "tc_plan_4",
          name: "update_plan",
          args: {
            summary: "Fix sum_positive bug using code-quality checklist and verify in Linux bash",
            items: [
              {
                id: "p1",
                title: "Read code-quality checklist & app.py",
                dependencies: [],
                state: "done",
                note: "inspected app.py & checklist",
              },
              {
                id: "p2",
                title: "Edit sum_positive to skip non-positive ints",
                dependencies: ["p1"],
                state: "done",
                note: "app.py updated",
              },
              {
                id: "p3",
                title: "Run unittest suite via bash",
                dependencies: ["p2"],
                state: "done",
                note: "3 tests OK",
              },
            ],
          },
        },
      ],
    };
  }

  return {
    reasoning: `Completed with model ${state.model}.`,
    text: `Fixed \`sum_positive\` in \`app.py\` per \`code-quality\` skill checklist using model \`${state.model}\`, and verified \`python3 -m unittest -v test_app.py\` passed (3 tests OK).`,
  };
}

function sendOpenAiMockSse(res, body) {
  const state = extractMockState(body, false);
  const turn = decideMockTurn(state);
  res.writeHead(200, {
    "Content-Type": "text/event-stream",
    "Cache-Control": "no-cache",
    Connection: "close",
  });

  if (turn.reasoning) {
    res.write(
      `data: ${JSON.stringify({
        choices: [{ delta: { reasoning_content: turn.reasoning } }],
      })}\n\n`,
    );
  }

  if (turn.toolCalls) {
    turn.toolCalls.forEach((tc, index) => {
      res.write(
        `data: ${JSON.stringify({
          choices: [
            {
              delta: {
                tool_calls: [
                  {
                    index,
                    id: tc.id,
                    type: "function",
                    function: {
                      name: tc.name,
                      arguments: JSON.stringify(tc.args),
                    },
                  },
                ],
              },
            },
          ],
        })}\n\n`,
      );
    });
    res.write(
      `data: ${JSON.stringify({
        choices: [{ delta: {}, finish_reason: "tool_calls" }],
        usage: { prompt_tokens: 120, completion_tokens: 45, total_tokens: 165 },
      })}\n\n`,
    );
  } else {
    const words = turn.text.split(" ");
    for (let i = 0; i < words.length; i += 1) {
      const token = (i === 0 ? "" : " ") + words[i];
      res.write(
        `data: ${JSON.stringify({
          choices: [{ delta: { content: token } }],
        })}\n\n`,
      );
    }
    res.write(
      `data: ${JSON.stringify({
        choices: [{ delta: {}, finish_reason: "stop" }],
        usage: { prompt_tokens: 180, completion_tokens: 40, total_tokens: 220 },
      })}\n\n`,
    );
  }
  res.end("data: [DONE]\n\n");
}

function sendAnthropicMockSse(res, body) {
  const state = extractMockState(body, true);
  const turn = decideMockTurn(state);
  res.writeHead(200, {
    "Content-Type": "text/event-stream",
    "Cache-Control": "no-cache",
    Connection: "close",
  });

  const emit = (ev, obj) => {
    res.write(`event: ${ev}\ndata: ${JSON.stringify(obj)}\n\n`);
  };

  const hasCacheControl =
    Array.isArray(body.system) && body.system.some((blk) => Boolean(blk?.cache_control));
  const msgCount = Array.isArray(body.messages) ? body.messages.length : 0;
  emit("message_start", {
    type: "message_start",
    message: {
      id: "msg_mock_1",
      model: state.model,
      usage: {
        input_tokens: 110,
        output_tokens: 0,
        cache_creation_input_tokens: hasCacheControl ? 640 : 0,
        cache_read_input_tokens: hasCacheControl && msgCount > 1 ? 1850 : 0,
      },
    },
  });

  let idx = 0;
  if (turn.reasoning) {
    emit("content_block_start", {
      type: "content_block_start",
      index: idx,
      content_block: { type: "thinking", thinking: "" },
    });
    emit("content_block_delta", {
      type: "content_block_delta",
      index: idx,
      delta: { type: "thinking_delta", thinking: turn.reasoning },
    });
    emit("content_block_stop", { type: "content_block_stop", index: idx });
    idx += 1;
  }

  if (turn.toolCalls) {
    for (const tc of turn.toolCalls) {
      emit("content_block_start", {
        type: "content_block_start",
        index: idx,
        content_block: { type: "tool_use", id: tc.id, name: tc.name, input: {} },
      });
      emit("content_block_delta", {
        type: "content_block_delta",
        index: idx,
        delta: { type: "input_json_delta", partial_json: JSON.stringify(tc.args) },
      });
      emit("content_block_stop", { type: "content_block_stop", index: idx });
      idx += 1;
    }
    emit("message_delta", {
      type: "message_delta",
      delta: { stop_reason: "tool_use" },
      usage: { output_tokens: 45 },
    });
  } else {
    emit("content_block_start", {
      type: "content_block_start",
      index: idx,
      content_block: { type: "text", text: "" },
    });
    emit("content_block_delta", {
      type: "content_block_delta",
      index: idx,
      delta: { type: "text_delta", text: turn.text },
    });
    emit("content_block_stop", { type: "content_block_stop", index: idx });
    emit("message_delta", {
      type: "message_delta",
      delta: { stop_reason: "end_turn" },
      usage: { output_tokens: 38 },
    });
  }
  emit("message_stop", { type: "message_stop" });
  res.end();
}

// ---------------------------------------------------------------------------
// Sandbox Manager (Docker Linux & OpenSandbox REST adapter)
// ---------------------------------------------------------------------------
export function createSandboxServer({
  port = PORT,
  bindHost = HOST,
  sandboxMode = DEFAULT_SANDBOX_MODE,
  sandboxImage = DEFAULT_SANDBOX_IMAGE,
} = {}) {
  const browserClients = new Set();
  const state = {
    active: false,
    mode: sandboxMode,
    containerId: null,
    containerName: null,
    opensandboxId: null,
    workspaceDir: null,
    hostPort: null,
    token: null,
    agentWs: null,
    statusMessage: "Idle",
  };

  function broadcastToUi(obj) {
    const payload = JSON.stringify(obj);
    for (const client of browserClients) {
      client.sendText(payload);
    }
  }

  function listWorkspaceFiles(dir, prefix = "") {
    if (!dir || !fs.existsSync(dir)) return [];
    const results = [];
    const entries = fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name));
    for (const ent of entries) {
      if (ent.name === ".git" || ent.name === "node_modules") continue;
      const rel = prefix ? `${prefix}/${ent.name}` : ent.name;
      const full = path.join(dir, ent.name);
      if (ent.isDirectory()) {
        results.push(...listWorkspaceFiles(full, rel));
      } else if (ent.isFile()) {
        results.push(rel);
      }
    }
    return results;
  }

  async function stopSandbox() {
    if (state.agentWs) {
      state.agentWs.close();
      state.agentWs = null;
    }
    if (state.containerName) {
      try {
        await execFileAsync("docker", ["rm", "-f", state.containerName]);
      } catch {
        // ignore already removed
      }
    }
    if (state.opensandboxId) {
      try {
        const headers = OPENSANDBOX_API_KEY ? { "OPEN-SANDBOX-API-KEY": OPENSANDBOX_API_KEY } : {};
        await fetch(`${OPENSANDBOX_URL}/sandboxes/${state.opensandboxId}`, {
          method: "DELETE",
          headers,
        });
      } catch {
        // ignore cleanup failure
      }
    }
    if (state.workspaceDir) {
      try {
        fs.rmSync(state.workspaceDir, { recursive: true, force: true });
      } catch {
        // ignore
      }
    }
    state.active = false;
    state.containerId = null;
    state.containerName = null;
    state.opensandboxId = null;
    state.workspaceDir = null;
    state.hostPort = null;
    state.token = null;
    state.statusMessage = "Stopped";
    broadcastToUi({ type: "sandbox_status", status: getStatusPayload() });
  }

  function getStatusPayload() {
    return {
      active: state.active,
      mode: state.mode,
      containerName: state.containerName,
      opensandboxId: state.opensandboxId,
      hostPort: state.hostPort,
      statusMessage: state.statusMessage,
    };
  }

  async function startSandbox(opts = {}) {
    await stopSandbox();
    const serverAddr = httpServer.address();
    const actualPort = typeof serverAddr === "object" && serverAddr ? serverAddr.port : port;
    const mode = opts.mode || sandboxMode;
    state.mode = mode;

    const workDir = fs.mkdtempSync(path.join(os.tmpdir(), "rla-sandbox-ws-"));
    fs.cpSync(DEMO_WORKSPACE_DIR, workDir, { recursive: true });
    state.workspaceDir = workDir;

    const token = crypto.randomBytes(24).toString("hex");
    state.token = token;

    const protocol = opts.apiProtocol || "openai-completions";
    const apiUrl =
      opts.apiUrl && opts.apiUrl.trim()
        ? opts.apiUrl.trim()
        : `http://host.docker.internal:${actualPort}/mock-llm/v1`;
    const modelId = (opts.modelId || "mock-coder-v1").trim();
    const provider = (opts.provider || "mock-openai").trim();
    const thinkingLevel = opts.thinkingLevel || "medium";
    const modelsCatalog = opts.modelsJson
      ? typeof opts.modelsJson === "string"
        ? opts.modelsJson
        : JSON.stringify(opts.modelsJson)
      : JSON.stringify([
          {
            id: "mock-coder-v1",
            name: "Mock Coder v1 (OpenAI SSE)",
            provider: "mock-openai",
            baseUrl: `http://host.docker.internal:${actualPort}/mock-llm/v1`,
            apiProtocol: "openai-completions",
            contextWindow: 128000,
            reasoning: true,
          },
          {
            id: "claude-mock-sonnet",
            name: "Claude Mock Sonnet (Anthropic SSE)",
            provider: "mock-anthropic",
            baseUrl: `http://host.docker.internal:${actualPort}/mock-llm/v1`,
            apiProtocol: "anthropic-messages",
            contextWindow: 200000,
            maxTokens: 4096,
            reasoning: true,
          },
        ]);

    const envMap = {
      SANDBOX_TOKEN: token,
      OPENAI_BASE_URL: apiUrl,
      OPENAI_API_KEY: opts.apiKey || "mock-key",
      AGENT_MODEL: modelId,
      AGENT_PROVIDER: provider,
      AGENT_API_PROTOCOL: protocol,
      AGENT_THINKING_LEVEL: thinkingLevel,
      AGENT_DEFER_TOOLS: opts.deferTools || "ls",
      AGENT_MODELS_JSON: modelsCatalog,
    };
    if (opts.temperature !== undefined && opts.temperature !== null && `${opts.temperature}` !== "") {
      envMap.AGENT_TEMPERATURE = `${opts.temperature}`;
    }
    if (opts.maxTokens !== undefined && opts.maxTokens !== null && `${opts.maxTokens}` !== "") {
      envMap.AGENT_MAX_TOKENS = `${opts.maxTokens}`;
    }

    const startupScript = [
      "set -eu",
      "mkdir -p /tmp/agent-tls",
      'printf "%s" "$SANDBOX_TOKEN" > /tmp/agent-tls/token',
      "openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out /tmp/agent-tls/key.pem >/dev/null 2>&1",
      "openssl req -new -x509 -key /tmp/agent-tls/key.pem -out /tmp/agent-tls/cert.pem -days 1 -subj /CN=localhost >/dev/null 2>&1",
      "exec rust-lightweight-agent wss-serve --listen 0.0.0.0:8443 --cwd /workspace --tls-cert /tmp/agent-tls/cert.pem --tls-key /tmp/agent-tls/key.pem --token-file /tmp/agent-tls/token",
    ].join("\n");

    let connectHost = "127.0.0.1";
    let connectPort = 0;

    if (mode === "opensandbox") {
      state.statusMessage = "Creating OpenSandbox Linux container...";
      broadcastToUi({ type: "sandbox_status", status: getStatusPayload() });
      const headers = { "Content-Type": "application/json" };
      if (OPENSANDBOX_API_KEY) headers["OPEN-SANDBOX-API-KEY"] = OPENSANDBOX_API_KEY;

      const createResp = await fetch(`${OPENSANDBOX_URL}/sandboxes`, {
        method: "POST",
        headers,
        body: JSON.stringify({
          image: { uri: sandboxImage },
          entrypoint: ["sh", "-lc", startupScript],
          timeout: 1800,
          env: envMap,
          volumes: [
            {
              name: "workspace",
              host: { path: workDir },
              mountPath: "/workspace",
              readOnly: false,
            },
          ],
        }),
      });
      if (!createResp.ok) {
        const body = await createResp.text();
        throw new Error(`OpenSandbox create failed (${createResp.status}): ${body}`);
      }
      const created = await createResp.json();
      state.opensandboxId = created.id;

      // Poll OpenSandbox until Running + endpoint on 8443 is ready
      for (let i = 0; i < 40; i += 1) {
        const epResp = await fetch(`${OPENSANDBOX_URL}/sandboxes/${state.opensandboxId}/endpoints/8443`, {
          headers,
        });
        if (epResp.ok) {
          const epData = await epResp.json();
          const epStr = epData.endpoint || "";
          const parts = epStr.split(":");
          if (parts.length === 2 && Number(parts[1]) > 0) {
            connectHost = parts[0];
            connectPort = Number(parts[1]);
            break;
          }
        }
        await new Promise((r) => setTimeout(r, 300));
      }
      if (!connectPort) {
        throw new Error("Timed out waiting for OpenSandbox endpoint on port 8443");
      }
    } else {
      state.statusMessage = "Starting Docker Linux container...";
      broadcastToUi({ type: "sandbox_status", status: getStatusPayload() });
      const cname = `rla-sandbox-${Date.now()}-${crypto.randomBytes(3).toString("hex")}`;
      const args = [
        "run",
        "-d",
        "--rm",
        "--name",
        cname,
        "--add-host=host.docker.internal:host-gateway",
        "-p",
        "127.0.0.1:0:8443",
        "-v",
        `${workDir}:/workspace`,
        "-w",
        "/workspace",
      ];
      for (const [k, v] of Object.entries(envMap)) {
        args.push("-e", `${k}=${v}`);
      }
      args.push("--entrypoint", "sh", sandboxImage, "-lc", startupScript);

      const { stdout: cid } = await execFileAsync("docker", args);
      state.containerId = cid;
      state.containerName = cname;

      const { stdout: portMapping } = await execFileAsync("docker", ["port", cname, "8443/tcp"]);
      const firstLine = portMapping.split(/\r?\n/)[0] || "";
      const portMatch = firstLine.match(/:(\d+)\s*$/);
      if (!portMatch) {
        throw new Error(`Could not resolve mapped Docker port from: ${portMapping}`);
      }
      connectPort = Number(portMatch[1]);
    }

    state.hostPort = connectPort;
    state.statusMessage = `Connecting WSS to Linux sandbox (${connectHost}:${connectPort})...`;
    broadcastToUi({ type: "sandbox_status", status: getStatusPayload() });

    let agentWs = null;
    let lastErr = null;
    for (let attempt = 0; attempt < 30; attempt += 1) {
      try {
        agentWs = await connectAgentTlsWs({ host: connectHost, port: connectPort, token });
        break;
      } catch (err) {
        lastErr = err;
        await new Promise((r) => setTimeout(r, 250));
      }
    }
    if (!agentWs) {
      let logs = "";
      if (state.containerName) {
        try {
          const out = await execFileAsync("docker", ["logs", state.containerName]);
          logs = out.stdout || out.stderr;
        } catch {
          // ignore
        }
      }
      await stopSandbox();
      throw new Error(`Failed to connect WSS to sandbox agent: ${lastErr?.message || "unknown"}\n${logs}`);
    }

    state.agentWs = agentWs;
    state.active = true;
    state.statusMessage = `Connected (${mode}: ${connectHost}:${connectPort})`;

    agentWs.onText = (line) => {
      try {
        const parsed = JSON.parse(line);
        broadcastToUi({ type: "agent_rpc", payload: parsed });
      } catch {
        broadcastToUi({ type: "agent_raw", payload: line });
      }
    };
    agentWs.onClose = () => {
      if (state.active) {
        state.active = false;
        state.statusMessage = "Agent WSS disconnected";
        broadcastToUi({ type: "sandbox_status", status: getStatusPayload() });
      }
    };
    agentWs.onError = (err) => {
      broadcastToUi({ type: "error", error: err.message });
    };

    broadcastToUi({ type: "sandbox_status", status: getStatusPayload() });
    return getStatusPayload();
  }

  function readJsonBody(req) {
    return new Promise((resolve, reject) => {
      let data = "";
      req.on("data", (chunk) => {
        data += chunk;
        if (data.length > 5 * 1024 * 1024) reject(new Error("Request body too large"));
      });
      req.on("end", () => {
        if (!data.trim()) {
          resolve({});
          return;
        }
        try {
          resolve(JSON.parse(data));
        } catch (err) {
          reject(err);
        }
      });
      req.on("error", reject);
    });
  }

  function jsonRes(res, status, obj) {
    const body = JSON.stringify(obj);
    res.writeHead(status, { "Content-Type": "application/json" });
    res.end(body);
  }

  const httpServer = http.createServer(async (req, res) => {
    const url = new URL(req.url || "/", `http://${req.headers.host || "localhost"}`);
    try {
      if (req.method === "GET" && url.pathname === "/") {
        const html = fs.readFileSync(INDEX_HTML_PATH, "utf8");
        res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
        res.end(html);
        return;
      }

      if (req.method === "GET" && url.pathname === "/api/status") {
        jsonRes(res, 200, getStatusPayload());
        return;
      }

      if (req.method === "POST" && url.pathname === "/api/sandbox/start") {
        const body = await readJsonBody(req);
        const status = await startSandbox(body);
        jsonRes(res, 200, status);
        return;
      }

      if (req.method === "POST" && url.pathname === "/api/sandbox/stop") {
        await stopSandbox();
        jsonRes(res, 200, getStatusPayload());
        return;
      }

      if (req.method === "GET" && url.pathname === "/api/workspace/files") {
        jsonRes(res, 200, {
          files: listWorkspaceFiles(state.workspaceDir || DEMO_WORKSPACE_DIR),
        });
        return;
      }

      if (req.method === "GET" && url.pathname === "/api/workspace/file") {
        const rel = url.searchParams.get("path") || "";
        const base = path.resolve(state.workspaceDir || DEMO_WORKSPACE_DIR);
        const target = path.resolve(base, rel);
        if (!target.startsWith(base + path.sep) && target !== base) {
          jsonRes(res, 403, { error: "Path outside workspace" });
          return;
        }
        if (!fs.existsSync(target) || !fs.statSync(target).isFile()) {
          jsonRes(res, 404, { error: "File not found" });
          return;
        }
        jsonRes(res, 200, { path: rel, content: fs.readFileSync(target, "utf8") });
        return;
      }

      if (req.method === "POST" && url.pathname === "/mock-llm/v1/chat/completions") {
        const body = await readJsonBody(req);
        sendOpenAiMockSse(res, body);
        return;
      }

      if (req.method === "POST" && url.pathname === "/mock-llm/v1/messages") {
        const body = await readJsonBody(req);
        sendAnthropicMockSse(res, body);
        return;
      }

      jsonRes(res, 404, { error: "Not found" });
    } catch (err) {
      jsonRes(res, 500, { error: err.message });
    }
  });

  httpServer.on("upgrade", (req, socket) => {
    const url = new URL(req.url || "/", `http://${req.headers.host || "localhost"}`);
    if (url.pathname !== "/ws") {
      socket.destroy();
      return;
    }
    const ws = acceptServerWs(req, socket);
    if (!ws) return;
    browserClients.add(ws);
    ws.sendText(JSON.stringify({ type: "sandbox_status", status: getStatusPayload() }));

    ws.onText = (msg) => {
      let parsed;
      try {
        parsed = JSON.parse(msg);
      } catch {
        return;
      }
      if (parsed.type === "rpc" && parsed.command) {
        if (!state.agentWs || !state.active) {
          ws.sendText(JSON.stringify({ type: "error", error: "Sandbox is not running" }));
          return;
        }
        state.agentWs.sendText(JSON.stringify(parsed.command));
      }
    };
    ws.onClose = () => {
      browserClients.delete(ws);
    };
  });

  return {
    httpServer,
    startSandbox,
    stopSandbox,
    getStatusPayload,
    listen: () =>
      new Promise((resolve) => {
        httpServer.listen(port, bindHost, () => {
          const addr = httpServer.address();
          resolve({ port: addr.port, host: bindHost });
        });
      }),
    close: async () => {
      await stopSandbox();
      await new Promise((resolve) => httpServer.close(resolve));
    },
  };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const srv = createSandboxServer();
  srv.listen().then(({ port }) => {
    console.log(`Mock UI + OpenSandbox/Docker BE listening on http://127.0.0.1:${port}`);
    console.log(`Sandbox mode: ${DEFAULT_SANDBOX_MODE}, image: ${DEFAULT_SANDBOX_IMAGE}`);
  });
  for (const sig of ["SIGINT", "SIGTERM"]) {
    process.on(sig, async () => {
      await srv.close();
      process.exit(0);
    });
  }
}
