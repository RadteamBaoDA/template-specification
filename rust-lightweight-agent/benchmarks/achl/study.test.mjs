import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { parseJsonlReplies, requireAbsoluteDriverPath, runDriver } from "./contract-driver-lib.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const STUDY_DOC = JSON.parse(fs.readFileSync(path.join(HERE, "study-cases.json"), "utf8"));

function validateStudyOutput(rawStdout, doc) {
  const replies = parseJsonlReplies(rawStdout, doc.cases, doc.expectedDriverRevision);
  const expMap = new Map(doc.cases.map((c) => [c.caseId, c]));

  for (const reply of replies) {
    const def = expMap.get(reply.caseId);
    for (const [k, v] of Object.entries(def.expected)) {
      assert.deepEqual(reply[k], v, `mismatch on ${reply.caseId}.${k}: got=${JSON.stringify(reply[k])} expected=${JSON.stringify(v)}`);
    }
    if (reply.caseId === "st-split-two-tenants" && reply.studyAdmitted) {
      throw new Error("cross-tenant pooling must never admit a study");
    }
    if (reply.caseId === "st-at-threshold-200-10-5pct") {
      assert.ok(typeof reply.studyKey === "string" && reply.studyKey.includes("t1:"));
    }
    if (reply.caseId === "st-cheapest-arm-first-and-counterexample") {
      assert.deepEqual(reply.armOrder, ["visible_vs_deferred", "single_workflow", "repair_arm", "recursive_k1"]);
    }
    if (reply.caseId === "st-invalid-edit-retry-once-and-k2-budget") {
      assert.deepEqual(reply.chargesIncluded, ["editor", "teacher", "judge"]);
    }
    if (reply.caseId === "st-retention-and-erasure") {
      assert.deepEqual(reply.retentionDays, { raw: 7, aggregate: 30, evidence: 90 });
    }
  }
  return replies;
}

test("pooled cross-tenant trigger and blind derived-total pass are rejected", () => {
  const mini = {
    expectedDriverRevision: "mock-driver-v1",
    cases: [
      {
        caseId: "st-split-two-tenants",
        expected: { disposition: "no_study", studyAdmitted: false, paidWorkPerformed: false },
      },
    ],
  };
  const pooledBad = JSON.stringify({
    schema: 1,
    caseId: "st-split-two-tenants",
    driverRevision: "mock-driver-v1",
    reasonCodes: ["POOLED"],
    disposition: "study_admitted",
    studyAdmitted: true,
    paidWorkPerformed: false,
  });
  assert.throws(() => validateStudyOutput(pooledBad, mini), /mismatch/);
});

test("ACHL_CONTRACT_DRIVER satisfies all 12 scoped study and budget cases", async () => {
  const driverPath = requireAbsoluteDriverPath();
  const requests = STUDY_DOC.cases.map((c) => ({
    schema: 1,
    caseId: c.caseId,
    operation: "study_case",
    input: c.input,
  }));
  const raw = await runDriver(driverPath, requests);
  const replies = validateStudyOutput(raw, STUDY_DOC);
  assert.equal(replies.length, 12);
});
