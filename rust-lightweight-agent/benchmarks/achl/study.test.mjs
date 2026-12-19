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
const STUDY_DOC = JSON.parse(fs.readFileSync(path.join(HERE, "study-cases.json"), "utf8"));

function validateStudyOutput(rawStdout, doc, expectedRevision = doc.expectedDriverRevision) {
  const replies = parseJsonlReplies(rawStdout, doc.cases, expectedRevision);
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
    // Cross-field invariants.
    if (reply.studyAdmitted === false) {
      assert.equal(reply.paidWorkPerformed, false, `unadmitted study must not run paid work: ${reply.caseId}`);
      assert.equal(reply.studyKey, null, `unadmitted study must have null studyKey: ${reply.caseId}`);
    } else if (reply.studyAdmitted === true) {
      const parts = String(reply.studyKey ?? "").split(":");
      assert.equal(parts.length, 6, `studyKey must encode tenant:cell:parent:code:window:fixtureRev, got ${reply.studyKey}`);
    }
    if (reply.caseId === "st-cheapest-arm-and-derived-counterexample") {
      assert.deepEqual(reply.armOrder, ["visible_vs_deferred", "single_workflow", "repair_arm", "recursive_k1"]);
    }
    if (reply.caseId === "st-invalid-edit-retry-once-and-k2-budget") {
      assert.deepEqual(reply.chargesIncluded, ["editor", "judge", "teacher"]);
    }
    if (reply.caseId === "st-retention-and-erasure") {
      assert.deepEqual(reply.retentionDays, { raw: 7, aggregate: 30, decisionAudit: 90 });
    }
  }
  return replies;
}

test("pooled cross-tenant trigger, blind derived-total pass, and unpaid-work invariant violations are rejected", () => {
  const poolMini = {
    expectedDriverRevision: "mock-driver-v1",
    cases: [{ caseId: "st-split-two-tenants", expected: { disposition: "no_study", studyAdmitted: false, paidWorkPerformed: false, studyKey: null } }],
  };
  assert.throws(
    () =>
      validateStudyOutput(
        JSON.stringify({
          schema: 1,
          caseId: "st-split-two-tenants",
          driverRevision: "mock-driver-v1",
          reasonCodes: ["POOLED"],
          disposition: "study_admitted",
          studyAdmitted: true,
          paidWorkPerformed: false,
          studyKey: "pooled:c:p:x:w:f",
        }),
        poolMini,
      ),
    /mismatch/,
  );

  const blindMini = {
    expectedDriverRevision: "mock-driver-v1",
    cases: [{ caseId: "st-ce", expected: { disposition: "study_admitted", studyAdmitted: true, blindSumPassedCounterexample: false } }],
  };
  assert.throws(
    () =>
      validateStudyOutput(
        JSON.stringify({
          schema: 1,
          caseId: "st-ce",
          driverRevision: "mock-driver-v1",
          reasonCodes: ["BLIND_SUM"],
          disposition: "study_admitted",
          studyAdmitted: true,
          paidWorkPerformed: true,
          studyKey: "t1:c:p:x:w:f",
          blindSumPassedCounterexample: true,
        }),
        blindMini,
      ),
    /mismatch/,
  );

  assert.throws(
    () =>
      validateStudyOutput(
        JSON.stringify({
          schema: 1,
          caseId: "st-split-two-tenants",
          driverRevision: "mock-driver-v1",
          reasonCodes: ["BAD_INV"],
          disposition: "no_study",
          studyAdmitted: false,
          paidWorkPerformed: false,
          studyKey: "should-be-null",
        }),
        poolMini,
      ),
    /mismatch/,
  );
});

test("ACHL_CONTRACT_DRIVER satisfies all 16 raw-input study and budget cases", async () => {
  const driverPath = requireAbsoluteDriverPath();
  const expectedRev = resolveExpectedDriverRevision(STUDY_DOC.expectedDriverRevision);
  const requests = STUDY_DOC.cases.map((c) => ({
    schema: 1,
    caseId: c.caseId,
    operation: "study_case",
    input: c.input,
  }));
  const raw = await runDriver(driverPath, requests);
  const replies = validateStudyOutput(raw, STUDY_DOC, expectedRev);
  assert.equal(replies.length, 16);
});
