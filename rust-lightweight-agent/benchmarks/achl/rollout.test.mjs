import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  parseJsonlReplies,
  requireAbsoluteDriverPath,
  resolveExpectedDriverRevision,
  runDriver,
} from "./contract-driver-lib.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROLLOUT_DOC = JSON.parse(fs.readFileSync(path.join(HERE, "rollout-cases.json"), "utf8"));

function validateRolloutOutput(rawStdout, doc, expectedRevision = doc.expectedDriverRevision) {
  const replies = parseJsonlReplies(rawStdout, doc.cases, expectedRevision);
  const expMap = new Map(doc.cases.map((c) => [c.caseId, c]));

  for (const reply of replies) {
    const def = expMap.get(reply.caseId);
    // Universal cross-field invariants.
    assert.ok((reply.acceptedPromotions ?? 0) <= 1, `double promotion on ${reply.caseId}`);
    if (reply.suspended === true) {
      assert.equal(reply.expansionFrozen, true, `suspended rollout must freeze expansion: ${reply.caseId}`);
    }
    assert.notEqual(reply.rawUserContentExposed, true, `raw user content leaked on ${reply.caseId}`);
    assert.notEqual(reply.claimsLegalValidity, true, `UI-02 must never claim legal validity: ${reply.caseId}`);

    for (const [k, v] of Object.entries(def.expected)) {
      assert.deepEqual(
        reply[k],
        v,
        `mismatch on ${reply.caseId}.${k}: got=${JSON.stringify(reply[k])} expected=${JSON.stringify(v)}`,
      );
    }
  }
  return replies;
}

test("double promotion, wrong denominator (90/93), and unfrozen suspension are rejected", () => {
  const raceDoc = {
    expectedDriverRevision: "mock-driver-v1",
    cases: [{ caseId: "ro-race", expected: { disposition: "one_won_one_conflict", acceptedPromotions: 1, conflict: true } }],
  };
  assert.throws(
    () =>
      validateRolloutOutput(
        JSON.stringify({
          schema: 1,
          caseId: "ro-race",
          driverRevision: "mock-driver-v1",
          reasonCodes: ["BOTH_WON"],
          disposition: "one_won_one_conflict",
          acceptedPromotions: 2,
          conflict: true,
        }),
        raceDoc,
      ),
    /double promotion/,
  );

  const denomDoc = {
    expectedDriverRevision: "mock-driver-v1",
    cases: [{ caseId: "ro-denom", expected: { disposition: "frozen", verifiedCount: 90, assignedCount: 100, observedRate: "90/100", expansionFrozen: true } }],
  };
  assert.throws(
    () =>
      validateRolloutOutput(
        JSON.stringify({
          schema: 1,
          caseId: "ro-denom",
          driverRevision: "mock-driver-v1",
          reasonCodes: ["EXCLUDED_CANCELLED"],
          disposition: "frozen",
          verifiedCount: 90,
          assignedCount: 93,
          observedRate: "90/93",
          expansionFrozen: true,
        }),
        denomDoc,
      ),
    /mismatch/,
  );

  assert.throws(
    () =>
      validateRolloutOutput(
        JSON.stringify({
          schema: 1,
          caseId: "ro-race",
          driverRevision: "mock-driver-v1",
          reasonCodes: ["BAD_SUSPEND"],
          disposition: "one_won_one_conflict",
          acceptedPromotions: 0,
          suspended: true,
          expansionFrozen: false,
          conflict: true,
        }),
        raceDoc,
      ),
    /freeze expansion/,
  );
});

test("ACHL_CONTRACT_DRIVER satisfies all 17 raw-input rollout, UI-01/UI-02, and rollback cases", async () => {
  const driverPath = requireAbsoluteDriverPath();
  const expectedRev = resolveExpectedDriverRevision(ROLLOUT_DOC.expectedDriverRevision);
  const requests = ROLLOUT_DOC.cases.map((c) => ({
    schema: 1,
    caseId: c.caseId,
    operation: "rollout_case",
    input: c.input,
  }));
  const raw = await runDriver(driverPath, requests);
  const replies = validateRolloutOutput(raw, ROLLOUT_DOC, expectedRev);
  assert.equal(replies.length, 17);
});
