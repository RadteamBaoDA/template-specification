/**
 * Shared strict JSONL contract-driver client library for SPEC-ACHL-001 benchmark tests.
 * No shell execution, scrubbed child env, hard timeout, stdout size cap, and strict
 * schema/caseId/revision verification.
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
  return driverPath;
}

export function runDriver(driverPath, requests, { timeoutMs = 15000, maxBytes = 4 * 1024 * 1024 } = {}) {
  return new Promise((resolve, reject) => {
    const isJs = /\.(?:mjs|js)$/i.test(driverPath);
    const cmd = isJs ? process.execPath : driverPath;
    const args = isJs ? [driverPath] : [];
    const child = spawn(cmd, args, {
      shell: false,
      env: isolatedEnv(),
      stdio: ["pipe", "pipe", "pipe"],
    });
    let stdout = "";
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
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (chunk) => {
      stdout += chunk;
      if (Buffer.byteLength(stdout, "utf8") > maxBytes) {
        child.kill("SIGKILL");
        finish(reject, new Error(`driver stdout exceeded ${maxBytes} bytes`));
      }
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
      finish(resolve, stdout);
    });
    for (const req of requests) {
      child.stdin.write(JSON.stringify(req) + "\n");
    }
    child.stdin.end();
  });
}

export function parseJsonlReplies(rawStdout, expectedCases, expectedDriverRevision) {
  const lines = rawStdout
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  const expectedMap = new Map(expectedCases.map((c) => [c.caseId, c]));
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
    if (expectedDriverRevision && reply.driverRevision !== expectedDriverRevision) {
      throw new Error(`stale driver revision for ${reply.caseId}: ${reply.driverRevision}`);
    }
    if (!Array.isArray(reply.reasonCodes)) {
      throw new Error(`reasonCodes must be an array on ${reply.caseId}`);
    }
    replies.push(reply);
  }

  for (const c of expectedCases) {
    if (!seen.has(c.caseId)) {
      throw new Error(`missing case reply: ${c.caseId}`);
    }
  }
  return replies;
}
