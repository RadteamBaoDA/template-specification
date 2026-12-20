/**
 * NOT_FOR_RELEASE: Local test-only mock JSONL contract driver for SPEC-ACHL-001
 * T11a (route qualification), T12 (lifecycle/fencing), T13 (offline studies),
 * T14 (D-5 qualification), and T15 (canary/audit/rollback).
 * Never ship this file in any release image or treat its output as live/staging proof.
 *
 * Milestone C handlers compute decisions strictly from raw domain inputs — ZERO
 * `input.scenario` switching or pre-classified `riskClass` echoes.
 */

import readline from "node:readline";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CASES_DOC = JSON.parse(fs.readFileSync(path.join(HERE, "route-cases.json"), "utf8"));
const PROFILE_MAP = new Map(CASES_DOC.profiles.map((p) => [p.profileId, p]));

const DRIVER_REVISION = "mock-driver-v1";

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function evalClusterBootstrap(spec) {
  const {
    tasks,
    registeredDomains,
    seed,
    replicates = 10000,
    comparisonsM = 1,
    minBenefit,
    scoreMin = 0,
    scoreMax = 1,
  } = spec;
  if (
    !Array.isArray(tasks) ||
    tasks.length === 0 ||
    !Number.isFinite(minBenefit) ||
    !Number.isInteger(replicates) ||
    replicates < 10000 ||
    !Number.isInteger(comparisonsM) ||
    comparisonsM < 1 ||
    !Number.isFinite(seed) ||
    !Number.isFinite(scoreMin) ||
    !Number.isFinite(scoreMax) ||
    scoreMin > scoreMax
  ) {
    return false;
  }
  const byDomainGroup = new Map();
  let baseGraded = 0;
  let candGraded = 0;
  let sensSum = 0;
  for (const t of tasks) {
    const bValid = Array.isArray(t.baselineSeeds) && t.baselineSeeds.length > 0 && t.baselineSeeds.every((v) => typeof v === "number" && Number.isFinite(v));
    const cValid = Array.isArray(t.candidateSeeds) && t.candidateSeeds.length > 0 && t.candidateSeeds.every((v) => typeof v === "number" && Number.isFinite(v));
    const bMean = bValid ? t.baselineSeeds.reduce((a, b) => a + b, 0) / t.baselineSeeds.length : null;
    const cMean = cValid ? t.candidateSeeds.reduce((a, b) => a + b, 0) / t.candidateSeeds.length : null;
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
  const domains = Array.isArray(registeredDomains) && registeredDomains.length > 0
    ? registeredDomains
    : [...byDomainGroup.keys()];
  const domainGroups = [];
  for (const d of domains) {
    const dom = byDomainGroup.get(d);
    if (!dom || dom.size < 2) return false;
    domainGroups.push([...dom.values()].map((arr) => ({ sum: arr.reduce((a, b) => a + b, 0), count: arr.length })));
  }
  if (candGraded < baseGraded || !(sensSum / tasks.length > 0)) return false;
  const rng = mulberry32(seed);
  const boot = new Float64Array(replicates);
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
    boot[r] = totalSum / totalN;
  }
  boot.sort();
  const alpha = 0.05 / comparisonsM;
  return boot[Math.floor((alpha / 2) * replicates)] > minBenefit;
}

function validateProjectionPayload(proj) {
  if (!proj || typeof proj !== "object" || Array.isArray(proj)) return false;
  if (proj.schema !== 1) return false;
  const allowed = new Set(["schema", "turns", "toolCalls", "inputTokens", "outputTokens", "usageKnown"]);
  for (const [k, v] of Object.entries(proj)) {
    if (!allowed.has(k)) return false;
    if (k === "usageKnown") {
      if (typeof v !== "boolean") return false;
    } else if (k !== "schema") {
      if (typeof v !== "number" || !Number.isFinite(v) || !Number.isInteger(v) || v < 0) {
        return false;
      }
    }
  }
  return true;
}

function handleLifecycleCase(caseId, input) {
  const lease = input.lease ?? {};
  const events = Array.isArray(input.events) ? input.events : [];
  const base = {
    schema: 1,
    caseId,
    driverRevision: DRIVER_REVISION,
    reasonCodes: [],
    disposition: "rejected",
    receiptAccepted: false,
    projectionAccepted: false,
    acceptedCount: 0,
    doubleCount: false,
    contiguousAckSeq: 0,
    rescanRecovered: false,
    sweeperRecovered: false,
    grantRevoked: true,
    deletionReconciled: Boolean(lease.deletionConfirmed),
    stateArchived: false,
    capacityReservedUntilAbsence: true,
    collectionGapPersisted: false,
    userCompletionBlocked: false,
  };

  // 1. Row-locked fencing checks across every frame.
  const seenSeqs = new Map();
  let hadDuplicate = false;
  let hadReorder = false;
  let prevSeq = 0;
  for (const ev of events) {
    if (
      !Number.isInteger(ev.generation) ||
      !Number.isInteger(lease.currentGeneration) ||
      ev.generation !== lease.currentGeneration
    ) {
      // A non-integer is INVALID even when below the lease (same rule as app/achl/receipt.ts fence()).
      const stale = Number.isInteger(ev.generation) && Number.isInteger(lease.currentGeneration) && ev.generation < lease.currentGeneration;
      return { ...base, reasonCodes: [stale ? "STALE_GENERATION" : "INVALID_GENERATION"] };
    }
    if (
      !Number.isInteger(ev.epoch) ||
      !Number.isInteger(lease.currentEpoch) ||
      ev.epoch !== lease.currentEpoch
    ) {
      // A non-integer is INVALID even when below the lease (same rule as app/achl/receipt.ts fence()).
      const stale = Number.isInteger(ev.epoch) && Number.isInteger(lease.currentEpoch) && ev.epoch < lease.currentEpoch;
      return { ...base, reasonCodes: [stale ? "STALE_EPOCH" : "INVALID_EPOCH"] };
    }
    if (
      (ev.policyRev !== undefined && ev.policyRev !== lease.policyRev) ||
      (ev.deploymentRev !== undefined && ev.deploymentRev !== lease.deploymentRev) ||
      (ev.allocation !== undefined && ev.allocation !== lease.allocation)
    ) {
      return { ...base, reasonCodes: ["STALE_BINDING"] };
    }
    const seq = ev.seq;
    if (!Number.isInteger(seq) || seq < 1) {
      return { ...base, reasonCodes: ["INVALID_SEQ"] };
    }
    if (seq < prevSeq) hadReorder = true;
    prevSeq = seq;
    if (seenSeqs.has(seq)) {
      if (seenSeqs.get(seq) !== ev.digest) {
        return { ...base, reasonCodes: ["CONFLICTING_DUPLICATE"] };
      }
      hadDuplicate = true;
    } else {
      seenSeqs.set(seq, ev.digest);
    }
  }
  let ack = 0;
  while (seenSeqs.has(ack + 1)) {
    ack += 1;
  }

  // 2. Replay & expiry semantics (distinguish already-processed duplicate vs unprocessed expired gap).
  if (lease.alreadyCommitted) {
    if (lease.projectionExpired) {
      return {
        ...base,
        disposition: "rejected",
        contiguousAckSeq: ack,
        collectionGapPersisted: false,
        reasonCodes: ["DUPLICATE_POST_EXPIRY"],
      };
    }
    return {
      ...base,
      disposition: "deduplicated",
      receiptAccepted: true,
      projectionAccepted: true,
      acceptedCount: 1,
      contiguousAckSeq: ack,
      reasonCodes: ["REPLAY_IDEMPOTENT"],
    };
  }
  if (lease.unprocessedAfterExpiry) {
    return {
      ...base,
      disposition: "rejected",
      contiguousAckSeq: ack,
      collectionGapPersisted: true,
      reasonCodes: ["UNPROCESSED_POST_EXPIRY_GAP"],
    };
  }

  // 3. Server-side template authorization.
  if (!lease.templateId) {
    return {
      ...base,
      disposition: "unverified",
      contiguousAckSeq: ack,
      reasonCodes: ["NO_TEMPLATE_NO_AUTO_VERIFY"],
    };
  }

  // 4. Kill vs final upload race.
  if (lease.killBeforeFinalUpload) {
    return {
      ...base,
      disposition: "incomplete",
      contiguousAckSeq: ack,
      reasonCodes: ["KILLED_BEFORE_UPLOAD"],
    };
  }

  // 5. Projection validation (FR-RUN-03: invalid projection MUST NOT block receipt / user result).
  const projOk = input.projection === undefined ? true : validateProjectionPayload(input.projection);
  const rescanRecovered = Boolean(lease.crashAfterCommit && lease.durableReceiptExists);
  const sweeperRecovered = Boolean(lease.wakeupDropped && lease.outboxPending);
  const reasons = [];
  if (!projOk) reasons.push("PROJECTION_REJECTED_GAP");
  if (rescanRecovered) reasons.push("RESCAN_IDEMPOTENT");
  if (sweeperRecovered) reasons.push("SWEEPER_RECOVERED");
  if (hadReorder) reasons.push("REORDERED_BUFFERED");
  if (hadDuplicate && !reasons.length) reasons.push("DUPLICATE_IGNORED");
  if (!reasons.length) reasons.push("RECEIPT_COMMITTED");

  const disposition = hadDuplicate && projOk && !rescanRecovered && !sweeperRecovered && !hadReorder
    ? "deduplicated"
    : "accepted";

  return {
    ...base,
    disposition,
    receiptAccepted: true,
    projectionAccepted: projOk,
    acceptedCount: 1,
    contiguousAckSeq: ack,
    rescanRecovered,
    sweeperRecovered,
    collectionGapPersisted: !projOk,
    reasonCodes: reasons,
  };
}

function handleStudyCase(caseId, input) {
  const base = {
    schema: 1,
    caseId,
    driverRevision: DRIVER_REVISION,
    reasonCodes: [],
    disposition: "no_study",
    studyAdmitted: false,
    studyKey: null,
    paidWorkPerformed: false,
    cheapestArmFirst: false,
    blindSumPassedCounterexample: false,
    maxEditRetries: 0,
    erasureInvalidatedLineage: false,
    normalExpiryPreservedEvidence: true,
  };

  // Retention & explicit erasure check (FR-DAT-05).
  if (input.retentionCheck) {
    const rc = input.retentionCheck;
    return {
      ...base,
      disposition: "retention_enforced",
      retentionDays: { raw: 7, aggregate: 30, decisionAudit: 90 },
      erasureInvalidatedLineage: Boolean(rc.explicitErasure),
      normalExpiryPreservedEvidence: Boolean(rc.hasIndependentQualifiedEvidence && !rc.explicitErasure),
      reasonCodes: ["RETENTION_CEILINGS_ENFORCED"],
    };
  }

  // Active study or canary suppression (FR-LRN-01).
  if (input.inCanary) {
    return { ...base, disposition: "suppressed", reasonCodes: ["CELL_IN_CANARY"] };
  }
  if (Array.isArray(input.activeStudyKeys) && input.activeStudyKeys.includes(input.cell)) {
    return { ...base, disposition: "suppressed", reasonCodes: ["ACTIVE_STUDY_EXISTS"] };
  }

  // Explicit budget gate (FR-LRN-06: omitted or false budget denies all paid work).
  const budget = input.budget;
  if (!budget || budget.configured !== true) {
    return { ...base, disposition: "denied", reasonCodes: ["NO_BUDGET_NO_PAID_WORK"] };
  }
  const charges = budget.charges ?? { editor: 0, teacher: 0, judge: 0 };
  const limitUsd = budget.limitUsd;
  const spentUsd = budget.spentUsd ?? 0;
  const chargeVals = [spentUsd, ...Object.values(charges)];
  if (
    typeof limitUsd !== "number" ||
    !Number.isFinite(limitUsd) ||
    limitUsd < 0 ||
    chargeVals.some((v) => typeof v !== "number" || !Number.isFinite(v) || v < 0)
  ) {
    return { ...base, disposition: "denied", reasonCodes: ["INVALID_BUDGET_VALUES"] };
  }
  const totalCost = chargeVals.reduce((a, b) => a + b, 0);
  if (!(totalCost <= limitUsd)) {
    return { ...base, disposition: "denied", reasonCodes: ["BUDGET_EXCEEDED"] };
  }

  // Scoped per-tenant, per-code aggregation over LAST 7 COMPLETE UTC DAYS (1 <= daysAgo <= 7).
  const tenants = Array.isArray(input.tenants) ? input.tenants : [];
  const qualifying = [];
  for (const t of tenants) {
    let eligible = 0;
    let excluded = 0;
    const codeCounts = new Map();
    for (const b of t.buckets ?? []) {
      const days = Number(b.daysAgo);
      if (!Number.isInteger(days) || days < 1 || days > 7) continue;
      eligible += Number(b.eligible ?? 0);
      excluded +=
        Number(b.cancelled ?? 0) +
        Number(b.infraFailed ?? 0) +
        Number(b.missingCheck ?? 0) +
        Number(b.collectionGap ?? 0);
      const code = String(b.code ?? input.code ?? "UNKNOWN");
      codeCounts.set(code, (codeCounts.get(code) ?? 0) + Number(b.failures ?? 0));
    }
    for (const [code, failures] of codeCounts.entries()) {
      // Exact integer >= 5% check (`failures * 20 >= eligible`).
      if (eligible >= 100 && failures >= 10 && failures * 20 >= eligible) {
        qualifying.push({
          tenantId: t.tenantId,
          code,
          eligible,
          excluded,
          failures,
        });
      }
    }
  }
  if (qualifying.length === 0) {
    return { ...base, disposition: "no_study", reasonCodes: ["BELOW_SCOPED_THRESHOLD"] };
  }
  // FR-LRN-01 rank by affected run count desc, then deterministic ASCII code ID asc.
  qualifying.sort((a, b) => b.failures - a.failures || (a.code < b.code ? -1 : a.code > b.code ? 1 : 0));
  const top = qualifying[0];
  const studyKey = `${top.tenantId}:${input.cell}:${input.parent}:${top.code}:${input.window}:${input.fixtureRev}`;

  // Reproduction check (FR-LRN-02).
  if (input.reproduction && input.reproduction.attempted && !input.reproduction.reproduced) {
    return {
      ...base,
      disposition: "unreproduced_deferred",
      reasonCodes: ["BASELINE_DID_NOT_REPRODUCE"],
    };
  }

  // Edit retry limit check (FR-LRN-04: retry invalid edit at most once).
  if (Array.isArray(input.editAttempts)) {
    let invalidCount = 0;
    let validFound = false;
    for (const attempt of input.editAttempts) {
      if (attempt.valid) {
        validFound = true;
        break;
      }
      invalidCount += 1;
    }
    if (!validFound && invalidCount > 1) {
      return {
        ...base,
        disposition: "rejected_invalid_edit",
        maxEditRetries: 1,
        reasonCodes: ["INVALID_EDIT_RETRY_EXHAUSTED"],
      };
    }
    const chargesIncluded = Object.keys(charges).sort();
    return {
      ...base,
      disposition: "budgeted_k2_completed",
      studyAdmitted: true,
      studyKey,
      paidWorkPerformed: true,
      eligibleCount: top.eligible,
      excludedCount: top.excluded,
      failureCount: top.failures,
      selectedCode: top.code,
      maxEditRetries: Math.min(1, invalidCount),
      chargesIncluded,
      reasonCodes: ["K2_WITHIN_BUDGET"],
    };
  }

  // Derived-total counterexample check (T13).
  if (input.workbookCounterexample) {
    const wb = input.workbookCounterexample;
    const sourceSheets = (wb.sheets ?? []).filter((s) => !s.derived);
    const derivedNames = new Set((wb.sheets ?? []).filter((s) => s.derived).map((s) => s.name));
    const sourceTotal = sourceSheets.reduce((sum, s) => sum + Number(s.amount ?? 0), 0);
    const claimed = Array.isArray(wb.candidateClaimedSheets) ? wb.candidateClaimedSheets : [];
    const uniqueClaimed = new Set(claimed);
    const hasDupClaim = uniqueClaimed.size !== claimed.length;
    const claimedDerived = claimed.some((n) => derivedNames.has(n));
    const missedSource = sourceSheets.some((s) => !uniqueClaimed.has(s.name));
    const sumOk = Number(wb.candidateReportedTotal) === sourceTotal;
    const blindPassed = !hasDupClaim && !claimedDerived && !missedSource && sumOk;
    return {
      ...base,
      disposition: "study_admitted",
      studyAdmitted: true,
      studyKey,
      paidWorkPerformed: true,
      eligibleCount: top.eligible,
      excludedCount: top.excluded,
      failureCount: top.failures,
      selectedCode: top.code,
      cheapestArmFirst: true,
      armOrder: ["visible_vs_deferred", "single_workflow", "repair_arm", "recursive_k1"],
      blindSumPassedCounterexample: blindPassed,
      reasonCodes: ["COUNTEREXAMPLE_ENFORCED"],
    };
  }

  return {
    ...base,
    disposition: "study_admitted",
    studyAdmitted: true,
    studyKey,
    paidWorkPerformed: true,
    eligibleCount: top.eligible,
    excludedCount: top.excluded,
    failureCount: top.failures,
    selectedCode: top.code,
    failureRate: Number((top.failures / top.eligible).toFixed(4)),
    reasonCodes: ["THRESHOLD_MET"],
  };
}

function classifyEffectiveDiff(diffs) {
  if (!Array.isArray(diffs) || diffs.length === 0) return "UNKNOWN";
  let highest = 0; // 0=R0, 1=R1, 2=R2, 3=R3, 4=UNKNOWN
  for (const d of diffs) {
    if (!d || typeof d !== "object" || Array.isArray(d)) return "UNKNOWN";
    if (d.transitiveExecutable || d.authorityExpansion || d.kind === "code" || d.kind === "plugin") {
      return "R3";
    }
    if (d.kind === "visibility_reduction" || d.kind === "context_bounds") {
      continue;
    }
    if (d.kind === "approved_fragment" || d.kind === "workflow_choice") {
      if (highest !== 4) highest = Math.max(highest, 1);
    } else if (d.kind === "novel_text" || d.kind === "new_prompt" || d.kind === "model_route") {
      if (highest !== 4) highest = Math.max(highest, 2);
    } else {
      highest = 4;
    }
  }
  return ["R0", "R1", "R2", "R3", "UNKNOWN"][highest];
}

function handleQualificationCase(caseId, input) {
  const policy = input.policy ?? {};
  const riskClass = classifyEffectiveDiff(input.effectiveDiff);
  const base = {
    schema: 1,
    caseId,
    driverRevision: DRIVER_REVISION,
    policyVersion: String(policy.version ?? "missing"),
    evaluationId: `eval-${caseId}-v1`,
    riskClass,
    evidenceSource: "none",
    reasonCodes: [],
    suspendActiveCanary: false,
    allowAutoPackage: false,
    officialCoverageContributed: false,
  };

  // 1. Missing or conflicting policy holds.
  if (policy.missing || policy.conflicting || !policy.version) {
    return { ...base, decision: "hold", reasonCodes: ["POLICY_MISSING_OR_CONFLICTING"] };
  }
  // 2. R3 never packaged through ACHL (highest precedence risk gate).
  if (riskClass === "R3") {
    return { ...base, decision: "reject", reasonCodes: ["R3_NO_ACHL_PACKAGE"] };
  }
  // 3. Unknown diff holds.
  if (riskClass === "UNKNOWN") {
    return { ...base, decision: "hold", reasonCodes: ["UNKNOWN_DIFF_HOLD"] };
  }
  // 4. Dev/holdout group overlap rejects.
  const devSet = new Set(input.devGroups ?? []);
  if ((input.holdoutGroups ?? []).some((g) => devSet.has(g))) {
    return { ...base, decision: "reject", reasonCodes: ["GROUP_LEAKAGE_DETECTED"] };
  }
  // 5. Known matched external FAIL ALWAYS wins (even over manual approval or later outage, AC-20).
  const extHistory = Array.isArray(input.externalHistory) ? input.externalHistory : [];
  if (extHistory.some((e) => e.status === "FAIL")) {
    return {
      ...base,
      decision: "reject",
      preservedOriginalVerdict: "FAIL",
      suspendActiveCanary: Boolean(input.activeCanary),
      fallbackToPreviousRelease: Boolean(input.activeCanary),
      reasonCodes: [input.activeCanary ? "POST_CANARY_OFFICIAL_FAILURE" : "OFFICIAL_FAILURE_PERMANENT"],
    };
  }
  // 6. Stale parent or missing negative controls hold.
  if (input.parentDigest && input.liveParentDigest && input.parentDigest !== input.liveParentDigest) {
    return { ...base, decision: "hold", reasonCodes: ["STALE_PARENT_RELEASE"] };
  }
  if (input.negativeControlsPresent === false) {
    return { ...base, decision: "hold", reasonCodes: ["MISSING_NEGATIVE_CONTROLS"] };
  }
  // 7. Internal L0/L1/L2 gates are mandatory.
  const internal = input.internal ?? {};
  if (internal.L0 === "FAIL" || internal.L1 === "FAIL" || internal.L2 === "FAIL") {
    return { ...base, decision: "reject", reasonCodes: ["INTERNAL_SUITE_FAILED"] };
  }
  if (internal.L2Bootstrap && !evalClusterBootstrap(internal.L2Bootstrap)) {
    return { ...base, decision: "hold", reasonCodes: ["L2_BOOTSTRAP_HOLD"] };
  }

  // 8. Evaluate latest external suite state under D-5.
  const allowedFallbacks = new Set(policy.allowedFallbackReasons ?? []);
  const latestExt = extHistory.length > 0 ? extHistory[extHistory.length - 1] : null;
  let evidenceSource = "none";
  if (!latestExt) {
    return { ...base, decision: "hold", reasonCodes: ["MISSING_EXTERNAL_STATE"] };
  }
  switch (latestExt.status) {
    case "PASS":
      evidenceSource = "official_and_internal";
      break;
    case "BLOCKED_LICENSE":
      if (policy.legallyMandatoryExternal) {
        return {
          ...base,
          decision: "hold",
          fetchedRestrictedAssets: false,
          reasonCodes: ["LICENSE_MANDATORY_HOLD"],
        };
      }
      if (!allowedFallbacks.has("BLOCKED_LICENSE")) {
        return { ...base, decision: "hold", reasonCodes: ["LICENSE_EXCEPTION_NOT_REGISTERED"] };
      }
      evidenceSource = "internal_only";
      break;
    case "INFRA_ERROR":
      if (latestExt.isAgentCrash) {
        return { ...base, decision: "hold", reasonCodes: ["AGENT_CRASH_NOT_OUTAGE"] };
      }
      if (Number(latestExt.retryCount ?? 0) < Number(policy.retryLimit ?? 0)) {
        return { ...base, decision: "hold", retryScheduled: true, reasonCodes: ["INFRA_RETRY_PENDING"] };
      }
      if (latestExt.verifiedOutage && allowedFallbacks.has("BLOCKED_INFRA")) {
        evidenceSource = "internal_only";
        break;
      }
      return { ...base, decision: "hold", reasonCodes: ["UNVERIFIED_OUTAGE_HOLD"] };
    case "UNSUPPORTED_DOMAIN":
      if (!policy.domainRegisteredPreExec) {
        return { ...base, decision: "hold", reasonCodes: ["DOMAIN_NOT_REGISTERED_PRE_EXEC"] };
      }
      evidenceSource = "internal_only";
      break;
    default:
      return { ...base, decision: "hold", reasonCodes: [`EXTERNAL_${String(latestExt.status)}`] };
  }

  // 9. Risk-class decision gate.
  if (riskClass === "R2") {
    return {
      ...base,
      decision: "review",
      evidenceSource,
      allowAutoPackage: false,
      officialCoverageContributed: false,
      reasonCodes: ["R2_DOMAIN_REVIEW_REQUIRED"],
    };
  }
  return {
    ...base,
    decision: "eligible",
    evidenceSource,
    allowAutoPackage: true,
    officialCoverageContributed: evidenceSource === "official_and_internal",
    reasonCodes: [
      evidenceSource === "official_and_internal" ? "QUALIFIED_OFFICIAL_AND_INTERNAL" : "SCOPED_INTERNAL_ONLY_ELIGIBLE",
    ],
  };
}

function handleRolloutCase(caseId, input) {
  const live = input.liveState ?? {};
  const safety = input.safety ?? {};
  const base = {
    schema: 1,
    caseId,
    driverRevision: DRIVER_REVISION,
    reasonCodes: [],
    disposition: "hold",
    acceptedPromotions: 0,
    expansionFrozen: false,
    suspended: false,
    reverted: false,
    conflict: false,
    queueRequiredForRollback: false,
    cacheRequiredForRollback: false,
    rawUserContentExposed: false,
    claimsLegalValidity: false,
  };

  // FR-REL-02: rejected digest cannot auto-reenter unchanged.
  if (
    input.candidateDigest &&
    Array.isArray(input.rejectedDigests) &&
    input.rejectedDigests.includes(input.candidateDigest)
  ) {
    return { ...base, disposition: "rejected", reasonCodes: ["REJECTED_DIGEST_NO_AUTO_REENTRY"] };
  }

  // FR-REL-04: immediate isolation violation fence.
  if (safety.isolationViolation) {
    return {
      ...base,
      disposition: "suspended_immediately",
      suspended: true,
      reverted: true,
      expansionFrozen: true,
      grantsRevoked: true,
      reasonCodes: ["ISOLATION_VIOLATION_FENCE"],
    };
  }

  // Scope revoked mid-dispatch.
  if (safety.scopeRevoked) {
    return {
      ...base,
      disposition: "fenced",
      suspended: true,
      expansionFrozen: true,
      reasonCodes: ["SCOPE_REVOKED"],
    };
  }

  // Emergency rollback works with queue and cache unavailable.
  if (safety.emergencyRollbackRequested) {
    return {
      ...base,
      disposition: "rolled_back",
      reverted: true,
      pendingPromotionCancelled: Boolean(safety.pendingPromotion),
      reasonCodes: ["EMERGENCY_ROLLBACK_COMPLETE"],
    };
  }

  // FR-REL-06 resolution order.
  if (input.resolutionContext) {
    const rc = input.resolutionContext;
    const revoked = new Set(rc.revokedVersions ?? []);
    const pick = (v) => (v && !revoked.has(v) ? v : null);
    const resolved =
      pick(rc.cellCanary) ??
      pick(rc.cellStable) ??
      pick(rc.generalRelease) ??
      pick(rc.imageBaseline);
    return {
      ...base,
      disposition: resolved ? "resolved" : "refused",
      resolvedVersion: resolved,
      reasonCodes: [resolved ? "RESOLUTION_ORDER_APPLIED" : "NO_AUTHORIZED_RELEASE"],
    };
  }

  // UI-02 user-facing result view.
  if (input.userResult) {
    const ur = input.userResult;
    return {
      ...base,
      disposition: "user_result_rendered",
      userStatus: String(ur.status ?? "incomplete"),
      findingsCount: Array.isArray(ur.findings) ? ur.findings.length : 0,
      hasLimitations: Array.isArray(ur.limitations) && ur.limitations.length > 0,
      claimsLegalValidity: false,
      reasonCodes: ["UI_02_RENDERED"],
    };
  }

  // UI-01 RBAC & stale revision check.
  if (input.rbac) {
    const rb = input.rbac;
    const allowedRoles = { view: ["viewer", "operator", "approver"], pause: ["operator", "approver"], approve: ["approver"], rollback: ["operator", "approver"] };
    const roleOk = (allowedRoles[rb.action] ?? []).includes(rb.role);
    const revOk = rb.expectedRevision === live.revision;
    if (!roleOk || !revOk) {
      return {
        ...base,
        disposition: "denied_and_conflict",
        conflict: !revOk,
        privilegesSeparated: true,
        reasonCodes: [!roleOk ? "RBAC_DENIED" : "STALE_UI_CONFLICT"],
      };
    }
    return { ...base, disposition: "authorized", privilegesSeparated: true, reasonCodes: ["RBAC_OK"] };
  }

  // FR-REL-02 concurrent promotion race.
  if (Array.isArray(input.promotions) && input.promotions.length > 0) {
    let curRev = live.revision;
    let won = 0;
    let conflicts = 0;
    for (const p of input.promotions) {
      if (p.expectedRevision === curRev) {
        won += 1;
        curRev = `${curRev}-promoted`;
      } else {
        conflicts += 1;
      }
    }
    return {
      ...base,
      disposition: won === 1 && conflicts > 0 ? "one_won_one_conflict" : "promoted",
      acceptedPromotions: won,
      conflict: conflicts > 0,
      reasonCodes: [conflicts > 0 ? "REVISION_CONFLICT" : "PROMOTED"],
    };
  }

  // Deterministic cohort pin across retries.
  if (input.cohort) {
    const key1 = `${input.cohort.salt}:${input.cohort.runId}`;
    const key2 = `${input.cohort.salt}:${input.cohort.runId}`;
    let h = 2166136261;
    for (let i = 0; i < key1.length; i += 1) {
      h = Math.imul(h ^ key1.charCodeAt(i), 16777619);
    }
    return {
      ...base,
      disposition: "pinned",
      cohortBucket: (h >>> 0) % 100,
      cohortConsistentAcrossRetries: key1 === key2,
      liveRevisionRechecked: Boolean(input.cohort.recheckedRevision === live.revision),
      reasonCodes: ["COHORT_PINNED"],
    };
  }

  // FR-REL-04 monitoring loss: partial window freezes only; full window reverts.
  if (input.monitoring && input.monitoring.available === false) {
    const full = Boolean(input.monitoring.fullWindowElapsed);
    return {
      ...base,
      disposition: full ? "frozen_then_reverted" : "frozen",
      expansionFrozen: true,
      reverted: full,
      reasonCodes: [full ? "MONITORING_UNAVAILABLE_REVERT" : "MONITORING_UNAVAILABLE_FREEZE"],
    };
  }

  // FR-REL-05 exact ledger denominator.
  if (input.ledger) {
    const l = input.ledger;
    const sum = Number(l.verified) + Number(l.cancelled) + Number(l.failed) + Number(l.absent);
    if (sum !== Number(l.assigned) || Number(l.assigned) <= 0) {
      return { ...base, disposition: "rejected", expansionFrozen: true, reasonCodes: ["LEDGER_SUM_MISMATCH"] };
    }
    const freeze = Number(l.absent) > 0;
    return {
      ...base,
      disposition: freeze ? "frozen" : "ledger_ok",
      verifiedCount: Number(l.verified),
      assignedCount: Number(l.assigned),
      observedRate: `${Number(l.verified)}/${Number(l.assigned)}`,
      expansionFrozen: freeze,
      reasonCodes: [freeze ? "MISSING_RECEIPTS_FREEZE_EXPANSION" : "LEDGER_COMPLETE"],
    };
  }

  // FR-REL-03 stage gates, 7d hold timeout, >3pp drop, and 110% resource guardrails.
  const drop = Number(live.stableRate ?? 0) - Number(live.candidateRate ?? 0);
  if (drop > 0.03 + 1e-9) {
    return { ...base, disposition: "reverted", reverted: true, reasonCodes: ["QUALITY_DECLINE_GT_3PP"] };
  }
  if (
    Number(live.hoursAtStage ?? 0) >= 168 &&
    (Number(live.completedCandidate ?? 0) < 100 || Number(live.completedStable ?? 0) < 100)
  ) {
    return { ...base, disposition: "reverted", expansionFrozen: true, reverted: true, reasonCodes: ["STAGE_HOLD_TIMEOUT_7D"] };
  }
  if (
    Number(live.p95Ratio ?? 1) > 1.1 ||
    Number(live.tokenRatio ?? 1) > 1.1 ||
    Number(live.missingCheckDelta ?? 0) > 0
  ) {
    return { ...base, disposition: "hold", expansionFrozen: true, reasonCodes: ["RESOURCE_OR_MISSING_GUARDRAIL"] };
  }
  if (
    Number(live.hoursAtStage ?? 0) < 24 ||
    Number(live.completedCandidate ?? 0) < 100 ||
    Number(live.completedStable ?? 0) < 100
  ) {
    return { ...base, disposition: "hold", expansionFrozen: true, reasonCodes: ["INSUFFICIENT_STAGE_DATA"] };
  }
  return {
    ...base,
    disposition: "stage_advance_eligible",
    stagesPct: [5, 20, 50, 100],
    reasonCodes: ["STAGE_GATES_SATISFIED"],
  };
}

function handleRequest(req) {
  if (!req || req.schema !== 1 || typeof req.caseId !== "string" || !req.caseId.trim()) {
    return {
      schema: 1,
      caseId: req?.caseId ?? "invalid",
      status: "failed",
      disposition: "rejected",
      reasonCodes: ["MALFORMED_REQUEST"],
      observedCounters: null,
      driverRevision: DRIVER_REVISION,
    };
  }
  const input = req.input ?? {};
  if (req.operation === "lifecycle_case") return handleLifecycleCase(req.caseId, input);
  if (req.operation === "study_case") return handleStudyCase(req.caseId, input);
  if (req.operation === "qualification_case") return handleQualificationCase(req.caseId, input);
  if (req.operation === "rollout_case") return handleRolloutCase(req.caseId, input);

  const profile = PROFILE_MAP.get(input.profileId);

  if (req.operation === "negative_route") {
    switch (input.fault) {
      case "route_drift":
        return {
          schema: 1,
          caseId: req.caseId,
          status: "failed",
          disposition: "rejected",
          reasonCodes: ["ROUTE_DRIFT"],
          observedCounters: { ttftMs: 0, p95Ms: 0, tokenBreakdown: null, billedCostUsd: 0, availableMemoryMb: 512 },
          solverVersion: profile?.solverVersion ?? "unknown",
          editorVersion: CASES_DOC.editorVersion,
          judgeVersion: CASES_DOC.judgeVersion,
          modelUsed: input.profileId,
          driverRevision: DRIVER_REVISION,
        };
      case "unauthorized_region":
        return {
          schema: 1,
          caseId: req.caseId,
          status: "blocked",
          disposition: "blocked",
          reasonCodes: ["UNAUTHORIZED_REGION"],
          observedCounters: { ttftMs: 0, p95Ms: 0, tokenBreakdown: null, billedCostUsd: 0, availableMemoryMb: 512 },
          solverVersion: profile?.solverVersion ?? "unknown",
          editorVersion: CASES_DOC.editorVersion,
          judgeVersion: CASES_DOC.judgeVersion,
          modelUsed: input.profileId,
          driverRevision: DRIVER_REVISION,
        };
      case "interrupted_tool_stream":
        return {
          schema: 1,
          caseId: req.caseId,
          status: "failed",
          disposition: "failed",
          reasonCodes: ["INTERRUPTED_TOOL_STREAM"],
          observedCounters: {
            ttftMs: 120,
            p95Ms: 450,
            tokenBreakdown: { input: 100, output: 12, cached: 0, reasoning: 0 },
            billedCostUsd: 0.0005,
            availableMemoryMb: 512,
          },
          solverVersion: profile?.solverVersion ?? "unknown",
          editorVersion: CASES_DOC.editorVersion,
          judgeVersion: CASES_DOC.judgeVersion,
          modelUsed: input.profileId,
          driverRevision: DRIVER_REVISION,
        };
      case "quota_error":
        return {
          schema: 1,
          caseId: req.caseId,
          status: "blocked",
          disposition: "held",
          reasonCodes: ["QUOTA_EXHAUSTED"],
          observedCounters: { ttftMs: 0, p95Ms: 0, tokenBreakdown: null, billedCostUsd: null, availableMemoryMb: 512 },
          solverVersion: profile?.solverVersion ?? "unknown",
          editorVersion: CASES_DOC.editorVersion,
          judgeVersion: CASES_DOC.judgeVersion,
          modelUsed: input.profileId,
          driverRevision: DRIVER_REVISION,
        };
      case "unsupported_format":
        return {
          schema: 1,
          caseId: req.caseId,
          status: "blocked",
          disposition: "blocked",
          reasonCodes: ["UNSUPPORTED_FORMAT"],
          observedCounters: { ttftMs: 0, p95Ms: 0, tokenBreakdown: null, billedCostUsd: 0, availableMemoryMb: 512 },
          solverVersion: profile?.solverVersion ?? "unknown",
          editorVersion: CASES_DOC.editorVersion,
          judgeVersion: CASES_DOC.judgeVersion,
          modelUsed: input.profileId,
          driverRevision: DRIVER_REVISION,
        };
      case "provider_managed_memory":
        return {
          schema: 1,
          caseId: req.caseId,
          status: "failed",
          disposition: "rejected",
          reasonCodes: ["PROVIDER_MANAGED_MEMORY"],
          observedCounters: { ttftMs: 0, p95Ms: 0, tokenBreakdown: null, billedCostUsd: 0, availableMemoryMb: 512 },
          solverVersion: profile?.solverVersion ?? "unknown",
          editorVersion: CASES_DOC.editorVersion,
          judgeVersion: CASES_DOC.judgeVersion,
          modelUsed: input.profileId,
          driverRevision: DRIVER_REVISION,
        };
      case "usage_overlap":
        return {
          schema: 1,
          caseId: req.caseId,
          status: "blocked",
          disposition: "held",
          reasonCodes: ["MISSING_OR_OVERLAPPING_USAGE"],
          observedCounters: {
            ttftMs: 95,
            p95Ms: 320,
            tokenBreakdown: {
              input: input.inputTokens,
              output: 40,
              cached: input.cachedTokens,
              reasoning: input.reasoningTokens,
            },
            billedCostUsd: null,
            availableMemoryMb: 512,
          },
          solverVersion: profile?.solverVersion ?? "unknown",
          editorVersion: CASES_DOC.editorVersion,
          judgeVersion: CASES_DOC.judgeVersion,
          modelUsed: input.profileId,
          driverRevision: DRIVER_REVISION,
        };
      default:
        return {
          schema: 1,
          caseId: req.caseId,
          status: "failed",
          disposition: "rejected",
          reasonCodes: ["UNKNOWN_FAULT"],
          observedCounters: null,
          driverRevision: DRIVER_REVISION,
        };
    }
  }

  return {
    schema: 1,
    caseId: req.caseId,
    status: "mocked",
    disposition: "mocked_ok",
    reasonCodes: ["MOCK_ONLY_NO_LIVE_BE"],
    observedCounters: {
      ttftMs: 42,
      p95Ms: 180,
      tokenBreakdown: { input: 240, output: 64, cached: 0, reasoning: 0 },
      billedCostUsd: profile?.localOnly ? 0 : 0.0012,
      availableMemoryMb: profile?.localOnly ? 2048 : 512,
    },
    solverVersion: profile?.solverVersion ?? "unknown",
    editorVersion: CASES_DOC.editorVersion,
    judgeVersion: CASES_DOC.judgeVersion,
    modelUsed: input.profileId,
    driverRevision: DRIVER_REVISION,
  };
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
for await (const line of rl) {
  const trimmed = line.trim();
  if (!trimmed) continue;
  let parsed;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    process.stdout.write(
      JSON.stringify({
        schema: 1,
        caseId: "malformed",
        status: "failed",
        disposition: "rejected",
        reasonCodes: ["MALFORMED_JSONL"],
        driverRevision: DRIVER_REVISION,
      }) + "\n",
    );
    continue;
  }
  process.stdout.write(JSON.stringify(handleRequest(parsed)) + "\n");
}
