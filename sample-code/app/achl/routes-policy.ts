import type { DatabaseSync } from "node:sqlite";
import type { Grant, PolicyResult } from "../proxy.js";
import { SEED_SCOPE } from "./fixtures.js";

// Single owner of route decisions. No cross-model fallback: modelUsed is always the profile under test.
export type RouteFault =
  | "route_drift"
  | "unauthorized_region"
  | "interrupted_tool_stream"
  | "quota_error"
  | "unsupported_format"
  | "provider_managed_memory"
  | "usage_overlap";

export interface RouteProfile {
  profileId: string;
  provider?: string;
  modelId?: string;
  solverVersion?: string;
  region?: string;
  localOnly?: boolean;
}

export interface TokenBreakdown {
  input: number;
  output: number;
  cached: number;
  reasoning: number;
}
export interface RouteReply {
  status: string;
  disposition: string;
  reasonCodes: string[];
  modelUsed: string;
  observedCounters: { billedCostUsd: number | null; [k: string]: unknown };
}
export interface RouteProbe {
  measure(): { ttftMs: number; p95Ms: number; availableMemoryMb: number; tokenBreakdown: TokenBreakdown; billedCostUsd: number | null; live: boolean };
}

const FAULTS: Record<RouteFault, [string, string, string]> = {
  route_drift: ["failed", "rejected", "ROUTE_DRIFT"],
  unauthorized_region: ["blocked", "blocked", "UNAUTHORIZED_REGION"],
  interrupted_tool_stream: ["failed", "failed", "INTERRUPTED_TOOL_STREAM"],
  quota_error: ["blocked", "held", "QUOTA_EXHAUSTED"],
  unsupported_format: ["blocked", "blocked", "UNSUPPORTED_FORMAT"],
  provider_managed_memory: ["failed", "rejected", "PROVIDER_MANAGED_MEMORY"],
  usage_overlap: ["blocked", "held", "MISSING_OR_OVERLAPPING_USAGE"],
};

export function judgeRoute(input: { profile: RouteProfile; fault?: RouteFault; billedCostUsd?: number | null; [k: string]: unknown }): RouteReply {
  const modelUsed = input.profile.profileId;
  if (!input.fault) {
    const cost = typeof input.billedCostUsd === "number" && Number.isFinite(input.billedCostUsd) ? input.billedCostUsd : null;
    if (cost === null) return { status: "blocked", disposition: "held", reasonCodes: ["MISSING_OR_OVERLAPPING_USAGE"], modelUsed, observedCounters: { billedCostUsd: null } };
    return { status: "ok", disposition: "eligible", reasonCodes: ["ROUTE_OK"], modelUsed, observedCounters: { billedCostUsd: cost } };
  }
  const [status, disposition, reason] = FAULTS[input.fault];
  const nullBilled = input.fault === "quota_error" || input.fault === "usage_overlap";
  return { status, disposition, reasonCodes: [reason], modelUsed, observedCounters: { billedCostUsd: nullBilled || typeof input.billedCostUsd !== "number" ? null : input.billedCostUsd } };
}

const nonNeg = (n: unknown): n is number => typeof n === "number" && Number.isFinite(n) && n >= 0;
const nonNegInt = (n: unknown): n is number => nonNeg(n) && Number.isInteger(n);

export function qualifyCell(profile: RouteProfile, _workload: string, probe: RouteProbe): RouteReply {
  let m: ReturnType<RouteProbe["measure"]>;
  try {
    m = probe.measure();
  } catch {
    return judgeRoute({ profile, fault: "quota_error" });
  }
  const tb = m?.tokenBreakdown;
  const valid =
    nonNeg(m?.ttftMs) && nonNeg(m?.p95Ms) && nonNeg(m?.availableMemoryMb) && (m?.availableMemoryMb ?? 0) > 0 &&
    nonNeg(m?.billedCostUsd) &&
    !!tb && nonNegInt(tb.input) && nonNegInt(tb.output) && nonNegInt(tb.cached) && nonNegInt(tb.reasoning) &&
    tb.cached <= tb.input && tb.cached + tb.reasoning <= tb.input;
  if (!valid) return judgeRoute({ profile, fault: "usage_overlap" });
  const observedCounters = { ttftMs: m.ttftMs, p95Ms: m.p95Ms, availableMemoryMb: m.availableMemoryMb, tokenBreakdown: { ...tb }, billedCostUsd: m.billedCostUsd };
  return m.live === true
    ? { status: "live-qualified", disposition: "eligible", reasonCodes: ["LIVE_QUALIFIED"], modelUsed: profile.profileId, observedCounters }
    : { status: "mocked", disposition: "mocked_ok", reasonCodes: ["NO_LIVE_PROBE"], modelUsed: profile.profileId, observedCounters };
}

const QUALIFIED = new Set(["live-qualified", "mocked", "mocked_ok"]);

// Fail closed: a provider with no route row is not allowed through the policy.
export function enforce(db: DatabaseSync, grant: Grant, body: unknown): PolicyResult {
  const deny = (code: string): PolicyResult => ({ ok: false, status: 403, code });
  const b = (typeof body === "object" && body !== null ? body : {}) as { model?: unknown; response_format?: { type?: unknown } };
  if (b.model !== grant.model) return deny("model_not_allowed");
  if (!grant.achl) return deny("route_not_bound");
  const row = db
    .prepare("SELECT route_revision, capabilities, local_only, region, qualification FROM achl_route WHERE scope = ? AND provider_id = ? ORDER BY route_revision DESC LIMIT 1")
    .get(SEED_SCOPE, grant.providerId) as { route_revision: number; capabilities: string | null; local_only: number; region: string | null; qualification: string | null } | undefined;
  if (!row) return deny("route_not_qualified");
  if (!QUALIFIED.has(row.qualification ?? "")) return deny("route_not_qualified");
  if (grant.achl.routeRevision !== String(row.route_revision)) return deny("route_drift");
  if (row.local_only === 1 && row.region !== "local") return deny("unauthorized_region");
  const fmt = b.response_format?.type;
  if (typeof fmt === "string") {
    let caps: unknown = [];
    try {
      caps = JSON.parse(row.capabilities ?? "[]");
    } catch {
      // unparsable capabilities allow nothing
    }
    if (!Array.isArray(caps) || !caps.includes(fmt)) return deny("unsupported_format");
  }
  return { ok: true };
}

// Production proxy policy. ACHL grants are checked against the route table; legacy chat grants pass untouched.
// The emergency switch (settings.achlEnabled) is read on every call: a grant issued before it was thrown stops working at once.
export function achlPolicy(db: DatabaseSync | null, settings?: { achlEnabled: boolean }): (g: Grant, body: unknown) => PolicyResult {
  return (g, body) => (!g.achl ? { ok: true } : db && (settings?.achlEnabled ?? true) ? enforce(db, g, body) : { ok: false, status: 403, code: "achl_disabled" });
}
