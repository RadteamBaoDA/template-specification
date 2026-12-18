// Cross-agent OVERHEAD benchmark against a local mock LLM (no real API is ever contacted).
// Agents: rust-lightweight-agent (ours), Claude Code, Codex CLI, opencode, pi.
// Usage: node benchmarks/cross-agent.mjs [--runs 5] [--only ours,claude] [--scratch DIR] [--pi-dir DIR] [--keep] [--skip-write]
// Default scratch is D:/xbench-<timestamp> (outside the user profile, so agents' ancestor-directory
// skill/instruction discovery cannot pick up personal files). Removed on exit unless --keep.
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { spawn, spawnSync, execFile } from "node:child_process";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CRATE = path.resolve(HERE, "..");
const argv = process.argv.slice(2);
const opt = (n, d) => { const i = argv.indexOf(`--${n}`); return i >= 0 ? argv[i + 1] : d; };
const flag = (n) => argv.includes(`--${n}`);
const RUNS = Number(opt("runs", 5));
const ONLY = opt("only", "ours,claude,codex,opencode,pi").split(",");
const SCRATCH = path.resolve(opt("scratch", `D:/xbench-${Date.now()}`));
const PI_DIR = path.resolve(opt("pi-dir", path.join(path.dirname(SCRATCH), "xbench-pi")));
const CONTAM = [
  { name: "<available_skills>", re: /<available_skills>/i },
  { name: "SKILL.md", re: /SKILL\.md/i },
  { name: "C:/Users/doana", re: /C:\/Users\/doana/i },
  { name: "C:\\Users\\doana", re: /C:\\Users\\doana/i },
];
const TASK = "Read target.py and tell me the name of the first function.";
const FINAL = "The first function is mod_entry.";
const DUMMY_KEY = "sk-mock-000";
const NPM_GLOBAL = path.join(process.env.APPDATA || "", "npm", "node_modules");

// ---------------------------------------------------------------- stats / fs helpers
const nowMs = () => Number(process.hrtime.bigint()) / 1e6;
const sorted = (a) => [...a].sort((x, y) => x - y);
const median = (a) => { const s = sorted(a); const m = s.length >> 1; return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2; };
const p95 = (a) => { const s = sorted(a); return s[Math.min(s.length - 1, Math.ceil(s.length * 0.95) - 1)]; };
const r1 = (x) => (x == null ? null : Math.round(x * 10) / 10);
function dirSize(p) {
  let t = 0;
  const st = fs.lstatSync(p);
  if (st.isDirectory()) for (const e of fs.readdirSync(p)) t += dirSize(path.join(p, e));
  else t = st.size;
  return t;
}
const mb = (b) => r1(b / 1048576);

// ---------------------------------------------------------------- mock LLM server
const T_NAMES = [/^read$/i, /^read_file$/i, /^view$/i, /^readfile$/i];
const SHELL_NAMES = [/^shell_command$/, /^shell$/, /^exec_command$/, /^local_shell$/, /^bash$/i];

function normTools(body, proto) {
  const out = [];
  for (const t of body.tools || []) {
    if (proto === "chat") out.push({ name: t.function?.name, schema: t.function?.parameters, type: t.type });
    else if (proto === "anthropic") out.push({ name: t.name, schema: t.input_schema, type: t.type });
    else out.push({ name: t.name, schema: t.parameters, type: t.type });
  }
  return out;
}

function pickCall(tools, file) {
  const fwd = file.replace(/\\/g, "/");
  const props = (t) => t.schema?.properties || {};
  const readTool = tools.find((t) => t.name && T_NAMES.some((r) => r.test(t.name)) && Object.keys(props(t)).some((k) => /path|file/i.test(k)));
  if (readTool) {
    const key = Object.keys(props(readTool)).find((k) => /^(file_?path|path|file)$/i.test(k)) || Object.keys(props(readTool)).find((k) => /path|file/i.test(k));
    return { name: readTool.name, args: { [key]: file } };
  }
  for (const re of SHELL_NAMES) {
    const t = tools.find((x) => x.name && re.test(x.name) && x.type !== "custom");
    if (!t) continue;
    const p = props(t);
    const key = p.command ? "command" : p.cmd ? "cmd" : Object.keys(p).find((k) => /command|cmd/i.test(k));
    if (!key) continue;
    const isArr = p[key].type === "array";
    return { name: t.name, args: { [key]: isArr ? ["powershell.exe", "-NoProfile", "-Command", `Get-Content -Raw '${fwd}'`] : `Get-Content -Raw '${fwd}'` } };
  }
  const any = tools.find((t) => t.name && Object.keys(props(t)).some((k) => /path/i.test(k)));
  if (any) { const k = Object.keys(props(any)).find((x) => /path/i.test(x)); return { name: any.name, args: { [k]: file } }; }
  return null;
}

function analyze(body, proto) {
  const j = (x) => Buffer.byteLength(typeof x === "string" ? x : JSON.stringify(x ?? ""));
  let sys = 0, n = 0, toolResult = false;
  if (proto === "chat") {
    n = (body.messages || []).length;
    for (const m of body.messages || []) {
      if (m.role === "system" || m.role === "developer") sys += j(m.content);
      if (m.role === "tool") toolResult = true;
    }
  } else if (proto === "anthropic") {
    sys = body.system ? j(body.system) : 0;
    n = (body.messages || []).length;
    for (const m of body.messages || []) if (Array.isArray(m.content) && m.content.some((c) => c.type === "tool_result")) toolResult = true;
  } else {
    sys = body.instructions ? j(body.instructions) : 0;
    const input = Array.isArray(body.input) ? body.input : [{ role: "user", content: body.input }];
    n = input.length;
    for (const it of input) {
      if (it.role === "system" || it.role === "developer") sys += j(it.content);
      if (/_output$/.test(it.type || "")) toolResult = true;
    }
  }
  return { sys, n, toolResult };
}

// Every string leaf of a request's system/instructions and messages/input, to detect operator-profile leakage.
function strLeaves(x, out = []) {
  if (typeof x === "string") out.push(x);
  else if (Array.isArray(x)) for (const v of x) strLeaves(v, out);
  else if (x && typeof x === "object") for (const v of Object.values(x)) strLeaves(v, out);
  return out;
}
function contamination(body) {
  const parts = [body.system, body.instructions, body.messages, body.input];
  const hits = new Set();
  for (const s of strLeaves(parts)) for (const c of CONTAM) if (c.re.test(s)) hits.add(c.name);
  return [...hits];
}

const mockFileRef = { current: "" };
function startMock() {
  const state = { reqs: [], probes: [], finalServed: false, seq: 0 };
  const server = http.createServer((req, res) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const raw = Buffer.concat(chunks);
      const url = req.url.split("?")[0];
      let body = {};
      try { body = JSON.parse(raw.toString("utf8") || "{}"); } catch {}
      let proto = null;
      if (req.method === "POST") {
        if (/\/chat\/completions$/.test(url)) proto = "chat";
        else if (/\/responses$/.test(url)) proto = "responses";
        else if (/\/v1\/messages$/.test(url)) proto = "anthropic";
      }
      if (!proto) {
        state.probes.push(`${req.method} ${url}`);
        res.setHeader("content-type", "application/json");
        if (/count_tokens/.test(url)) return res.end(JSON.stringify({ input_tokens: 100 }));
        if (/models/.test(url)) return res.end(JSON.stringify({ object: "list", data: [{ id: "mock-model", object: "model", type: "model", display_name: "mock" }], has_more: false }));
        return res.end("{}");
      }
      const tools = normTools(body, proto);
      const a = analyze(body, proto);
      const call = a.toolResult || !tools.length ? null : pickCall(tools, mockFileRef.current);
      const rec = {
        proto, path: url, bodyBytes: raw.length, tools: tools.length,
        toolsBytes: Buffer.byteLength(JSON.stringify(body.tools || [])), sysBytes: a.sys, messages: a.n,
        toolTurn: !!call, hadToolResult: a.toolResult, toolNames: tools.map((t) => t.name || t.type),
        contaminationMatches: contamination(body),
      };
      rec.contaminated = rec.contaminationMatches.length > 0;
      state.reqs.push(rec);
      if (!tools.length || a.toolResult) {
        if (a.toolResult) state.finalServed = true;
      }
      const text = tools.length ? FINAL : "mock";
      const id = `${++state.seq}`;
      const stream = body.stream !== false;
      if (!stream) {
        res.setHeader("content-type", "application/json");
        return res.end(JSON.stringify(nonStream(proto, id, call, text)));
      }
      res.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-cache" });
      emitSse(proto, res, id, call, text);
      res.end();
    });
  });
  return new Promise((ok) => server.listen(0, "127.0.0.1", () => ok({ server, state, port: server.address().port })));
}

function nonStream(proto, id, call, text) {
  const usage = { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 };
  if (proto === "chat") return { id: `c${id}`, object: "chat.completion", created: 0, model: "mock-model", usage,
    choices: [{ index: 0, finish_reason: call ? "tool_calls" : "stop", message: call ? { role: "assistant", content: null, tool_calls: [{ id: `call_${id}`, type: "function", function: { name: call.name, arguments: JSON.stringify(call.args) } }] } : { role: "assistant", content: text } }] };
  if (proto === "anthropic") return { id: `msg_${id}`, type: "message", role: "assistant", model: "mock-model", stop_reason: call ? "tool_use" : "end_turn", usage: { input_tokens: 10, output_tokens: 5 },
    content: call ? [{ type: "tool_use", id: `toolu_${id}`, name: call.name, input: call.args }] : [{ type: "text", text }] };
  return { id: `resp_${id}`, object: "response", status: "completed", model: "mock-model", usage: { input_tokens: 10, output_tokens: 5, total_tokens: 15 },
    output: call ? [{ type: "function_call", id: `fc_${id}`, call_id: `call_${id}`, name: call.name, arguments: JSON.stringify(call.args), status: "completed" }] : [{ type: "message", id: `msg_${id}`, role: "assistant", status: "completed", content: [{ type: "output_text", text, annotations: [] }] }] };
}

function emitSse(proto, res, id, call, text) {
  const ev = (name, obj) => res.write(`${name ? `event: ${name}\n` : ""}data: ${JSON.stringify(obj)}\n\n`);
  if (proto === "chat") {
    const base = { id: `c${id}`, object: "chat.completion.chunk", created: 0, model: "mock-model" };
    ev(null, { ...base, choices: [{ index: 0, delta: { role: "assistant", content: call ? null : "" }, finish_reason: null }] });
    if (call) {
      const a = JSON.stringify(call.args);
      ev(null, { ...base, choices: [{ index: 0, delta: { tool_calls: [{ index: 0, id: `call_${id}`, type: "function", function: { name: call.name, arguments: "" } }] }, finish_reason: null }] });
      ev(null, { ...base, choices: [{ index: 0, delta: { tool_calls: [{ index: 0, function: { arguments: a } }] }, finish_reason: null }] });
    } else ev(null, { ...base, choices: [{ index: 0, delta: { content: text }, finish_reason: null }] });
    ev(null, { ...base, choices: [{ index: 0, delta: {}, finish_reason: call ? "tool_calls" : "stop" }], usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 } });
    res.write("data: [DONE]\n\n");
  } else if (proto === "anthropic") {
    ev("message_start", { type: "message_start", message: { id: `msg_${id}`, type: "message", role: "assistant", model: "mock-model", content: [], stop_reason: null, stop_sequence: null, usage: { input_tokens: 10, output_tokens: 1 } } });
    if (call) {
      ev("content_block_start", { type: "content_block_start", index: 0, content_block: { type: "tool_use", id: `toolu_${id}`, name: call.name, input: {} } });
      ev("content_block_delta", { type: "content_block_delta", index: 0, delta: { type: "input_json_delta", partial_json: JSON.stringify(call.args) } });
    } else {
      ev("content_block_start", { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } });
      ev("content_block_delta", { type: "content_block_delta", index: 0, delta: { type: "text_delta", text } });
    }
    ev("content_block_stop", { type: "content_block_stop", index: 0 });
    ev("message_delta", { type: "message_delta", delta: { stop_reason: call ? "tool_use" : "end_turn", stop_sequence: null }, usage: { output_tokens: 5 } });
    ev("message_stop", { type: "message_stop" });
  } else {
    let seq = 0;
    const full = nonStream("responses", id, call, text);
    const inProg = { ...full, status: "in_progress", output: [], usage: null };
    ev("response.created", { type: "response.created", sequence_number: seq++, response: inProg });
    ev("response.in_progress", { type: "response.in_progress", sequence_number: seq++, response: inProg });
    const item = full.output[0];
    if (call) {
      ev("response.output_item.added", { type: "response.output_item.added", sequence_number: seq++, output_index: 0, item: { ...item, arguments: "", status: "in_progress" } });
      ev("response.function_call_arguments.delta", { type: "response.function_call_arguments.delta", sequence_number: seq++, item_id: item.id, output_index: 0, delta: item.arguments });
      ev("response.function_call_arguments.done", { type: "response.function_call_arguments.done", sequence_number: seq++, item_id: item.id, output_index: 0, arguments: item.arguments });
    } else {
      ev("response.output_item.added", { type: "response.output_item.added", sequence_number: seq++, output_index: 0, item: { ...item, content: [], status: "in_progress" } });
      ev("response.content_part.added", { type: "response.content_part.added", sequence_number: seq++, item_id: item.id, output_index: 0, content_index: 0, part: { type: "output_text", text: "", annotations: [] } });
      ev("response.output_text.delta", { type: "response.output_text.delta", sequence_number: seq++, item_id: item.id, output_index: 0, content_index: 0, delta: text });
      ev("response.output_text.done", { type: "response.output_text.done", sequence_number: seq++, item_id: item.id, output_index: 0, content_index: 0, text });
      ev("response.content_part.done", { type: "response.content_part.done", sequence_number: seq++, item_id: item.id, output_index: 0, content_index: 0, part: item.content[0] });
    }
    ev("response.output_item.done", { type: "response.output_item.done", sequence_number: seq++, output_index: 0, item });
    ev("response.completed", { type: "response.completed", sequence_number: seq++, response: full });
  }
}

// ---------------------------------------------------------------- memory sampler (one long-lived powershell)
const PS = String.raw`
Add-Type -TypeDefinition @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Snap {
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
  struct PE { public uint dwSize, cntUsage, th32ProcessID; public IntPtr th32DefaultHeapID; public uint th32ModuleID, cntThreads, th32ParentProcessID; public int pcPriClassBase; public uint dwFlags; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=260)] public string szExeFile; }
  [DllImport("kernel32.dll")] static extern IntPtr CreateToolhelp32Snapshot(uint f, uint p);
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode)] static extern bool Process32First(IntPtr h, ref PE e);
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode)] static extern bool Process32Next(IntPtr h, ref PE e);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  public static Dictionary<int,int> Parents() {
    var d = new Dictionary<int,int>(); IntPtr h = CreateToolhelp32Snapshot(2, 0);
    PE e = new PE(); e.dwSize = (uint)Marshal.SizeOf(typeof(PE));
    if (Process32First(h, ref e)) do { d[(int)e.th32ProcessID] = (int)e.th32ParentProcessID; } while (Process32Next(h, ref e));
    CloseHandle(h); return d;
  }
}
"@
$out = [Console]::Out
while ($true) {
  $par = [Snap]::Parents()
  $sb = New-Object System.Text.StringBuilder
  [void]$sb.Append([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
  foreach ($p in [System.Diagnostics.Process]::GetProcesses()) {
    $pp = 0; [void]$par.TryGetValue($p.Id, [ref]$pp)
    [void]$sb.Append('|').Append($p.Id).Append(':').Append($pp).Append(':').Append($p.WorkingSet64)
    $p.Dispose()
  }
  $out.WriteLine($sb.ToString()); $out.Flush()
  Start-Sleep -Milliseconds 40
}`;

async function startSampler(dir) {
  const f = path.join(dir, "sampler.ps1");
  fs.writeFileSync(f, PS);
  const child = spawn("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", f], { stdio: ["ignore", "pipe", "ignore"], windowsHide: true });
  const samples = []; // {t, procs:[[pid,ppid,ws]]}
  let buf = "";
  child.stdout.on("data", (d) => {
    buf += d.toString();
    let i;
    while ((i = buf.indexOf("\n")) >= 0) {
      const line = buf.slice(0, i).trim(); buf = buf.slice(i + 1);
      const parts = line.split("|");
      if (parts.length < 2) continue;
      samples.push({ t: Number(parts[0]), procs: parts.slice(1).map((s) => s.split(":").map(Number)) });
      if (samples.length > 20000) samples.splice(0, 10000);
    }
  });
  for (let i = 0; i < 300 && !samples.length; i++) await new Promise((r) => setTimeout(r, 100));
  if (!samples.length) throw new Error("memory sampler failed to start");
  return { child, samples };
}

// Peak sum of WorkingSet64 over the root + descendants (membership accumulated across samples so
// orphaned grandchildren stay counted). Returns also the set of tree pids seen.
function treePeak(samples, rootPid, t0, t1) {
  const members = new Set([rootPid]);
  let peak = 0, n = 0;
  for (const s of samples) {
    if (s.t < t0 - 20 || s.t > t1 + 50) continue;
    let grew = true;
    while (grew) { grew = false; for (const [pid, ppid] of s.procs) if (!members.has(pid) && members.has(ppid) && pid !== 0) { members.add(pid); grew = true; } }
    let sum = 0;
    for (const [pid, , ws] of s.procs) if (members.has(pid)) sum += ws;
    if (sum > peak) peak = sum;
    n++;
  }
  return { peak, n, members };
}

function killTree(pid) {
  spawnSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" });
}
function killPids(pids) { for (const p of pids) spawnSync("taskkill", ["/PID", String(p), "/F"], { stdio: "ignore" }); }

// ---------------------------------------------------------------- agents
function cleanEnv(home) {
  const keep = ["PATH", "PATHEXT", "SystemRoot", "SYSTEMROOT", "windir", "ComSpec", "COMSPEC", "SystemDrive", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE", "OS", "TEMP", "TMP", "CommonProgramFiles", "ALLUSERSPROFILE", "PUBLIC", "USERNAME", "COMPUTERNAME"];
  const env = {};
  for (const k of keep) if (process.env[k] != null) env[k] = process.env[k];
  fs.mkdirSync(path.join(home, "AppData", "Roaming"), { recursive: true });
  fs.mkdirSync(path.join(home, "AppData", "Local"), { recursive: true });
  Object.assign(env, { HOME: home, USERPROFILE: home, APPDATA: path.join(home, "AppData", "Roaming"), LOCALAPPDATA: path.join(home, "AppData", "Local"), MOCK_KEY: DUMMY_KEY, NO_COLOR: "1", CI: "1" });
  return env;
}

const OURS_EXE = path.join(CRATE, "target", "release", "rust-lightweight-agent.exe");
const CLAUDE_EXE = process.env.CLAUDE_EXE || path.join(os.homedir(), ".local", "bin", "claude.exe");
const CODEX_JS = path.join(NPM_GLOBAL, "@openai", "codex", "bin", "codex.js");
const OPENCODE_EXE = path.join(NPM_GLOBAL, "opencode-ai", "bin", "opencode.exe");
const PI_JS = path.join(PI_DIR, "node_modules", "@mariozechner", "pi-coding-agent", "dist", "cli.js");
const NODE = process.execPath;

const AGENTS = {
  ours: {
    label: "rust-lightweight-agent",
    footprint: () => ({ path: OURS_EXE, bytes: fs.statSync(OURS_EXE).size, note: "single native exe" }),
    cmd: () => OURS_EXE,
    version: ["--version"],
    setup: ({ home }) => ({ env: {}, cfg: path.join(home, "agent") }),
    args: ({ port, ws, cfg }) => ["run", "--cwd", ws, "--agent-dir", cfg, "--api-url", `http://127.0.0.1:${port}/v1`, "--api-key-env", "MOCK_KEY", "--model", "mock-model", "--api-protocol", "openai-completions", "--no-mcp", TASK],
  },
  claude: {
    label: "Claude Code",
    footprint: () => { const real = fs.realpathSync(CLAUDE_EXE); return { path: real, bytes: fs.statSync(real).size, note: "single native exe (bundled runtime)" }; },
    cmd: () => CLAUDE_EXE,
    version: ["--version"],
    setup: ({ home, port }) => ({ env: { CLAUDE_CONFIG_DIR: path.join(home, "claude-cfg"), ANTHROPIC_BASE_URL: `http://127.0.0.1:${port}`, ANTHROPIC_API_KEY: DUMMY_KEY, CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1", DISABLE_TELEMETRY: "1", DISABLE_AUTOUPDATER: "1", DISABLE_ERROR_REPORTING: "1", DISABLE_BUG_COMMAND: "1" } }),
    args: () => ["-p", TASK, "--output-format", "json", "--permission-mode", "acceptEdits", "--model", "claude-mock", "--no-session-persistence"],
  },
  codex: {
    label: "Codex CLI",
    footprint: () => { const d = path.join(NPM_GLOBAL, "@openai", "codex"); return { path: d, bytes: dirSize(d), note: "npm package incl. platform binary; launched via node" }; },
    cmd: () => NODE,
    version: [CODEX_JS, "--version"],
    setup: ({ home, port }) => {
      const ch = path.join(home, "codex-home");
      fs.mkdirSync(ch, { recursive: true });
      fs.writeFileSync(path.join(ch, "config.toml"), [
        'model = "mock-model"', 'model_provider = "mock"', "check_for_update_on_startup = false",
        "[analytics]", "enabled = false", "[feedback]", "enabled = false",
        "[model_providers.mock]", 'name = "mock"', `base_url = "http://127.0.0.1:${port}/v1"`, 'env_key = "MOCK_KEY"', `wire_api = "${process.env.CODEX_WIRE || "responses"}"`,
        "request_max_retries = 0", "stream_max_retries = 0", "",
      ].join("\n"));
      return { env: { CODEX_HOME: ch } };
    },
    args: () => [CODEX_JS, "exec", "--skip-git-repo-check", "--sandbox", "read-only", "-m", "mock-model", TASK],
  },
  opencode: {
    label: "opencode",
    footprint: () => { const d = path.join(NPM_GLOBAL, "opencode-ai"); return { path: d, bytes: dirSize(d), note: "npm package incl. platform binaries" }; },
    cmd: () => OPENCODE_EXE,
    version: ["--version"],
    setup: ({ home, port }) => {
      const x = (n) => { const d = path.join(home, "xdg", n); fs.mkdirSync(d, { recursive: true }); return d; };
      const cfg = path.join(home, "opencode.json");
      fs.writeFileSync(cfg, JSON.stringify({
        $schema: "https://opencode.ai/config.json", autoupdate: false, share: "disabled", model: "mock/mock-model",
        provider: { mock: { npm: "@ai-sdk/openai-compatible", name: "mock", options: { baseURL: `http://127.0.0.1:${port}/v1`, apiKey: DUMMY_KEY },
          models: { "mock-model": { name: "mock", tool_call: true, limit: { context: 128000, output: 8000 } } } } },
      }));
      return { env: { XDG_CONFIG_HOME: x("config"), XDG_DATA_HOME: x("data"), XDG_STATE_HOME: x("state"), XDG_CACHE_HOME: x("cache"), OPENCODE_CONFIG: cfg, OPENCODE_DISABLE_AUTOUPDATE: "1", OPENCODE_DISABLE_MODELS_FETCH: "1", OPENCODE_DISABLE_LSP_DOWNLOAD: "1", OPENCODE_DISABLE_DEFAULT_PLUGINS: "1" } };
    },
    args: () => ["run", "-m", "mock/mock-model", TASK],
  },
  pi: {
    label: "pi",
    footprint: () => { const d = path.join(PI_DIR, "node_modules"); return { path: d, bytes: dirSize(d), note: "node_modules tree (needs Node)" }; },
    cmd: () => NODE,
    version: [PI_JS, "--version"],
    setup: ({ home, port }) => {
      const ad = path.join(home, "pi-agent");
      fs.mkdirSync(ad, { recursive: true });
      fs.writeFileSync(path.join(ad, "models.json"), JSON.stringify({ providers: { mock: { baseUrl: `http://127.0.0.1:${port}/v1`, api: "openai-completions", apiKey: DUMMY_KEY, models: [{ id: "mock-model", name: "mock" }] } } }));
      return { env: { PI_CODING_AGENT_DIR: ad, PI_OFFLINE: "1", PI_SKIP_VERSION_CHECK: "1" } };
    },
    args: () => [PI_JS, "-p", "--no-session", "--provider", "mock", "--model", "mock-model", TASK],
  },
};

// ---------------------------------------------------------------- running
function makeWorkspace(dir) {
  fs.mkdirSync(dir, { recursive: true });
  const lines = ["# sample module", "import os", "", "def mod_entry():", '    """Entry point."""', "    return helper_a() + helper_b()", ""];
  for (let i = 0; i < 40; i++) lines.push(`def helper_${i}(x=${i}):`, `    return x * ${i + 1}`, "");
  fs.writeFileSync(path.join(dir, "target.py"), lines.join("\n"));
  fs.writeFileSync(path.join(dir, "README.md"), "# demo\n");
  fs.writeFileSync(path.join(dir, "util.py"), "def util():\n    return 1\n");
  fs.writeFileSync(path.join(dir, "notes.txt"), "scratch notes\n");
}

function runOnce(name, a, ctx, mock, sampler, wsDir, timeoutMs = 120000, audit = null) {
  return new Promise((resolve) => {
    mock.state.reqs = []; mock.state.finalServed = false;
    const env = { ...ctx.env };
    const t0w = Date.now(), t0 = nowMs();
    const child = spawn(a.cmd(), a.args({ ...ctx, ws: wsDir }), { cwd: wsDir, env, stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
    let out = "", err = "", timedOut = false;
    child.stdout.on("data", (d) => (out += d));
    child.stderr.on("data", (d) => (err += d));
    let poll = null;
    if (audit) poll = setInterval(() => execFile("netstat", ["-ano", "-p", "tcp"], { encoding: "utf8" }, (e, so) => {
      if (e) return;
      const { members } = treePeak(sampler.samples, child.pid, t0w, Date.now());
      for (const l of so.split(/\r?\n/)) { const c = l.trim().split(/\s+/); if (c.length < 5 || !members.has(Number(c[4]))) continue; const remote = c[2]; if (/^(127\.0\.0\.1|\[::1\]|0\.0\.0\.0|\[::\]|\*)/.test(remote)) continue; audit.add(`${remote} ${c[3]}`); }
    }), 150);
    const to = setTimeout(() => { timedOut = true; killTree(child.pid); }, timeoutMs);
    child.on("exit", async (code) => {
      const wall = nowMs() - t0, t1w = Date.now();
      clearTimeout(to); if (poll) clearInterval(poll);
      await new Promise((r) => setTimeout(r, 150)); // let sampler catch up
      const { peak, n, members } = treePeak(sampler.samples, child.pid, t0w, t1w);
      killTree(child.pid);
      killPids([...members].filter((p) => p !== child.pid)); // orphans seen in the tree
      const first = mock.state.reqs.find((r) => r.tools > 0) || mock.state.reqs[0] || null;
      const ok = code === 0 && !timedOut && out.includes("mod_entry") && mock.state.finalServed;
      resolve({ wallMs: wall, exit: code, timedOut, ok, peakMiB: peak / 1048576, memSamples: n, requests: mock.state.reqs.length, toolRequests: mock.state.reqs.filter((r) => r.tools > 0).length, first, reqs: mock.state.reqs, stdoutTail: out.slice(-300), stderrTail: err.slice(-600) });
    });
    child.on("error", (e) => { clearTimeout(to); resolve({ wallMs: nowMs() - t0, exit: -1, ok: false, error: String(e), peakMiB: 0, requests: 0, reqs: [] }); });
  });
}

async function main() {
  fs.mkdirSync(SCRATCH, { recursive: true });
  try {
    await run();
  } finally {
    if (!flag("keep")) fs.rmSync(SCRATCH, { recursive: true, force: true });
  }
}

async function run() {
  const names = ONLY.filter((n) => AGENTS[n]);
  const mockFile = path.join(SCRATCH, "ws-template", "target.py");
  makeWorkspace(path.dirname(mockFile));
  const mock = await startMock();
  const sampler = await startSampler(SCRATCH);
  const results = { env: { os: `${os.type()} ${os.release()}`, cpu: os.cpus()[0].model, cores: os.cpus().length, ramGiB: r1(os.totalmem() / 2 ** 30), node: process.version, date: new Date().toISOString() }, task: TASK, runs: RUNS, agents: {} };
  const ctxs = {};
  try {
    for (const n of names) {
      const a = AGENTS[n];
      const home = path.join(SCRATCH, `home-${n}`);
      fs.mkdirSync(home, { recursive: true });
      const base = cleanEnv(home);
      const s = a.setup({ home, port: mock.port });
      ctxs[n] = { port: mock.port, home, cfg: s.cfg, env: { ...base, ...s.env } };
      const R = (results.agents[n] = { label: a.label, runs: [] });
      try { const fp = a.footprint(); R.footprint = { ...fp, mb: mb(fp.bytes) }; } catch (e) { R.footprint = { error: String(e) }; }
      // cold --version
      const times = []; let ver = "";
      for (let i = 0; i < 5; i++) {
        const t0 = nowMs();
        const r = spawnSync(a.cmd(), a.version, { env: ctxs[n].env, encoding: "utf8", windowsHide: true, timeout: 60000 });
        times.push(nowMs() - t0);
        ver = ver || (r.stdout || r.stderr || "").trim().split(/\r?\n/).pop();
      }
      R.version = ver; R.cold = { medianMs: r1(median(times)), p95Ms: r1(p95(times)), all: times.map(r1) };
      console.error(`[${n}] ${ver} footprint ${R.footprint.mb} MB, cold ${R.cold.medianMs} ms`);
    }
    // warm-up (not counted) then interleaved iterations
    const probesBefore = new Set();
    for (let it = -1; it < RUNS; it++) {
      for (const n of names) {
        const ws = path.join(SCRATCH, `ws-${n}-${it + 1}`);
        makeWorkspace(ws);
        // target path must be the one in this run's workspace
        const file = path.join(ws, "target.py");
        mockFileRef.current = file;
        const r = await runOnce(n, AGENTS[n], ctxs[n], mock, sampler, ws);
        r.warmup = it < 0;
        results.agents[n].runs.push(r);
        console.error(`[${n}] ${it < 0 ? "warmup" : "run " + (it + 1)}: ${r1(r.wallMs)} ms exit=${r.exit} ok=${r.ok} mem=${r1(r.peakMiB)} MiB reqs=${r.requests}${r.ok ? "" : " | " + (r.stderrTail || r.stdoutTail || r.error || "").replace(/\s+/g, " ").slice(-300)}`);
      }
    }
    for (const n of names) { // one extra run per agent watching for non-loopback TCP from its process tree
      const ws = path.join(SCRATCH, `ws-${n}-audit`); makeWorkspace(ws); mockFileRef.current = path.join(ws, "target.py");
      const seen = new Set(); const ar = await runOnce(n, AGENTS[n], ctxs[n], mock, sampler, ws, 120000, seen);
      results.agents[n].nonLoopbackTcp = [...seen];
      results.agents[n].auditRequests = ar.reqs.length;
      results.agents[n].auditContaminated = ar.reqs.filter((r) => r.contaminated).length;
      results.agents[n].auditMatches = [...new Set(ar.reqs.flatMap((r) => r.contaminationMatches))];
      console.error(`[${n}] non-loopback TCP seen: ${[...seen].join(", ") || "none"}; contaminated requests: ${results.agents[n].auditContaminated}`);
    }
    results.mockProbes = [...new Set(mock.state.probes)];
  } finally {
    sampler.child.kill();
    killTree(sampler.child.pid);
    mock.server.close();
  }
  // summarise
  for (const n of names) {
    const R = results.agents[n];
    const rr = R.runs.filter((r) => !r.warmup);
    const w = rr.map((r) => r.wallMs), m = rr.map((r) => r.peakMiB);
    const f = (rr.find((r) => r.first) || {}).first || (R.runs.find((r) => r.first) || {}).first;
    const allReqs = R.runs.flatMap((r) => r.reqs);
    const contaminatedRequests = allReqs.filter((r) => r.contaminated).length + (R.auditContaminated || 0);
    const contaminationMatches = [...new Set([...allReqs.flatMap((r) => r.contaminationMatches), ...(R.auditMatches || [])])];
    R.summary = { n: rr.length, successes: rr.filter((r) => r.ok).length, contaminatedRequests, contaminationMatches, requestsChecked: allReqs.length + (R.auditRequests || 0), wallMedianMs: r1(median(w)), wallP95Ms: r1(p95(w)), peakMiBMedian: r1(median(m)), peakMiBMax: r1(Math.max(...m)), memSamplesMedian: median(rr.map((r) => r.memSamples || 0)), requestsMedian: median(rr.map((r) => r.requests)), first: f && { bodyBytes: f.bodyBytes, sysBytes: f.sysBytes, tools: f.tools, toolsBytes: f.toolsBytes, toolNames: f.toolNames, proto: f.proto, approxOverheadTokens: Math.round((f.sysBytes + f.toolsBytes) / 4) } };
  }
  const rows = ["| Agent | Version | Install MB | Cold --version med/p95 ms | Task wall med/p95 ms | OK | Clean | Peak tree MiB (med/max) | LLM reqs | 1st req body B | System B | Tools | Tools JSON B | ~Overhead tok/req |", "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"];
  for (const n of names) {
    const R = results.agents[n], s = R.summary, f = s.first || {};
    const clean = s.contaminatedRequests === 0 ? "yes" : `no (${s.contaminationMatches.join(", ")})`;
    rows.push(`| ${R.label} | ${R.version} | ${R.footprint.mb ?? "?"} | ${R.cold.medianMs} / ${R.cold.p95Ms} | ${s.wallMedianMs} / ${s.wallP95Ms} | ${s.successes}/${s.n} | ${clean} | ${s.peakMiBMedian} / ${s.peakMiBMax} | ${s.requestsMedian} | ${f.bodyBytes ?? "-"} | ${f.sysBytes ?? "-"} | ${f.tools ?? "-"} | ${f.toolsBytes ?? "-"} | ${f.approxOverheadTokens ?? "-"} |`);
  }
  results.markdown = rows.join("\n");
  console.log(results.markdown);
  if (!flag("skip-write")) fs.writeFileSync(path.join(HERE, "results-cross-agent.json"), JSON.stringify(results, null, 2));
}

main().catch((e) => { console.error(e); process.exit(1); });
