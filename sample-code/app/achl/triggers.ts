import { createHmac, randomBytes, randomUUID } from "node:crypto";
import type { DatabaseSync } from "node:sqlite";
import { tx } from "./db.js";
import { unreconciledUnknowns } from "./budget.js";
import type { Settings } from "../config.js";
import { ApiError } from "../store.js";
import { listFixtures, SEED_SCOPE } from "./fixtures.js";
import { GENERAL_CELL, cellSolver, getCellIdentity, getDeployment } from "./releases.js";

export const THRESHOLDS = {
  production: { days: 7, eligible: 100, failures: 10 },
  local: { days: 7, eligible: 10, failures: 3 },
} as const;
export type Profile = keyof typeof THRESHOLDS;

// Rate rule, identical in both profiles: failures * 20 >= eligible (5 %).
const RATE_DENOMINATOR = 20;
const DAY_MS = 86_400_000;
const LEARNING_BUDGET_KIND = "study";

export interface Trigger {
  studyKey: string;
  scope: string;
  cell: string;
  cellRef: string;
  parent: string;
  code: string;
  window: string;
  fixtureRev: number;
  eligible: number;
  failures: number;
  excluded: number;
}

export interface NeedsFixture {
  scope: string;
  cell: string;
  parent: string;
  code: string;
  status: "needs_fixture";
}

export function utcDay(ms: number): string {
  return new Date(ms).toISOString().slice(0, 10);
}

// Opaque cell reference: HMAC of the cell under a server secret kept in achl_meta.
function cellRefOf(db: DatabaseSync, cell: string): string {
  db.prepare("INSERT OR IGNORE INTO achl_meta(key, value) VALUES ('cell_ref_key', ?)").run(randomBytes(32).toString("hex"));
  const key = (db.prepare("SELECT value FROM achl_meta WHERE key = 'cell_ref_key'").get() as { value: string }).value;
  return createHmac("sha256", Buffer.from(key, "hex")).update(cell).digest("hex");
}

interface Candidate {
  scope: string;
  cell: string;
  parent: string;
  code: string;
  eligible: number;
  failures: number;
  excluded: number;
}

// Per (scope, cell, release, code) over complete UTC days 1..days ago. Scopes and releases are never pooled.
function candidates(db: DatabaseSync, profile: Profile, nowMs: number): Candidate[] {
  const t = THRESHOLDS[profile];
  const newest = utcDay(nowMs - DAY_MS);
  const oldest = utcDay(nowMs - t.days * DAY_MS);
  const totals = db
    .prepare(
      `SELECT scope, cell, release_digest AS parent,
              SUM(CASE WHEN outcome IN ('verified', 'failed') THEN runs ELSE 0 END) AS eligible,
              SUM(CASE WHEN outcome = 'excluded' THEN runs ELSE 0 END) AS excluded
         FROM achl_bucket WHERE day BETWEEN ? AND ? AND origin <> 'eval' GROUP BY scope, cell, release_digest`,
    )
    .all(oldest, newest) as { scope: string; cell: string; parent: string; eligible: number; excluded: number }[];
  const failed = db
    .prepare(
      `SELECT scope, cell, release_digest AS parent, code, SUM(runs) AS failures
         FROM achl_bucket WHERE day BETWEEN ? AND ? AND origin <> 'eval' AND outcome = 'failed' GROUP BY scope, cell, release_digest, code`,
    )
    .all(oldest, newest) as { scope: string; cell: string; parent: string; code: string; failures: number }[];
  const byRelease = new Map(totals.map((r) => [`${r.scope}\u0000${r.cell}\u0000${r.parent}`, r]));
  return failed.flatMap((f) => {
    const tot = byRelease.get(`${f.scope}\u0000${f.cell}\u0000${f.parent}`);
    if (!tot) return [];
    return [{ scope: f.scope, cell: f.cell, parent: f.parent, code: f.code, eligible: tot.eligible, failures: f.failures, excluded: tot.excluded }];
  });
}

function meetsProfile(c: { eligible: number; failures: number }, profile: Profile): boolean {
  const t = THRESHOLDS[profile];
  return c.eligible >= t.eligible && c.failures >= t.failures && c.failures * RATE_DENOMINATOR >= c.eligible;
}

// Latest approved fixture revision that covers the code, or null when none exists.
function approvedFixtureRev(db: DatabaseSync, code: string): number | null {
  const revs = listFixtures(db, { status: "approved" })
    .filter((f) => f.codes.includes(code))
    .map((f) => f.revision);
  return revs.length === 0 ? null : Math.max(...revs);
}

// Returns qualifying triggers ranked by failures (desc) then code (asc). Cells with no approved fixture are reported by needsFixture instead.
export function findTriggers(db: DatabaseSync, profile: Profile, nowMs: number): Trigger[] {
  const window = `${utcDay(nowMs - THRESHOLDS[profile].days * DAY_MS)}..${utcDay(nowMs - DAY_MS)}`;
  const out: Trigger[] = [];
  for (const c of candidates(db, profile, nowMs)) {
    if (!meetsProfile(c, profile)) continue;
    const fixtureRev = approvedFixtureRev(db, c.code);
    if (fixtureRev === null) continue;
    out.push({
      studyKey: `${c.scope}:${c.cell}:${c.parent}:${c.code}:${window}:${fixtureRev}`,
      scope: c.scope,
      cell: c.cell,
      cellRef: cellRefOf(db, c.cell),
      parent: c.parent,
      code: c.code,
      window,
      fixtureRev,
      eligible: c.eligible,
      failures: c.failures,
      excluded: c.excluded,
    });
  }
  return out.sort((a, b) => b.failures - a.failures || (a.code < b.code ? -1 : a.code > b.code ? 1 : 0));
}

// Cells that meet the profile thresholds but have no approved fixture for the failing code.
export function needsFixture(db: DatabaseSync, profile: Profile, nowMs: number): NeedsFixture[] {
  return candidates(db, profile, nowMs)
    .filter((c) => meetsProfile(c, profile) && approvedFixtureRev(db, c.code) === null)
    .map((c) => ({ scope: c.scope, cell: c.cell, parent: c.parent, code: c.code, status: "needs_fixture" as const }));
}

export type AdmitReason =
  | "CELL_IN_CANARY"
  | "ACTIVE_STUDY_EXISTS"
  | "STUDY_ALREADY_RECORDED"
  | "NO_BUDGET_NO_PAID_WORK"
  | "INVALID_BUDGET_VALUES"
  | "BUDGET_EXCEEDED"
  | "BELOW_SCOPED_THRESHOLD";

export type AdmitResult =
  | { admitted: true; studyId: string }
  | { admitted: false; disposition: "suppressed" | "denied" | "no_study"; reason: AdmitReason };

function refuse(disposition: "suppressed" | "denied" | "no_study", reason: AdmitReason): AdmitResult {
  return { admitted: false, disposition, reason };
}

function liveStudyExists(db: DatabaseSync, scope: string, cell: string): boolean {
  return db.prepare("SELECT 1 FROM achl_study WHERE scope = ? AND cell = ? AND status IN ('leased', 'reproduced')").get(scope, cell) !== undefined;
}

function spentMicro(db: DatabaseSync, scope: string): number {
  return (db.prepare("SELECT COALESCE(SUM(amount_micro), 0) AS s FROM achl_charge WHERE scope = ?").get(scope) as { s: number }).s;
}

// A cell with a candidate in canary: the one predicate behind admitStudy's `inCanary` (production and the contract driver).
export function cellInCanary(db: DatabaseSync, scope: string, cell: string): boolean {
  return getDeployment(db, cell, scope)?.candidate_digest != null;
}

// Admits one study for a trigger, or says why not. `profile` sets the floor the trigger must still meet (production by default).
export function admitStudy(
  db: DatabaseSync,
  t: Trigger,
  ctx: { inCanary: boolean; activeStudy: boolean; profile?: Profile },
): AdmitResult {
  if (ctx.inCanary) return refuse("suppressed", "CELL_IN_CANARY");
  if (ctx.activeStudy || liveStudyExists(db, t.scope, t.cell)) return refuse("suppressed", "ACTIVE_STUDY_EXISTS");
  // The cell's deployed profile wins; the caller's profile is only a fallback.
  const dep = getDeployment(db, t.cell, t.scope);
  const profile: Profile = dep && Object.hasOwn(THRESHOLDS, dep.threshold_profile) ? (dep.threshold_profile as Profile) : (ctx.profile ?? "production");
  if (!meetsProfile(t, profile)) return refuse("no_study", "BELOW_SCOPED_THRESHOLD");

  const budget = db.prepare("SELECT ceiling_micro FROM achl_budget WHERE scope = ? AND kind = ?").get(t.scope, LEARNING_BUDGET_KIND) as
    | { ceiling_micro: unknown }
    | undefined;
  if (!budget) return refuse("denied", "NO_BUDGET_NO_PAID_WORK");
  const ceiling = budget.ceiling_micro;
  if (typeof ceiling !== "number" || !Number.isInteger(ceiling) || ceiling < 0) return refuse("denied", "INVALID_BUDGET_VALUES");
  // A study with any unknown charge cannot start new paid work.
  if (unreconciledUnknowns(db, t.scope) > 0) return refuse("denied", "NO_BUDGET_NO_PAID_WORK");
  if (spentMicro(db, t.scope) >= ceiling) return refuse("denied", "BUDGET_EXCEEDED");

  const windowEnd = t.window.split("..")[1] ?? "";
  const natural = db
    .prepare("SELECT 1 FROM achl_study WHERE scope = ? AND cell = ? AND parent_digest = ? AND code = ? AND window_end = ? AND fixture_revision = ?")
    .get(t.scope, t.cell, t.parent, t.code, windowEnd, t.fixtureRev);
  if (natural) return refuse("suppressed", "STUDY_ALREADY_RECORDED");

  const studyId = randomUUID();
  try {
    tx(db, () => {
      db.prepare(
        "INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status, spend_micro) VALUES (?, ?, ?, ?, ?, ?, ?, 'leased', 0)",
      ).run(t.scope, studyId, t.cell, t.parent, t.code, windowEnd, t.fixtureRev);
    });
  } catch (err) {
    // The live-study unique index is the final guard against a race between two admissions.
    const msg = String(err);
    if (/UNIQUE/i.test(msg)) return refuse("suppressed", /achl_study\.code/.test(msg) ? "STUDY_ALREADY_RECORDED" : "ACTIVE_STUDY_EXISTS");
    throw err;
  }
  return { admitted: true, studyId };
}

// ---- study lease (the learner's study row: leased -> reproduced -> a closed status) -----------------------------------
// Plain functions over the achl_study table; the internal API only parses requests and maps ApiError to HTTP.

export const LEASE_MS = 30 * 60_000;
export const STUDY_STATUSES = ["reproduced", "unreproduced", "failed", "done"] as const;
export const LIVE = ["leased", "reproduced"];

export interface StudyRow {
  id: string;
  cell: string;
  parent_digest: string;
  code: string;
  status: string;
  lease_expires_at: number | null;
}

export function getStudy(db: DatabaseSync, id: string): StudyRow | undefined {
  return db.prepare("SELECT id, cell, parent_digest, code, status, lease_expires_at FROM achl_study WHERE scope = ? AND id = ?").get(SEED_SCOPE, id) as StudyRow | undefined;
}

export function touchStudy(db: DatabaseSync, now: number, id: string): void {
  db.prepare("UPDATE achl_study SET lease_owner = 'learner', lease_expires_at = ? WHERE scope = ? AND id = ? AND status IN ('leased', 'reproduced')").run(now + LEASE_MS, SEED_SCOPE, id);
}

export const studyLapsed = (s: StudyRow, now: number): boolean => LIVE.includes(s.status) && (s.lease_expires_at ?? 0) <= now;

export function naturalStudy(db: DatabaseSync, t: Trigger): StudyRow | undefined {
  return db
    .prepare("SELECT id, cell, parent_digest, code, status, lease_expires_at FROM achl_study WHERE scope = ? AND cell = ? AND parent_digest = ? AND code = ? AND window_end = ? AND fixture_revision = ?")
    .get(SEED_SCOPE, t.cell, t.parent, t.code, t.window.split("..")[1] ?? "", t.fixtureRev) as StudyRow | undefined;
}

// What a study may be started for now: no canary, no other live study, and no recorded study unless its lease lapsed.
export function startableStudy(db: DatabaseSync, now: number, t: Trigger): boolean {
  if (getDeployment(db, t.cell)?.candidate_digest != null || !getCellIdentity(db, t.cell) || !cellSolver(db, t.cell)) return false;
  const live = db.prepare("SELECT id, status, lease_expires_at FROM achl_study WHERE scope = ? AND cell = ? AND status IN ('leased', 'reproduced')").get(SEED_SCOPE, t.cell) as StudyRow | undefined;
  const nat = naturalStudy(db, t);
  if (live) return nat !== undefined && nat.id === live.id && studyLapsed(nat, now);
  return nat === undefined;
}

// Leases a study for a trigger: admits a new one or takes over the lapsed one. Throws ApiError (409 / 402 / 412) when it cannot.
export function leaseStudy(db: DatabaseSync, settings: Settings, now: number, t: Trigger): string {
  const ident = getCellIdentity(db, t.cell);
  if (!ident || t.cell === GENERAL_CELL) throw new ApiError(409, "no_such_trigger");
  // The solver under study is the cell's pinned profile; a cell whose route was un-qualified, revised or re-modelled has none (FR-MDL-03).
  if (!cellSolver(db, t.cell)) throw new ApiError(412, "solver_unpinned");
  if ((getDeployment(db, t.cell)?.stable_digest ?? null) !== t.parent) throw new ApiError(409, "parent_not_live");
  const nat = naturalStudy(db, t);
  let studyId: string;
  if (nat && studyLapsed(nat, now)) {
    if (cellInCanary(db, SEED_SCOPE, t.cell)) throw new ApiError(409, "CELL_IN_CANARY");
    studyId = nat.id; // the previous learner stopped heartbeating: the same study is leased again
  } else {
    const r = admitStudy(db, t, { inCanary: cellInCanary(db, SEED_SCOPE, t.cell), activeStudy: false, profile: settings.thresholdProfile });
    if (!r.admitted) {
      const paid = r.reason === "BUDGET_EXCEEDED" || r.reason === "NO_BUDGET_NO_PAID_WORK" || r.reason === "INVALID_BUDGET_VALUES";
      throw new ApiError(paid ? 402 : 409, r.reason);
    }
    studyId = r.studyId;
  }
  touchStudy(db, now, studyId);
  return studyId;
}

// PATCH: a heartbeat and/or a status change. `status` is already validated against STUDY_STATUSES.
export function patchStudy(db: DatabaseSync, now: number, s: StudyRow, status: string | undefined, heartbeat: boolean): void {
  if (heartbeat) touchStudy(db, now, s.id); // a heartbeat extends the lease even when the status is unchanged
  if (status === s.status) return; // idempotent
  if (!LIVE.includes(s.status)) throw new ApiError(409, "study_closed");
  if (status === undefined) {
    touchStudy(db, now, s.id); // heartbeat: a lapsed lease can be taken over by leaseStudy, a live one is simply extended
    return;
  }
  if (status === "reproduced") {
    if (s.status !== "leased") throw new ApiError(409, "study_closed");
    // The learner's claim is not evidence: the BE must have recorded a parent-arm rollout of a fixture tagged with the study code that returned it.
    const codes = new Map(listFixtures(db, { status: "approved" }).map((f) => [f.id, f.codes as string[]]));
    const rows = db.prepare("SELECT fixture_id, pinned_identities FROM achl_evaluation WHERE scope = ? AND study_id = ? AND arm = 'parent' AND accepted = 0").all(SEED_SCOPE, s.id) as { fixture_id: string; pinned_identities: string }[];
    if (!rows.some((r) => codes.get(r.fixture_id)?.includes(s.code) && (JSON.parse(r.pinned_identities) as { code?: string }).code === s.code)) throw new ApiError(409, "reproduction_unverified");
  }
  db.prepare("UPDATE achl_study SET status = ?, lease_expires_at = ? WHERE scope = ? AND id = ? AND status IN ('leased', 'reproduced')").run(status, now + LEASE_MS, SEED_SCOPE, s.id);
}
