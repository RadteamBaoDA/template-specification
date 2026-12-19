/**
 * NOT_FOR_RELEASE: Local test-only mock JSONL contract driver for SPEC-ACHL-001 T11a.
 * Never ship this file in any release image or treat its output as live qualification.
 */

import readline from "node:readline";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CASES_DOC = JSON.parse(fs.readFileSync(path.join(HERE, "route-cases.json"), "utf8"));
const PROFILE_MAP = new Map(CASES_DOC.profiles.map((p) => [p.profileId, p]));

const DRIVER_REVISION = "mock-driver-v1";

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
          // Never switch to another model on failure.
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

  // Strictly mark local mock cells as "mocked", NEVER "live-qualified".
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
