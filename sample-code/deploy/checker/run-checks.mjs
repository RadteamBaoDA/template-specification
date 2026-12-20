// Runs inside the disposable checker sandbox as root. Reads /check/input.json and /check/snapshot.tar, extracts the
// snapshot with no links, runs the scan FIRST (before any untrusted code runs), then runs the pinned checks in
// checks-runner.mjs as uid 1000 in its own process group, and prints ONE JSON line on stdout. The runner's result
// is accepted only on exit code 0 with exactly one valid line; anything else makes every required check unavailable.
// As root the runner DEFERS code.tests / code.tests_workspace (ACHL_DEFER_CODE_TESTS=1: placeholder verdicts); after the runner exits
// and uid 1000 is swept, runCodePhase re-extracts a pristine tree from the root-owned snapshot.tar and runs each code check in this
// (root) process via checks.runCodeCheck: a trusted test host (uid 1000) and a separate code host (CODE_UID), each in its own
// user+network namespace, so the code under test can never write the verdict (see runIsolatedNodeTests in checks.mjs).
// Env overrides (CHECK_DIR, CHECKER_DIR, CHECKER_SCAN_PY, CHECKER_PYTHON, CHECKER_RUNNER_TIMEOUT_MS) exist only for
// local fake-sandbox tests; without root the uid drop is skipped.
import { spawn, spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const CHECK_DIR = process.env.CHECK_DIR || "/check";
const CHECKER_DIR = process.env.CHECKER_DIR || "/opt/checker";
const SCAN_PY = process.env.CHECKER_SCAN_PY || path.join(CHECKER_DIR, "scan.py");
const PYTHON = process.env.CHECKER_PYTHON || "python3";
// Budget: the host allows 120 s for the whole run (see CHECKER_BUDGET in app/sandbox.ts); scan 15 s + runner 30 s + code phase 10 s here.
// Same rule as assertNodeMajor in app/config.ts (the checker image is node:24; a different node must not run the checks).
export function assertNodeMajor(version = process.versions.node, min = 24) {
  if (!(Number(version.split(".")[0]) >= min)) throw new Error(`Node ${min} or newer is required (running ${version})`);
}

export const SCAN_TIMEOUT_MS = 15_000;
export const RUNNER_TIMEOUT_MS_DEFAULT = 30_000;
export const CODE_PHASE_TIMEOUT_MS = 10_000; // every code check of one run together; <= CHECKER_BUDGET.code
export const CODE_UID = 1002; // code under test (code.tests*): its own uid, distinct from UNPRIVILEGED (test host) and SCAN_UID
const RUNNER_TIMEOUT_MS = Number(process.env.CHECKER_RUNNER_TIMEOUT_MS) || RUNNER_TIMEOUT_MS_DEFAULT;
const RUNNER_MAX_STDOUT = 4 * 1024 * 1024;
const RUNNER_PATH = fileURLToPath(new URL("./checks-runner.mjs", import.meta.url));
export const UNPRIVILEGED = 1000;
export const TEST_UID = 1003; // trusted test host of code.tests*: never runs untrusted code (UNPRIVILEGED runs web.action / the browser)
// The one wrapper argv (tests pin app/sandbox.ts NETNS_PREFIX to it): uid N in its own user+network namespace, then netns-exec.sh
// (lo up, no nested userns, no capabilities). Absolute paths: nothing here may be found through a PATH or cwd the untrusted code can write.
export const netnsPrefix = (uid) => ["/usr/bin/setpriv", `--reuid=${uid}`, `--regid=${uid}`, "--clear-groups", "/usr/bin/unshare", "-Urn", "--", "/bin/sh", `${CHECKER_DIR}/netns-exec.sh`];
// The scan reads untrusted files, so it runs as its own uid: it cannot signal or ptrace the root run-checks or the
// uid-1000 runner, and cannot write the root-owned /check.
export const SCAN_UID = 1001;
// The code host additionally gets its own PID namespace (same flags as the agent tool wrapper, app/sandbox.ts TOOL_NETNS_WRAPPER): its
// whole tree dies with it, nothing survives into the next check, and /proc no longer shows the test host.
export const codeNetnsPrefix = (uid) => ["/usr/bin/setpriv", `--reuid=${uid}`, `--regid=${uid}`, "--clear-groups", "/usr/bin/unshare", "-Urnpf", "--kill-child", "--mount-proc", "--", "/bin/sh", `${CHECKER_DIR}/netns-exec.sh`];
// afterRun returns false when a process of either uid survived the sweeps (runIsolatedNodeTests then fails the check).
export function codeIsolation(netns) {
  return { prefix: netns ? netnsPrefix : undefined, codePrefix: netns ? codeNetnsPrefix : undefined, testUid: TEST_UID, codeUid: CODE_UID, afterRun: () => [sweepUid(CODE_UID), sweepUid(TEST_UID)].every(Boolean) };
}
const SCAN_STATUSES = ["clean", "pii_warn", "secret_blocked", "scan_failed"];
const VERDICTS = ["pass", "fail", "unavailable"];
const isRoot = typeof process.getuid === "function" && process.getuid() === 0;

const cstr = (buf, start, len) => {
  const end = buf.indexOf(0, start);
  return buf.subarray(start, end === -1 || end > start + len ? start + len : end).toString("utf8");
};

function safeRelPath(name) {
  if (!name || name.includes("\0") || name.includes("\\") || name.startsWith("/") || /^[A-Za-z]:/.test(name)) {
    throw new Error(`refused tar path: ${JSON.stringify(name)}`);
  }
  const parts = name.split("/").filter((p) => p !== "" && p !== ".");
  if (parts.length === 0 || parts.includes("..")) throw new Error(`refused tar path: ${JSON.stringify(name)}`);
  return parts;
}

// Extracts regular files and directories only. Symlinks, hardlinks, devices and anything else are refused.
// GNU long names ('L') and pax path records ('x') are honoured for the name only.
export function extractTar(tarPath, dest) {
  const buf = fs.readFileSync(tarPath);
  const root = path.resolve(dest);
  let longName = null;
  let paxPath = null;
  let off = 0;
  while (off + 512 <= buf.length) {
    const h = buf.subarray(off, off + 512);
    if (h.every((b) => b === 0)) break;
    const type = String.fromCharCode(h[156]);
    const size = parseInt(cstr(h, 124, 12).trim() || "0", 8);
    if (!Number.isFinite(size) || size < 0) throw new Error("refused tar: bad size field");
    const bodyStart = off + 512;
    if (bodyStart + size > buf.length) throw new Error("refused tar: truncated entry");
    const body = buf.subarray(bodyStart, bodyStart + size);
    off = bodyStart + size + ((512 - (size % 512)) % 512);

    if (type === "L") {
      longName = cstr(body, 0, body.length);
      continue;
    }
    if (type === "x") {
      const m = /(?:^|\n)\d+ path=([^\n]*)/.exec(body.toString("utf8"));
      paxPath = m ? m[1] : null;
      continue;
    }
    if (type === "g") continue;

    let name = longName ?? paxPath ?? cstr(h, 0, 100);
    if (longName === null && paxPath === null && cstr(h, 257, 6).startsWith("ustar")) {
      const prefix = cstr(h, 345, 155);
      if (prefix) name = `${prefix}/${name}`;
    }
    longName = null;
    paxPath = null;

    const isDir = type === "5";
    if (!isDir && type !== "0" && type !== "\0") throw new Error(`refused tar entry type ${JSON.stringify(type)}: ${name}`);
    const parts = safeRelPath(name);
    const target = path.join(root, ...parts);
    if (target !== root && !target.startsWith(root + path.sep)) throw new Error(`refused tar path escape: ${name}`);
    if (isDir) {
      fs.mkdirSync(target, { recursive: true });
    } else {
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.writeFileSync(target, body, { flag: "wx" });
    }
  }
}

export function scanSpawnOptions(root, tmp) {
  return {
    encoding: "utf8",
    timeout: SCAN_TIMEOUT_MS,
    maxBuffer: 4 * 1024 * 1024,
    cwd: tmp,
    env: { PATH: process.env.PATH, HOME: tmp, PYTHONUTF8: "1" },
    ...(root ? { uid: SCAN_UID, gid: SCAN_UID } : {}),
  };
}

export function scanCommand(wrap, outDir) {
  const argv = wrap ? [...netnsPrefix(SCAN_UID), PYTHON, SCAN_PY, outDir] : [PYTHON, SCAN_PY, outDir];
  return [argv[0], argv.slice(1)];
}

// The spawn triple for the scan. Wrapped: setpriv in the wrapper needs root for --reuid/--clear-groups, so uid/gid are not set on the spawn.
export function scanSpawn(wrap, root, tmp, outDir) {
  const { uid, gid, ...opts } = scanSpawnOptions(root, tmp);
  const [cmd, args] = scanCommand(wrap, outDir);
  return [cmd, args, wrap ? opts : { ...opts, ...(root ? { uid, gid } : {}) }];
}

// Scan output is parsed as JSON; spawn error, timeout or non-JSON output all become scan_failed. Runs as SCAN_UID
// with a private tmp dir; any leftover SCAN_UID process is swept afterwards.
function runScan(outDir, netns = false) {
  if (!fs.existsSync(SCAN_PY)) return null;
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "achl-scan-"));
  try {
    if (isRoot) fs.chownSync(tmp, SCAN_UID, SCAN_UID);
    // netns: the scan parses hostile bytes, so it gets the same empty-netns wrapper as the checks (execd unreachable, no caps, no nested userns).
    const wrap = netns && isRoot;
    const r = spawnSync(...scanSpawn(wrap, isRoot, tmp, outDir));
    if (r.error || r.status === null) return { status: "scan_failed" };
    const parsed = JSON.parse(r.stdout.trim().split("\n").pop() ?? "");
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) && SCAN_STATUSES.includes(parsed.status) ? parsed : { status: "scan_failed" };
  } catch {
    return { status: "scan_failed" };
  } finally {
    sweepUid(SCAN_UID);
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

// Children first, the top last (see chownTree in checks.mjs): while the top is root-owned nobody of that uid can swap a directory for a link.
function chownTree(dir) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) chownTree(p);
    else fs.lchownSync(p, UNPRIVILEGED, UNPRIVILEGED);
  }
  fs.lchownSync(dir, UNPRIVILEGED, UNPRIVILEGED);
}

// Kills every remaining process of `uid` (setsid escapees included). Needs root and /proc. Returns false when a process of the uid
// was still found after the last round (or the sweep could not run as root), true when the uid is clear.
function procStatus(pid) {
  return parseProcStatus(fs.readFileSync(`/proc/${pid}/status`, "utf8"));
}

// Pure parser of /proc/<pid>/status (exported for tests): uids = real/effective/saved/fs, state = first letter of State.
export function parseProcStatus(text) {
  const field = (k) => (text.split("\n").find((l) => l.startsWith(k + ":")) ?? "").slice(k.length + 1).trim();
  return { uids: field("Uid").split(/\s+/).filter(Boolean).map(Number), state: field("State").charAt(0) };
}

export function sweepUid(uid) {
  if (!isRoot || !fs.existsSync("/proc")) return !isRoot; // non-root dev: nothing to sweep
  for (let round = 0; round < 10; round++) {
    if (round > 0) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 25); // a SIGKILLed tree needs a moment to be torn down by the kernel
    let found = false;
    for (const name of fs.readdirSync("/proc")) {
      if (!/^\d+$/.test(name)) continue;
      try {
        // /proc/<pid>/status, not the /proc/<pid> owner (a non-dumpable process shows as root there) and not a regex over
        // /proc/<pid>/stat (comm may contain ") Z "). Any of real/effective/saved/fs uid matching counts.
        if (!procStatus(name).uids.includes(uid)) continue;
        process.kill(Number(name), "SIGKILL");
        // A killed child we have not reaped yet (this sweep is synchronous) is a zombie: dead, not a survivor.
        if (procStatus(name).state !== "Z") found = true;
      } catch {}
    }
    if (!found) return true;
  }
  return false;
}

// Kills the runner's process group, then sweeps every remaining uid-1000 process.
function killUntrusted(pid) {
  try {
    process.kill(-pid, "SIGKILL");
  } catch {
    try {
      process.kill(pid, "SIGKILL");
    } catch {}
  }
  sweepUid(UNPRIVILEGED);
}

// Resolves to the runner's single stdout line, or null on any deviation (signal, non-zero exit, timeout, spawn
// error, oversize, not exactly one non-empty line). The result is read on stdout `close` so nothing a pipe holder
// wrote can be missed; on `exit` the untrusted uid is swept (which closes any inherited pipe), with a short fallback
// so an escapee we cannot kill (no root) cannot hang the run.
// netns=true (root only, --netns): the runner starts as uid 1000 in its own user + network namespace (`unshare -Urn`; the host
// requests a seccomp/apparmor-unconfined sandbox at creation so that is allowed), so the in-sandbox execd on 127.0.0.1 is
// unreachable. netns-exec.sh brings lo up and drops all capabilities; if that fails the runner never runs and every check is
// unavailable (fail closed).
export function runUntrusted(outDir, execPath = process.execPath, netns = false, defer = false) {
  return new Promise((resolve) => {
    const useNetns = netns && isRoot;
    const drop = isRoot && !useNetns ? { uid: UNPRIVILEGED, gid: UNPRIVILEGED } : {};
    // Node 22 cannot resolve a main script inside the user namespace (MODULE_NOT_FOUND), but import() of the same file works.
    const argv = useNetns ? ["--disable-sigusr1", "-e", `import(${JSON.stringify(pathToFileURL(RUNNER_PATH).href)})`] : ["--disable-sigusr1", RUNNER_PATH];
    const [cmd, args] = useNetns ? [netnsPrefix(UNPRIVILEGED)[0], [...netnsPrefix(UNPRIVILEGED).slice(1), execPath, ...argv]] : [execPath, argv];
    const child = spawn(cmd, args, {
      ...drop,
      detached: true,
      stdio: ["ignore", "pipe", "ignore"],
      cwd: outDir,
      env: { PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, HOME: "/tmp", CHECK_DIR, CHECKS_PATH: path.join(CHECKER_DIR, "checks.mjs"), PLAYWRIGHT_BROWSERS_PATH: path.join(CHECKER_DIR, "browsers"), ...(defer ? { ACHL_DEFER_CODE_TESTS: "1" } : {}) },
    });
    const chunks = [];
    let size = 0;
    let bad = false;
    let exit = null;
    let settled = false;
    const timers = [];
    const finish = (value) => {
      if (settled) return;
      settled = true;
      timers.forEach(clearTimeout);
      child.stdout.destroy();
      resolve(value);
    };
    timers.push(setTimeout(() => {
      bad = true;
      killUntrusted(child.pid);
    }, RUNNER_TIMEOUT_MS));
    child.stdout.on("data", (c) => {
      size += c.length;
      if (size > RUNNER_MAX_STDOUT) bad = true;
      else chunks.push(c);
    });
    child.once("error", () => {
      if (child.pid) killUntrusted(child.pid);
      finish(null);
    });
    child.once("exit", (code, signal) => {
      exit = { code, signal };
      killUntrusted(child.pid);
      timers.push(setTimeout(() => finish(null), 2000));
    });
    child.once("close", (code, signal) => {
      const e = exit ?? { code, signal };
      const lines = Buffer.concat(chunks).toString("utf8").split("\n").filter((l) => l.trim() !== "");
      finish(!bad && e.code === 0 && e.signal === null && lines.length === 1 ? lines[0] : null);
    });
  });
}

function validRunnerResult(line) {
  try {
    const o = JSON.parse(line);
    if (!o || !Array.isArray(o.results) || !Array.isArray(o.limitations)) return null;
    const results = o.results.map((r) => {
      if (!r || typeof r.checkId !== "string" || !VERDICTS.includes(r.verdict) || (r.errorCode !== null && typeof r.errorCode !== "string")) throw new Error("bad result");
      return { checkId: r.checkId, verdict: r.verdict, errorCode: r.errorCode };
    });
    return { results, limitations: o.limitations.filter((l) => typeof l === "string") };
  } catch {
    return null;
  }
}

// Fills the deferred code.tests / code.tests_workspace results of `ok` (see header). null = results do not line up: all unavailable.
// A duplicate id is a fail here (not the runner's word: the runner is uid 1000). unavailable is only for faults of the checker itself
// BEFORE any agent code ran (staging/extract, a uid that cannot be cleared up front); once a code check ran, an error is a fail.
export async function runCodePhase(ok, input, netns, checksDir = CHECKER_DIR, checkDir = CHECK_DIR, timeoutMs = CODE_PHASE_TIMEOUT_MS) {
  const required = input.requiredChecks;
  if (ok.results.length !== required.length || ok.results.some((r, i) => r.checkId !== required[i])) return null;
  const checks = await import(pathToFileURL(path.join(checksDir, "checks.mjs")).href);
  if (typeof checks.runCodeCheck !== "function") return ok; // fake checkers in tests
  const deadline = Date.now() + timeoutMs; // covers the extract too
  const set = (i, verdict, errorCode = null) => { ok.results[i] = { checkId: required[i], verdict, errorCode }; };
  const isCode = (i) => checks.CODE_CHECK_IDS.has(required[i]);
  const dir = path.join(checkDir, "code");
  try {
    for (let i = 0; i < required.length; i++) if (isCode(i) && required.indexOf(required[i]) !== i) set(i, "fail", "DUPLICATE_CHECK_ID");
    const iso = codeIsolation(netns);
    if (isRoot && !iso.afterRun()) throw new Error("test/code uid not clear before the code phase"); // checker fault: nothing of the agent runs here
    fs.rmSync(dir, { recursive: true, force: true });
    fs.mkdirSync(dir, { mode: 0o700 });
    extractTar(path.join(checkDir, "snapshot.tar"), dir); // pristine: /check/out was writable by uid 1000
    let poisoned = false;
    let ranAny = false; // agent code has run: from here on a missing budget is the agent's doing, never "unavailable"
    const codeIdx = required.map((_, i) => i).filter((i) => isCode(i) && required.indexOf(required[i]) === i);
    // Each code check gets a fixed slice (4 s headroom each for the exit wait, sweeps and rmSync), so one check cannot eat another's time.
    const slice = Math.floor((deadline - Date.now() - 4000 * codeIdx.length) / Math.max(1, codeIdx.length));
    for (const i of codeIdx) {
      const remaining = Math.min(slice, deadline - Date.now() - 4000);
      if (poisoned) { set(i, "fail", "CODE_REGRESSION"); continue; }
      if (remaining <= 0) { set(i, ranAny ? "fail" : "unavailable", ranAny ? "CODE_REGRESSION" : null); continue; }
      let v;
      try {
        ranAny = true;
        v = await checks.runCodeCheck(required[i], input.template ?? {}, dir, { ...iso, timeoutMs: remaining });
      } catch {
        v = { verdict: "unavailable", errorCode: null }; // runCodeCheck throws only before the code host spawned (its own staging)
      }
      if (v?.verdict === "fail" && v.errorCode === "CODE_REGRESSION" && /survived|aborted/.test(String(v.detail))) poisoned = true;
      set(i, VERDICTS.includes(v?.verdict) ? v.verdict : "unavailable", typeof v?.errorCode === "string" ? v.errorCode : null);
    }
  } catch {
    required.forEach((id, i) => { if (isCode(i) && required.indexOf(id) === i) set(i, "unavailable"); });
  } finally {
    try {
      fs.rmSync(dir, { recursive: true, force: true });
    } catch {}
  }
  return ok;
}

async function main() {
  assertNodeMajor();
  const input = JSON.parse(fs.readFileSync(path.join(CHECK_DIR, "input.json"), "utf8"));
  if (!Array.isArray(input.requiredChecks) || !input.requiredChecks.every((c) => typeof c === "string")) {
    throw new Error("input.requiredChecks must be a string array");
  }
  const outDir = path.join(CHECK_DIR, "out");
  fs.rmSync(outDir, { recursive: true, force: true });
  fs.mkdirSync(outDir);
  extractTar(path.join(CHECK_DIR, "snapshot.tar"), outDir);

  // Scan before any untrusted code runs; it never affects the verdict.
  const netns = process.argv.includes("--netns");
  const scan = runScan(outDir, netns);
  if (isRoot) chownTree(outDir);

  // checks.mjs imports checks-web.mjs from the same directory: the digest covers both files.
  const webPath = path.join(CHECKER_DIR, "checks-web.mjs");
  const checksBytes = Buffer.concat([fs.readFileSync(path.join(CHECKER_DIR, "checks.mjs")), ...(fs.existsSync(webPath) ? [fs.readFileSync(webPath)] : [])]);
  const defer = isRoot; // only root can give the code host its own uid
  const line = await runUntrusted(outDir, process.execPath, netns, defer);
  let ok = line === null ? null : validRunnerResult(line);
  if (ok && defer) ok = await runCodePhase(ok, input, netns);
  else if (ok && process.env.ACHL_ALLOW_SAME_UID !== "1") {
    // Not root: the runner ran the code checks with the test and code hosts in ONE uid, which is forgeable. Fail closed (dev: ACHL_ALLOW_SAME_UID=1).
    const ids = (await import(pathToFileURL(path.join(CHECKER_DIR, "checks.mjs")).href)).CODE_CHECK_IDS;
    if (ids) {
      ok.results = ok.results.map((r) => (ids.has(r.checkId) ? { checkId: r.checkId, verdict: "unavailable", errorCode: null } : r));
      ok.limitations.push("code-tests-need-root");
    }
  }
  const { results, limitations } = ok ?? {
    results: input.requiredChecks.map((checkId) => ({ checkId, verdict: "unavailable", errorCode: null })),
    limitations: ["checks runner did not produce a trusted result"],
  };
  // The engine that decides web.load (playwright-core + Chromium revision, recorded in VERSION at image build) is part of the provenance.
  const versionPath = path.join(CHECKER_DIR, "VERSION");
  const checksVersion = crypto.createHash("sha256").update(checksBytes).update(fs.existsSync(versionPath) ? fs.readFileSync(versionPath) : "").digest("hex");
  process.stdout.write(`${JSON.stringify({ schema: 1, checksVersion, results, limitations, scan })}\n`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    process.stderr.write(`run-checks failed: ${err.message}\n`);
    process.exit(1);
  });
}
