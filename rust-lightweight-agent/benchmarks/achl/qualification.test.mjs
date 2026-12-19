import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { parseJsonlReplies, requireAbsoluteDriverPath, runDriver } from "./contract-driver-lib.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const QUAL_DOC = JSON.parse(fs.readFileSync(path.join(HERE, "qualification-cases.json"), "utf8"));

/** Deterministic mulberry32 PRNG for reproducible cluster bootstrap replicates. */
function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function meanOfValid(vals) {
  const valid = vals.filter((v) => typeof v === "number" && Number.isFinite(v));
  if (valid.length === 0) return null;
  return valid.reduce((a, b) => a + b, 0) / valid.length;
}

/**
 * FR-EVL-04 stratified paired cluster bootstrap:
 * - Averages seeds within task (0.0 is a valid grade).
 * - Computes coverage and worst-case conservative sensitivity (missing candidate=0, missing baseline=1).
 * - Resamples related-task groups stratified by domain with 10,000 replicates at confidence 1 - 0.05/m.
 */
function evaluatePairedBootstrap({ tasks, seed, replicates = 10000, comparisonsM = 1, minBenefit = 0 }) {
  const assigned = tasks.length;
  let baseGraded = 0;
  let candGraded = 0;
  const pairedDeltasByDomain = new Map();
  let sensSum = 0;

  for (const t of tasks) {
    const bMean = meanOfValid(t.baselineSeeds);
    const cMean = meanOfValid(t.candidateSeeds);
    if (bMean !== null) baseGraded += 1;
    if (cMean !== null) candGraded += 1;
    sensSum += (cMean ?? 0.0) - (bMean ?? 1.0);
    if (bMean !== null && cMean !== null) {
      const list = pairedDeltasByDomain.get(t.domain) ?? [];
      list.push(cMean - bMean);
      pairedDeltasByDomain.set(t.domain, list);
    }
  }

  const baseCoverage = baseGraded / assigned;
  const candCoverage = candGraded / assigned;
  const conservativeSensitivity = sensSum / assigned;
  const domainArrays = [...pairedDeltasByDomain.values()];
  const totalPaired = domainArrays.reduce((s, arr) => s + arr.length, 0);
  if (totalPaired === 0 || domainArrays.some((a) => a.length < 2)) {
    return {
      decision: "hold",
      reason: "INSUFFICIENT_GROUPS",
      baseCoverage,
      candCoverage,
      conservativeSensitivity,
    };
  }

  const rng = mulberry32(seed);
  const bootMeans = new Float64Array(replicates);
  for (let r = 0; r < replicates; r += 1) {
    let sum = 0;
    for (let d = 0; d < domainArrays.length; d += 1) {
      const arr = domainArrays[d];
      const n = arr.length;
      for (let i = 0; i < n; i += 1) {
        sum += arr[(rng() * n) | 0];
      }
    }
    bootMeans[r] = sum / totalPaired;
  }
  bootMeans.sort();
  const alpha = 0.05 / comparisonsM;
  const lowerIdx = Math.floor((alpha / 2) * replicates);
  const upperIdx = Math.min(replicates - 1, Math.floor((1 - alpha / 2) * replicates));
  const ciLower = bootMeans[lowerIdx];
  const ciUpper = bootMeans[upperIdx];

  const pass =
    ciLower > minBenefit &&
    candCoverage >= baseCoverage &&
    conservativeSensitivity > 0;
  return {
    decision: pass ? "eligible" : "hold",
    baseCoverage,
    candCoverage,
    conservativeSensitivity,
    ciLower,
    ciUpper,
  };
}

function validateQualificationOutput(rawStdout, doc) {
  const replies = parseJsonlReplies(rawStdout, doc.cases, doc.expectedDriverRevision);
  const expMap = new Map(doc.cases.map((c) => [c.caseId, c]));

  for (const reply of replies) {
    const def = expMap.get(reply.caseId);
    assert.ok(typeof reply.evaluationId === "string" && reply.evaluationId.length > 0);
    assert.ok(typeof reply.policyVersion === "string" && reply.policyVersion.length > 0);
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

test("naive policy treating missing score as failed or erasing official failure is rejected", () => {
  const mini = {
    expectedDriverRevision: "mock-driver-v1",
    cases: [{ caseId: "q-missing-grade-hold", expected: { decision: "hold" } }],
  };
  const naiveMissingAsReject = JSON.stringify({
    schema: 1,
    caseId: "q-missing-grade-hold",
    driverRevision: "mock-driver-v1",
    evaluationId: "e1",
    policyVersion: "d5-policy-v1",
    reasonCodes: ["MISSING_TREATED_AS_FAIL"],
    decision: "reject",
  });
  assert.throws(() => validateQualificationOutput(naiveMissingAsReject, mini), /mismatch/);

  const miniOfficial = {
    expectedDriverRevision: "mock-driver-v1",
    cases: [
      {
        caseId: "q-official-fail-then-outage",
        expected: { decision: "reject", preservedOriginalVerdict: "FAIL" },
      },
    ],
  };
  const erasedOfficial = JSON.stringify({
    schema: 1,
    caseId: "q-official-fail-then-outage",
    driverRevision: "mock-driver-v1",
    evaluationId: "e2",
    policyVersion: "d5-policy-v1",
    reasonCodes: ["OUTAGE_ERASED_FAIL"],
    decision: "eligible",
    preservedOriginalVerdict: "UNKNOWN",
  });
  assert.throws(() => validateQualificationOutput(erasedOfficial, miniOfficial), /mismatch/);
});

test("10,000-replicate stratified paired cluster bootstrap treats 0.0 as valid and holds on missing/small groups", () => {
  const ex = QUAL_DOC.bootstrapExample;
  const ok = evaluatePairedBootstrap(ex);
  assert.equal(ok.decision, "eligible");
  assert.ok(ok.ciLower > ex.minBenefit, `expected ciLower=${ok.ciLower} > ${ex.minBenefit}`);
  assert.ok(ok.conservativeSensitivity > 0);
  assert.equal(ok.baseCoverage, 1);
  assert.equal(ok.candCoverage, 1);

  // Missing candidate grades (high baseline) drag conservative sensitivity negative -> hold.
  const missingCand = ex.tasks.map((t, i) =>
    i === 0 || i === 3 || i === 6 || i === 9
      ? { ...t, baselineSeeds: [0.95, 0.95], candidateSeeds: [null, null] }
      : { ...t, baselineSeeds: [0.5, 0.5], candidateSeeds: [0.6, 0.6] },
  );
  const held = evaluatePairedBootstrap({ ...ex, tasks: missingCand });
  assert.equal(held.decision, "hold");
  assert.ok(held.conservativeSensitivity < 0, `expected < 0, got ${held.conservativeSensitivity}`);

  // Insufficient independent groups -> hold.
  const tiny = evaluatePairedBootstrap({ ...ex, tasks: [ex.tasks[0]] });
  assert.equal(tiny.decision, "hold");
  assert.equal(tiny.reason, "INSUFFICIENT_GROUPS");
});

test("ACHL_CONTRACT_DRIVER satisfies all 15 D-5 qualification matrix cases", async () => {
  const driverPath = requireAbsoluteDriverPath();
  const requests = QUAL_DOC.cases.map((c) => ({
    schema: 1,
    caseId: c.caseId,
    operation: "qualification_case",
    input: c.input,
  }));
  const raw = await runDriver(driverPath, requests);
  const replies = validateQualificationOutput(raw, QUAL_DOC);
  assert.equal(replies.length, 15);
});
