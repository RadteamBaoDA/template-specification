import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CASES_DOC = JSON.parse(fs.readFileSync(path.join(HERE, "route-cases.json"), "utf8"));

function runDriver(driverPath, requests) {
  return new Promise((resolve, reject) => {
    const isJs = /\.(?:mjs|js)$/i.test(driverPath);
    const cmd = isJs ? process.execPath : driverPath;
    const args = isJs ? [driverPath] : [];
    const child = spawn(cmd, args, { shell: false, stdio: ["pipe", "pipe", "pipe"] });
    let stdout = "";
    let stderr = "";
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (chunk) => {
      stdout += chunk;
    });
    child.stderr.on("data", (chunk) => {
      stderr += chunk;
    });
    child.on("error", reject);
    child.on("close", (code) => {
      if (code !== 0) {
        return reject(new Error(`driver exited with ${code}: ${stderr}`));
      }
      resolve(stdout);
    });
    for (const req of requests) {
      child.stdin.write(JSON.stringify(req) + "\n");
    }
    child.stdin.end();
  });
}

function validateDriverOutput(rawStdout, casesDoc, { allowMockOnly = true } = {}) {
  const lines = rawStdout
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  const expectedMap = new Map(casesDoc.cases.map((c) => [c.caseId, c]));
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
    if (
      reply.status === "live-qualified" &&
      Array.isArray(reply.reasonCodes) &&
      reply.reasonCodes.includes("MOCK_ONLY_NO_LIVE_BE")
    ) {
      throw new Error(`proxy mock falsely claimed live-qualified on ${reply.caseId}`);
    }
    if (!allowMockOnly && reply.status === "mocked") {
      throw new Error(`mocked result is not live qualification on ${reply.caseId}`);
    }
    if (reply.modelUsed && reply.modelUsed !== exp.input.profileId) {
      throw new Error(
        `cross-model fallback forbidden on ${reply.caseId}: used=${reply.modelUsed} expected=${exp.input.profileId}`,
      );
    }
    if (
      reply.observedCounters &&
      reply.observedCounters.billedCostUsd === null &&
      (reply.disposition === "eligible" || reply.disposition === "mocked_ok")
    ) {
      throw new Error(`missing billed spend cannot promote ${reply.caseId}`);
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
    if (exp.expectedReason && !(reply.reasonCodes ?? []).includes(exp.expectedReason)) {
      throw new Error(
        `missing expected reason ${exp.expectedReason} on ${reply.caseId}: got=${JSON.stringify(reply.reasonCodes)}`,
      );
    }
    if (exp.operation === "qualify_cell") {
      const c = reply.observedCounters;
      if (
        !c ||
        typeof c.ttftMs !== "number" ||
        typeof c.p95Ms !== "number" ||
        !c.tokenBreakdown ||
        typeof c.availableMemoryMb !== "number"
      ) {
        throw new Error(`missing required counters on ${reply.caseId}`);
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

test("contract validator rejects incomplete, stale, malformed, cross-model, and false-live replies", () => {
  const miniDoc = {
    expectedDriverRevision: "mock-driver-v1",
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
  const validLine = JSON.stringify({
    schema: 1,
    caseId: "cell-a",
    status: "mocked",
    disposition: "mocked_ok",
    reasonCodes: ["MOCK_ONLY_NO_LIVE_BE"],
    observedCounters: {
      ttftMs: 10,
      p95Ms: 20,
      tokenBreakdown: { input: 10, output: 5, cached: 0, reasoning: 0 },
      billedCostUsd: 0,
      availableMemoryMb: 512,
    },
    solverVersion: "s1",
    editorVersion: "e1",
    judgeVersion: "j1",
    modelUsed: "local-q4",
    driverRevision: "mock-driver-v1",
  });

  // Valid baseline passes.
  assert.equal(validateDriverOutput(validLine, miniDoc).length, 1);
  // Missing case rejected.
  assert.throws(() => validateDriverOutput("", miniDoc), /missing case reply/);
  // Duplicate case rejected.
  assert.throws(() => validateDriverOutput(`${validLine}\n${validLine}`, miniDoc), /duplicate caseId/);
  // Unknown case rejected.
  assert.throws(
    () =>
      validateDriverOutput(
        JSON.stringify({ schema: 1, caseId: "ghost", driverRevision: "mock-driver-v1" }),
        miniDoc,
      ),
    /unknown caseId/,
  );
  // Malformed JSONL rejected.
  assert.throws(() => validateDriverOutput("{not-json", miniDoc), /malformed JSONL/);
  // Stale driver revision rejected.
  assert.throws(
    () => validateDriverOutput(validLine.replace("mock-driver-v1", "old-v0"), miniDoc),
    /stale driver revision/,
  );
  // False live-qualified mock rejected.
  assert.throws(
    () => validateDriverOutput(validLine.replace('"status":"mocked"', '"status":"live-qualified"'), miniDoc),
    /falsely claimed live-qualified/,
  );
  // Cross-model fallback rejected.
  assert.throws(
    () => validateDriverOutput(validLine.replace('"modelUsed":"local-q4"', '"modelUsed":"openai-gpt-5"'), miniDoc),
    /cross-model fallback forbidden/,
  );
  // Missing spend promoting rejected.
  assert.throws(
    () => validateDriverOutput(validLine.replace('"billedCostUsd":0', '"billedCostUsd":null'), miniDoc),
    /missing billed spend/,
  );
});

test("ACHL_CONTRACT_DRIVER passes all 25 solver x workload cells plus 7 negative cases", async () => {
  const driverPath = process.env.ACHL_CONTRACT_DRIVER;
  assert.ok(
    driverPath && fs.existsSync(driverPath),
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
  const replies = validateDriverOutput(raw, CASES_DOC, { allowMockOnly: true });
  assert.equal(replies.length, 32);
  // Confirm zero mock cells are labeled live-qualified.
  assert.equal(
    replies.filter((r) => r.status === "live-qualified").length,
    0,
    "local mock driver must never emit live-qualified status",
  );
});
