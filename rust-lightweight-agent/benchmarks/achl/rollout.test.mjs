import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { parseJsonlReplies, requireAbsoluteDriverPath, runDriver } from "./contract-driver-lib.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROLLOUT_DOC = JSON.parse(fs.readFileSync(path.join(HERE, "rollout-cases.json"), "utf8"));

function validateRolloutOutput(rawStdout, doc) {
  const replies = parseJsonlReplies(rawStdout, doc.cases, doc.expectedDriverRevision);
  const expMap = new Map(doc.cases.map((c) => [c.caseId, c]));

  for (const reply of replies) {
    const def = expMap.get(reply.caseId);
    for (const [k, v] of Object.entries(def.expected)) {
      assert.deepEqual(
        reply[k],
        v,
        `mismatch on ${reply.caseId}.${k}: got=${JSON.stringify(reply[k])} expected=${JSON.stringify(v)}`,
      );
    }
    if (reply.caseId === "ro-race-double-promotion" && reply.acceptedPromotions !== 1) {
      throw new Error("double promotion must be impossible");
    }
    if (reply.caseId === "ro-exact-denominator-90-100" && reply.observedRate !== "90/100") {
      throw new Error(`wrong denominator: ${reply.observedRate}`);
    }
    if (
      reply.caseId === "ro-emergency-rollback-no-queue-no-cache" &&
      (reply.queueRequiredForRollback || reply.cacheRequiredForRollback)
    ) {
      throw new Error("emergency rollback must work with queue and cache unavailable");
    }
  }
  return replies;
}

test("double promotion and wrong denominator (90/93) are rejected", () => {
  const raceDoc = {
    expectedDriverRevision: "mock-driver-v1",
    cases: [
      {
        caseId: "ro-race-double-promotion",
        expected: { disposition: "one_won_one_conflict", acceptedPromotions: 1, conflict: true },
      },
    ],
  };
  const doublePromo = JSON.stringify({
    schema: 1,
    caseId: "ro-race-double-promotion",
    driverRevision: "mock-driver-v1",
    reasonCodes: ["BOTH_WON"],
    disposition: "one_won_one_conflict",
    acceptedPromotions: 2,
    conflict: true,
  });
  assert.throws(() => validateRolloutOutput(doublePromo, raceDoc), /mismatch/);

  const denomDoc = {
    expectedDriverRevision: "mock-driver-v1",
    cases: [
      {
        caseId: "ro-exact-denominator-90-100",
        expected: { disposition: "frozen", verifiedCount: 90, assignedCount: 100, observedRate: "90/100", expansionFrozen: true },
      },
    ],
  };
  const wrongDenom = JSON.stringify({
    schema: 1,
    caseId: "ro-exact-denominator-90-100",
    driverRevision: "mock-driver-v1",
    reasonCodes: ["EXCLUDED_CANCELLED"],
    disposition: "frozen",
    verifiedCount: 90,
    assignedCount: 93,
    observedRate: "90/93",
    expansionFrozen: true,
  });
  assert.throws(() => validateRolloutOutput(wrongDenom, denomDoc), /mismatch/);
});

test("ACHL_CONTRACT_DRIVER satisfies all 11 canary, audit, and rollback cases", async () => {
  const driverPath = requireAbsoluteDriverPath();
  const requests = ROLLOUT_DOC.cases.map((c) => ({
    schema: 1,
    caseId: c.caseId,
    operation: "rollout_case",
    input: c.input,
  }));
  const raw = await runDriver(driverPath, requests);
  const replies = validateRolloutOutput(raw, ROLLOUT_DOC);
  assert.equal(replies.length, 11);
});
