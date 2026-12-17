import http from "node:http";
import tls from "node:tls";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { execFile, spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DEMO_WORKSPACE_DIR = path.join(__dirname, "demo-workspace");
const INDEX_HTML_PATH = path.join(__dirname, "index.html");
const DEFAULT_WORKSPACES_DIR = path.join(__dirname, ".workspaces");

function loadDotEnvFile(filePath, overrideExisting = false) {
  if (!fs.existsSync(filePath)) return false;
  const raw = fs.readFileSync(filePath, "utf8");
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const eq = trimmed.indexOf("=");
    if (eq <= 0) continue;
    const key = trimmed.slice(0, eq).trim();
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(key)) continue;
    let val = trimmed.slice(eq + 1).trim();
    if (
      (val.startsWith('"') && val.endsWith('"')) ||
      (val.startsWith("'") && val.endsWith("'"))
    ) {
      val = val.slice(1, -1).replace(/\\n/g, "\n");
    }
    if (overrideExisting || process.env[key] === undefined) {
      process.env[key] = val;
    }
  }
  return true;
}

const ENV_LOADED_FROM = [];
// `node --test` sets NODE_TEST_CONTEXT: tests must not pick up a local .env (bind host, real keys).
if (!process.env.NODE_TEST_CONTEXT) {
  if (loadDotEnvFile(path.join(__dirname, ".env"))) {
    ENV_LOADED_FROM.push("mock-ui/.env");
  }
  if (loadDotEnvFile(path.resolve(__dirname, "..", ".env"))) {
    ENV_LOADED_FROM.push(".env");
  }
}

function parseBoolEnv(raw, fallback) {
  if (raw === undefined || raw === null || `${raw}`.trim() === "") return fallback;
  return ["1", "true", "yes", "on"].includes(String(raw).trim().toLowerCase());
}

export function getRuntimeConfig() {
  const apiKey = process.env.LLM_API_KEY ?? process.env.OPENAI_API_KEY ?? "";
  return {
    envFilesLoaded: ENV_LOADED_FROM,
    sandboxMode: process.env.SANDBOX_MODE ?? "local",
    sandboxImage: process.env.SANDBOX_IMAGE ?? "rust-lightweight-agent:sandbox",
    apiProtocol: process.env.LLM_API_PROTOCOL ?? "openai-completions",
    modelId: process.env.LLM_MODEL ?? "mock-coder-v1",
    provider: process.env.LLM_PROVIDER ?? "mock-openai",
    apiUrl: process.env.LLM_API_URL ?? process.env.OPENAI_BASE_URL ?? "",
    hasApiKey: Boolean(apiKey && apiKey.trim() && apiKey !== "mock-key"),
    thinkingLevel: process.env.LLM_THINKING_LEVEL ?? "medium",
    temperature: process.env.LLM_TEMPERATURE ?? "0.2",
    maxTokens: process.env.LLM_MAX_TOKENS ?? "",
    contextWindow: process.env.LLM_CONTEXT_WINDOW ?? "128000",
    modelsJson: process.env.AGENT_MODELS_JSON ?? "",
    permissionMode: process.env.AGENT_PERMISSION_MODE ?? "bypass",
    projectTrust: process.env.AGENT_PROJECT_TRUST ?? "always",
    targetRepoUrl: process.env.TARGET_REPO_URL ?? "https://github.com/ViePACS/front-end",
    targetRepoBranch: process.env.TARGET_REPO_BRANCH ?? "",
    workspacesDir: process.env.MOCK_WORKSPACES_DIR || DEFAULT_WORKSPACES_DIR,
    graphifyEnabled: parseBoolEnv(process.env.GRAPHIFY_ENABLED, true),
    graphifyUvxCmd: process.env.GRAPHIFY_UVX_CMD || "uvx",
    graphifyPackage: process.env.GRAPHIFY_PACKAGE || "graphifyy[mcp]",
    graphifyForceReindex: parseBoolEnv(process.env.GRAPHIFY_FORCE_REINDEX, false),
  };
}

const PORT = Number(process.env.PORT ?? 3456);
const HOST = process.env.BIND_HOST ?? "127.0.0.1";
const DEFAULT_SANDBOX_MODE = process.env.SANDBOX_MODE ?? "local";
const DEFAULT_SANDBOX_IMAGE = process.env.SANDBOX_IMAGE ?? "rust-lightweight-agent:sandbox";
const OPENSANDBOX_URL = (process.env.OPENSANDBOX_URL ?? "http://127.0.0.1:8080/v1").replace(/\/+$/, "");
const OPENSANDBOX_API_KEY = process.env.OPENSANDBOX_API_KEY ?? "";

const WS_MAGIC = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

function execFileAsync(cmd, args, opts = {}) {
  return new Promise((resolve, reject) => {
    execFile(
      cmd,
      args,
      { encoding: "utf8", maxBuffer: 50 * 1024 * 1024, ...opts, shell: false },
      (err, stdout, stderr) => {
        if (err) {
          const msg = `${cmd} ${args.join(" ")} failed: ${stderr || stdout || err.message}`;
          reject(new Error(msg));
          return;
        }
        resolve({ stdout: stdout.trim(), stderr: stderr.trim() });
      },
    );
  });
}

function repoSlugFromUrl(repoUrl) {
  const cleaned = String(repoUrl || "").trim().replace(/\.git$/i, "").replace(/\/+$/, "");
  const parts = cleaned.split(/[/:]/).filter(Boolean);
  const tail = parts.slice(-2).join("-") || "repo";
  return tail.replace(/[^A-Za-z0-9._-]+/g, "-");
}

function badRequest(message) {
  return Object.assign(new Error(message), { status: 400 });
}

// /api/sandbox/start allowlist with the expected JSON type of each field.
const START_FIELDS = {
  ...Object.fromEntries(
    "mode workspaceSource repoUrl branch apiProtocol apiUrl apiKey modelId provider thinkingLevel modelsJson permissionMode projectTrust".split(" ").map((k) => [k, "string"]),
  ),
  ...Object.fromEntries("temperature maxTokens contextWindow maxTurns".split(" ").map((k) => [k, "string|number"])),
  ...Object.fromEntries("indexWithGraphify forceReindex deferTools nonInteractive noMcp".split(" ").map((k) => [k, "boolean"])),
};

function validateStartBody(body) {
  if (!body || typeof body !== "object" || Array.isArray(body)) throw badRequest("body must be an object");
  for (const [k, v] of Object.entries(body)) {
    if (!Object.hasOwn(START_FIELDS, k)) throw badRequest(`unknown field: ${k}`);
    if (v === undefined || v === null) continue;
    const want = START_FIELDS[k];
    const ok = want === "string|number" ? typeof v === "string" || typeof v === "number" : typeof v === want;
    if (!ok) throw badRequest(`invalid type for ${k}`);
  }
  return body;
}
const REPO_KEYS = new Set(["repoUrl", "branch", "indexWithGraphify", "forceReindex"]);
const BRANCH_RE = /^[A-Za-z0-9][A-Za-z0-9._/-]{0,199}$/;
const CHILD_RE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;

export function validateRepoRequest(body = {}) {
  if (!body || typeof body !== "object" || Array.isArray(body)) throw badRequest("body must be an object");
  for (const k of Object.keys(body)) if (!REPO_KEYS.has(k)) throw badRequest(`unknown field: ${k}`);
  const cfg = getRuntimeConfig();
  const repoUrl = String(body.repoUrl || cfg.targetRepoUrl || "").trim();
  let u;
  try {
    u = new URL(repoUrl);
  } catch {
    throw badRequest("repoUrl must be an https:// URL");
  }
  if (u.protocol !== "https:" || !u.hostname || u.username || u.password || /\s/.test(repoUrl))
    throw badRequest("repoUrl must be an https:// URL without credentials");
  const branch = String(body.branch ?? cfg.targetRepoBranch ?? "").trim();
  if (
    branch &&
    (!BRANCH_RE.test(branch) ||
      branch.includes("..") ||
      branch.includes("//") ||
      branch.includes("/.") ||
      branch.endsWith("/") ||
      branch.endsWith(".lock"))
  )
    throw badRequest("invalid branch");
  const flag = (v, d) => {
    if (v === undefined || v === null) return d;
    if (typeof v !== "boolean") throw badRequest("indexWithGraphify and forceReindex must be booleans");
    return v;
  };
  return {
    repoUrl: u.href,
    branch,
    indexWithGraphify: flag(body.indexWithGraphify, true),
    forceReindex: flag(body.forceReindex, false),
  };
}

// Absolute path of `name` directly under rootDir; refuses traversal and symlinks that leave rootDir.
export function confinedChild(rootDir, name) {
  if (typeof name !== "string" || !CHILD_RE.test(name) || name.includes("..")) throw badRequest("invalid workspace name");
  const realRoot = fs.realpathSync(rootDir);
  const child = path.join(realRoot, name);
  // lstat sees dangling links too; a link whose target is missing cannot be proven confined, so it is refused.
  if (fs.lstatSync(child, { throwIfNoEntry: false })) {
    let real;
    try {
      real = fs.realpathSync(child);
    } catch {
      throw badRequest("workspace escapes root");
    }
    if (path.dirname(real) !== realRoot) throw badRequest("workspace escapes root");
  }
  return child;
}

function isInside(base, target) {
  const r = path.relative(base, target);
  return r === "" || (r !== ".." && !r.startsWith(".." + path.sep) && !path.isAbsolute(r));
}

function readGraphifyStats(graphPath) {
  if (!fs.existsSync(graphPath)) return null;
  const raw = fs.readFileSync(graphPath, "utf8");
  const parsed = JSON.parse(raw);
  const nodesCount = Array.isArray(parsed.nodes) ? parsed.nodes.length : 0;
  const edgesCount = Array.isArray(parsed.links)
    ? parsed.links.length
    : Array.isArray(parsed.edges)
      ? parsed.edges.length
      : 0;
  return {
    indexed: true,
    graphPath,
    nodesCount,
    edgesCount,
    sizeBytes: fs.statSync(graphPath).size,
  };
}

export async function prepareRepoWorkspace(req = {}) {
  const { repoUrl: targetUrl, branch: b, indexWithGraphify, forceReindex } = validateRepoRequest(req);
  const cfg = getRuntimeConfig();
  const rootDir = path.resolve(cfg.workspacesDir);
  fs.mkdirSync(rootDir, { recursive: true });
  const repoDir = confinedChild(rootDir, repoSlugFromUrl(targetUrl));
  let reusedClone = false;

  if (fs.existsSync(path.join(repoDir, ".git"))) {
    reusedClone = true;
  } else {
    if (fs.existsSync(repoDir)) {
      fs.rmSync(repoDir, { recursive: true, force: true });
    }
    await execFileAsync("git", ["clone", "--depth", "1", ...(b ? ["--branch", b] : []), "--", targetUrl, repoDir]);
  }

  let graphify = {
    indexed: false,
    graphPath: path.join(repoDir, "graphify-out", "graph.json"),
    nodesCount: 0,
    edgesCount: 0,
    sizeBytes: 0,
    durationMs: 0,
  };

  if (indexWithGraphify) {
    const graphPath = path.join(repoDir, "graphify-out", "graph.json");
    const t0 = Date.now();
    if (!fs.existsSync(graphPath) || forceReindex) {
      await execFileAsync(cfg.graphifyUvxCmd, ["--from", cfg.graphifyPackage, "graphify", "update", repoDir, "--force"], {
        cwd: repoDir,
        env: {
          ...process.env,
          PYTHONUTF8: "1",
          PYTHONIOENCODING: "utf-8",
          GRAPHIFY_FORCE: "1",
        },
      });
    }
    const stats = readGraphifyStats(graphPath);
    if (!stats || stats.nodesCount === 0) {
      throw new Error(`Graphify did not produce a valid graph at ${graphPath}`);
    }
    graphify = {
      ...stats,
      durationMs: Date.now() - t0,
    };
  }

  return {
    repoUrl: targetUrl,
    branch: b,
    workspaceDir: repoDir,
    reusedClone,
    graphify,
  };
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
  let lastHumanUserIdx = -1;

  for (let i = 0; i < msgs.length; i += 1) {
    const m = msgs[i];
    if (m.role === "user") {
      if (typeof m.content === "string") {
        if (!m.content.startsWith("<compaction_summary")) {
          lastUserPrompt = m.content;
          lastHumanUserIdx = i;
        }
      } else if (Array.isArray(m.content)) {
        let sawHumanText = false;
        for (const blk of m.content) {
          if (blk.type === "text" && blk.text && !blk.text.startsWith("<compaction_summary")) {
            lastUserPrompt = blk.text;
            sawHumanText = true;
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
        if (sawHumanText) lastHumanUserIdx = i;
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

  const toolTextsSincePrompt = [];
  if (lastHumanUserIdx >= 0) {
    for (let i = lastHumanUserIdx + 1; i < msgs.length; i += 1) {
      const m = msgs[i];
      if (!isAnthropic && m.role === "tool") {
        toolTextsSincePrompt.push(typeof m.content === "string" ? m.content : "");
      }
      if (isAnthropic && m.role === "user" && Array.isArray(m.content)) {
        for (const blk of m.content) {
          if (blk.type === "tool_result") {
            toolTextsSincePrompt.push(typeof blk.content === "string" ? blk.content : "");
          }
        }
      }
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
    toolTextsSincePrompt,
  };
}

function pickExistingFiles(wsDir, candidates) {
  if (!wsDir || !fs.existsSync(wsDir)) return [];
  const found = [];
  for (const rel of candidates) {
    try {
      const full = path.resolve(wsDir, rel);
      if (fs.existsSync(full) && fs.statSync(full).isFile()) {
        found.push(rel);
      }
    } catch {
      // ignore
    }
  }
  return found;
}

function extractExplicitFilePaths(promptText) {
  const withoutUrls = String(promptText || "").replace(/https?:\/\/\S+/gi, " ");
  const matches =
    withoutUrls.match(
      /[A-Za-z0-9._-]+(?:\/[A-Za-z0-9._-]+)*\.(?:tsx|ts|jsx|js|mjs|cjs|json|markdown|md|py|rs|html|scss|css|yaml|yml|txt|sh)(?![A-Za-z0-9_])/g,
    ) || [];
  return [...new Set(matches)].slice(0, 4);
}

function decideMockTurn(state, runtimeCtx = {}) {
  const results = state.toolTextsSincePrompt || [];
  if (results.length >= 8) {
    return {
      text: `Stopped after ${results.length} tool outputs (circuit breaker). Latest output:\n${results.slice(-2).join("\n---\n").slice(0, 1500)}`,
    };
  }

  if (state.lastUserPrompt.includes("Summarize the earlier conversation")) {
    return {
      text: "LLM Compaction Summary: Audited workspace via MCP dep_audit, read code-quality checklist, fixed sum_positive in app.py, and verified python3 -m unittest (3 tests OK).",
    };
  }

  const wsDir = runtimeCtx.workspaceDir || "";
  const hasAppPy = Boolean(wsDir && fs.existsSync(path.join(wsDir, "app.py")));
  const hasDemoMcp = Boolean(
    wsDir && fs.existsSync(path.join(wsDir, ".agent", "demo-mcp-server.py")),
  );
  const lowerPrompt = state.lastUserPrompt.toLowerCase();

  if (lowerPrompt.includes("test abort") || lowerPrompt.includes("slow abort")) {
    return {
      slowStream: true,
      reasoning: "Streaming slow chunks to exercise live abort cancellation.",
      text: Array.from({ length: 20 }, (_, i) => `chunk_${String(i + 1).padStart(2, "0")}`).join(" "),
    };
  }

  if (lowerPrompt.includes("graphify") || lowerPrompt.includes("code graph")) {
    if (!runtimeCtx.hasGraphify && results.length === 0) {
      return {
        text: "Graphify MCP is not attached to the current Demo workspace. Switch Workspace Source to Git Repo + Graphify Code Graph MCP and restart sandbox to query Graphify.",
      };
    }
    if (results.length === 0) {
      return {
        reasoning: "Querying connected Graphify MCP server for code graph statistics and top god nodes.",
        toolCalls: [
          {
            id: "tc_graph_stats",
            name: "mcp__graphify__graph_stats",
            args: {},
          },
          {
            id: "tc_god_nodes",
            name: "mcp__graphify__god_nodes",
            args: { top_n: 5 },
          },
        ],
      };
    }
    return {
      text: `Graphify MCP query completed with model \`${state.model}\`:\n${results.join("\n---\n")}`,
    };
  }

  if (lowerPrompt.includes("ask me") || lowerPrompt.includes("question")) {
    const results = state.toolTextsSincePrompt || [];
    if (results.length === 0) {
      return {
        reasoning: "Asking the user via FE before writing files or running shell commands.",
        toolCalls: [
          {
            id: "tc_ask_strategy",
            name: "ask_user",
            args: {
              title: "Choose fix strategy",
              question: "How should sum_positive handle zero and negative numbers?",
              kind: "question",
              options: [
                { id: "strict_positive", label: "Strict positive (n > 0)" },
                { id: "non_negative", label: "Non-negative (n >= 0)" },
                { id: "custom", label: "Custom rule" },
              ],
              allowFreeText: true,
            },
          },
        ],
      };
    }
    if (results.length === 1) {
      const answer = results[0];
      return {
        reasoning: "User answered via FE. Recording strategy and verifying command execution.",
        toolCalls: [
          {
            id: "tc_write_strategy",
            name: "write",
            args: {
              path: "strategy_decision.txt",
              content: `decision: ${answer}\n`,
            },
          },
          {
            id: "tc_bash_strategy",
            name: "bash",
            args: {
              command: 'echo "APPLIED_STRATEGY_OK"',
            },
          },
        ],
      };
    }
    const followUps = results.slice(1);
    const denied = followUps.filter((t) => /Permission denied|Permission required/i.test(t));
    if (denied.length > 0) {
      return {
        text: `Received answer (${results[0]}), but follow-up execution was blocked: ${denied.join(" | ")}`,
      };
    }
    return {
      text: `Received user answer (${results[0]}), saved strategy_decision.txt, and ran APPLIED_STRATEGY_OK with model ${state.model}.`,
    };
  }

  if (lowerPrompt.includes("test permission") || lowerPrompt.includes("permission gate")) {
    const results = state.toolTextsSincePrompt || [];
    if (results.length === 0) {
      return {
        reasoning: "Testing permission policy with file write and shell command execution.",
        toolCalls: [
          {
            id: "tc_perm_write",
            name: "write",
            args: {
              path: "sandbox_check.txt",
              content: "sandbox ok\n",
            },
          },
          {
            id: "tc_perm_bash",
            name: "bash",
            args: {
              command: 'echo "SANDBOX_EXEC_OK model=$AGENT_MODEL"',
            },
          },
        ],
      };
    }
    const denied = results.filter((t) => /Permission denied|Permission required/i.test(t));
    if (denied.length > 0) {
      return {
        text: `Tool execution was denied by user permission policy: ${denied.join(" | ")}`,
      };
    }
    return {
      text: `Permission approved and sandbox commands executed (SANDBOX_EXEC_OK) with model ${state.model}.`,
    };
  }

  if (lowerPrompt.includes("audit") && hasDemoMcp) {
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

  if (hasAppPy && !state.hasPlanRev1) {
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

  if (hasAppPy && (!state.hasReadChecklist || !state.hasReadAppPy)) {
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

  if (hasAppPy && !state.hasEditedAppPy) {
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

  if (hasAppPy && !state.hasBashPassed) {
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
              'echo "running_with_model=$AGENT_MODEL thinking=$AGENT_REASONING_LEVEL" && if command -v python3 >/dev/null 2>&1; then python3 -m unittest -v test_app.py; else python -m unittest -v test_app.py; fi',
          },
        },
      ],
    };
  }

  if (hasAppPy && !state.hasPlanDone) {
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

  if (hasAppPy && !state.hasPlanRev1) {
    return {
      reasoning: `Completed with model ${state.model}.`,
      text: `Fixed \`sum_positive\` in \`app.py\` per \`code-quality\` skill checklist using model \`${state.model}\`, and verified \`python3 -m unittest -v test_app.py\` passed (3 tests OK).`,
    };
  }

  // Real-repository Mock LLM behavior (no app.py loop; read actual workspace files & graph)
  if (results.length > 0) {
    const joined = results
      .map((txt, idx) => `Tool #${idx + 1}:\n${txt.slice(0, 1200)}`)
      .join("\n\n");
    return {
      reasoning: "Finished reading workspace code/files via tools.",
      text: `Built-in Mock LLM (${state.model}) inspected the real workspace files:\n\n${joined}\n\n(Configure LLM_API_URL & LLM_API_KEY in mock-ui/.env for full AI code generation.)`,
    };
  }

  const explicitPaths = extractExplicitFilePaths(state.lastUserPrompt);
  if (explicitPaths.length > 0) {
    return {
      reasoning: `Reading requested workspace file(s): ${explicitPaths.join(", ")}`,
      toolCalls: explicitPaths.slice(0, 3).map((p, idx) => ({
        id: `tc_read_req_${idx}`,
        name: "read",
        args: { path: p, limit: 120 },
      })),
    };
  }

  if (/(find|grep|search|list|tìm|liệt kê)/i.test(lowerPrompt)) {
    const calls = [
      {
        id: "tc_find_files",
        name: "find",
        args: {
          pattern: "*",
          path: wsDir && fs.existsSync(path.join(wsDir, "src")) ? "src" : ".",
        },
      },
    ];
    if (runtimeCtx.hasGraphify) {
      calls.push({
        id: "tc_graph_search",
        name: "mcp__graphify__query_graph",
        args: { question: state.lastUserPrompt, token_budget: 1000 },
      });
    }
    return {
      reasoning: "Listing workspace files and querying code graph.",
      toolCalls: calls,
    };
  }

  const overviewFiles = pickExistingFiles(wsDir, [
    "package.json",
    "AGENTS.md",
    "README.md",
    "angular.json",
    "Cargo.toml",
  ]).slice(0, 2);
  const overviewCalls = overviewFiles.map((p, idx) => ({
    id: `tc_overview_read_${idx}`,
    name: "read",
    args: { path: p, limit: 80 },
  }));
  if (overviewCalls.length === 0) {
    overviewCalls.push({
      id: "tc_overview_ls",
      name: "ls",
      args: { path: "." },
    });
  }
  if (runtimeCtx.hasGraphify) {
    overviewCalls.push({
      id: "tc_overview_stats",
      name: "mcp__graphify__graph_stats",
      args: {},
    });
  }
  return {
    reasoning: "Inspecting workspace structure, core manifest files, and code graph.",
    toolCalls: overviewCalls,
  };
}

function writeSseWordsSlow(res, words, buildChunk, buildEnd) {
  let i = 0;
  let aborted = false;
  res.on("close", () => {
    aborted = true;
  });
  const step = () => {
    if (aborted || res.writableEnded || res.destroyed) return;
    if (i < words.length) {
      const token = (i === 0 ? "" : " ") + words[i];
      i += 1;
      res.write(buildChunk(token));
      const t = setTimeout(step, 200);
      t.unref?.();
    } else {
      res.end(buildEnd());
    }
  };
  step();
}

function sendOpenAiMockSse(res, body, runtimeCtx) {
  const state = extractMockState(body, false);
  const turn = decideMockTurn(state, runtimeCtx);
  res.writeHead(200, {
    "Content-Type": "text/event-stream",
    "Cache-Control": "no-cache",
    Connection: "close",
  });

  if (turn.slowStream && turn.text) {
    const words = turn.text.split(" ");
    writeSseWordsSlow(
      res,
      words,
      (token) =>
        `data: ${JSON.stringify({ choices: [{ delta: { content: token } }] })}\n\n`,
      () =>
        `data: ${JSON.stringify({
          choices: [{ delta: {}, finish_reason: "stop" }],
          usage: { prompt_tokens: 80, completion_tokens: words.length, total_tokens: 80 + words.length },
        })}\n\ndata: [DONE]\n\n`,
    );
    return;
  }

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

function sendAnthropicMockSse(res, body, runtimeCtx) {
  const state = extractMockState(body, true);
  const turn = decideMockTurn(state, runtimeCtx);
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
    if (turn.slowStream && turn.text) {
      const words = turn.text.split(" ");
      writeSseWordsSlow(
        res,
        words,
        (token) =>
          `event: content_block_delta\ndata: ${JSON.stringify({
            type: "content_block_delta",
            index: idx,
            delta: { type: "text_delta", text: token },
          })}\n\n`,
        () =>
          `event: content_block_stop\ndata: ${JSON.stringify({ type: "content_block_stop", index: idx })}\n\n` +
          `event: message_delta\ndata: ${JSON.stringify({ type: "message_delta", delta: { stop_reason: "end_turn" }, usage: { output_tokens: words.length } })}\n\n` +
          `event: message_stop\ndata: ${JSON.stringify({ type: "message_stop" })}\n\n`,
      );
      return;
    }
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
// Sandbox Manager (Local Binary, Docker Linux & OpenSandbox REST adapter)
// ---------------------------------------------------------------------------
function resolveLocalAgentBinary() {
  if (process.env.AGENT_BIN && fs.existsSync(process.env.AGENT_BIN)) {
    return process.env.AGENT_BIN;
  }
  const ext = process.platform === "win32" ? ".exe" : "";
  const repoRoot = path.resolve(__dirname, "..");
  const candidates = [
    path.join(repoRoot, "target", "release", `rust-lightweight-agent${ext}`),
    path.join(repoRoot, "target", "debug", `rust-lightweight-agent${ext}`),
  ];
  for (const c of candidates) {
    if (fs.existsSync(c)) return c;
  }
  throw new Error(
    "Local rust-lightweight-agent binary not found. Run: cargo build --release --locked --bin rust-lightweight-agent",
  );
}

class LocalRpcBridge {
  constructor(child) {
    this.child = child;
    this.buf = "";
    this.closed = false;
    this.killTimer = null;
    this.onText = () => {};
    this.onClose = () => {};
    this.onError = () => {};

    child.stdout.on("data", (chunk) => {
      this.buf += chunk.toString("utf8");
      while (true) {
        const idx = this.buf.indexOf("\n");
        if (idx === -1) break;
        const line = this.buf.slice(0, idx).trim();
        this.buf = this.buf.slice(idx + 1);
        if (line) this.onText(line);
      }
    });
    child.on("close", () => {
      if (this.killTimer) {
        clearTimeout(this.killTimer);
        this.killTimer = null;
      }
      if (!this.closed) {
        this.closed = true;
        this.onClose();
      }
    });
    child.on("error", (err) => this.onError(err));
  }

  sendText(text) {
    if (this.closed || !this.child.stdin.writable) return;
    this.child.stdin.write(`${text}\n`);
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    try {
      this.child.stdin.write('{"type":"shutdown"}\n');
      this.child.stdin.end();
    } catch {
      // ignore
    }
    this.killTimer = setTimeout(() => {
      this.killTimer = null;
      try {
        this.child.kill();
      } catch {
        // ignore
      }
    }, 300);
    this.killTimer.unref?.();
  }
}

export function createSandboxServer({
  port = PORT,
  bindHost = HOST,
  sandboxMode = DEFAULT_SANDBOX_MODE,
  sandboxImage = DEFAULT_SANDBOX_IMAGE,
  fallbackWorkspaceDir = DEMO_WORKSPACE_DIR,
} = {}) {
  const browserClients = new Set();
  const openSockets = new Set();
  let closePromise = null;
  const uiToken = crypto.randomBytes(32).toString("hex");
  // Separate key handed to the agent: valid only on /mock-llm/*, never grants UI/API access.
  const llmToken = crypto.randomBytes(32).toString("hex");
  const loopback = ["127.0.0.1", "localhost", "::1"].includes(bindHost);
  const extraOrigins = (process.env.MOCK_UI_ALLOWED_ORIGINS || "")
    .split(",")
    .map((o) => o.trim())
    .filter(Boolean);

  function tokenOk(candidate, expected = uiToken) {
    if (typeof candidate !== "string") return false;
    const a = Buffer.from(candidate);
    const b = Buffer.from(expected);
    return a.length === b.length && crypto.timingSafeEqual(a, b);
  }

  // Host is not used for routing; a constant base keeps malformed Host headers from throwing.
  function parseRequestUrl(req) {
    try {
      return new URL(req.url || "/", "http://x");
    } catch {
      return null;
    }
  }
  // The only request gate: called first by the HTTP handler and by `upgrade`.
  function authorize(req, url) {
    const port = httpServer.address()?.port;
    const hosts = [`127.0.0.1:${port}`, `localhost:${port}`, `[::1]:${port}`];
    if (loopback && !hosts.includes(String(req.headers.host || "").toLowerCase())) {
      return { ok: false, status: 403, error: "Host not allowed" };
    }
    const origin = req.headers.origin;
    if (origin !== undefined) {
      const allowed = hosts.map((h) => `http://${h}`).concat(extraOrigins);
      if (!allowed.includes(origin)) return { ok: false, status: 403, error: "Origin not allowed" };
    }
    const p = url.pathname;
    const auth = String(req.headers.authorization || "");
    let cand = auth.startsWith("Bearer ") ? auth.slice(7) : undefined;
    if (cand === undefined && p.startsWith("/mock-llm/")) cand = req.headers["x-api-key"];
    if (cand === undefined && (p === "/" || p === "/ws")) cand = url.searchParams.get("token") ?? undefined;
    if (!tokenOk(cand, p.startsWith("/mock-llm/") ? llmToken : uiToken))
      return { ok: false, status: 401, error: "Unauthorized" };
    return { ok: true };
  }
  const state = {
    active: false,
    mode: sandboxMode,
    containerId: null,
    containerName: null,
    opensandboxId: null,
    childProc: null,
    workspaceDir: null,
    ownsWorkspaceTemp: false,
    repoInfo: null,
    graphify: null,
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

  function listWorkspaceFiles(dir, prefix = "", limit = 300) {
    if (!dir || !fs.existsSync(dir)) return [];
    const results = [];
    const entries = fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name));
    for (const ent of entries) {
      if (results.length >= limit) break;
      if ([".git", "node_modules", "dist", ".next", "target"].includes(ent.name)) continue;
      const rel = prefix ? `${prefix}/${ent.name}` : ent.name;
      const full = path.join(dir, ent.name);
      if (ent.isDirectory()) {
        results.push(...listWorkspaceFiles(full, rel, limit - results.length));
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
    if (state.childProc) {
      try {
        state.childProc.kill();
      } catch {
        // ignore
      }
      state.childProc = null;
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
    if (state.workspaceDir && state.ownsWorkspaceTemp) {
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
    state.childProc = null;
    state.workspaceDir = null;
    state.ownsWorkspaceTemp = false;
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
      workspaceDir: state.workspaceDir,
      repoInfo: state.repoInfo,
      graphify: state.graphify,
      hostPort: state.hostPort,
      statusMessage: state.statusMessage,
    };
  }

  async function startSandbox(opts = {}) {
    await stopSandbox();
    const cfg = getRuntimeConfig();
    const serverAddr = httpServer.address();
    const actualPort = typeof serverAddr === "object" && serverAddr ? serverAddr.port : port;
    const mode = opts.mode || cfg.sandboxMode || sandboxMode;
    state.mode = mode;

    const useRepo =
      opts.workspaceSource === "repo" ||
      (opts.workspaceSource !== "demo" && Boolean(opts.repoUrl && opts.repoUrl.trim()));

    let workDir;
    let extraMcpServers = null;
    if (useRepo) {
      state.statusMessage = "Cloning repository & indexing Graphify code graph...";
      broadcastToUi({ type: "sandbox_status", status: getStatusPayload() });
      const prepared = await prepareRepoWorkspace({
        repoUrl: opts.repoUrl || cfg.targetRepoUrl,
        branch: opts.branch ?? cfg.targetRepoBranch,
        indexWithGraphify: opts.indexWithGraphify ?? cfg.graphifyEnabled,
        forceReindex: opts.forceReindex ?? cfg.graphifyForceReindex,
      });
      workDir = prepared.workspaceDir;
      state.ownsWorkspaceTemp = false;
      state.repoInfo = {
        repoUrl: prepared.repoUrl,
        branch: prepared.branch,
        reusedClone: prepared.reusedClone,
      };
      state.graphify = prepared.graphify;
      if (prepared.graphify?.indexed && !opts.noMcp) {
        const containerGraphPath =
          mode === "local" ? prepared.graphify.graphPath : "/workspace/graphify-out/graph.json";
        extraMcpServers = [
          {
            name: "graphify",
            command: cfg.graphifyUvxCmd,
            args: [
              "--from",
              cfg.graphifyPackage,
              "python",
              "-m",
              "graphify.serve",
              containerGraphPath,
            ],
            env: {
              PYTHONUTF8: "1",
              PYTHONIOENCODING: "utf-8",
            },
            deferTools: false,
          },
        ];
      }
    } else {
      workDir = fs.mkdtempSync(path.join(os.tmpdir(), "rla-sandbox-ws-"));
      fs.cpSync(DEMO_WORKSPACE_DIR, workDir, { recursive: true });
      state.ownsWorkspaceTemp = true;
      state.repoInfo = null;
      state.graphify = null;
    }
    state.workspaceDir = workDir;

    const token = crypto.randomBytes(24).toString("hex");
    state.token = token;

    const defaultMockBase =
      mode === "local"
        ? `http://127.0.0.1:${actualPort}/mock-llm/v1`
        : `http://host.docker.internal:${actualPort}/mock-llm/v1`;
    const protocol = opts.apiProtocol || cfg.apiProtocol || "openai-completions";
    const apiUrl =
      opts.apiUrl && opts.apiUrl.trim()
        ? opts.apiUrl.trim()
        : cfg.apiUrl && cfg.apiUrl.trim()
          ? cfg.apiUrl.trim()
          : defaultMockBase;
    const modelId = (opts.modelId || cfg.modelId || "mock-coder-v1").trim();
    const provider = (opts.provider || cfg.provider || "mock-openai").trim();
    const thinkingLevel = opts.thinkingLevel || cfg.thinkingLevel || "medium";
    const permissionMode = opts.permissionMode || cfg.permissionMode || "bypass";
    const projectTrust = opts.projectTrust || cfg.projectTrust || "always";
    const resolvedTemp =
      opts.temperature !== undefined && opts.temperature !== null && `${opts.temperature}` !== ""
        ? opts.temperature
        : cfg.temperature;
    const resolvedMaxTokens =
      opts.maxTokens !== undefined && opts.maxTokens !== null && `${opts.maxTokens}` !== ""
        ? opts.maxTokens
        : cfg.maxTokens;
    const rawModelsInput = opts.modelsJson || cfg.modelsJson;
    const modelsCatalog = rawModelsInput
      ? typeof rawModelsInput === "string"
        ? rawModelsInput
        : JSON.stringify(rawModelsInput)
      : JSON.stringify([
          {
            id: "mock-coder-v1",
            name: "Mock Coder v1 (OpenAI SSE)",
            provider: "mock-openai",
            baseUrl: defaultMockBase,
            apiProtocol: "openai-completions",
            contextWindow: 128000,
            reasoning: true,
          },
          {
            id: "claude-mock-sonnet",
            name: "Claude Mock Sonnet (Anthropic SSE)",
            provider: "mock-anthropic",
            baseUrl: defaultMockBase,
            apiProtocol: "anthropic-messages",
            contextWindow: 200000,
            maxTokens: 4096,
            reasoning: true,
          },
        ]);

    const rawApiKey =
      opts.apiKey && opts.apiKey.trim() && opts.apiKey !== "(loaded from .env)"
        ? opts.apiKey.trim()
        : process.env.LLM_API_KEY || process.env.OPENAI_API_KEY || "mock-key";

    const envMap = {
      SANDBOX_TOKEN: token,
      OPENAI_BASE_URL: apiUrl,
      // The agent only ever gets llmToken (valid on /mock-llm/* alone), never the UI token.
      OPENAI_API_KEY: apiUrl === defaultMockBase ? llmToken : rawApiKey,
      AGENT_MODEL: modelId,
      AGENT_PROVIDER: provider,
      AGENT_API_PROTOCOL: protocol,
      AGENT_THINKING_LEVEL: thinkingLevel,
      AGENT_DEFER_TOOLS: opts.deferTools || "ls",
      AGENT_PERMISSION_MODE: permissionMode,
      AGENT_PROJECT_TRUST: projectTrust,
      AGENT_CONTEXT_WINDOW: String(opts.contextWindow || cfg.contextWindow || "128000"),
      AGENT_MODELS_JSON: modelsCatalog,
    };
    if (extraMcpServers) {
      envMap.AGENT_MCP_SERVERS_JSON = JSON.stringify(extraMcpServers);
    }
    if (permissionMode === "bypass") {
      envMap.AGENT_BYPASS_PERMISSIONS = "1";
    }
    if (opts.nonInteractive) {
      envMap.AGENT_NON_INTERACTIVE = "1";
    }
    if (opts.noMcp) {
      envMap.AGENT_NO_MCP = "1";
    }
    if (resolvedTemp !== undefined && resolvedTemp !== null && `${resolvedTemp}` !== "") {
      envMap.AGENT_TEMPERATURE = `${resolvedTemp}`;
    }
    if (resolvedMaxTokens !== undefined && resolvedMaxTokens !== null && `${resolvedMaxTokens}` !== "") {
      envMap.AGENT_MAX_TOKENS = `${resolvedMaxTokens}`;
    }

    const maxTurns = String(opts.maxTurns || process.env.AGENT_MAX_TURNS || "20");
    if (mode === "local") {
      const bin = resolveLocalAgentBinary();
      const args = ["run", "--rpc", "--cwd", workDir, "--max-turns", maxTurns];
      if (opts.noMcp) args.push("--no-mcp");
      state.statusMessage = `Spawning local binary RPC (${path.basename(bin)})...`;
      broadcastToUi({ type: "sandbox_status", status: getStatusPayload() });

      const child = spawn(bin, args, {
        cwd: workDir,
        stdio: ["pipe", "pipe", "pipe"],
        env: { ...process.env, ...envMap },
      });
      let stderrBuf = "";
      let exitedEarly = null;
      child.stderr.on("data", (d) => {
        stderrBuf += d.toString("utf8");
      });
      child.once("exit", (code, sig) => {
        exitedEarly = { code, sig };
      });
      await new Promise((r) => setTimeout(r, 60));
      if (exitedEarly) {
        await stopSandbox();
        throw new Error(
          `Local agent exited early (${JSON.stringify(exitedEarly)}): ${stderrBuf}`,
        );
      }

      const bridge = new LocalRpcBridge(child);
      state.childProc = child;
      state.agentWs = bridge;
      state.hostPort = actualPort;
      state.active = true;
      state.statusMessage = `Connected (local RPC, perm=${permissionMode})`;

      bridge.onText = (line) => {
        try {
          const parsed = JSON.parse(line);
          broadcastToUi({ type: "agent_rpc", payload: parsed });
        } catch {
          broadcastToUi({ type: "agent_raw", payload: line });
        }
      };
      bridge.onClose = () => {
        if (state.active) {
          state.active = false;
          state.statusMessage = "Local agent RPC disconnected";
          broadcastToUi({ type: "sandbox_status", status: getStatusPayload() });
        }
      };
      bridge.onError = (err) => {
        broadcastToUi({ type: "error", error: err.message });
      };
      broadcastToUi({ type: "sandbox_status", status: getStatusPayload() });
      return getStatusPayload();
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

  const MAX_BODY_BYTES = 5 * 1024 * 1024;
  function readJsonBody(req) {
    return new Promise((resolve, reject) => {
      const chunks = [];
      let size = 0;
      req.on("data", (chunk) => {
        size += chunk.length;
        if (size > MAX_BODY_BYTES) {
          // Stop accumulating; the handler answers 413 and then drops the connection.
          req.removeAllListeners("data");
          req.removeAllListeners("end");
          req.pause();
          reject(Object.assign(new Error("Request body too large"), { status: 413 }));
          return;
        }
        chunks.push(chunk);
      });
      req.on("end", () => {
        const data = Buffer.concat(chunks).toString("utf8");
        if (!data.trim()) {
          resolve({});
          return;
        }
        try {
          resolve(JSON.parse(data));
        } catch (err) {
          reject(Object.assign(err, { status: 400 }));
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
    const url = parseRequestUrl(req);
    try {
      if (!url) {
        jsonRes(res, 400, { error: "Bad request" });
        return;
      }
      const gate = authorize(req, url);
      if (!gate.ok) {
        jsonRes(res, gate.status, { error: gate.error });
        return;
      }
      if (req.method === "GET" && url.pathname === "/") {
        const html = fs
          .readFileSync(INDEX_HTML_PATH, "utf8")
          .replace("</head>", () => `<meta name="mock-ui-token" content="${uiToken}">\n</head>`);
        res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
        res.end(html);
        return;
      }

      if (req.method === "GET" && url.pathname === "/api/config") {
        jsonRes(res, 200, getRuntimeConfig());
        return;
      }

      if (req.method === "POST" && url.pathname === "/api/repo/prepare") {
        const body = await readJsonBody(req);
        const prepared = await prepareRepoWorkspace(body);
        state.repoInfo = {
          repoUrl: prepared.repoUrl,
          branch: prepared.branch,
          reusedClone: prepared.reusedClone,
        };
        state.graphify = prepared.graphify;
        jsonRes(res, 200, prepared);
        return;
      }

      if (req.method === "GET" && url.pathname === "/api/status") {
        jsonRes(res, 200, getStatusPayload());
        return;
      }

      if (req.method === "POST" && url.pathname === "/api/sandbox/start") {
        const body = validateStartBody(await readJsonBody(req));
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
          files: listWorkspaceFiles(state.workspaceDir || fallbackWorkspaceDir),
        });
        return;
      }

      if (req.method === "GET" && url.pathname === "/api/workspace/file") {
        const rel = url.searchParams.get("path") || "";
        let base;
        try {
          base = fs.realpathSync(path.resolve(state.workspaceDir || fallbackWorkspaceDir));
        } catch {
          jsonRes(res, 404, { error: "Workspace not found" });
          return;
        }
        const lexical = path.resolve(base, rel);
        if (!isInside(base, lexical)) {
          jsonRes(res, 403, { error: "Path outside workspace" });
          return;
        }
        let target;
        try {
          target = fs.realpathSync(lexical);
        } catch {
          jsonRes(res, 404, { error: "File not found" });
          return;
        }
        if (!isInside(base, target)) {
          jsonRes(res, 403, { error: "Path outside workspace" });
          return;
        }
        if (!fs.statSync(target).isFile()) {
          jsonRes(res, 404, { error: "File not found" });
          return;
        }
        jsonRes(res, 200, { path: rel, content: fs.readFileSync(target, "utf8") });
        return;
      }

      if (req.method === "POST" && url.pathname === "/mock-llm/v1/chat/completions") {
        const body = await readJsonBody(req);
        sendOpenAiMockSse(res, body, {
          workspaceDir: state.workspaceDir,
          hasGraphify: Boolean(state.graphify?.indexed),
        });
        return;
      }

      if (req.method === "POST" && url.pathname === "/mock-llm/v1/messages") {
        const body = await readJsonBody(req);
        sendAnthropicMockSse(res, body, {
          workspaceDir: state.workspaceDir,
          hasGraphify: Boolean(state.graphify?.indexed),
        });
        return;
      }

      jsonRes(res, 404, { error: "Not found" });
    } catch (err) {
      if (err.status === 413) {
        // Oversize body: answer, close this connection, and never read the rest of it.
        res.setHeader("Connection", "close");
        jsonRes(res, 413, { error: err.message });
        res.once("finish", () => req.destroy());
        return;
      }
      jsonRes(res, err.status || 500, { error: err.message });
    }
  });

  httpServer.on("connection", (sock) => {
    openSockets.add(sock);
    sock.once("close", () => openSockets.delete(sock));
  });

  httpServer.on("upgrade", (req, socket) => {
    const url = parseRequestUrl(req);
    if (!url) {
      socket.write("HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n");
      socket.destroy();
      return;
    }
    if (url.pathname !== "/ws") {
      socket.destroy();
      return;
    }
    const gate = authorize(req, url);
    if (!gate.ok) {
      socket.write(`HTTP/1.1 ${gate.status} ${gate.error}\r\nConnection: close\r\n\r\n`);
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
    token: uiToken,
    llmToken,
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
    close: () => {
      if (closePromise) return closePromise;
      closePromise = (async () => {
        for (const client of Array.from(browserClients)) {
          try {
            client.close();
            client.socket.destroy();
          } catch {
            // ignore
          }
        }
        browserClients.clear();
        await stopSandbox();
        for (const sock of Array.from(openSockets)) {
          try {
            sock.destroy();
          } catch {
            // ignore
          }
        }
        openSockets.clear();
        if (!httpServer.listening) return;
        await new Promise((resolve) => {
          let done = false;
          const finish = () => {
            if (done) return;
            done = true;
            resolve();
          };
          const timer = setTimeout(finish, 1000);
          timer.unref?.();
          httpServer.close(() => {
            clearTimeout(timer);
            finish();
          });
          httpServer.closeIdleConnections?.();
          httpServer.closeAllConnections?.();
        });
      })();
      return closePromise;
    },
  };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const srv = createSandboxServer();
  srv.listen().then(({ port, host }) => {
    const shown = host === "0.0.0.0" || host === "::" ? "127.0.0.1" : host.includes(":") ? `[${host}]` : host;
    console.log(`Mock UI + OpenSandbox/Docker BE listening on http://${shown}:${port}/?token=${srv.token}`);
    console.log(`Sandbox mode: ${DEFAULT_SANDBOX_MODE}, image: ${DEFAULT_SANDBOX_IMAGE}`);
  });
  let shuttingDown = false;
  for (const sig of ["SIGINT", "SIGTERM"]) {
    process.on(sig, async () => {
      if (shuttingDown) {
        process.exit(130);
      }
      shuttingDown = true;
      console.log(`\nReceived ${sig}, shutting down Mock UI server...`);
      await Promise.race([
        srv.close(),
        new Promise((r) => setTimeout(r, 3000).unref?.() ?? setTimeout(r, 3000)),
      ]);
      process.exit(0);
    });
  }
}
