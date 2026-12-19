import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CASES_DOC = JSON.parse(fs.readFileSync(path.join(HERE, "route-cases.json"), "utf8"));

function isolatedEnv() {
  const env = {};
  for (const key of ["PATH", "Path", "SYSTEMROOT", "SystemRoot", "TEMP", "TMP", "HOME"]) {
    if (process.env[key] !== undefined) {
      env[key] = process.env[key];
    }
  }
  return env;
}

function runDriver(driverPath, requests, { timeoutMs = 15000, maxBytes = 4 * 1024 * 1024 } = {}) {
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

function isNonNegInt(n) {
  return typeof n === "number" && Number.isInteger(n) && n >= 0;
}

function validateDriverOutput(rawStdout, casesDoc, { allowLive = false } = {}) {
  const lines = rawStdout
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  const expectedMap = new Map(casesDoc.cases.map((c) => [c.caseId, c]));
  const profileMap = new Map((casesDoc.profiles ?? []).map((p) => [p.profileId, p]));
  const seen = new Set();
  const replies = [];

  for (const line of lines) {
    let reply;
    try {
      reply = JSON.parse(line);
    } catch {
      throw new Error(`malformed JSONL reply: ${line}`);
    }
    if (reply.schema !== 1) {
      throw new Error(`unexpected schema ${reply.schema}`);
    }
    if (!expectedMap.has(reply.caseId)) {
      throw new Error(`unknown caseId: ${reply.caseId}`);
    }
    if (seen.has(reply.caseId)) {
      throw new Error(`duplicate caseId: ${reply.caseId}`);
    }
    seen.add(reply.caseId);

    const exp = expectedMap.get(reply.caseId);
    if (reply.driverRevision !== casesDoc.expectedDriverRevision) {
      throw new Error(`stale driver revision for ${reply.caseId}: ${reply.driverRevision}`);
    }
    if (!Array.isArray(reply.reasonCodes)) {
      throw new Error(`reasonCodes must be an array on ${reply.caseId}`);
    }
    const isMockSignal =
      String(reply.driverRevision ?? "").startsWith("mock-") ||
      reply.reasonCodes.some((code) => String(code).startsWith("MOCK_"));
    if (reply.status === "live-qualified" && (!allowLive || isMockSignal)) {
      throw new Error(`proxy mock falsely claimed live-qualified on ${reply.caseId}`);
    }
    if (typeof reply.modelUsed !== "string" || !reply.modelUsed.trim()) {
      throw new Error(`missing modelUsed on ${reply.caseId}`);
    }
    if (reply.modelUsed !== exp.input.profileId) {
      throw new Error(
        `cross-model fallback forbidden on ${reply.caseId}: used=${reply.modelUsed} expected=${exp.input.profileId}`,
      );
    }

    const expectedProfile = profileMap.get(exp.input.profileId);
    if (expectedProfile && reply.solverVersion !== expectedProfile.solverVersion) {
      throw new Error(
        `stale solverVersion on ${reply.caseId}: got=${reply.solverVersion} expected=${expectedProfile.solverVersion}`,
      );
    }
    if (casesDoc.editorVersion && reply.editorVersion !== casesDoc.editorVersion) {
      throw new Error(`stale editorVersion on ${reply.caseId}: got=${reply.editorVersion}`);
    }
    if (casesDoc.judgeVersion && reply.judgeVersion !== casesDoc.judgeVersion) {
      throw new Error(`stale judgeVersion on ${reply.caseId}: got=${reply.judgeVersion}`);
    }

    const isPromotable =
      reply.disposition === "eligible" ||
      reply.disposition === "mocked_ok" ||
      reply.status === "live-qualified";
    if (isPromotable) {
      const c = reply.observedCounters;
      if (
        !c ||
        typeof c !== "object" ||
        typeof c.billedCostUsd !== "number" ||
        !Number.isFinite(c.billedCostUsd) ||
        c.billedCostUsd < 0
      ) {
        throw new Error(`missing or invalid billed spend cannot promote ${reply.caseId}`);
      }
    }

    if (reply.status !== exp.expectedStatus) {
      throw new Error(
        `status mismatch on ${reply.caseId}: got=${reply.status} expected=${exp.expectedStatus}`,
      );
    }
    if (reply.disposition !== exp.expectedDisposition) {
      throw new Error(
        `disposition mismatch on ${reply.caseId}: got=${reply.disposition} expected=${exp.expectedDisposition}`,
      );
    }
    if (exp.expectedReason && !reply.reasonCodes.includes(exp.expectedReason)) {
      throw new Error(
        `missing expected reason ${exp.expectedReason} on ${reply.caseId}: got=${JSON.stringify(reply.reasonCodes)}`,
      );
    }
    if (exp.operation === "qualify_cell") {
      const c = reply.observedCounters;
      if (
        !c ||
        typeof c.ttftMs !== "number" ||
        !Number.isFinite(c.ttftMs) ||
        c.ttftMs < 0 ||
        typeof c.p95Ms !== "number" ||
        !Number.isFinite(c.p95Ms) ||
        c.p95Ms < 0 ||
        typeof c.availableMemoryMb !== "number" ||
        !Number.isFinite(c.availableMemoryMb) ||
        c.availableMemoryMb <= 0
      ) {
        throw new Error(`missing or invalid required counters on ${reply.caseId}`);
      }
      const tb = c.tokenBreakdown;
      if (
        !tb ||
        !isNonNegInt(tb.input) ||
        !isNonNegInt(tb.output) ||
        !isNonNegInt(tb.cached) ||
        !isNonNegInt(tb.reasoning)
      ) {
        throw new Error(`invalid tokenBreakdown values on ${reply.caseId}`);
      }
      if (tb.cached > tb.input || tb.cached + tb.reasoning > tb.input) {
        throw new Error(`overlapping tokenBreakdown exceeds input on ${reply.caseId}`);
      }
      if (!reply.solverVersion || !reply.editorVersion || !reply.judgeVersion) {
        throw new Error(`missing separate solver/editor/judge versions on ${reply.caseId}`);
      }
    }
    replies.push(reply);
  }

  for (const c of casesDoc.cases) {
    if (!seen.has(c.caseId)) {
      throw new Error(`missing case reply: ${c.caseId}`);
    }
  }
  return replies;
}

test("contract validator rejects incomplete, stale, malformed, cross-model, overlap, and false-live replies", () => {
  const miniDoc = {
    expectedDriverRevision: "mock-driver-v1",
    editorVersion: "e1",
    judgeVersion: "j1",
    profiles: [{ profileId: "local-q4", solverVersion: "s1" }],
    cases: [
      {
        caseId: "cell-a",
        operation: "qualify_cell",
        input: { profileId: "local-q4" },
        expectedStatus: "mocked",
        expectedDisposition: "mocked_ok",
      },
    ],
  };
  const validObj = {
    schema: 1,
    caseId: "cell-a",
    status: "mocked",
    disposition: "mocked_ok",
    reasonCodes: ["MOCK_ONLY_NO_LIVE_BE"],
    observedCounters: {
      ttftMs: 10,
      p95Ms: 20,
      tokenBreakdown: { input: 100, output: 5, cached: 10, reasoning: 20 },
      billedCostUsd: 0,
      availableMemoryMb: 512,
    },
    solverVersion: "s1",
    editorVersion: "e1",
    judgeVersion: "j1",
    modelUsed: "local-q4",
    driverRevision: "mock-driver-v1",
  };
  const validLine = JSON.stringify(validObj);

  assert.equal(validateDriverOutput(validLine, miniDoc).length, 1);
  assert.throws(() => validateDriverOutput("", miniDoc), /missing case reply/);
  assert.throws(() => validateDriverOutput(`${validLine}\n${validLine}`, miniDoc), /duplicate caseId/);
  assert.throws(
    () => validateDriverOutput(JSON.stringify({ schema: 1, caseId: "ghost", driverRevision: "mock-driver-v1" }), miniDoc),
    /unknown caseId/,
  );
  assert.throws(() => validateDriverOutput("{not-json", miniDoc), /malformed JSONL/);
  assert.throws(() => validateDriverOutput(JSON.stringify({ ...validObj, driverRevision: "old-v0" }), miniDoc), /stale driver revision/);
  assert.throws(() => validateDriverOutput(JSON.stringify({ ...validObj, solverVersion: "old-s0" }), miniDoc), /stale solverVersion/);
  assert.throws(() => validateDriverOutput(JSON.stringify({ ...validObj, reasonCodes: "MOCK_STR" }), miniDoc), /reasonCodes must be an array/);
  assert.throws(() => validateDriverOutput(JSON.stringify({ ...validObj, status: "live-qualified", reasonCodes: [] }), miniDoc), /falsely claimed live-qualified/);
  assert.throws(() => validateDriverOutput(JSON.stringify({ ...validObj, modelUsed: "" }), miniDoc), /missing modelUsed/);
  assert.throws(() => validateDriverOutput(JSON.stringify({ ...validObj, modelUsed: "openai-gpt-5" }), miniDoc), /cross-model fallback forbidden/);
  assert.throws(() => validateDriverOutput(JSON.stringify({ ...validObj, observedCounters: { ...validObj.observedCounters, billedCostUsd: null } }), miniDoc), /billed spend/);
  assert.throws(() => validateDriverOutput(JSON.stringify({ ...validObj, observedCounters: { ...validObj.observedCounters, billedCostUsd: -1 } }), miniDoc), /billed spend/);
  assert.throws(() => validateDriverOutput(JSON.stringify({ ...validObj, observedCounters: { ...validObj.observedCounters, billedCostUsd: undefined } }), miniDoc), /billed spend/);
  assert.throws(
    () =>
      validateDriverOutput(
        JSON.stringify({
          ...validObj,
          observedCounters: {
            ...validObj.observedCounters,
            tokenBreakdown: { input: 100, output: 5, cached: 60, reasoning: 60 },
          },
        }),
        miniDoc,
      ),
    /overlapping tokenBreakdown/,
  );
});

test("runDriver enforces hard timeout on hanging driver", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "achl-hang-drv-"));
  const drv = path.join(dir, "hang.mjs");
  fs.writeFileSync(drv, "setTimeout(() => {}, 10000);\n", "utf8");
  try {
    await assert.rejects(() => runDriver(drv, [], { timeoutMs: 250 }), /timed out/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("ACHL_CONTRACT_DRIVER passes all 25 solver x workload cells plus 7 negative cases", async () => {
  const driverPath = process.env.ACHL_CONTRACT_DRIVER;
  assert.ok(
    driverPath && path.isAbsolute(driverPath) && fs.existsSync(driverPath),
    "ACHL_CONTRACT_DRIVER must be set to an existing absolute driver path",
  );
  assert.equal(CASES_DOC.profiles.length, 5);
  assert.equal(CASES_DOC.workloads.length, 5);
  assert.equal(CASES_DOC.cases.filter((c) => c.operation === "qualify_cell").length, 25);
  assert.equal(CASES_DOC.cases.filter((c) => c.operation === "negative_route").length, 7);

  const requests = CASES_DOC.cases.map((c) => ({
    schema: 1,
    caseId: c.caseId,
    operation: c.operation,
    input: c.input,
  }));
  const raw = await runDriver(driverPath, requests);
  const replies = validateDriverOutput(raw, CASES_DOC, { allowLive: false });
  assert.equal(replies.length, 32);
  assert.equal(
    replies.filter((r) => r.status === "live-qualified").length,
    0,
    "local mock driver must never emit live-qualified status",
  );
});
