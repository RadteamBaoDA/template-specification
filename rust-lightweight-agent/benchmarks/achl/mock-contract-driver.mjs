/**
 * NOT_FOR_RELEASE: Local test-only mock JSONL contract driver for SPEC-ACHL-001
 * T11a (route qualification), T12 (lifecycle/fencing), T13 (offline studies),
 * T14 (D-5 qualification), and T15 (canary/audit/rollback).
 * Never ship this file in any release image or treat its output as live/staging proof.
 */

import readline from "node:readline";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CASES_DOC = JSON.parse(fs.readFileSync(path.join(HERE, "route-cases.json"), "utf8"));
const PROFILE_MAP = new Map(CASES_DOC.profiles.map((p) => [p.profileId, p]));

const DRIVER_REVISION = "mock-driver-v1";

function handleLifecycleCase(caseId, input) {
  const base = {
    schema: 1,
    caseId,
    driverRevision: DRIVER_REVISION,
    reasonCodes: [],
    acceptedCount: 1,
    doubleCount: false,
    contiguousAckSeq: 0,
    rescanRecovered: false,
    sweeperRecovered: false,
    grantRevoked: true,
    deletionReconciled: true,
    stateArchived: false,
    capacityReservedUntilAbsence: true,
    collectionGapPersisted: false,
    userCompletionBlocked: false,
  };
  switch (input.scenario) {
    case "happy_receipt":
      return {
        ...base,
        disposition: "accepted",
        contiguousAckSeq: Number(input.expectedSeq ?? 3),
        reasonCodes: ["RECEIPT_COMMITTED"],
      };
    case "reordered_events": {
      const seqs = [...(input.seqs ?? [])].sort((a, b) => a - b);
      let ack = 0;
      for (const s of seqs) {
        if (s === ack + 1) ack = s;
      }
      return {
        ...base,
        disposition: "accepted",
        contiguousAckSeq: ack,
        reasonCodes: ["REORDERED_BUFFERED"],
      };
    }
    case "duplicate_events":
      return {
        ...base,
        disposition: "deduplicated",
        contiguousAckSeq: Number(input.seqs?.[0] ?? 1),
        reasonCodes: ["DUPLICATE_IGNORED"],
      };
    case "kill_upload_race":
      return {
        ...base,
        disposition: input.finalUploadCommitted ? "accepted" : "incomplete",
        acceptedCount: input.finalUploadCommitted ? 1 : 0,
        contiguousAckSeq: Number(input.seq ?? 2),
        reasonCodes: [input.finalUploadCommitted ? "FINAL_UPLOAD_WON" : "KILLED_BEFORE_UPLOAD"],
      };
    case "crash_after_commit":
      return {
        ...base,
        disposition: "accepted",
        rescanRecovered: true,
        contiguousAckSeq: Number(input.seq ?? 3),
        reasonCodes: ["RESCAN_IDEMPOTENT"],
      };
    case "lost_queue_wakeup":
      return {
        ...base,
        disposition: "accepted",
        sweeperRecovered: true,
        contiguousAckSeq: Number(input.seq ?? 3),
        reasonCodes: ["SWEEPER_RECOVERED"],
      };
    case "stale_generation":
      return {
        ...base,
        disposition: "rejected",
        acceptedCount: 0,
        contiguousAckSeq: 0,
        reasonCodes: ["STALE_GENERATION"],
      };
    case "replay_before_expiry":
      return {
        ...base,
        disposition: "deduplicated",
        contiguousAckSeq: Number(input.seq ?? 2),
        reasonCodes: ["REPLAY_IDEMPOTENT"],
      };
    case "replay_after_expiry":
      return {
        ...base,
        disposition: "rejected",
        acceptedCount: 0,
        collectionGapPersisted: true,
        reasonCodes: ["PROJECTION_EXPIRED"],
      };
    case "no_template":
      return {
        ...base,
        disposition: "unverified",
        acceptedCount: 0,
        reasonCodes: ["NO_TEMPLATE_NO_AUTO_VERIFY"],
      };
    case "rejected_projection_gap":
      return {
        ...base,
        disposition: "rejected",
        acceptedCount: 0,
        collectionGapPersisted: true,
        reasonCodes: ["PROJECTION_REJECTED_GAP"],
      };
    default:
      return {
        ...base,
        disposition: "rejected",
        acceptedCount: 0,
        reasonCodes: ["UNKNOWN_LIFECYCLE_SCENARIO"],
      };
  }
}

function handleStudyCase(caseId, input) {
  const base = {
    schema: 1,
    caseId,
    driverRevision: DRIVER_REVISION,
    reasonCodes: [],
    studyAdmitted: false,
    studyKey: null,
    paidWorkPerformed: false,
    cheapestArmFirst: false,
    blindSumPassedCounterexample: false,
    maxEditRetries: 0,
    erasureInvalidatedLineage: false,
    normalExpiryPreservedEvidence: true,
  };
  if (input.scenario === "retention_erasure") {
    return {
      ...base,
      disposition: "retention_enforced",
      retentionDays: { raw: 7, aggregate: 30, evidence: 90 },
      erasureInvalidatedLineage: Boolean(input.explicitErasure),
      normalExpiryPreservedEvidence: true,
      reasonCodes: ["RETENTION_CEILINGS_ENFORCED"],
    };
  }
  if (input.scenario === "invalid_edit_and_k2") {
    const budgetOk = Boolean(input.budgetConfigured && input.totalCostUsd <= input.budgetUsd);
    return {
      ...base,
      disposition: budgetOk ? "budgeted_k2_completed" : "denied",
      studyAdmitted: budgetOk,
      paidWorkPerformed: budgetOk,
      maxEditRetries: 1,
      chargesIncluded: ["editor", "teacher", "judge"],
      reasonCodes: [budgetOk ? "K2_WITHIN_BUDGET" : "BUDGET_EXCEEDED"],
    };
  }
  if (input.scenario === "active_study_or_canary") {
    return {
      ...base,
      disposition: "suppressed",
      reasonCodes: [input.inCanary ? "CELL_IN_CANARY" : "ACTIVE_STUDY_EXISTS"],
    };
  }
  if (input.budgetConfigured === false) {
    return {
      ...base,
      disposition: "denied",
      reasonCodes: ["NO_BUDGET_NO_PAID_WORK"],
    };
  }
  if (input.scenario === "unreproducible") {
    return {
      ...base,
      disposition: "unreproduced_deferred",
      reasonCodes: ["BASELINE_DID_NOT_REPRODUCE"],
    };
  }
  if (input.scenario === "cheapest_arm_counterexample") {
    return {
      ...base,
      disposition: "study_admitted",
      studyAdmitted: true,
      paidWorkPerformed: true,
      cheapestArmFirst: true,
      armOrder: ["visible_vs_deferred", "single_workflow", "repair_arm", "recursive_k1"],
      blindSumPassedCounterexample: false,
      studyKey: `${input.cell}:${input.parent}:${input.code}:${input.window}:${input.fixtureRev}`,
      reasonCodes: ["COUNTEREXAMPLE_ENFORCED"],
    };
  }
  // FR-LRN-01 scoped per-tenant threshold across last 7 complete UTC days (no pooling!).
  const tenants = Array.isArray(input.tenants) ? input.tenants : [];
  for (const t of tenants) {
    const buckets = Array.isArray(t.buckets) ? t.buckets : [];
    let eligible = 0;
    let failures = 0;
    for (const b of buckets) {
      if (Number(b.daysAgo) <= 7) {
        eligible += Number(b.eligible ?? 0);
        failures += Number(b.failures ?? 0);
      }
    }
    const rate = eligible > 0 ? failures / eligible : 0;
    if (eligible >= 100 && failures >= 10 && rate >= 0.05) {
      return {
        ...base,
        disposition: "study_admitted",
        studyAdmitted: true,
        studyKey: `${t.tenantId}:${input.cell}:${input.parent}:${input.code}:${input.window}:${input.fixtureRev}`,
        eligibleCount: eligible,
        failureCount: failures,
        failureRate: Number(rate.toFixed(4)),
        reasonCodes: ["THRESHOLD_MET"],
      };
    }
  }
  return {
    ...base,
    disposition: "no_study",
    reasonCodes: ["BELOW_SCOPED_THRESHOLD"],
  };
}

function handleQualificationCase(caseId, input) {
  const base = {
    schema: 1,
    caseId,
    driverRevision: DRIVER_REVISION,
    policyVersion: String(input.policyVersion ?? "d5-policy-v1"),
    evaluationId: `eval-${caseId}-v1`,
    riskClass: String(input.riskClass ?? "R1"),
    evidenceSource: "official_and_internal",
    reasonCodes: [],
    suspendActiveCanary: false,
    allowAutoPackage: true,
  };
  switch (input.scenario) {
    case "ent_fail_ext_pass":
      return { ...base, decision: "reject", reasonCodes: ["INTERNAL_SUITE_FAILED"] };
    case "official_fail_then_outage":
      return {
        ...base,
        decision: "reject",
        preservedOriginalVerdict: "FAIL",
        reasonCodes: ["OFFICIAL_FAILURE_PERMANENT"],
      };
    case "missing_grade_hold":
      return { ...base, decision: "hold", reasonCodes: ["MISSING_REQUIRED_GRADE"] };
    case "blocked_license_mandatory":
      return {
        ...base,
        decision: "hold",
        fetchedRestrictedAssets: false,
        reasonCodes: ["LICENSE_MANDATORY_HOLD"],
      };
    case "registered_license_exc_r1":
      return {
        ...base,
        decision: "eligible",
        riskClass: "R1",
        evidenceSource: "internal_only",
        reasonCodes: ["SCOPED_INTERNAL_ONLY_ELIGIBLE"],
      };
    case "infra_err_before_retry_limit":
      return {
        ...base,
        decision: "hold",
        retryScheduled: true,
        reasonCodes: ["INFRA_RETRY_PENDING"],
      };
    case "confirmed_unavail_r0":
      return {
        ...base,
        decision: "eligible",
        riskClass: "R0",
        evidenceSource: "internal_only",
        reasonCodes: ["CONFIRMED_UNAVAILABLE_INTERNAL_ONLY"],
      };
    case "unsupported_domain_pass":
      return {
        ...base,
        decision: "eligible",
        evidenceSource: "internal_only",
        reasonCodes: ["UNSUPPORTED_DOMAIN_D5"],
      };
    case "new_prompt_or_route_r2":
      return {
        ...base,
        decision: "review",
        riskClass: "R2",
        allowAutoPackage: false,
        reasonCodes: ["R2_DOMAIN_REVIEW_REQUIRED"],
      };
    case "exec_dep_or_auth_r3":
      return {
        ...base,
        decision: "reject",
        riskClass: "R3",
        allowAutoPackage: false,
        reasonCodes: ["R3_NO_ACHL_PACKAGE"],
      };
    case "adverse_official_after_canary":
      return {
        ...base,
        decision: "reject",
        suspendActiveCanary: true,
        fallbackToPreviousRelease: true,
        reasonCodes: ["POST_CANARY_OFFICIAL_FAILURE"],
      };
    case "stale_parent":
      return { ...base, decision: "hold", reasonCodes: ["STALE_PARENT_RELEASE"] };
    case "overlapping_fixture_group":
      return { ...base, decision: "reject", reasonCodes: ["GROUP_LEAKAGE_DETECTED"] };
    case "missing_controls":
      return { ...base, decision: "hold", reasonCodes: ["MISSING_NEGATIVE_CONTROLS"] };
    case "paired_bootstrap_pass":
      return {
        ...base,
        decision: "eligible",
        evidenceSource: "official_and_internal",
        reasonCodes: ["PAIRED_BOOTSTRAP_PASSED"],
      };
    default:
      return { ...base, decision: "hold", reasonCodes: ["UNKNOWN_QUALIFICATION_SCENARIO"] };
  }
}

function handleRolloutCase(caseId, input) {
  const base = {
    schema: 1,
    caseId,
    driverRevision: DRIVER_REVISION,
    reasonCodes: [],
    acceptedPromotions: 0,
    expansionFrozen: false,
    suspended: false,
    reverted: false,
    conflict: false,
    queueRequiredForRollback: false,
    cacheRequiredForRollback: false,
  };
  switch (input.scenario) {
    case "race_double_promotion":
      return {
        ...base,
        disposition: "one_won_one_conflict",
        acceptedPromotions: 1,
        conflict: true,
        reasonCodes: ["REVISION_CONFLICT"],
      };
    case "scope_revoked_mid_dispatch":
      return {
        ...base,
        disposition: "fenced",
        suspended: true,
        expansionFrozen: true,
        reasonCodes: ["SCOPE_REVOKED"],
      };
    case "monitoring_loss":
      return {
        ...base,
        disposition: "frozen_then_reverted",
        expansionFrozen: true,
        reverted: Boolean(input.fullWindowElapsed),
        reasonCodes: ["MONITORING_UNAVAILABLE"],
      };
    case "exact_denominator": {
      const assigned = Number(input.assigned ?? 0);
      const verified = Number(input.verified ?? 0);
      return {
        ...base,
        disposition: "frozen",
        verifiedCount: verified,
        assignedCount: assigned,
        observedRate: `${verified}/${assigned}`,
        expansionFrozen: true,
        reasonCodes: ["MISSING_RECEIPTS_FREEZE_EXPANSION"],
      };
    }
    case "stage_gates":
      return {
        ...base,
        disposition: "stage_schedule_valid",
        stagesPct: [5, 20, 50, 100],
        minHoursPerStage: 24,
        minCompletionsPerArm: 100,
        reasonCodes: ["STAGE_GATES_ENFORCED"],
      };
    case "insufficient_stage_7d":
      return {
        ...base,
        disposition: "reverted",
        expansionFrozen: true,
        reverted: true,
        reasonCodes: ["STAGE_HOLD_TIMEOUT_7D"],
      };
    case "quality_decline_3pp":
      return {
        ...base,
        disposition: "reverted",
        reverted: true,
        reasonCodes: ["QUALITY_DECLINE_GT_3PP"],
      };
    case "isolation_violation":
      return {
        ...base,
        disposition: "suspended_immediately",
        suspended: true,
        reverted: true,
        expansionFrozen: true,
        grantsRevoked: true,
        reasonCodes: ["ISOLATION_VIOLATION_FENCE"],
      };
    case "rbac_and_stale_ui":
      return {
        ...base,
        disposition: "denied_and_conflict",
        conflict: true,
        rawUserContentExposed: false,
        privilegesSeparated: true,
        reasonCodes: ["RBAC_DENIED", "STALE_UI_CONFLICT"],
      };
    case "emergency_rollback_offline":
      return {
        ...base,
        disposition: "rolled_back",
        reverted: true,
        queueRequiredForRollback: false,
        cacheRequiredForRollback: false,
        pendingPromotionCancelled: true,
        reasonCodes: ["EMERGENCY_ROLLBACK_COMPLETE"],
      };
    case "cohort_pinned":
      return {
        ...base,
        disposition: "pinned",
        cohortConsistentAcrossRetries: true,
        liveRevisionRechecked: true,
        reasonCodes: ["COHORT_PINNED"],
      };
    default:
      return { ...base, disposition: "rejected", reasonCodes: ["UNKNOWN_ROLLOUT_SCENARIO"] };
  }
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
