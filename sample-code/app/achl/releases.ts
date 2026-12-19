import { createHash } from "node:crypto";
import type { DatabaseSync } from "node:sqlite";
import { nowMs, tx } from "./db.js";
import type { PackageManifest } from "./packages.js";

// ponytail: single scope until the multi-tenant learning cells land (same as receipt.ts).
export const RELEASE_SCOPE = "default";

export interface CellIdentity {
  scope: string;
  family: string;
  templateRevision: number;
  language: string;
  profile: string;
  image: string;
  policy: string;
}

// sha256 of the canonical (sorted-key) JSON of the cell identity, first 32 hex chars.
export function cellKey(c: CellIdentity): string {
  const canonical = JSON.stringify({
    family: c.family,
    image: c.image,
    language: c.language,
    policy: c.policy,
    profile: c.profile,
    scope: c.scope,
    templateRevision: c.templateRevision,
  });
  return createHash("sha256").update(canonical, "utf8").digest("hex").slice(0, 32);
}

export type RiskClass = "R0" | "R1" | "R2" | "R3" | "UNKNOWN";

export interface DiffEntry {
  kind: string;
  transitiveExecutable?: boolean;
  authorityExpansion?: boolean;
}

const RANK: Record<string, number> = { R0: 0, R1: 1, R2: 2 };

function entryRisk(e: DiffEntry): RiskClass {
  if (e.transitiveExecutable || e.authorityExpansion || e.kind === "code" || e.kind === "plugin") return "R3";
  switch (e.kind) {
    case "visibility_reduction":
    case "context_bounds":
      return "R0";
    case "approved_fragment":
    case "workflow_choice":
      return "R1";
    case "novel_text":
    case "new_prompt":
    case "model_route":
      return "R2";
    default:
      // Includes tool_expansion and limits_expansion from diffReleases: unknown holds.
      return "UNKNOWN";
  }
}

export function classifyRisk(diff: DiffEntry[]): RiskClass {
  if (diff.length === 0) return "UNKNOWN";
  const risks = diff.map(entryRisk);
  if (risks.includes("R3")) return "R3";
  if (risks.includes("UNKNOWN")) return "UNKNOWN";
  return risks.reduce((a, b) => (RANK[b] > RANK[a] ? b : a));
}

export type ReleaseStatus =
  | "candidate" | "evaluating" | "held" | "review" | "rejected" | "canary" | "stable" | "suspended" | "retired";
const RELEASE_STATUSES: readonly string[] = ["candidate", "evaluating", "held", "review", "rejected", "canary", "stable", "suspended", "retired"];

export interface DraftItem {
  id: string;
  kind: string;
  /** true when the catalog item is already approved; false means new text. */
  approved: boolean;
}

export interface ReleaseRow {
  digest: string;
  parent: string | null;
  cell: string;
  manifest: PackageManifest;
  itemIds: string[];
  riskClass: RiskClass;
  status: ReleaseStatus;
  studyId: string | null;
  evaluationId: string | null;
  createdAt: number;
}

export interface ReleaseDraft {
  digest: string;
  parent: string | null;
  cell: string;
  manifest: PackageManifest;
  itemIds: string[];
  items: DraftItem[];
  riskClass: RiskClass;
  studyId?: string | null;
  evaluationId?: string | null;
}

// Input to classifyRisk. Items already in the parent are not a change.
export function diffReleases(parent: ReleaseRow, child: ReleaseDraft): DiffEntry[] {
  const out: DiffEntry[] = [];
  const inParent = new Set(parent.itemIds);
  for (const item of child.items) {
    if (inParent.has(item.id)) continue;
    if (item.approved) out.push({ kind: "approved_fragment" });
    else out.push({ kind: item.kind === "prompt" ? "new_prompt" : "novel_text" });
  }

  const skill = child.items.find((i) => i.id === child.manifest.skill);
  if (child.manifest.skill !== parent.manifest.skill && skill?.approved) out.push({ kind: "workflow_choice" });

  const parentActive = new Set(parent.manifest.active);
  if (child.manifest.active.some((t) => !parentActive.has(t))) out.push({ kind: "tool_expansion" });
  else if (child.manifest.active.length !== parent.manifest.active.length) out.push({ kind: "visibility_reduction" });

  const p = parent.manifest.limits;
  const c = child.manifest.limits;
  const pTools = p.toolCalls ?? Infinity;
  const cTools = c.toolCalls ?? Infinity;
  if (c.turns > p.turns || c.repairs > p.repairs || cTools > pTools) out.push({ kind: "limits_expansion" });
  else if (c.turns < p.turns || c.repairs < p.repairs || cTools < pTools) out.push({ kind: "context_bounds" });
  return out;
}

function rowToRelease(r: Record<string, unknown>): ReleaseRow {
  return {
    digest: r.digest as string,
    parent: (r.parent as string | null) ?? null,
    cell: r.cell as string,
    manifest: JSON.parse(r.manifest as string) as PackageManifest,
    itemIds: JSON.parse(r.item_ids as string) as string[],
    riskClass: r.risk_class as RiskClass,
    status: r.status as ReleaseStatus,
    studyId: (r.study_id as string | null) ?? null,
    evaluationId: (r.evaluation_id as string | null) ?? null,
    createdAt: r.created_at as number,
  };
}

export function getRelease(db: DatabaseSync, digest: string): ReleaseRow | undefined {
  const row = db.prepare("SELECT * FROM achl_release WHERE scope = ? AND digest = ?").get(RELEASE_SCOPE, digest) as Record<string, unknown> | undefined;
  return row === undefined ? undefined : rowToRelease(row);
}

export function createRelease(db: DatabaseSync, draft: ReleaseDraft): ReleaseRow {
  const createdAt = nowMs();
  const studyId = draft.studyId ?? null;
  const evaluationId = draft.evaluationId ?? null;
  db.prepare(
    "INSERT INTO achl_release(scope, digest, parent, cell, manifest, item_ids, risk_class, status, study_id, evaluation_id, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, 'candidate', ?, ?, ?)",
  ).run(
    RELEASE_SCOPE,
    draft.digest,
    draft.parent,
    draft.cell,
    JSON.stringify(draft.manifest),
    JSON.stringify(draft.itemIds),
    draft.riskClass,
    studyId,
    evaluationId,
    createdAt,
  );
  return {
    digest: draft.digest,
    parent: draft.parent,
    cell: draft.cell,
    manifest: draft.manifest,
    itemIds: draft.itemIds,
    riskClass: draft.riskClass,
    status: "candidate",
    studyId,
    evaluationId,
    createdAt,
  };
}

export interface AuditEntry {
  actor: string;
  policy?: string | null;
  reasons?: string[];
  digests?: string[];
  revision?: number | null;
}

// Append-only (trigger achl_audit_append_only). Must not open its own transaction.
export function audit(db: DatabaseSync, entry: AuditEntry): void {
  db.prepare(
    "INSERT INTO achl_audit(scope, actor, policy, reasons, digests, revision, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
  ).run(
    RELEASE_SCOPE,
    entry.actor,
    entry.policy ?? null,
    entry.reasons === undefined ? null : JSON.stringify(entry.reasons),
    entry.digests === undefined ? null : JSON.stringify(entry.digests),
    entry.revision ?? null,
    nowMs(),
  );
}

export function setReleaseStatus(db: DatabaseSync, digest: string, status: ReleaseStatus, actor: string, reasons: string[]): void {
  if (!RELEASE_STATUSES.includes(status)) throw new Error("unknown release status");
  tx(db, () => {
    const r = db.prepare("UPDATE achl_release SET status = ? WHERE scope = ? AND digest = ?").run(status, RELEASE_SCOPE, digest);
    if (Number(r.changes) !== 1) throw new Error("unknown release");
    audit(db, { actor, reasons, digests: [digest] });
  });
}

// Marks the item revoked and suspends every non-retired release that references it.
// ponytail: linear scan of all releases in scope; add an item_ids index if the release count grows.
export function revokeItem(db: DatabaseSync, itemId: string): void {
  tx(db, () => {
    db.prepare("UPDATE achl_catalog_item SET status = 'revoked' WHERE scope = ? AND item_ref = ?").run(RELEASE_SCOPE, itemId);
    const rows = db.prepare("SELECT digest, item_ids, status FROM achl_release WHERE scope = ?").all(RELEASE_SCOPE) as {
      digest: string;
      item_ids: string;
      status: string;
    }[];
    const hit = rows
      .filter((r) => r.status !== "retired" && (JSON.parse(r.item_ids) as string[]).includes(itemId))
      .map((r) => r.digest);
    for (const digest of hit) {
      db.prepare("UPDATE achl_release SET status = 'suspended' WHERE scope = ? AND digest = ?").run(RELEASE_SCOPE, digest);
    }
    audit(db, { actor: "system", reasons: ["ITEM_REVOKED"], digests: hit });
  });
}

export interface DeploymentPatch {
  stableDigest?: string | null;
  candidateDigest?: string | null;
  percent?: number;
  cohortSalt?: string;
  stageStartedAt?: number | null;
  previousStableDigest?: string | null;
  policy?: string | null;
  thresholdProfile?: string;
}

const DEPLOYMENT_COLUMNS: Record<keyof DeploymentPatch, string> = {
  stableDigest: "stable_digest",
  candidateDigest: "candidate_digest",
  percent: "percent",
  cohortSalt: "cohort_salt",
  stageStartedAt: "stage_started_at",
  previousStableDigest: "previous_stable_digest",
  policy: "policy",
  thresholdProfile: "threshold_profile",
};

export type CasResult = { ok: true; revision: number } | { ok: false; conflict: true };

// Compare-and-set on the cell's deployment revision. expectedRevision 0 creates the row at revision 0 if missing.
export function casDeployment(db: DatabaseSync, cell: string, expectedRevision: number, patch: DeploymentPatch): CasResult {
  if (patch.percent !== undefined && (!Number.isInteger(patch.percent) || patch.percent < 0 || patch.percent > 100)) {
    throw new Error("percent must be an integer 0..100");
  }
  return tx<CasResult>(db, () => {
    if (expectedRevision === 0) {
      db.prepare(
        "INSERT OR IGNORE INTO achl_deployment(scope, cell, revision, cohort_salt, percent, threshold_profile) VALUES (?, ?, 0, ?, 0, 'production')",
      ).run(RELEASE_SCOPE, cell, createHash("sha256").update(`${cell}:${nowMs()}:${Math.random()}`).digest("hex").slice(0, 32));
    }
    const keys = (Object.keys(patch) as (keyof DeploymentPatch)[]).filter((k) => patch[k] !== undefined);
    const sets = [...keys.map((k) => `${DEPLOYMENT_COLUMNS[k]} = ?`), "revision = revision + 1"].join(", ");
    const r = db
      .prepare(`UPDATE achl_deployment SET ${sets} WHERE scope = ? AND cell = ? AND revision = ?`)
      .run(...keys.map((k) => patch[k] as string | number | null), RELEASE_SCOPE, cell, expectedRevision);
    if (Number(r.changes) !== 1) return { ok: false, conflict: true };
    return { ok: true, revision: expectedRevision + 1 };
  });
}

export interface EvidenceDecision {
  decision: "eligible" | "hold" | "reject";
  policyValid: boolean;
  evidenceSource: "official_and_internal" | "internal_only" | "none";
  reasonCodes: string[];
  preservedOriginalVerdict?: "FAIL";
  suspendActiveCanary?: boolean;
  fallbackToPreviousRelease?: boolean;
  retryScheduled?: boolean;
  fetchedRestrictedAssets?: boolean;
}

export interface QualificationReply extends Omit<EvidenceDecision, "policyValid" | "decision"> {
  decision: "eligible" | "hold" | "reject" | "review";
  riskClass: RiskClass;
  allowAutoPackage: boolean;
  officialCoverageContributed: boolean;
}

// Single combiner of risk class and D-5 evidence decision (Task 15 relies on this order).
export function finalDecision(risk: RiskClass, evidence: EvidenceDecision): QualificationReply {
  const { policyValid, decision: _decision, ...rest } = evidence;
  const base = { ...rest, riskClass: risk, allowAutoPackage: false, officialCoverageContributed: false };
  const withReason = (code: string) => ({ ...base, reasonCodes: [...base.reasonCodes, code] });
  if (policyValid === false) return { ...base, decision: "hold" };
  if (risk === "R3") return { ...withReason("R3_NO_ACHL_PACKAGE"), decision: "reject" };
  if (risk === "UNKNOWN") return { ...withReason("UNKNOWN_DIFF_HOLD"), decision: "hold" };
  if (evidence.decision !== "eligible") return { ...base, decision: evidence.decision };
  if (risk === "R2") return { ...base, decision: "review" };
  return {
    ...base,
    decision: "eligible",
    allowAutoPackage: true,
    officialCoverageContributed: evidence.evidenceSource === "official_and_internal",
  };
}
