import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { spawn, execFileSync } from "node:child_process";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(HERE, "..");
const DEFAULT_OUT_JSON = path.join(HERE, "results-latest.json");

function parseArgs(argv) {
  const opts = {
    skipWrite: false,
    out: DEFAULT_OUT_JSON,
    bin: null,
    runs: 5,
    w1Runs: 10,
    baselineCmd: null,
    baselineArgs: [],
    baselineColdArgsPrefix: [],
    baselineEnv: {},
  };

  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === "--skip-write") {
      opts.skipWrite = true;
    } else if (a === "--out" && argv[i + 1]) {
      opts.out = path.resolve(argv[++i]);
    } else if (a === "--bin" && argv[i + 1]) {
      opts.bin = path.resolve(argv[++i]);
    } else if (a === "--runs" && argv[i + 1]) {
      opts.runs = Math.max(1, Number.parseInt(argv[++i], 10));
    } else if (a === "--w1-runs" && argv[i + 1]) {
      opts.w1Runs = Math.max(1, Number.parseInt(argv[++i], 10));
    } else if (a === "--baseline-cmd" && argv[i + 1]) {
      opts.baselineCmd = argv[++i];
    } else if (a === "--baseline-args" && argv[i + 1]) {
      opts.baselineArgs = JSON.parse(argv[++i]);
    } else if (a === "--baseline-cold-prefix" && argv[i + 1]) {
      opts.baselineColdArgsPrefix = JSON.parse(argv[++i]);
    } else if (a === "--baseline-env" && argv[i + 1]) {
      opts.baselineEnv = JSON.parse(argv[++i]);
    } else if (a === "--help" || a === "-h") {
      console.log(`Usage: node benchmarks/run-benchmark.mjs [options]

Options:
  --skip-write                  Run benchmark and print JSON without writing file
  --out <path>                  Output JSON path (default: benchmarks/results-latest.json)
  --bin <path>                  Path to rust-lightweight-agent executable
  --runs <n>                    Iterations for cold CLI and W2-W4 (default: 5)
  --w1-runs <n>                 Iterations for W1 SSE stream test (default: 10)
  --baseline-cmd <bin>          Optional baseline executable for head-to-head run
  --baseline-args <json>        JSON array of RPC args for baseline ({baseUrl},{cwd},{agentDir})
  --baseline-cold-prefix <json> JSON array prefix for baseline --version/--help runs
  --baseline-env <json>         JSON object of extra env vars for baseline
`);
      process.exit(0);
    }
  }
  return opts;
}

function resolveRustBinary(overridePath) {
  if (overridePath) {
    if (!fs.existsSync(overridePath)) {
      throw new Error(`Binary not found at --bin ${overridePath}`);
    }
    return overridePath;
  }
  const ext = process.platform === "win32" ? ".exe" : "";
  const candidates = [
    path.join(REPO_ROOT, "target", "release", `rust-lightweight-agent${ext}`),
    path.join(REPO_ROOT, "target", "debug", `rust-lightweight-agent${ext}`),
  ];
  for (const c of candidates) {
    if (fs.existsSync(c)) return c;
  }
  throw new Error(
    `rust-lightweight-agent binary not found. Build it first:\n  cargo build --release --locked --bin rust-lightweight-agent`,
  );
}

function nowMs() {
  return Number(process.hrtime.bigint()) / 1e6;
}

function summarize(arr) {
  const s = [...arr].sort((a, b) => a - b);
  const sum = s.reduce((a, b) => a + b, 0);
  const mid = Math.floor(s.length / 2);
  const median = s.length % 2 === 0 ? (s[mid - 1] + s[mid]) / 2 : s[mid];
  const p95Idx = Math.min(s.length - 1, Math.ceil(s.length * 0.95) - 1);
  return {
    n: s.length,
    min: Number(s[0].toFixed(2)),
    median: Number(median.toFixed(2)),
    mean: Number((sum / s.length).toFixed(2)),
    p95: Number(s[p95Idx].toFixed(2)),
    max: Number(s[s.length - 1].toFixed(2)),
    samples: s.map((v) => Number(v.toFixed(2))),
  };
}

function walkStats(rootDir, exts) {
  let files = 0;
  let bytes = 0;
  let lines = 0;
  const stack = [rootDir];
  while (stack.length > 0) {
    const dir = stack.pop();
    let entries;
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const ent of entries) {
      if (ent.name === "target" || ent.name === ".git") continue;
      const full = path.join(dir, ent.name);
      if (ent.isDirectory()) {
        stack.push(full);
      } else if (ent.isFile()) {
        if (exts && !exts.some((e) => ent.name.endsWith(e))) continue;
        files += 1;
        const st = fs.statSync(full);
        bytes += st.size;
        if (exts) {
          const content = fs.readFileSync(full, "utf8");
          lines += content.split(/\r?\n/).length;
        }
      }
    }
  }
  return { files, bytes, lines };
}

function measureProcessMemory(pid) {
  if (process.platform === "win32") {
    try {
      const out = execFileSync(
        "powershell.exe",
        [
          "-NoProfile",
          "-Command",
          `$p = Get-Process -Id ${pid} -ErrorAction SilentlyContinue; if ($p) { @{ workingSet = $p.WorkingSet64; privateMem = $p.PrivateMemorySize64 } | ConvertTo-Json -Compress }`,
        ],
        { encoding: "utf8" },
      ).trim();
      if (!out) return null;
      const parsed = JSON.parse(out);
      return {
        workingSetMiB: Number((parsed.workingSet / (1024 * 1024)).toFixed(2)),
        privateMiB: Number((parsed.privateMem / (1024 * 1024)).toFixed(2)),
      };
    } catch {
      return null;
    }
  }

  if (process.platform === "linux") {
    try {
      const status = fs.readFileSync(`/proc/${pid}/status`, "utf8");
      const rssKb = Number((status.match(/^VmRSS:\s+(\d+)/m) || [])[1] || 0);
      const anonKb = Number((status.match(/^RssAnon:\s+(\d+)/m) || [])[1] || 0);
      return {
        workingSetMiB: Number((rssKb / 1024).toFixed(2)),
        privateMiB: Number(((anonKb || rssKb) / 1024).toFixed(2)),
      };
    } catch {
      return null;
    }
  }

  try {
    const rssKb = Number(
      execFileSync("ps", ["-o", "rss=", "-p", String(pid)], { encoding: "utf8" }).trim() || 0,
    );
    return {
      workingSetMiB: Number((rssKb / 1024).toFixed(2)),
      privateMiB: Number((rssKb / 1024).toFixed(2)),
    };
  } catch {
    return null;
  }
}

function runColdBench(cmd, args, runs = 5, extraEnv = {}) {
  const times = [];
  for (let i = 0; i < runs; i += 1) {
    const t0 = nowMs();
    execFileSync(cmd, args, { stdio: "ignore", env: { ...process.env, ...extraEnv } });
    times.push(nowMs() - t0);
  }
  return summarize(times);
}

function createBenchWorkspace(baseDir) {
  const ws = path.join(baseDir, "ws");
  const pkg = path.join(ws, "src");
  fs.mkdirSync(pkg, { recursive: true });

  // 200 Python files + target.py (~500 lines) for reproducible search/edit workload
  for (let i = 1; i <= 200; i += 1) {
    const num = String(i).padStart(3, "0");
    const marker = i % 25 === 0 ? "# BENCH_NEEDLE telemetry hook\n" : "";
    fs.writeFileSync(
      path.join(pkg, `mod_${num}.py`),
      `${marker}def fn_${num}(x: int) -> int:\n    return x + ${i}\n`,
    );
  }

  const lines = ["# Target module for coding loop benchmark"];
  for (let i = 1; i <= 490; i += 1) {
    if (i === 120) lines.push("value_one = 1");
    else if (i === 360) lines.push("value_two = 2");
    else lines.push(`def helper_${i}(v): return v + ${i}`);
  }
  const initialTarget = `${lines.join("\n")}\n`;
  fs.writeFileSync(path.join(ws, "target.py"), initialTarget);
  return { ws, initialTarget };
}

function startMockSseServer() {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const chunks = [];
      req.on("data", (d) => chunks.push(d));
      req.on("end", () => {
        const body = JSON.parse(Buffer.concat(chunks).toString("utf8"));
        const msgs = Array.isArray(body.messages) ? body.messages : [];
        let lastUserIdx = -1;
        let lastUserText = "";
        for (let i = msgs.length - 1; i >= 0; i -= 1) {
          if (msgs[i].role === "user") {
            lastUserIdx = i;
            if (typeof msgs[i].content === "string") {
              lastUserText = msgs[i].content;
            } else if (Array.isArray(msgs[i].content)) {
              lastUserText = msgs[i].content.map((c) => c.text || "").join("\n");
            }
            break;
          }
        }
        const toolResultsSinceUser = msgs
          .slice(lastUserIdx + 1)
          .filter((m) => m.role === "tool").length;

        res.writeHead(200, {
          "Content-Type": "text/event-stream",
          "Cache-Control": "no-cache",
          Connection: "close",
        });

        const writeChunk = (obj) => res.write(`data: ${JSON.stringify(obj)}\n\n`);
        const endStream = () => {
          res.write("data: [DONE]\n\n");
          res.end();
        };

        if (lastUserText.includes("BENCH_STREAM")) {
          for (let i = 0; i < 20; i += 1) {
            writeChunk({
              id: "chatcmpl-bench",
              object: "chat.completion.chunk",
              model: "bench-model",
              choices: [{ index: 0, delta: { content: `tok${i} ` }, finish_reason: null }],
            });
          }
          writeChunk({
            id: "chatcmpl-bench",
            object: "chat.completion.chunk",
            model: "bench-model",
            choices: [{ index: 0, delta: {}, finish_reason: "stop" }],
            usage: { prompt_tokens: 100, completion_tokens: 20, total_tokens: 120 },
          });
          endStream();
          return;
        }

        const emitToolCalls = (calls) => {
          const deltaCalls = calls.map((c, idx) => ({
            index: idx,
            id: c.id,
            type: "function",
            function: { name: c.name, arguments: JSON.stringify(c.args) },
          }));
          writeChunk({
            id: "chatcmpl-bench",
            object: "chat.completion.chunk",
            model: "bench-model",
            choices: [{ index: 0, delta: { tool_calls: deltaCalls }, finish_reason: "tool_calls" }],
            usage: { prompt_tokens: 150, completion_tokens: 30, total_tokens: 180 },
          });
          endStream();
        };

        const emitText = (text) => {
          writeChunk({
            id: "chatcmpl-bench",
            object: "chat.completion.chunk",
            model: "bench-model",
            choices: [{ index: 0, delta: { content: text }, finish_reason: "stop" }],
            usage: { prompt_tokens: 160, completion_tokens: 10, total_tokens: 170 },
          });
          endStream();
        };

        if (lastUserText.includes("BENCH_CODE_LOOP")) {
          if (toolResultsSinceUser === 0) {
            emitToolCalls([{ id: "cl_1", name: "read", args: { path: "target.py" } }]);
          } else if (toolResultsSinceUser === 1) {
            emitToolCalls([
              {
                id: "cl_2",
                name: "edit",
                args: {
                  path: "target.py",
                  edits: [
                    { oldText: "value_one = 1", newText: "value_one = 101" },
                    { oldText: "value_two = 2", newText: "value_two = 202" },
                  ],
                },
              },
            ]);
          } else if (toolResultsSinceUser === 2) {
            emitToolCalls([{ id: "cl_3", name: "read", args: { path: "target.py" } }]);
          } else {
            emitText("CODE_LOOP_DONE");
          }
          return;
        }

        if (lastUserText.includes("BENCH_PARALLEL")) {
          if (toolResultsSinceUser === 0) {
            emitToolCalls([
              { id: "p_1", name: "read", args: { path: "src/mod_001.py" } },
              { id: "p_2", name: "read", args: { path: "src/mod_002.py" } },
              { id: "p_3", name: "read", args: { path: "src/mod_003.py" } },
              { id: "p_4", name: "read", args: { path: "src/mod_004.py" } },
              { id: "p_5", name: "write", args: { path: "out_a.txt", content: "alpha" } },
              { id: "p_6", name: "write", args: { path: "out_b.txt", content: "beta" } },
            ]);
          } else {
            emitText("PARALLEL_DONE");
          }
          return;
        }

        if (lastUserText.includes("BENCH_SEARCH")) {
          if (toolResultsSinceUser === 0) {
            emitToolCalls([
              { id: "s_1", name: "grep", args: { pattern: "BENCH_NEEDLE", path: "src" } },
              { id: "s_2", name: "find", args: { pattern: "*.py", path: "src" } },
            ]);
          } else {
            emitText("SEARCH_DONE");
          }
          return;
        }

        emitText("OK");
      });
    });

    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      resolve({
        baseUrl: `http://127.0.0.1:${port}/v1`,
        close: () => new Promise((r) => server.close(r)),
      });
    });
  });
}

class RpcProcess {
  constructor(name, cmd, args, cwd, extraEnv = {}) {
    this.name = name;
    this.tSpawn = nowMs();
    this.proc = spawn(cmd, args, {
      cwd,
      stdio: ["pipe", "pipe", "pipe"],
      env: { ...process.env, ...extraEnv },
    });
    this.buf = "";
    this.stderr = "";
    this.lines = [];
    this.waiters = [];

    this.proc.stdout.on("data", (d) => {
      this.buf += d.toString("utf8");
      while (true) {
        const idx = this.buf.indexOf("\n");
        if (idx === -1) break;
        const line = this.buf.slice(0, idx).trim();
        this.buf = this.buf.slice(idx + 1);
        if (!line) continue;
        let obj;
        try {
          obj = JSON.parse(line);
        } catch {
          continue;
        }
        const matchedIdx = this.waiters.findIndex((w) => w.pred(obj));
        if (matchedIdx !== -1) {
          const [w] = this.waiters.splice(matchedIdx, 1);
          w.resolve(obj);
        } else {
          this.lines.push(obj);
        }
      }
    });
    this.proc.stderr.on("data", (d) => {
      this.stderr += d.toString("utf8");
    });
  }

  waitFor(pred, timeoutMs = 30000) {
    const existing = this.lines.findIndex(pred);
    if (existing !== -1) {
      return Promise.resolve(this.lines.splice(existing, 1)[0]);
    }
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        const idx = this.waiters.indexOf(entry);
        if (idx !== -1) this.waiters.splice(idx, 1);
        reject(new Error(`${this.name} RPC timeout (${timeoutMs}ms). stderr: ${this.stderr}`));
      }, timeoutMs);
      const entry = {
        pred,
        resolve: (val) => {
          clearTimeout(timer);
          resolve(val);
        },
      };
      this.waiters.push(entry);
    });
  }

  send(obj) {
    this.proc.stdin.write(`${JSON.stringify(obj)}\n`);
  }

  async call(type, payload = {}, idPrefix = "req") {
    const id = `${idPrefix}_${Math.random().toString(36).slice(2, 8)}`;
    this.send({ id, type, ...payload });
    const resp = await this.waitFor((m) => m.type === "response" && m.id === id);
    if (!resp.success) {
      throw new Error(`${this.name} RPC ${type} failed: ${resp.error || JSON.stringify(resp)}`);
    }
    return resp;
  }

  async runPrompt(message) {
    // Wait briefly if previous turn teardown hasn't flipped isStreaming=false yet (outside timer)
    for (let attempt = 0; attempt < 20; attempt += 1) {
      const st = await this.call("get_state", {}, "pre");
      const streaming = st.data?.isStreaming ?? st.data?.is_streaming ?? false;
      if (!streaming) break;
      await new Promise((r) => setTimeout(r, 5));
    }
    this.lines.length = 0;
    const t0 = nowMs();
    const id = `p_${Math.random().toString(36).slice(2, 8)}`;
    this.send({ id, type: "prompt", message });
    const resp = await this.waitFor((m) => m.type === "response" && m.id === id);
    if (!resp.success) {
      throw new Error(`${this.name} prompt RPC error: ${resp.error || JSON.stringify(resp)}`);
    }
    const endEv = await this.waitFor((m) => {
      if (m.type === "agent_end") return true;
      if (m.type === "event" && m.event?.type === "agent_end") return true;
      return false;
    });
    const elapsedMs = nowMs() - t0;
    const msgs = endEv.messages || endEv.event?.messages || [];
    return { elapsedMs, msgs };
  }

  async close() {
    try {
      this.proc.stdin.end();
    } catch {}
    await new Promise((resolve) => {
      const t = setTimeout(() => {
        try {
          this.proc.kill();
        } catch {}
        resolve();
      }, 2000);
      this.proc.once("exit", () => {
        clearTimeout(t);
        resolve();
      });
    });
  }
}

async function benchRpcAgent(name, spawnSpec, wsDir, initialTarget, { w1Runs, runs, requireW4 }) {
  const { cmd, args, env } = spawnSpec;
  const rpc = new RpcProcess(name, cmd, args, wsDir, env);
  try {
    await rpc.call("get_state", {}, "init");
    const rpcReadyMs = Number((nowMs() - rpc.tSpawn).toFixed(2));
    const idleMemory = measureProcessMemory(rpc.proc.pid);

    // W1: 1 warmup + N runs SSE 20-chunk stream
    await rpc.runPrompt("BENCH_STREAM warmup");
    const w1Times = [];
    for (let i = 0; i < w1Runs; i += 1) {
      const r = await rpc.runPrompt(`BENCH_STREAM #${i}`);
      w1Times.push(r.elapsedMs);
    }

    // W2: read -> edit 2 hunks -> read
    const runCodeLoop = async (tag) => {
      fs.writeFileSync(path.join(wsDir, "target.py"), initialTarget);
      const res = await rpc.runPrompt(`BENCH_CODE_LOOP ${tag}`);
      const after = fs.readFileSync(path.join(wsDir, "target.py"), "utf8");
      assert.ok(after.includes("value_one = 101"), `${name}: missing edit 1`);
      assert.ok(after.includes("value_two = 202"), `${name}: missing edit 2`);
      return res.elapsedMs;
    };
    await runCodeLoop("warmup");
    const w2Times = [];
    for (let i = 0; i < runs; i += 1) {
      w2Times.push(await runCodeLoop(`run${i}`));
    }
    fs.writeFileSync(path.join(wsDir, "target.py"), initialTarget);

    // W3: 6-tool batch (4x read + 2x write)
    const runParallel = async (tag) => {
      for (const f of ["out_a.txt", "out_b.txt"]) {
        const p = path.join(wsDir, f);
        if (fs.existsSync(p)) fs.unlinkSync(p);
      }
      const res = await rpc.runPrompt(`BENCH_PARALLEL ${tag}`);
      assert.equal(fs.readFileSync(path.join(wsDir, "out_a.txt"), "utf8"), "alpha");
      assert.equal(fs.readFileSync(path.join(wsDir, "out_b.txt"), "utf8"), "beta");
      return res.elapsedMs;
    };
    await runParallel("warmup");
    const w3Times = [];
    for (let i = 0; i < runs; i += 1) {
      w3Times.push(await runParallel(`run${i}`));
    }

    // W4: grep + find over 200 files
    let w4Note = "ok";
    const w4Warm = await rpc.runPrompt("BENCH_SEARCH warmup");
    const warmStr = JSON.stringify(w4Warm.msgs);
    if (!warmStr.includes("mod_025.py")) {
      const trs = w4Warm.msgs
        .filter((m) => m.role === "toolResult")
        .map((m) => ({
          tool: m.toolName,
          isError: m.isError,
          text: (m.content || []).map((c) => c.text || "").join(" ").slice(0, 160),
        }));
      w4Note = `tool_unavailable_or_empty: ${JSON.stringify(trs)}`;
      if (requireW4) {
        throw new Error(`${name}: W4 search failed: ${w4Note}`);
      }
    }
    const w4Times = [];
    for (let i = 0; i < runs; i += 1) {
      const r = await rpc.runPrompt(`BENCH_SEARCH run${i}`);
      const toolText = JSON.stringify(r.msgs);
      if (w4Note === "ok") {
        assert.ok(toolText.includes("mod_025.py"), `${name}: search missed mod_025.py`);
      }
      w4Times.push(r.elapsedMs);
    }

    const peakMemory = measureProcessMemory(rpc.proc.pid);

    return {
      rpcReadyMs,
      idleMemory,
      peakMemory,
      w1Stream20: summarize(w1Times),
      w2CodeLoop: summarize(w2Times),
      w3Batch6: summarize(w3Times),
      w4Search200: { ...summarize(w4Times), note: w4Note },
    };
  } finally {
    await rpc.close();
  }
}

function expandPlaceholders(args, vars) {
  return args.map((arg) =>
    String(arg)
      .replaceAll("{baseUrl}", vars.baseUrl)
      .replaceAll("{cwd}", vars.cwd)
      .replaceAll("{agentDir}", vars.agentDir)
      .replaceAll("{modelsJson}", vars.modelsJson),
  );
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const rustBin = resolveRustBinary(opts.bin);

  console.log(`[bench] Using binary: ${rustBin}`);
  const rustExeBytes = fs.statSync(rustBin).size;
  const rustSrc = walkStats(path.join(REPO_ROOT, "src"), [".rs"]);

  console.log(`[bench] Measuring cold CLI startup (--version, --help, n=${opts.runs})...`);
  const rustColdVersion = runColdBench(rustBin, ["--version"], opts.runs);
  const rustColdHelp = runColdBench(rustBin, ["--help"], opts.runs);

  const mock = await startMockSseServer();
  const tmpBase = fs.mkdtempSync(path.join(os.tmpdir(), "agent-bench-"));
  const rustHome = path.join(tmpBase, "rust-home");
  fs.mkdirSync(rustHome, { recursive: true });
  const rWs = createBenchWorkspace(path.join(tmpBase, "r-ws"));

  let baselineSection = null;
  let rustBench;

  try {
    console.log("[bench] Running RPC workloads for rust-lightweight-agent...");
    rustBench = await benchRpcAgent(
      "rust-lightweight-agent",
      {
        cmd: rustBin,
        args: [
          "run",
          "--rpc",
          "--cwd",
          rWs.ws,
          "--agent-dir",
          rustHome,
          "--no-mcp",
          "--no-skills",
          "--no-instructions",
          "--tools",
          "read,edit,write,grep,find,ls",
          "--api-url",
          mock.baseUrl,
          "--provider",
          "bench",
          "--model",
          "bench-model",
        ],
        env: { OPENAI_API_KEY: "bench-key" },
      },
      rWs.ws,
      rWs.initialTarget,
      { w1Runs: opts.w1Runs, runs: opts.runs, requireW4: true },
    );

    if (opts.baselineCmd) {
      console.log(`[bench] Running optional baseline: ${opts.baselineCmd}...`);
      const bHome = path.join(tmpBase, "baseline-home");
      fs.mkdirSync(bHome, { recursive: true });
      const bModelsJson = path.join(bHome, "models.json");
      fs.writeFileSync(
        bModelsJson,
        JSON.stringify(
          {
            providers: {
              bench: {
                baseUrl: mock.baseUrl,
                api: "openai-completions",
                apiKey: "bench-key",
                models: [
                  {
                    id: "bench-model",
                    name: "Bench Model",
                    reasoning: false,
                    input: ["text"],
                    cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
                    contextWindow: 128000,
                    maxTokens: 4096,
                  },
                ],
              },
            },
          },
          null,
          2,
        ),
      );
      const bWs = createBenchWorkspace(path.join(tmpBase, "b-ws"));
      const bColdVersion = runColdBench(
        opts.baselineCmd,
        [...opts.baselineColdArgsPrefix, "--version"],
        opts.runs,
        opts.baselineEnv,
      );
      const bColdHelp = runColdBench(
        opts.baselineCmd,
        [...opts.baselineColdArgsPrefix, "--help"],
        opts.runs,
        opts.baselineEnv,
      );
      const expandedArgs = expandPlaceholders(opts.baselineArgs, {
        baseUrl: mock.baseUrl,
        cwd: bWs.ws,
        agentDir: bHome,
        modelsJson: bModelsJson,
      });
      const bRpc = await benchRpcAgent(
        "baseline",
        { cmd: opts.baselineCmd, args: expandedArgs, env: opts.baselineEnv },
        bWs.ws,
        bWs.initialTarget,
        { w1Runs: opts.w1Runs, runs: opts.runs, requireW4: false },
      );
      baselineSection = {
        cmd: opts.baselineCmd,
        coldCli: { version: bColdVersion, help: bColdHelp },
        rpcWorkloads: bRpc,
      };
    }
  } finally {
    await mock.close();
    try {
      fs.rmSync(tmpBase, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    } catch {}
  }

  const results = {
    timestamp: new Date().toISOString(),
    environment: {
      os: `${os.platform()} ${os.release()}`,
      cpu: os.cpus()[0]?.model,
      cores: os.cpus().length,
      totalMemGiB: Number((os.totalmem() / 1024 ** 3).toFixed(1)),
      nodeVersion: process.version,
    },
    footprint: {
      rust: {
        binaryBytes: rustExeBytes,
        binaryMiB: Number((rustExeBytes / (1024 * 1024)).toFixed(2)),
        srcFiles: rustSrc.files,
        srcLines: rustSrc.lines,
      },
    },
    coldCli: {
      rustVersion: rustColdVersion,
      rustHelp: rustColdHelp,
    },
    rpcWorkloads: {
      rust: rustBench,
    },
    ...(baselineSection ? { baseline: baselineSection } : {}),
  };

  if (!opts.skipWrite) {
    fs.mkdirSync(path.dirname(opts.out), { recursive: true });
    fs.writeFileSync(opts.out, `${JSON.stringify(results, null, 2)}\n`);
    console.log(`[bench] Wrote ${opts.out}`);
  } else {
    console.log("[bench] --skip-write set; leaving existing results file untouched.");
  }
  console.log(JSON.stringify(results, null, 2));
}

main().catch((err) => {
  console.error("[bench] ERROR:", err);
  process.exit(1);
});
