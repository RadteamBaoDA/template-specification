// Runs inside the disposable checker sandbox. Reads /check/input.json and /check/snapshot.tar, extracts the
// snapshot with no links, runs the pinned checks and prints ONE JSON line on stdout.
// Env overrides (CHECK_DIR, CHECKER_DIR, CHECKER_SCAN_PY, CHECKER_PYTHON) exist only for local fake-sandbox tests.
import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const CHECK_DIR = process.env.CHECK_DIR || "/check";
const CHECKER_DIR = process.env.CHECKER_DIR || "/opt/checker";
const SCAN_PY = process.env.CHECKER_SCAN_PY || path.join(CHECKER_DIR, "scan.py");
const PYTHON = process.env.CHECKER_PYTHON || path.join(CHECKER_DIR, "venv/bin/python");
const SCAN_TIMEOUT_MS = 60_000;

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

// Scan output is parsed as JSON; spawn error, timeout or non-JSON output all become scan_failed.
function runScan(outDir) {
  if (!fs.existsSync(SCAN_PY)) return null;
  const r = spawnSync(PYTHON, [SCAN_PY, outDir], { encoding: "utf8", timeout: SCAN_TIMEOUT_MS, maxBuffer: 4 * 1024 * 1024 });
  if (r.error || r.status === null) return { status: "scan_failed" };
  try {
    const parsed = JSON.parse(r.stdout.trim().split("\n").pop() ?? "");
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? parsed : { status: "scan_failed" };
  } catch {
    return { status: "scan_failed" };
  }
}

async function main() {
  const input = JSON.parse(fs.readFileSync(path.join(CHECK_DIR, "input.json"), "utf8"));
  if (!Array.isArray(input.requiredChecks) || !input.requiredChecks.every((c) => typeof c === "string")) {
    throw new Error("input.requiredChecks must be a string array");
  }
  const outDir = path.join(CHECK_DIR, "out");
  fs.rmSync(outDir, { recursive: true, force: true });
  fs.mkdirSync(outDir);
  extractTar(path.join(CHECK_DIR, "snapshot.tar"), outDir);

  const checksPath = path.join(CHECKER_DIR, "checks.mjs");
  const checksBytes = fs.readFileSync(checksPath);
  const checks = await import(pathToFileURL(checksPath).href);
  const { results, limitations } = await checks.runPublicChecks({
    template: input.template ?? {},
    snapshotDir: outDir,
    requiredCheckIds: input.requiredChecks,
    env: input.env ?? {},
  });
  const scan = runScan(outDir);
  const checksVersion = crypto.createHash("sha256").update(checksBytes).digest("hex");
  process.stdout.write(`${JSON.stringify({ schema: 1, checksVersion, results, limitations, scan })}\n`);
}

main().catch((err) => {
  process.stderr.write(`run-checks failed: ${err.message}\n`);
  process.exit(1);
});
