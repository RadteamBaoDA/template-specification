import { CHECK_CODES } from "./templates.js";

type CheckVerdict = "pass" | "fail" | "unavailable";
const VERDICTS: readonly string[] = ["pass", "fail", "unavailable"];
const SCAN_STATUSES = ["clean", "pii_warn", "secret_blocked", "scan_failed"] as const;

// Task 9 scan output. USER-FACING ONLY (download gating, UI): never put it in the outbox, logs, buckets or
// anything the learner sees, and never let it influence the verdict (§7.2).
export interface ScanResult {
  status: (typeof SCAN_STATUSES)[number];
  files: { path: string; status: string; findings: { type: string; count: number; ranges: [number, number][]; lang: string }[] }[];
  versions: { detectSecrets: string; anydoc: string; rules: string };
}

// Output of deploy/checker/run-checks.mjs after the trust-boundary strip: no `detail` (AR-1).
export interface CheckerOutput {
  schema: 1;
  checksVersion: string;
  results: { checkId: string; verdict: CheckVerdict; errorCode: string | null }[];
  limitations: string[];
  scan: ScanResult | null;
}

export interface Verdict {
  verdict: CheckVerdict;
  code: string;
  failed: { checkId: string; errorCode: string }[];
  findings: string[];
}

// A fresh object each time: callers may mutate what they receive.
const scanFailed = (): ScanResult => ({ status: "scan_failed", files: [], versions: { detectSecrets: "", anydoc: "", rules: "" } });
const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const str = (v: unknown): string => {
  if (typeof v !== "string") throw new Error("bad scan field");
  return v;
};
const num = (v: unknown): number => {
  if (typeof v !== "number" || !Number.isFinite(v)) throw new Error("bad scan field");
  return v;
};

// A malformed scan never throws: it is user-facing only, so it degrades to scan_failed (the verdict is unaffected).
function sanitizeScan(raw: unknown): ScanResult | null {
  if (raw === null || raw === undefined) return null;
  try {
    if (!isObj(raw) || !SCAN_STATUSES.includes(raw.status as never)) return scanFailed();
    const status = raw.status as ScanResult["status"];
    if (status === "scan_failed" && raw.files === undefined) return scanFailed();
    if (!Array.isArray(raw.files) || !isObj(raw.versions)) return scanFailed();
    return {
      status,
      files: raw.files.map((f) => {
        if (!isObj(f) || !Array.isArray(f.findings)) throw new Error("bad scan file");
        return {
          path: str(f.path),
          status: str(f.status),
          findings: f.findings.map((x) => {
            if (!isObj(x) || !Array.isArray(x.ranges)) throw new Error("bad finding");
            return {
              type: str(x.type),
              count: num(x.count),
              ranges: x.ranges.map((r): [number, number] => {
                if (!Array.isArray(r) || r.length !== 2) throw new Error("bad range");
                return [num(r[0]), num(r[1])];
              }),
              lang: str(x.lang),
            };
          }),
        };
      }),
      versions: { detectSecrets: str(raw.versions.detectSecrets), anydoc: str(raw.versions.anydoc), rules: str(raw.versions.rules) },
    };
  } catch {
    return scanFailed();
  }
}

// Requires exactly one non-empty stdout line (a second line means something else wrote to the channel) and
// keeps only checkId / verdict / errorCode per result (AR-1: `detail` stops here).
export function parseCheckerStdout(stdout: string): CheckerOutput {
  const lines = stdout.split("\n").filter((l) => l.trim() !== "");
  if (lines.length !== 1) throw new Error(`checker output must be exactly one line (got ${lines.length})`);
  let parsed: unknown;
  try {
    parsed = JSON.parse(lines[0]!);
  } catch {
    throw new Error("checker output is not JSON");
  }
  if (!isObj(parsed) || parsed.schema !== 1 || !Array.isArray(parsed.results)) throw new Error("checker output has an unexpected shape");
  const results = parsed.results.map((r) => {
    if (!isObj(r) || typeof r.checkId !== "string" || !VERDICTS.includes(r.verdict as string)) throw new Error("checker output has an invalid result");
    if (r.errorCode !== null && typeof r.errorCode !== "string") throw new Error("checker output has an invalid result");
    return { checkId: r.checkId, verdict: r.verdict as CheckVerdict, errorCode: r.errorCode };
  });
  return {
    schema: 1,
    checksVersion: typeof parsed.checksVersion === "string" ? parsed.checksVersion : "",
    results,
    limitations: Array.isArray(parsed.limitations) ? parsed.limitations.filter((l): l is string => typeof l === "string") : [],
    scan: sanitizeScan(parsed.scan),
  };
}

const ORDER = new Map(CHECK_CODES.map((c) => [c.checkId, c]));

// Fails closed: no required checks, or a missing, duplicated, unknown or unavailable mandatory check, never
// yields "pass". The scan is ignored on purpose (§7.2). A definite failure takes precedence over unavailability;
// among failures the CHECK_CODES order decides.
export function evaluate(output: CheckerOutput, requiredChecks: string[]): Verdict {
  const required = [...new Set(requiredChecks)];
  const byId = new Map<string, CheckerOutput["results"]>();
  for (const r of output.results) byId.set(r.checkId, [...(byId.get(r.checkId) ?? []), r]);

  let unavailable = required.length === 0;
  let noTests = false; // a workspace with no user test files is incomplete, not a quality failure (own code)
  const failed: { checkId: string; errorCode: string; order: number }[] = [];
  for (const id of required) {
    const entry = ORDER.get(id);
    const rs = byId.get(id);
    const r = rs?.length === 1 ? rs[0] : undefined;
    if (!entry || !r || r.verdict === "unavailable") {
      unavailable = true;
    } else if (r.verdict === "fail" && r.errorCode === "CODE_NO_TESTS") {
      noTests = true;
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
  if (unavailable || noTests) return { verdict: "unavailable", code: noTests && !unavailable ? "CODE_NO_TESTS" : "CHECK_UNAVAILABLE", failed: [], findings: [] };
  return { verdict: "pass", code: "OK", failed: [], findings: [] };
}
