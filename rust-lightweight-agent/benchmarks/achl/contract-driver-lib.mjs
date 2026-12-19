/**
 * Shared strict JSONL contract-driver client library for SPEC-ACHL-001 benchmark tests.
 * No shell execution, scrubbed child env, hard timeout, O(n) stdout size cap, and strict
 * schema/caseId/revision/reasonCodes verification.
 */

import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export function isolatedEnv() {
  const env = {};
  for (const key of ["PATH", "Path", "SYSTEMROOT", "SystemRoot", "TEMP", "TMP", "HOME"]) {
    if (process.env[key] !== undefined) {
      env[key] = process.env[key];
    }
  }
  return env;
}

export function requireAbsoluteDriverPath() {
  const driverPath = process.env.ACHL_CONTRACT_DRIVER;
  if (!driverPath || !path.isAbsolute(driverPath) || !fs.existsSync(driverPath)) {
    throw new Error("ACHL_CONTRACT_DRIVER must be set to an existing absolute driver path");
  }
  if (!fs.statSync(driverPath).isFile()) {
    throw new Error("ACHL_CONTRACT_DRIVER must point to a regular file, not a directory");
  }
  return driverPath;
}

export function resolveExpectedDriverRevision(fallbackRevision) {
  const fromEnv = process.env.ACHL_EXPECTED_DRIVER_REVISION?.trim();
  const requireReal = process.env.ACHL_REQUIRE_REAL_DRIVER === "1";
  if (requireReal) {
    if (!fromEnv) {
      throw new Error("ACHL_EXPECTED_DRIVER_REVISION must be set when ACHL_REQUIRE_REAL_DRIVER=1");
    }
    if (fromEnv.toLowerCase().startsWith("mock-")) {
      throw new Error(`mock driver revision ${fromEnv} is forbidden when ACHL_REQUIRE_REAL_DRIVER=1`);
    }
    return fromEnv;
  }
  const rev = fromEnv || String(fallbackRevision ?? "").trim();
  if (!rev) {
    throw new Error("expectedDriverRevision must be a non-empty string");
  }
  return rev;
}

export function runDriver(driverPath, requests, { timeoutMs = 15000, maxBytes = 4 * 1024 * 1024 } = {}) {
  return new Promise((resolve, reject) => {
    const isJs = /\.(?:mjs|js|cjs)$/i.test(driverPath);
    const cmd = isJs ? process.execPath : driverPath;
    const args = isJs ? [driverPath] : [];
    const child = spawn(cmd, args, {
      shell: false,
      env: isolatedEnv(),
      stdio: ["pipe", "pipe", "pipe"],
    });
    const chunks = [];
    let stdoutBytes = 0;
    let stderr = "";
    let settled = false;
    const finish = (fn, val) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      fn(val);
    };
    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      finish(reject, new Error(`driver timed out after ${timeoutMs}ms`));
    }, timeoutMs);

    child.stdin.on("error", () => {});
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (chunk) => {
      const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk, "utf8");
      stdoutBytes += buf.length;
      if (stdoutBytes > maxBytes) {
        child.kill("SIGKILL");
        finish(reject, new Error(`driver stdout exceeded ${maxBytes} bytes`));
        return;
      }
      chunks.push(buf);
    });
    child.stderr.on("data", (chunk) => {
      if (stderr.length < 4096) {
        stderr += chunk;
      }
    });
    child.on("error", (err) => finish(reject, err));
    child.on("close", (code) => {
      if (code !== 0) {
        return finish(reject, new Error(`driver exited with ${code}: ${stderr}`));
      }
      finish(resolve, Buffer.concat(chunks).toString("utf8"));
    });
    for (const req of requests) {
      child.stdin.write(JSON.stringify(req) + "\n");
    }
    child.stdin.end();
  });
}

export function parseJsonlReplies(rawStdout, expectedCases, expectedDriverRevision) {
  if (typeof expectedDriverRevision !== "string" || !expectedDriverRevision.trim()) {
    throw new Error("expectedDriverRevision must be a non-empty string");
  }
  const expectedMap = new Map();
  for (const c of expectedCases) {
    if (typeof c.caseId !== "string" || !c.caseId.trim()) {
      throw new Error("fixture case missing non-empty caseId");
    }
    if (expectedMap.has(c.caseId)) {
      throw new Error(`duplicate caseId in fixture: ${c.caseId}`);
    }
    expectedMap.set(c.caseId, c);
  }

  const lines = rawStdout
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  const seen = new Set();
  const replies = [];

  for (const line of lines) {
    let reply;
    try {
      reply = JSON.parse(line);
    } catch {
      throw new Error(`malformed JSONL reply: ${line}`);
    }
    if (!reply || reply.schema !== 1) {
      throw new Error(`unexpected schema ${reply?.schema}`);
    }
    if (typeof reply.caseId !== "string" || !expectedMap.has(reply.caseId)) {
      throw new Error(`unknown caseId: ${reply.caseId}`);
    }
    if (seen.has(reply.caseId)) {
      throw new Error(`duplicate caseId: ${reply.caseId}`);
    }
    seen.add(reply.caseId);
    if (reply.driverRevision !== expectedDriverRevision) {
      throw new Error(`stale driver revision for ${reply.caseId}: ${reply.driverRevision}`);
    }
    if (
      !Array.isArray(reply.reasonCodes) ||
      reply.reasonCodes.length === 0 ||
      !reply.reasonCodes.every((r) => typeof r === "string" && r.trim().length > 0)
    ) {
      throw new Error(`reasonCodes must be a non-empty array of non-empty strings on ${reply.caseId}`);
    }
    replies.push(reply);
  }

  for (const cid of expectedMap.keys()) {
    if (!seen.has(cid)) {
      throw new Error(`missing case reply: ${cid}`);
    }
  }
  return replies;
}
