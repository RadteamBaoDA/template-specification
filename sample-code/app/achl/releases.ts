import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import { nowMs, tx } from "./db.js";
import type { Settings } from "../config.js";
import { ApiError } from "../store.js";
import { listFixtures, SEED_SCOPE } from "./fixtures.js";
import { buildPackage, type PackageInput, type PackageManifest } from "./packages.js";
import { classify } from "./projector.js";
import type { StudyRow } from "./triggers.js";
import { SEED_CATALOG, type Family, type Template } from "./templates.js";

// One scope `local` (spec §7.3), shared with the seeded catalog, templates and fixtures.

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
  /** sha256 of the item text inside the package; must equal the catalog row's sha256. */
  sha256: string;
  // Approval, revocation and the authoritative kind come from achl_catalog_item, never from the caller.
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
  /** The sandbox and checker image references the release was created (evaluated) with; null for releases created before this record. */
  images: ReleaseImages | null;
}

export interface ReleaseImages {
  sandbox: string;
  checker: string;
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
  images?: ReleaseImages | null;
}

const ITEM_KINDS = ["prompt", "skill", "lesson", "reference"];

interface KnownItem {
  kind: string;
  approved: boolean;
}

// Validates a draft's item set against the DB and returns it keyed by id. Fails closed:
// items and itemIds must be the same set, revoked items are rejected, and the kind and approval
// state come from achl_catalog_item (an id absent from the catalog is new, unapproved text).
function resolveItems(db: DatabaseSync, d: Pick<ReleaseDraft, "itemIds" | "items">): Map<string, KnownItem> {
  const ids = new Set(d.itemIds);
  const listed = new Set(d.items.map((i) => i.id));
  if (ids.size !== d.itemIds.length || listed.size !== d.items.length || ids.size !== listed.size || [...ids].some((i) => !listed.has(i))) {
    throw new Error("items and itemIds differ");
  }
  const out = new Map<string, KnownItem>();
  const get = db.prepare("SELECT kind, status FROM achl_catalog_item WHERE scope = ? AND item_ref = ?");
  for (const item of d.items) {
    const row = get.get(SEED_SCOPE, item.id) as { kind: string; status: string } | undefined;
    if (row?.status === "revoked") throw new Error(`revoked item: ${item.id}`);
    if (row && row.kind !== item.kind) throw new Error(`item kind mismatch: ${item.id}`);
    out.set(item.id, { kind: item.kind, approved: row?.status === "approved" });
  }
  return out;
}

const sameSet = (a: string[], b: string[]): boolean => a.length === b.length && new Set([...a, ...b]).size === new Set(a).size;
const HANDLED_MANIFEST_KEYS = new Set(["release", "family", "profile", "image", "policy", "prompt", "skill", "lesson", "active", "deferred", "checks", "limits"]);

// Input to classifyRisk: default-deny. Every manifest field is compared; anything not explicitly
// classified lands in an UNKNOWN entry. Items already in the parent are not a change.
export function diffReleases(db: DatabaseSync, passed: ReleaseRow, child: ReleaseDraft): DiffEntry[] {
  const out: DiffEntry[] = [];
  const items = resolveItems(db, child);
  // Gate bound to the draft's own cell and the DB-held parent, never to a caller-chosen baseline.
  const dbParent = child.parent === null ? undefined : getRelease(db, child.parent);
  if (!dbParent || dbParent.digest !== passed.digest) out.push({ kind: "parent_mismatch" });
  // Diff against the DB row, never the caller-passed content (a matching digest does not vouch for it).
  const parent = dbParent ?? passed;
  if (child.cell !== parent.cell) out.push({ kind: "cell_change", authorityExpansion: true });
  const dep = getDeployment(db, child.cell);
  if (dep?.stable_digest !== parent.digest) out.push({ kind: "parent_not_stable" });
  const ident = getCellIdentity(db, child.cell);
  if (!ident) out.push({ kind: "unregistered_cell" });
  else if (manifestMismatch(child.manifest, ident) !== null) out.push({ kind: "identity_change", authorityExpansion: true });
  const inParent = new Set(parent.itemIds);
  const pm = parent.manifest;
  const cm = child.manifest;

  for (const [id, it] of items) {
    if (inParent.has(id)) continue;
    if (it.kind === "code" || it.kind === "plugin") out.push({ kind: it.kind });
    else if (!ITEM_KINDS.includes(it.kind)) out.push({ kind: "unknown_item_kind" });
    else if (it.approved) out.push({ kind: "approved_fragment" });
    else out.push({ kind: it.kind === "prompt" ? "new_prompt" : "novel_text" });
  }
  if (parent.itemIds.some((id) => !items.has(id))) out.push({ kind: "context_bounds" });

  for (const f of ["prompt", "skill", "lesson"] as const) {
    const cv = cm[f];
    if (cv === undefined) {
      if (pm[f] !== undefined) out.push({ kind: "context_bounds" });
      continue;
    }
    const it = items.get(cv);
    if (!it) out.push({ kind: "unresolved_item_ref" });
    else if (it.kind !== f) out.push({ kind: "role_kind_mismatch" });
    else if (cv !== pm[f]) {
      if (it.approved && ITEM_KINDS.includes(it.kind)) out.push({ kind: "workflow_choice" });
      else if (!inParent.has(cv)) continue; // already reported by the item loop
      else out.push({ kind: it.kind === "prompt" ? "new_prompt" : "novel_text" });
    }
  }

  for (const f of ["family", "profile", "image", "policy"] as const) {
    if (cm[f] !== pm[f]) out.push({ kind: "identity_change", authorityExpansion: true });
  }

  const pActive = new Set(pm.active);
  const pAll = new Set([...pm.active, ...pm.deferred]);
  if (cm.active.some((t) => !pActive.has(t)) || cm.deferred.some((t) => !pAll.has(t))) out.push({ kind: "tool_expansion" });
  else if (!sameSet(cm.active, pm.active) || !sameSet(cm.deferred, pm.deferred)) out.push({ kind: "visibility_reduction" });

  if (pm.checks.some((c) => !cm.checks.includes(c))) out.push({ kind: "checks_removed" });
  if (cm.checks.some((c) => !pm.checks.includes(c))) out.push({ kind: "checks_added" });

  // A missing limit means unbounded (Infinity); a non-numeric limit cannot be compared and expands.
  const pl = pm.limits as unknown as Record<string, unknown>;
  const cl = cm.limits as unknown as Record<string, unknown>;
  let up = false;
  let down = false;
  for (const k of new Set([...Object.keys(pl), ...Object.keys(cl)])) {
    const pv = pl[k] === undefined ? Infinity : pl[k];
    const cv = cl[k] === undefined ? Infinity : cl[k];
    if (typeof pv !== "number" || typeof cv !== "number" || Number.isNaN(pv) || Number.isNaN(cv)) up = true;
    else if (cv > pv) up = true;
    else if (cv < pv) down = true;
  }
  if (up) out.push({ kind: "limits_expansion" });
  else if (down) out.push({ kind: "context_bounds" });

  const pr = pm as unknown as Record<string, unknown>;
  const cr = cm as unknown as Record<string, unknown>;
  // Own keys only: an own "__proto__" key is never silently equal to the inherited one.
  const own = (o: Record<string, unknown>, k: string): string | undefined => (Object.hasOwn(o, k) ? JSON.stringify(o[k]) ?? "undefined" : undefined);
  for (const k of new Set([...Object.keys(pr), ...Object.keys(cr)])) {
    if (!HANDLED_MANIFEST_KEYS.has(k) && (k === "__proto__" || own(pr, k) !== own(cr, k))) out.push({ kind: "unclassified_manifest_field" });
  }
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
    images: r.images ? (JSON.parse(r.images as string) as ReleaseImages) : null,
  };
}

export function getRelease(db: DatabaseSync, digest: string): ReleaseRow | undefined {
  const row = db.prepare("SELECT * FROM achl_release WHERE scope = ? AND digest = ?").get(SEED_SCOPE, digest) as Record<string, unknown> | undefined;
  return row === undefined ? undefined : rowToRelease(row);
}

// Binds the classified draft to the package that will launch: manifest bytes hash to the digest and equal the
// draft's manifest, and each item's sha256 equals the catalog row and an items/<sha>.md file in the package.
function verifyPackage(db: DatabaseSync, dataDir: string, draft: ReleaseDraft): void {
  const dir = join(dataDir, "packages", draft.digest);
  let bytes: Buffer;
  try {
    bytes = readFileSync(join(dir, "manifest.json"));
  } catch {
    throw new Error("package manifest missing");
  }
  if (sha256Hex(bytes) !== draft.digest) throw new Error("package manifest does not match digest");
  if (JSON.stringify(JSON.parse(bytes.toString("utf8"))) !== JSON.stringify(draft.manifest)) throw new Error("draft manifest differs from package manifest");
  const get = db.prepare("SELECT sha256 FROM achl_catalog_item WHERE scope = ? AND item_ref = ?");
  for (const i of draft.items) {
    const row = get.get(SEED_SCOPE, i.id) as { sha256: string } | undefined;
    if (row && row.sha256 !== i.sha256) throw new Error(`item sha256 differs from catalog: ${i.id}`);
    let text: Buffer;
    try {
      text = readFileSync(join(dir, "items", `${i.sha256}.md`));
    } catch {
      throw new Error(`package item missing: ${i.id}`);
    }
    if (sha256Hex(text) !== i.sha256) throw new Error(`package item sha256 mismatch: ${i.id}`);
  }
}

// The risk class is computed here against the DB-held parent; a draft's own riskClass only counts for a root.
export function createRelease(db: DatabaseSync, draft: ReleaseDraft, dataDir: string): ReleaseRow {
  resolveItems(db, draft); // rejects items/itemIds mismatch, kind mismatch and revoked items
  verifyPackage(db, dataDir, draft);
  if (draft.cell !== GENERAL_CELL) {
    const ident = getCellIdentity(db, draft.cell);
    if (!ident) throw new Error("unregistered cell");
    const bad = manifestMismatch(draft.manifest, ident);
    if (bad) throw new Error(`manifest does not match cell: ${bad}`);
  }
  // A root's own riskClass counts only for bootstrap: a GENERAL_CELL draft or a cell with no deployment row (seed path).
  const bootstrap =
    draft.cell === GENERAL_CELL || getDeployment(db, draft.cell) === undefined;
  let riskClass: RiskClass = draft.parent === null && !bootstrap ? "UNKNOWN" : draft.riskClass;
  if (draft.parent !== null) {
    const parent = getRelease(db, draft.parent);
    if (!parent) throw new Error("unknown parent release");
    riskClass = classifyRisk(diffReleases(db, parent, draft));
  }
  const createdAt = nowMs();
  const studyId = draft.studyId ?? null;
  const evaluationId = draft.evaluationId ?? null;
  db.prepare(
    "INSERT INTO achl_release(scope, digest, parent, cell, manifest, item_ids, risk_class, status, study_id, evaluation_id, created_at, images) VALUES (?, ?, ?, ?, ?, ?, ?, 'candidate', ?, ?, ?, ?)",
  ).run(
    SEED_SCOPE,
    draft.digest,
    draft.parent,
    draft.cell,
    JSON.stringify(draft.manifest),
    JSON.stringify(draft.itemIds),
    riskClass,
    studyId,
    evaluationId,
    createdAt,
    draft.images ? JSON.stringify(draft.images) : null,
  );
  return {
    digest: draft.digest,
    parent: draft.parent,
    cell: draft.cell,
    manifest: draft.manifest,
    itemIds: draft.itemIds,
    riskClass,
    status: "candidate",
    studyId,
    evaluationId,
    createdAt,
    images: draft.images ?? null,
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
    SEED_SCOPE,
    entry.actor,
    entry.policy ?? null,
    entry.reasons === undefined ? null : JSON.stringify(entry.reasons),
    entry.digests === undefined ? null : JSON.stringify(entry.digests),
    entry.revision ?? null,
    nowMs(),
  );
}

// Allowed status edges (FR-REL-04). `rejected` is terminal. A suspended release leaves suspension only through
// reactivateRelease, which needs an explicit admin approval. `retired` returns to `stable` only as a rollback, and only
// when restorable() holds (no revoked item, lineage intact); revokeItem and erasure suspend retired releases too.
export const TRANSITIONS: Record<ReleaseStatus, readonly ReleaseStatus[]> = {
  candidate: ["evaluating", "held", "review", "rejected", "canary", "stable", "suspended"],
  evaluating: ["held", "review", "rejected", "canary", "suspended"],
  held: ["evaluating", "rejected", "suspended"],
  review: ["canary", "rejected", "suspended"],
  canary: ["stable", "suspended"],
  stable: ["retired", "suspended"],
  retired: ["stable", "suspended"],
  suspended: [],
  rejected: [],
};

// One audited status write. `allowed` is the edge table the caller is permitted to use: TRANSITIONS for everyone,
// plus the single suspended -> review edge for reactivateRelease. Joins the caller's transaction (tx nests).
function moveRelease(db: DatabaseSync, digest: string, status: ReleaseStatus, actor: string, reasons: string[], policy: string | undefined, allowed: Partial<Record<ReleaseStatus, readonly ReleaseStatus[]>>): void {
  if (!RELEASE_STATUSES.includes(status)) throw new Error("unknown release status");
  tx(db, () => {
    const cur = getRelease(db, digest);
    if (!cur) throw new Error("unknown release");
    if (!allowed[cur.status]?.includes(status)) throw new Error(`illegal release transition: ${cur.status} -> ${status}`);
    db.prepare("UPDATE achl_release SET status = ? WHERE scope = ? AND digest = ?").run(status, SEED_SCOPE, digest);
    audit(db, { actor, policy, reasons, digests: [digest] });
  });
}

// The only writer of achl_release.status besides reactivateRelease: checks TRANSITIONS and writes one audit row.
export function setReleaseStatus(db: DatabaseSync, digest: string, status: ReleaseStatus, actor: string, reasons: string[], policy?: string): void {
  moveRelease(db, digest, status, actor, reasons, policy, TRANSITIONS);
}

// The only way out of `suspended` (FR-REL-04): an explicit, audited admin approval moves it to `review`.
export function reactivateRelease(db: DatabaseSync, digest: string, actor: string): void {
  tx(db, () => {
    const cur = getRelease(db, digest);
    if (!cur || cur.status !== "suspended") throw new Error("not a suspended release");
    if (!servableContent(db, cur)) throw new Error("release_not_restorable");
    moveRelease(db, digest, "review", actor, ["ADMIN_APPROVED_REACTIVATION"], undefined, { suspended: ["review"] });
  });
}

// True when a retired release may serve again (rollback or erasure fallback): every item still approved, the study and
// evaluation evidence still present, and no suspended ancestor.
export function restorable(db: DatabaseSync, digest: string): boolean {
  const r = getRelease(db, digest);
  if (r === undefined || r === null || r.status !== "retired" || !servableContent(db, r)) return false;
  for (let p = r.parent, hops = 0; p !== null && hops < 100; hops++) {
    const parent = getRelease(db, p);
    if (!parent) break;
    if (parent.status === "suspended") return false;
    p = parent.parent;
  }
  return true;
}

// The release's own content only (items approved, study/evaluation rows present), shared by every path that (re)admits a
// release. Ancestors are not checked: a revoked item in a retired ancestor must not block clean descendants. Ids and enums only (AR-1).
export function servableContent(db: DatabaseSync, r: NonNullable<ReturnType<typeof getRelease>>): boolean {
  for (const id of r.itemIds) {
    const it = db.prepare("SELECT status FROM achl_catalog_item WHERE scope = ? AND item_ref = ?").get(SEED_SCOPE, id) as { status: string } | undefined;
    if (!it || it.status === "revoked" || it.status === "suspended") return false;
  }
  if (r.studyId !== null && db.prepare("SELECT 1 FROM achl_study WHERE id = ?").get(r.studyId) === undefined) return false;
  if (r.evaluationId !== null && db.prepare("SELECT 1 FROM achl_evaluation WHERE id = ?").get(r.evaluationId) === undefined) return false;
  return true;
}

// Marks the item revoked and suspends every release that references it, retired ones included (a rollback must never
// serve a revoked item). Held and rejected releases keep their status.
// ponytail: linear scan of all releases in scope; add an item_ids index if the release count grows.
const SUSPENDABLE = ["candidate", "evaluating", "review", "canary", "stable", "retired"];
export function revokeItem(db: DatabaseSync, itemId: string): void {
  tx(db, () => {
    db.prepare("UPDATE achl_catalog_item SET status = 'revoked' WHERE scope = ? AND item_ref = ?").run(SEED_SCOPE, itemId);
    const rows = db.prepare("SELECT digest, item_ids, status FROM achl_release WHERE scope = ?").all(SEED_SCOPE) as {
      digest: string;
      item_ids: string;
      status: string;
    }[];
    const hit = rows
      .filter((r) => SUSPENDABLE.includes(r.status) && (JSON.parse(r.item_ids) as string[]).includes(itemId))
      .map((r) => r.digest);
    for (const digest of hit) setReleaseStatus(db, digest, "suspended", "system", ["ITEM_REVOKED"]);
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

// The deployment row of a cell: the one reader of achl_deployment. Writes go only through casDeployment.
export interface DepRow {
  cell: string;
  revision: number;
  stable_digest: string | null;
  candidate_digest: string | null;
  previous_stable_digest: string | null;
  percent: number;
  stage_started_at: number | null;
  threshold_profile: string;
  cohort_salt: string;
}

export function getDeployment(db: DatabaseSync, cell: string, scope: string = SEED_SCOPE): DepRow | undefined {
  return db.prepare("SELECT * FROM achl_deployment WHERE scope = ? AND cell = ?").get(scope, cell) as unknown as DepRow | undefined;
}

// Every deployment row of the scope; `canaryOnly` keeps the cells that have a candidate in flight.
export function listDeployments(db: DatabaseSync, canaryOnly = false, scope: string = SEED_SCOPE): DepRow[] {
  return db
    .prepare(`SELECT * FROM achl_deployment WHERE scope = ?${canaryOnly ? " AND candidate_digest IS NOT NULL" : ""}`)
    .all(scope) as unknown as DepRow[];
}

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
      ).run(SEED_SCOPE, cell, createHash("sha256").update(`${cell}:${nowMs()}:${Math.random()}`).digest("hex").slice(0, 32));
    }
    const keys = (Object.keys(patch) as (keyof DeploymentPatch)[]).filter((k) => patch[k] !== undefined);
    for (const k of keys) if (!Object.hasOwn(DEPLOYMENT_COLUMNS, k)) throw new Error(`unknown deployment column: ${k}`);
    const sets = [...keys.map((k) => `${DEPLOYMENT_COLUMNS[k]} = ?`), "revision = revision + 1"].join(", ");
    const r = db
      .prepare(`UPDATE achl_deployment SET ${sets} WHERE scope = ? AND cell = ? AND revision = ?`)
      .run(...keys.map((k) => patch[k] as string | number | null), SEED_SCOPE, cell, expectedRevision);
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
  // A rejected or held decision carries no evidence source, whatever the evidence module found (contract: evidenceSource "none").
  const none = { evidenceSource: "none" as const };
  if (policyValid === false) return { ...base, ...none, decision: "hold" };
  if (risk === "R3") return { ...withReason("R3_NO_ACHL_PACKAGE"), ...none, decision: "reject" };
  if (risk === "UNKNOWN") return { ...withReason("UNKNOWN_DIFF_HOLD"), ...none, decision: "hold" };
  if (evidence.decision !== "eligible") return { ...base, ...none, decision: evidence.decision };
  if (risk === "R2") return { ...base, decision: "review" };
  return {
    ...base,
    decision: "eligible",
    allowAutoPackage: true,
    officialCoverageContributed: evidence.evidenceSource === "official_and_internal",
  };
}

// ---- general-release authorization -------------------------------------------------------------

export const GENERAL_CELL = "general";

// Records the identity behind a cell key so resolution can check release compatibility (admin/seed only).
export function registerCell(db: DatabaseSync, cell: string, identity: CellIdentity): void {
  if (cellKey(identity) !== cell) throw new Error("cell key does not match identity");
  db.prepare("INSERT OR REPLACE INTO achl_meta(key, value) VALUES (?, ?)").run(`cell:${cell}`, JSON.stringify(identity));
}

export function getCellIdentity(db: DatabaseSync, cell: string): CellIdentity | undefined {
  const row = db.prepare("SELECT value FROM achl_meta WHERE key = ?").get(`cell:${cell}`) as { value: string } | undefined;
  return row === undefined ? undefined : (JSON.parse(row.value) as CellIdentity);
}

// Names the first manifest field of a release that does not match the cell, or null when compatible.
export function manifestMismatch(manifest: PackageManifest, cell: CellIdentity): string | null {
  for (const f of ["family", "profile", "image", "policy"] as const) if (manifest[f] !== cell[f]) return f;
  return null;
}

// A release is servable for a cell only if it belongs to that cell, has the wanted status and its manifest matches the cell identity.
export function liveRelease(db: DatabaseSync, cell: string, digest: string, status: "canary" | "stable"): ReleaseRow | undefined {
  const r = getRelease(db, digest);
  if (!r || r.status !== status || r.cell !== cell) return undefined;
  const ident = getCellIdentity(db, cell);
  return ident && manifestMismatch(r.manifest, ident) === null ? r : undefined;
}

// Admin/seed only: lets the cell fall back to a release published under the general cell.
// resolve.ts serves nothing from the general arm without this row.
export function authorizeGeneral(db: DatabaseSync, cell: string, releaseId: string): void {
  const ident = getCellIdentity(db, cell);
  if (!ident) throw new Error("unregistered cell");
  const rel = getRelease(db, releaseId);
  if (!rel) throw new Error("unknown release");
  if (rel.cell !== GENERAL_CELL) throw new Error("not a general release");
  const bad = manifestMismatch(rel.manifest, ident);
  if (bad) throw new Error(`general release does not match cell: ${bad}`);
  const tpl = (db.prepare("SELECT body FROM achl_template WHERE scope = ? AND revision = ?").all(SEED_SCOPE, ident.templateRevision) as { body: string }[]).some((r) => {
    const b = JSON.parse(r.body) as { family?: string; language?: string };
    return b.family === ident.family && b.language === ident.language;
  });
  if (!tpl) throw new Error("unknown template revision for cell");
  tx(db, () => {
    db.prepare("INSERT OR REPLACE INTO achl_meta(key, value) VALUES (?, ?)").run(`general:${cell}`, releaseId);
    audit(db, { actor: "admin", reasons: ["GENERAL_AUTHORIZED", cell], digests: [releaseId] });
  });
}

// ---- catalog blobs and seed baseline -----------------------------------------------------------

const sha256Hex = (b: Buffer): string => createHash("sha256").update(b).digest("hex");

// Content-addressed fragment store: data/catalog/<sha256>. Atomic (temp + rename); an existing blob must match its name.
export function storeFragment(dataDir: string, bytes: Buffer): string {
  const sha = sha256Hex(bytes);
  const dir = join(dataDir, "catalog");
  const dest = join(dir, sha);
  mkdirSync(dir, { recursive: true });
  const verify = (): void => {
    if (sha256Hex(readFileSync(dest)) !== sha) throw new Error(`catalog blob corrupt: ${sha}`);
  };
  if (existsSync(dest)) {
    verify();
    return sha;
  }
  const tmp = join(dir, `.tmp-${process.pid}-${nowMs()}-${Math.random().toString(36).slice(2)}`);
  try {
    writeFileSync(tmp, bytes);
    renameSync(tmp, dest);
  } catch (e) {
    rmSync(tmp, { force: true });
    if (!existsSync(dest)) throw e;
  }
  verify();
  return sha;
}

// Author's call: the seed tool lists and limits. Full = the template ceiling; narrowed drops one tool per family,
// staying inside the ceiling and the Rust ACHL-accepted set (read, write, edit, grep, find, ls, update_plan).
const FULL_TOOLS = ["read", "write", "edit", "grep", "find", "ls"];
export const SEED_TOOLS: Record<Family, { full: string[]; narrowed: string[] }> = {
  jobbench_professional: { full: FULL_TOOLS, narrowed: ["read", "write", "edit", "grep", "ls"] },
  lab_legal: { full: FULL_TOOLS, narrowed: ["read", "write", "grep", "find", "ls"] },
  workbuddy_office: { full: FULL_TOOLS, narrowed: ["read", "write", "grep", "ls"] },
  workbuddy_web: { full: FULL_TOOLS, narrowed: ["read", "write", "edit", "ls"] },
  workbuddy_code: { full: FULL_TOOLS, narrowed: ["read", "edit", "grep", "find", "ls"] },
};
// Author's call: default limits (turns / repairs / toolCalls) per family.
export const SEED_LIMITS: Record<Family, { turns: number; repairs: 0 | 1; delegates: 0; toolCalls: number }> = {
  jobbench_professional: { turns: 20, repairs: 1, delegates: 0, toolCalls: 60 },
  lab_legal: { turns: 20, repairs: 1, delegates: 0, toolCalls: 60 },
  workbuddy_office: { turns: 24, repairs: 1, delegates: 0, toolCalls: 80 },
  workbuddy_web: { turns: 16, repairs: 1, delegates: 0, toolCalls: 50 },
  workbuddy_code: { turns: 30, repairs: 1, delegates: 0, toolCalls: 100 },
};

// Author's call: policy rev. The solver profile is no constant: it is `<providerId>/<modelId>@<routeRevision>` of a
// qualified achl_route (SPEC-ACHL-001 §465), and the same string is manifest.profile and the launch RouteBinding.profileId
// (Rust: route.profile_id == manifest.profile). The image always comes from Settings.achlImage.
export const ACHL_POLICY = "default-policy";

export const routeProfile = (providerId: string, model: string, revision: number | string): string => `${providerId}/${model}@${revision}`;

export interface QualifiedRoute {
  providerId: string;
  revision: number;
  profile: string;
}

/** Latest-revision routes that are qualified, with the provider's current model. No qualified route = nothing to learn on. */
export function qualifiedRoutes(db: DatabaseSync): QualifiedRoute[] {
  const rows = db
    .prepare(
      `SELECT r.provider_id, r.route_revision, p.model FROM achl_route r JOIN providers p ON p.id = r.provider_id
        WHERE r.scope = ? AND r.qualification IN ('live-qualified', 'mocked', 'mocked_ok') AND (r.model_id IS NULL OR r.model_id = p.model)
          AND r.route_revision = (SELECT MAX(route_revision) FROM achl_route WHERE scope = r.scope AND provider_id = r.provider_id)
        ORDER BY r.provider_id`,
    )
    .all(SEED_SCOPE) as { provider_id: string; route_revision: number; model: string }[];
  return rows.map((r) => ({ providerId: r.provider_id, revision: r.route_revision, profile: routeProfile(r.provider_id, r.model, r.route_revision) }));
}

/** The solver of a cell = the provider whose qualified latest route is the cell's pinned profile; null when the route was un-qualified, revised or its model changed. */
export function cellSolver(db: DatabaseSync, cell: string): string | null {
  const ident = getCellIdentity(db, cell);
  return (ident && qualifiedRoutes(db).find((r) => r.profile === ident.profile)?.providerId) ?? null;
}

export interface SeedEnv {
  image: string; // Settings.achlImage
  checkerImage?: string; // Settings.checkerImage; recorded on the seeded releases with `image`
  profile?: string; // seed this profile only; omitted = every qualified route
  policy?: string;
  thresholdProfile?: string; // only used when a deployment row is first created
}

export function seedCellIdentity(t: Pick<Template, "family" | "revision" | "language">, env: SeedEnv & { profile: string }): CellIdentity {
  return { scope: SEED_SCOPE, family: t.family, templateRevision: t.revision, language: t.language, profile: env.profile, image: env.image, policy: env.policy ?? ACHL_POLICY };
}

const DEFAULT_SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));

// Per seed cell: first stable release built from the seed catalog, the baseline:<cell> meta row and deployment
// revision 1. Run after seedAchl. Idempotent; never resurrects a suspended release.
export function seedBaselineReleases(db: DatabaseSync, dataDir: string, env: SeedEnv, rootDir: string = DEFAULT_SEED_ROOT): void {
  const doc = JSON.parse(readFileSync(join(rootDir, "templates.json"), "utf8")) as { templates: Template[] };
  const row = db.prepare("SELECT sha256 FROM achl_catalog_item WHERE scope = ? AND item_ref = ?");
  const texts = new Map<string, string>();
  for (const e of SEED_CATALOG) {
    const buf = readFileSync(join(rootDir, "catalog", e.family, e.file));
    const have = row.get(SEED_SCOPE, e.ref) as { sha256: string } | undefined;
    if (!have) throw new Error(`seed item missing from catalog: ${e.ref}`);
    if (have.sha256 !== sha256Hex(buf)) throw new Error(`seed fragment sha256 mismatch: ${e.ref}`);
    storeFragment(dataDir, buf);
    texts.set(e.ref, buf.toString("utf8"));
  }
  const profiles = env.profile ? [env.profile] : qualifiedRoutes(db).map((r) => r.profile);
  for (const profile of profiles) for (const t of doc.templates) {
    const ident = seedCellIdentity(t, { ...env, profile });
    const cell = cellKey(ident);
    registerCell(db, cell, ident);
    const prompt = SEED_CATALOG.find((e) => e.family === t.family && e.kind === "prompt")!;
    const skill = SEED_CATALOG.find((e) => e.family === t.family && e.kind === "skill")!;
    const built = buildPackage(dataDir, {
      release: `${t.family}-baseline-1`,
      family: t.family,
      profile: ident.profile,
      image: ident.image,
      policy: ident.policy,
      promptId: prompt.ref,
      skillId: skill.ref,
      active: SEED_TOOLS[t.family].full,
      deferred: [],
      checks: t.requiredChecks,
      limits: SEED_LIMITS[t.family],
      items: [
        { id: prompt.ref, kind: "prompt", text: texts.get(prompt.ref)! },
        { id: skill.ref, kind: "skill", text: texts.get(skill.ref)! },
      ],
    });
    let rel = getRelease(db, built.digest);
    if (!rel) {
      rel = createRelease(db, {
        digest: built.digest,
        parent: null,
        cell,
        manifest: JSON.parse(readFileSync(join(built.dir, "manifest.json"), "utf8")) as PackageManifest,
        itemIds: [prompt.ref, skill.ref],
        items: built.entries.map((e) => ({ id: e.id, kind: e.kind, sha256: e.sha256 })),
        riskClass: "R1",
        ...(env.checkerImage ? { images: { sandbox: env.image, checker: env.checkerImage } } : {}),
      }, dataDir);
    }
    if (rel.status === "candidate") setReleaseStatus(db, built.digest, "stable", "system", ["BASELINE_SEED"]);
    db.prepare("INSERT OR IGNORE INTO achl_meta(key, value) VALUES (?, ?)").run(`baseline:${cell}`, built.digest);
    const dep = getDeployment(db, cell);
    if (!dep) casDeployment(db, cell, 0, { stableDigest: built.digest, ...(env.thresholdProfile ? { thresholdProfile: env.thresholdProfile } : {}) });
  }
}

// ---- candidate qualification (the BE's decision on a learner's candidate; the HTTP layer only parses and maps errors) ----

// Baseline and candidate outcomes on every holdout fixture, from the BE's own records; null when any is missing (or the digest is the parent).
export function holdoutVerdicts(db: DatabaseSync, study: StudyRow, family: string, digest: string): { fixtureId: string; baseline: boolean; candidate: boolean }[] | null {
  const ids = listFixtures(db, { family: family as never, split: "holdout", status: "approved" }).map((f) => f.id);
  if (ids.length === 0 || digest === study.parent_digest) return null;
  // Every attempt counts, never just the latest: the baseline passes if any attempt did, the candidate only if all did.
  // A candidate that failed once where the baseline ever passed is a regression, however often it was retried.
  const all = db.prepare("SELECT pinned_identities FROM achl_evaluation WHERE scope = ? AND study_id = ? AND arm = ? AND fixture_id = ? AND accepted = 0");
  const ok = (arm: string, fixtureId: string): boolean | null => {
    const rows = all.all(SEED_SCOPE, study.id, arm, fixtureId) as { pinned_identities: string }[];
    if (rows.length === 0) return null;
    // Only quality verdicts count: an attempt that ended in an infrastructure code (CAPACITY, TIMEOUT, ...) says nothing about the package.
    const codes = rows.map((r) => (JSON.parse(r.pinned_identities) as { code?: string }).code ?? "UNKNOWN").filter((c) => c === "OK" || classify("failed", c).outcome === "failed");
    if (codes.length === 0) return null;
    const passed = codes.map((c) => c === "OK");
    return arm === "parent" ? passed.some(Boolean) : passed.every(Boolean);
  };
  const out: { fixtureId: string; baseline: boolean; candidate: boolean }[] = [];
  for (const fixtureId of ids) {
    const baseline = ok("parent", fixtureId);
    const candidate = ok(`cand:${digest}`, fixtureId);
    if (baseline === null || candidate === null) return null;
    out.push({ fixtureId, baseline, candidate });
  }
  return out;
}

export interface CandidateInput {
  study: StudyRow;
  parent: ReleaseRow;
  ident: CellIdentity;
  blockers: string[]; // learner-reported code, plugin or unknown content: never packaged
  items: { id: string; sha256: string }[];
  pkg: PackageInput | null; // null when blockers is not empty
  evaluationId: string;
  evidence: EvidenceDecision;
  suites: Record<string, string>;
  onDigest?: (digest: string) => void; // called as soon as the digest is known, so a refusal can still be audited against it
}

const decisionStatus = (d: "eligible" | "hold" | "reject" | "review"): ReleaseStatus | null =>
  d === "eligible" ? null : d === "review" ? "review" : d === "hold" ? "held" : "rejected"; // eligible stays `candidate`: canary-ready, and audited

// Builds the package, rechecks the learner's evidence, writes the release and its decision in one transaction and returns
// the resulting status. Throws ApiError (409 server_regression / release_held / candidate_refused, 422 invalid_draft).
export function qualifyCandidate(db: DatabaseSync, settings: Settings, c: CandidateInput): { digest: string; status: ReleaseStatus; riskClass: RiskClass } {
  const { study, parent, ident, evaluationId, evidence, suites } = c;
  const sha = (x: string): string => createHash("sha256").update(x, "utf8").digest("hex");
  let built: ReturnType<typeof buildPackage> | undefined;
  if (c.pkg) {
    try {
      built = buildPackage(settings.dataDir, c.pkg);
    } catch (e) {
      if (e instanceof ApiError) throw e;
      throw new ApiError(422, "invalid_draft");
    }
  }
  const digest = built ? built.digest : sha(JSON.stringify([parent.digest, [...c.blockers].sort(), c.items.map((i) => [i.id, i.sha256]).sort()]));
  c.onDigest?.(digest);

  // Evidence integrity, rechecked here: the learner's own verdict is never enough.
  const reasons: string[] = [];
  if ((getDeployment(db, study.cell)?.stable_digest ?? null) !== study.parent_digest) reasons.push("STALE_PARENT_RELEASE");
  if (c.pkg) {
    // Scripts, plugins and unknown content are never packaged, so they need no evaluation: they are rejected or held on risk alone.
    const ev = db.prepare("SELECT pinned_identities FROM achl_evaluation WHERE scope = ? AND id = ? AND study_id = ? AND arm = 'paired' AND accepted = 1").get(SEED_SCOPE, evaluationId, study.id) as
      | { pinned_identities: string }
      | undefined;
    if (!ev) reasons.push("EVALUATION_MISSING");
    else {
      const pin = JSON.parse(ev.pinned_identities) as { parentDigest?: string; packageDigest?: string };
      if (pin.parentDigest !== study.parent_digest) reasons.push("STALE_PARENT_RELEASE");
      if (pin.packageDigest !== digest) reasons.push("EVALUATION_MISMATCH");
    }
    const served = holdoutVerdicts(db, study, ident.family, digest);
    if (!served) reasons.push("EVIDENCE_INCOMPLETE");
    // The learner's evidence block is not the authority: a pair the BE recorded as baseline-pass / candidate-fail is a regression.
    else if (evidence.decision === "eligible" && served.some((v) => v.baseline && !v.candidate)) throw new ApiError(409, "server_regression");
  }
  if (parent.manifest.policy !== ident.policy) reasons.push("POLICY_MISMATCH");
  const gates = ["L0", "L1", "L2"].map((k) => suites[k]);
  const gateFailed = gates.includes("FAIL");
  if (gateFailed) reasons.push("GATE_FAILED");
  if (gates.some((g) => g !== "PASS" && g !== "FAIL")) reasons.push("EVIDENCE_INCOMPLETE"); // a missing gate is not a pass (§4.3)
  const checked: EvidenceDecision = {
    ...evidence,
    policyValid: evidence.policyValid && !reasons.some((r) => r !== "GATE_FAILED"),
    decision: gateFailed && evidence.decision === "eligible" ? "reject" : evidence.decision,
    reasonCodes: [...new Set([...evidence.reasonCodes, ...reasons])],
  };
  const profile = getDeployment(db, study.cell)?.threshold_profile ?? settings.thresholdProfile;
  const record = (risk: RiskClass): QualificationReply => {
    const reply = finalDecision(risk, checked);
    audit(db, { actor: "learner", policy: profile, reasons: [`DECISION_${reply.decision.toUpperCase()}`, `RISK_${reply.riskClass}`, ...reply.reasonCodes], digests: [digest] });
    return reply;
  };

  let status: ReleaseStatus;
  let reply: QualificationReply;
  if (!built) {
    reply = tx(db, () => record(classifyRisk(c.blockers.map((kind) => ({ kind })))));
    status = decisionStatus(reply.decision) ?? "candidate";
  } else {
    const pkgBuilt = built;
    const manifest = JSON.parse(readFileSync(join(pkgBuilt.dir, "manifest.json"), "utf8")) as ReleaseRow["manifest"];
    try {
      // The release row and its decision commit together: a failure leaves neither (never a canary-ready release without a decision).
      ({ reply, status } = tx(db, () => {
        let rel = getRelease(db, digest);
        if (!rel) {
          const ins = db.prepare(
            "INSERT OR IGNORE INTO achl_catalog_item(scope, item_ref, kind, sha256, bytes, profile, language, triggers, status, origin_study) VALUES (?, ?, ?, ?, ?, 'any', ?, NULL, 'candidate', ?)",
          );
          for (const e of pkgBuilt.entries) ins.run(SEED_SCOPE, e.id, e.kind, e.sha256, e.bytes, ident.language, study.id);
          rel = createRelease(
            db,
            {
              digest,
              parent: parent.digest,
              cell: study.cell,
              manifest,
              itemIds: pkgBuilt.entries.map((e) => e.id),
              items: pkgBuilt.entries.map((e) => ({ id: e.id, kind: e.kind, sha256: e.sha256 })),
              riskClass: "UNKNOWN", // ignored: createRelease computes the class from the DB parent
              studyId: study.id,
              evaluationId,
              images: { sandbox: settings.achlImage, checker: settings.checkerImage },
            },
            settings.dataDir,
          );
        }
        const r = record(rel.riskClass);
        let st: ReleaseStatus = rel.status;
        const next = decisionStatus(r.decision);
        // A candidate moves on its decision; eligible leaves it a canary-ready candidate. A held release never goes back to
        // candidate/review (TRANSITIONS.held, spec §4.3 Held -> Evaluating only): the same digest is refused, and a
        // learner with new evidence must submit a changed package, which is a new release.
        if (rel.status === "candidate" || rel.status === "held") {
          const to: ReleaseStatus = next ?? "candidate";
          if (rel.status === "held" && (to === "candidate" || to === "review")) throw new ApiError(409, "release_held");
          if (to !== rel.status) setReleaseStatus(db, digest, to, "learner", [`STATUS_${to.toUpperCase()}`]);
          st = to;
        }
        return { reply: r, status: st };
      }));
    } catch (e) {
      if (e instanceof ApiError) throw e;
      throw new ApiError(409, "candidate_refused");
    }
  }
  const put = db.prepare("INSERT OR REPLACE INTO achl_suite_result(scope, suite, cell, candidate, status, proof, retries) VALUES (?, ?, ?, ?, ?, NULL, 0)");
  for (const [suite, st] of Object.entries(suites)) put.run(SEED_SCOPE, suite, study.cell, digest, st);
  return { digest, status, riskClass: reply.riskClass };
}
