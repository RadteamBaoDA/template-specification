import { CHECK_CODES } from "./templates.js";

// Output of deploy/checker/run-checks.mjs (one JSON line). Only checkId/verdict/errorCode are ever used
// past this module; `detail` stays inside the sandbox boundary (AR-1).
export interface CheckerOutput {
  schema: 1;
  checksVersion: string;
  results: { checkId: string; verdict: "pass" | "fail" | "unavailable"; errorCode: string | null; detail?: string }[];
  limitations: string[];
  scan: unknown; // ScanResult from Task 9, or null when scan.py is absent
}

export interface Verdict {
  verdict: "pass" | "fail" | "unavailable";
  code: string;
  failed: { checkId: string; errorCode: string }[];
  findings: string[];
}

// Parses the last JSON line of the checker's stdout and rejects anything that is not the schema-1 shape.
export function parseCheckerStdout(stdout: string): CheckerOutput {
  const line = stdout.trim().split("\n").pop() ?? "";
  let parsed: unknown;
  try {
    parsed = JSON.parse(line);
  } catch {
    throw new Error("checker output is not JSON");
  }
  const o = parsed as Partial<CheckerOutput>;
  if (o?.schema !== 1 || !Array.isArray(o.results)) throw new Error("checker output has an unexpected shape");
  return o as CheckerOutput;
}

const ORDER = new Map(CHECK_CODES.map((c) => [c.checkId, c]));

// Fails closed: a missing, unknown or unavailable mandatory check, or a failed scan, never yields "pass".
// A definite failure takes precedence over unavailability; among failures the CHECK_CODES order decides.
export function evaluate(output: CheckerOutput, requiredChecks: string[]): Verdict {
  const byId = new Map<string, CheckerOutput["results"][number]>();
  for (const r of output.results) if (!byId.has(r.checkId)) byId.set(r.checkId, r);

  let unavailable = (output.scan as { status?: string } | null)?.status === "scan_failed";
  const failed: { checkId: string; errorCode: string; order: number }[] = [];
  for (const id of requiredChecks) {
    const entry = ORDER.get(id);
    const r = byId.get(id);
    if (!entry || !r || r.verdict === "unavailable") {
      unavailable = true;
    } else if (r.verdict === "fail") {
      failed.push({ checkId: id, errorCode: entry.code, order: entry.order });
    } else if (r.verdict !== "pass") {
      unavailable = true;
    }
  }
  failed.sort((a, b) => a.order - b.order);
  const failedOut = failed.map(({ checkId, errorCode }) => ({ checkId, errorCode }));
  const findings = failedOut.map((f) => `${f.checkId}: ${f.errorCode}`);

  if (failed.length > 0) return { verdict: "fail", code: failed[0]!.errorCode, failed: failedOut, findings };
  if (unavailable) return { verdict: "unavailable", code: "CHECK_UNAVAILABLE", failed: [], findings: [] };
  return { verdict: "pass", code: "OK", failed: [], findings: [] };
}
