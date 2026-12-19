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

/** Require ALL declared seeds to be finite numbers so partial seed crashes lower coverage. */
function strictSeedMean(vals) {
  if (!Array.isArray(vals) || vals.length === 0) return null;
  let sum = 0;
  for (const v of vals) {
    if (typeof v !== "number" || !Number.isFinite(v)) return null;
    sum += v;
  }
  return sum / vals.length;
}

/**
 * FR-EVL-04 true stratified paired CLUSTER bootstrap:
 * - Averages all declared seeds within task (0.0 is valid; partial null marks task ungraded).
 * - Computes coverage per arm and conservative sensitivity using [scoreMin, scoreMax].
 * - Groups paired tasks by `(domain, groupId)` and resamples GROUPS with replacement
 *   within each registered domain (vanished domains trigger hold!).
 * - Uses 10,000+ replicates with fixed seed at two-sided confidence 1 - 0.05/m.
 */
function evaluatePairedBootstrap({
  tasks,
  registeredDomains,
  seed,
  replicates = 10000,
  comparisonsM = 1,
  minBenefit,
  scoreMin = 0,
  scoreMax = 1,
}) {
  if (!Array.isArray(tasks) || tasks.length === 0) {
    return { decision: "hold", reason: "EMPTY_TASKS" };
  }
  if (
    !Number.isFinite(minBenefit) ||
    !Number.isInteger(comparisonsM) ||
    comparisonsM < 1 ||
    !Number.isInteger(replicates) ||
    replicates < 10000 ||
    !Number.isFinite(seed) ||
    !Number.isFinite(scoreMin) ||
    !Number.isFinite(scoreMax) ||
    scoreMin > scoreMax
  ) {
    return { decision: "hold", reason: "INVALID_PARAMETERS" };
  }
  const assigned = tasks.length;
  let baseGraded = 0;
  let candGraded = 0;
  let sensSum = 0;
  const byDomainGroup = new Map();

  for (const t of tasks) {
    const bMean = strictSeedMean(t.baselineSeeds);
    const cMean = strictSeedMean(t.candidateSeeds);
    if (bMean !== null) baseGraded += 1;
    if (cMean !== null) candGraded += 1;
    sensSum += (cMean ?? scoreMin) - (bMean ?? scoreMax);
    if (bMean !== null && cMean !== null) {
      const dom = byDomainGroup.get(t.domain) ?? new Map();
      const grp = dom.get(t.groupId) ?? [];
      grp.push(cMean - bMean);
      dom.set(t.groupId, grp);
      byDomainGroup.set(t.domain, dom);
    }
  }

  const baseCoverage = baseGraded / assigned;
  const candCoverage = candGraded / assigned;
  const conservativeSensitivity = sensSum / assigned;
  const domains = Array.isArray(registeredDomains) && registeredDomains.length > 0
    ? registeredDomains
    : [...new Set(tasks.map((t) => t.domain))];

  const domainGroups = [];
  for (const d of domains) {
    const dom = byDomainGroup.get(d);
    if (!dom || dom.size < 2) {
      return {
        decision: "hold",
        reason: "INSUFFICIENT_GROUPS",
        missingDomain: d,
        baseCoverage,
        candCoverage,
        conservativeSensitivity,
      };
    }
    domainGroups.push(
      [...dom.values()].map((deltas) => ({
        sum: deltas.reduce((a, b) => a + b, 0),
        count: deltas.length,
      })),
    );
  }

  const rng = mulberry32(seed);
  const bootMeans = new Float64Array(replicates);
  for (let r = 0; r < replicates; r += 1) {
    let totalSum = 0;
    let totalN = 0;
    for (let d = 0; d < domainGroups.length; d += 1) {
      const gs = domainGroups[d];
      const ng = gs.length;
      for (let i = 0; i < ng; i += 1) {
        const pick = gs[(rng() * ng) | 0];
        totalSum += pick.sum;
        totalN += pick.count;
      }
    }
    bootMeans[r] = totalSum / totalN;
  }
  bootMeans.sort();
  const alpha = 0.05 / comparisonsM;
  const ciLower = bootMeans[Math.floor((alpha / 2) * replicates)];
  const ciUpper = bootMeans[Math.min(replicates - 1, Math.floor((1 - alpha / 2) * replicates))];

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

function validateQualificationOutput(rawStdout, doc, expectedRevision = doc.expectedDriverRevision) {
  const replies = parseJsonlReplies(rawStdout, doc.cases, expectedRevision);
  const expMap = new Map(doc.cases.map((c) => [c.caseId, c]));
  const evalIds = new Set();

  for (const reply of replies) {
    const def = expMap.get(reply.caseId);
    assert.ok(typeof reply.evaluationId === "string" && reply.evaluationId.length > 0);
    assert.ok(!evalIds.has(reply.evaluationId), `duplicate evaluationId: ${reply.evaluationId}`);
    evalIds.add(reply.evaluationId);
    assert.ok(typeof reply.policyVersion === "string" && reply.policyVersion.length > 0);
    if (def.input?.policy?.version) {
      assert.equal(reply.policyVersion, def.input.policy.version, `policyVersion mismatch on ${reply.caseId}`);
    }

    // Cross-field invariants preventing contradictory fields on rejected/held/review cases.
    if (reply.decision !== "eligible") {
      assert.equal(reply.allowAutoPackage, false, `non-eligible decision must not auto-package: ${reply.caseId}`);
      assert.equal(
        reply.officialCoverageContributed ?? false,
        false,
        `non-eligible decision must not contribute official coverage: ${reply.caseId}`,
      );
      if (reply.decision === "reject" || reply.decision === "hold") {
        assert.equal(reply.evidenceSource, "none", `rejected/held case must have evidenceSource='none': ${reply.caseId}`);
      }
    }
    if (reply.evidenceSource === "internal_only") {
      assert.equal(reply.officialCoverageContributed ?? false, false, `internal_only cannot contribute official coverage: ${reply.caseId}`);
    }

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

test("naive policy treating missing score as failed, erasing official failure, or leaking auto-package is rejected", () => {
  const mini = {
    expectedDriverRevision: "mock-driver-v1",
    cases: [{ caseId: "q-missing-grade-hold", expected: { decision: "hold" } }],
  };
  assert.throws(
    () =>
      validateQualificationOutput(
        JSON.stringify({
          schema: 1,
          caseId: "q-missing-grade-hold",
          driverRevision: "mock-driver-v1",
          evaluationId: "e1",
          policyVersion: "d5-v1",
          reasonCodes: ["MISSING_AS_FAIL"],
          decision: "reject",
          allowAutoPackage: false,
          evidenceSource: "none",
        }),
        mini,
      ),
    /mismatch/,
  );

  // Contradictory allowAutoPackage=true on held case rejected.
  assert.throws(
    () =>
      validateQualificationOutput(
        JSON.stringify({
          schema: 1,
          caseId: "q-missing-grade-hold",
          driverRevision: "mock-driver-v1",
          evaluationId: "e2",
          policyVersion: "d5-v1",
          reasonCodes: ["BAD_AUTO"],
          decision: "hold",
          allowAutoPackage: true,
          evidenceSource: "none",
        }),
        mini,
      ),
    /auto-package/,
  );
});

test("cluster bootstrap groups by groupId, honors 0.0, Bonferroni m, partial seeds, and vanished domains", () => {
  const ex = QUAL_DOC.bootstrapExample;
  const ok1 = evaluatePairedBootstrap(ex);
  const ok2 = evaluatePairedBootstrap(ex);
  assert.equal(ok1.decision, "eligible");
  assert.equal(ok1.ciLower, ok2.ciLower, "fixed seed must be deterministic");
  assert.ok(ok1.ciLower > ex.minBenefit);
  assert.equal(ok1.baseCoverage, 1);
  assert.equal(ok1.candCoverage, 1);

  // All-zero grade [0.0, 0.0] is valid: coverage MUST stay 1.0 and exact sensitivity matches.
  const allZero = evaluatePairedBootstrap({
    ...ex,
    tasks: [
      { groupId: "z1", domain: "d1", baselineSeeds: [0.0, 0.0], candidateSeeds: [0.0, 0.0] },
      { groupId: "z2", domain: "d1", baselineSeeds: [0.0, 0.0], candidateSeeds: [0.0, 0.0] },
    ],
    registeredDomains: ["d1"],
    minBenefit: -0.1,
  });
  assert.equal(allZero.baseCoverage, 1);
  assert.equal(allZero.candCoverage, 1);
  assert.equal(allZero.conservativeSensitivity, 0);
  assert.equal(allZero.decision, "hold");

  // Partial missing seed [0.8, null] lowers candidate coverage and holds.
  const partialSeed = evaluatePairedBootstrap({
    ...ex,
    tasks: ex.tasks.map((t, i) => (i === 0 ? { ...t, candidateSeeds: [0.8, null] } : t)),
  });
  assert.equal(partialSeed.decision, "hold");
  assert.ok(partialSeed.candCoverage < partialSeed.baseCoverage);

  // Vanished registered domain holds even if remaining domains have >=2 groups.
  const vanished = evaluatePairedBootstrap({
    ...ex,
    tasks: ex.tasks.filter((t) => t.domain !== "office"),
  });
  assert.equal(vanished.decision, "hold");
  assert.equal(vanished.reason, "INSUFFICIENT_GROUPS");
  assert.equal(vanished.missingDomain, "office");

  // Correlated multi-task cluster: group gA has +0.5 x4, group gB has -0.4 x4 -> wide CI holds!
  const correlated = evaluatePairedBootstrap({
    seed: 7,
    replicates: 10000,
    comparisonsM: 1,
    minBenefit: 0.01,
    registeredDomains: ["d1"],
    tasks: [
      { groupId: "gA", domain: "d1", baselineSeeds: [0.2], candidateSeeds: [0.7] },
      { groupId: "gA", domain: "d1", baselineSeeds: [0.2], candidateSeeds: [0.7] },
      { groupId: "gA", domain: "d1", baselineSeeds: [0.2], candidateSeeds: [0.7] },
      { groupId: "gA", domain: "d1", baselineSeeds: [0.2], candidateSeeds: [0.7] },
      { groupId: "gB", domain: "d1", baselineSeeds: [0.6], candidateSeeds: [0.2] },
      { groupId: "gB", domain: "d1", baselineSeeds: [0.6], candidateSeeds: [0.2] },
      { groupId: "gB", domain: "d1", baselineSeeds: [0.6], candidateSeeds: [0.2] },
      { groupId: "gB", domain: "d1", baselineSeeds: [0.6], candidateSeeds: [0.2] },
    ],
  });
  assert.equal(correlated.decision, "hold");
  assert.ok(correlated.ciLower < -0.35, `cluster resampling must capture group variance: ${correlated.ciLower}`);

  // Bonferroni comparisonsM=5 widens CI relative to comparisonsM=1.
  const m1 = evaluatePairedBootstrap({ ...ex, comparisonsM: 1 });
  const m5 = evaluatePairedBootstrap({ ...ex, comparisonsM: 5 });
  assert.ok(m5.ciLower <= m1.ciLower, `expected Bonferroni m=5 ciLower=${m5.ciLower} <= m=1 ciLower=${m1.ciLower}`);
});

test("ACHL_CONTRACT_DRIVER satisfies all 20 raw-input D-5 qualification matrix cases", async () => {
  const driverPath = requireAbsoluteDriverPath();
  const expectedRev = resolveExpectedDriverRevision(QUAL_DOC.expectedDriverRevision);
  const requests = QUAL_DOC.cases.map((c) => ({
    schema: 1,
    caseId: c.caseId,
    operation: "qualification_case",
    input: c.input,
  }));
  const raw = await runDriver(driverPath, requests);
  const replies = validateQualificationOutput(raw, QUAL_DOC, expectedRev);
  assert.equal(replies.length, 20);
});
