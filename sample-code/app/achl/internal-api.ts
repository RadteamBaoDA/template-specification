import { createHash, createHmac, randomUUID, timingSafeEqual } from "node:crypto";
import { classify } from "./projector.js";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { DatabaseSync } from "node:sqlite";
import express, { type Express, type NextFunction, type Request, type Response } from "express";
import type { Settings } from "../config.js";
import { ApiError } from "../store.js";
import { remaining } from "./budget.js";
import { nowMs, tx } from "./db.js";
import { FAMILIES, SEED_CATALOG } from "./templates.js";
import { listFixtures, SEED_SCOPE } from "./fixtures.js";
import { roleProvider } from "./model-roles.js";
import type { OneShot } from "./oneshot.js";
import { buildPackage, type PackageInput, type PackageItem } from "./packages.js";
import {
  audit,
  cellSolver,
  classifyRisk,
  createRelease,
  finalDecision,
  GENERAL_CELL,
  getCellIdentity,
  getRelease,
  type CellIdentity,
  type EvidenceDecision,
  type QualificationReply,
  type ReleaseRow,
  type ReleaseStatus,
  type RiskClass,
  setReleaseStatus,
} from "./releases.js";
import { readTar, writeTar } from "./tarpack.js";
import { admitStudy, cellInCanary, findTriggers, type Trigger } from "./triggers.js";

// The learner's door into the BE. Bearer-authenticated, loopback-only listener (main.ts). Responses carry opaque ids,
// fixture content the learner is meant to see and numbers: never scope, run ids, receipts, user data or error text (AR-1).

export interface InternalApiDeps {
  db: DatabaseSync;
  settings: Settings;
  oneshot: Pick<OneShot, "runFixture" | "runEditor">;
  clock?: () => number;
}

const LEASE_MS = 30 * 60_000;
const MICRO = 1_000_000;
const MAX_ITEMS = 20;
const MAX_ITEM_CHARS = 64 * 1024;
const MAX_MISSION_CHARS = 200_000;
const STUDY_STATUSES = ["reproduced", "unreproduced", "failed", "done"] as const;
const LIVE = ["leased", "reproduced"];
const SUITE_STATUSES = ["PASS", "FAIL", "BLOCKED_LICENSE", "BLOCKED_INFRA", "UNSUPPORTED_DOMAIN", "MISSING"];
export const SOURCES = ["official_and_internal", "internal_only", "none"];
const ID = /^[\w.:@-]{1,100}$/;
const TOOL = /^[a-z][a-z_]{0,31}$/;
const CODE = /^[A-Za-z0-9_]{1,64}$/;
const QUEUE_CAP = 2; // requests per study that may wait for the learning slot (one runs, one waits)
// The only reason codes the learner may name (qualify.decide_evidence). EXTERNAL_<STATUS> is a fixed family.
export const LEARNER_REASONS = new Set([
  "POLICY_MISSING_OR_CONFLICTING", "GROUP_LEAKAGE_DETECTED", "POST_CANARY_OFFICIAL_FAILURE", "OFFICIAL_FAILURE_PERMANENT", "STALE_PARENT_RELEASE",
  "MISSING_NEGATIVE_CONTROLS", "INTERNAL_SUITE_FAILED", "INTERNAL_SUITE_MISSING", "L2_BOOTSTRAP_HOLD", "MISSING_EXTERNAL_STATE", "LICENSE_MANDATORY_HOLD",
  "LICENSE_EXCEPTION_NOT_REGISTERED", "AGENT_CRASH_NOT_OUTAGE", "INFRA_RETRY_PENDING", "UNVERIFIED_OUTAGE_HOLD", "DOMAIN_NOT_REGISTERED_PRE_EXEC",
  "EXTERNAL_UNKNOWN", "QUALIFIED_OFFICIAL_AND_INTERNAL", "SCOPED_INTERNAL_ONLY_ELIGIBLE",
]);
export const knownReason = (c: string): boolean => LEARNER_REASONS.has(c) || /^EXTERNAL_[A-Z_]{1,32}$/.test(c);
const sha = (s: string): string => createHash("sha256").update(s, "utf8").digest("hex");

const bad = (code = "invalid_request"): never => {
  throw new ApiError(400, code);
};
const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const idOf = (v: unknown, code = "invalid_id"): string => (typeof v === "string" && ID.test(v) ? v : bad(code));
// The learner's evidence, rechecked by the BE (D-5): enum, source, reason whitelist and flags. Also used by the contract driver.
export function parseEvidence(v: unknown): EvidenceDecision {
  if (!isObj(v)) return bad("invalid_evidence");
  const e = v as Record<string, unknown>;
  if (!["eligible", "hold", "reject"].includes(e.decision as string)) bad("invalid_evidence");
  if (typeof e.policyValid !== "boolean" || !SOURCES.includes(e.evidenceSource as string)) bad("invalid_evidence");
  if (!Array.isArray(e.reasonCodes) || e.reasonCodes.length > 20 || !e.reasonCodes.every((c) => typeof c === "string" && CODE.test(c) && knownReason(c))) bad("invalid_evidence");
  const out: EvidenceDecision = { decision: e.decision as EvidenceDecision["decision"], policyValid: e.policyValid as boolean, evidenceSource: e.evidenceSource as EvidenceDecision["evidenceSource"], reasonCodes: e.reasonCodes as string[] };
  if (e.preservedOriginalVerdict === "FAIL") out.preservedOriginalVerdict = "FAIL";
  for (const k of ["suspendActiveCanary", "fallbackToPreviousRelease", "retryScheduled", "fetchedRestrictedAssets"] as const) {
    if (typeof e[k] === "boolean") out[k] = e[k] as boolean;
  }
  return out;
}

function only(o: Record<string, unknown>, keys: string[], code = "invalid_request"): void {
  if (Object.keys(o).some((k) => !keys.includes(k))) bad(code); // never a cell, risk class, status or digest from the learner
}

interface StudyRow {
  id: string;
  cell: string;
  parent_digest: string;
  code: string;
  status: string;
  lease_expires_at: number | null;
}

interface Item {
  id: string;
  kind: "prompt" | "skill";
  text: string;
  sha256: string;
}
interface Draft {
  items: Item[];
  blockers: string[]; // learner-reported code, plugin or unknown content: it is never packaged
  active?: string[];
  deferred?: string[];
  lesson?: { cue: string; lesson: string; evidence: string; confidence: string };
}

export function createInternalApi(deps: InternalApiDeps): Express {
  const { db, settings, oneshot } = deps;
  const clock = deps.clock ?? nowMs;
  const token = Buffer.from(settings.learnerToken ?? "", "utf8");
  if (token.length === 0) throw new Error("learner token required");

  const app = express();
  app.disable("x-powered-by");
  const note = (action: string, ids: string[]): void => {
    try {
      audit(db, { actor: "learner", reasons: [action], digests: ids.filter((i) => ID.test(i)) });
    } catch {
      // an audit failure never changes the reply
    }
  };

  // Bearer check first: nothing is parsed for a caller without the token.
  app.use((req: Request, res: Response, next: NextFunction) => {
    const h = req.headers.authorization ?? "";
    const given = Buffer.from(h.startsWith("Bearer ") ? h.slice(7) : "", "utf8");
    if (given.length !== token.length || !timingSafeEqual(given, token)) {
      note("auth_failed", []);
      res.status(401).json({ error: "unauthorized" });
      return;
    }
    next();
  });
  app.use(express.json({ limit: "8mb" }));
  // Emergency switch: while ACHL is off no study is leased, triggered or charged (receipts stay in the user API).
  app.use((_req: Request, res: Response, next: NextFunction) => {
    if (!settings.achlEnabled) {
      res.status(503).json({ error: "achl_disabled" });
      return;
    }
    next();
  });

  const route =
    (action: string, fn: (req: Request, ids: string[]) => Promise<{ status?: number; body: unknown }> | { status?: number; body: unknown }) =>
    async (req: Request, res: Response, next: NextFunction): Promise<void> => {
      const ids: string[] = [];
      try {
        const out = await fn(req, ids);
        res.status(out.status ?? 200).json(out.body);
      } catch (e) {
        next(e);
      } finally {
        note(action, ids);
      }
    };

  // ---- helpers ------------------------------------------------------------------------------------------------

  const getStudy = (id: string): StudyRow | undefined =>
    db.prepare("SELECT id, cell, parent_digest, code, status, lease_expires_at FROM achl_study WHERE scope = ? AND id = ?").get(SEED_SCOPE, id) as StudyRow | undefined;

  const touch = (id: string): void => {
    db.prepare("UPDATE achl_study SET lease_owner = 'learner', lease_expires_at = ? WHERE scope = ? AND id = ? AND status IN ('leased', 'reproduced')").run(clock() + LEASE_MS, SEED_SCOPE, id);
  };

  // A study the learner may still work on. Any request on it extends the lease.
  const liveStudy = (idRaw: unknown, reproduced = false): StudyRow => {
    const s = getStudy(idOf(idRaw, "invalid_studyId"));
    if (!s) throw new ApiError(404, "study_not_found");
    if (!LIVE.includes(s.status) || s.cell === GENERAL_CELL) throw new ApiError(409, "study_not_live");
    if (reproduced && s.status !== "reproduced") throw new ApiError(409, "study_not_reproduced"); // the negative control is the BE's record, not the learner's claim
    touch(s.id);
    return s;
  };

  const guardBudget = (studyId: string): void => {
    const r = remaining(db, studyId);
    if (r === null || r <= 0) throw new ApiError(402, "budget_exceeded");
  };

  const parentOf = (s: StudyRow): { parent: ReleaseRow; ident: CellIdentity } => {
    const parent = getRelease(db, s.parent_digest);
    const ident = getCellIdentity(db, s.cell);
    if (!parent || !ident || parent.cell !== s.cell) throw new ApiError(409, "parent_unavailable");
    return { parent, ident };
  };

  const stableOf = (cell: string): { stable: string | null; candidate: string | null } => {
    const d = db.prepare("SELECT stable_digest, candidate_digest FROM achl_deployment WHERE scope = ? AND cell = ?").get(SEED_SCOPE, cell) as
      | { stable_digest: string | null; candidate_digest: string | null }
      | undefined;
    return { stable: d?.stable_digest ?? null, candidate: d?.candidate_digest ?? null };
  };

  // The solver under study is the cell's pinned profile (provider, model, route revision). A cell whose route was
  // un-qualified, revised or re-modelled has none: it gets no new studies and stays on its baseline (FR-MDL-03).
  const solverProvider = (cell: string): string => {
    const p = cellSolver(db, cell);
    if (!p) throw new ApiError(412, "solver_unpinned");
    return p;
  };

  const fixtureLists = (family: string) => ({
    dev: listFixtures(db, { family: family as never, split: "dev", status: "approved" }),
    holdout: listFixtures(db, { family: family as never, split: "holdout", status: "approved" }),
  });

  const parentItems = (parent: ReleaseRow): { id: string; kind: string; text: string; sha256: string }[] => {
    const get = db.prepare("SELECT kind, sha256 FROM achl_catalog_item WHERE scope = ? AND item_ref = ?");
    return parent.itemIds.map((id) => {
      const c = get.get(SEED_SCOPE, id) as { kind: string; sha256: string } | undefined;
      if (!c) throw new ApiError(503, "parent_unavailable");
      let text: string;
      try {
        text = readFileSync(join(settings.dataDir, "packages", parent.digest, "items", `${c.sha256}.md`), "utf8");
      } catch {
        throw new ApiError(503, "parent_unavailable");
      }
      if (sha(text) !== c.sha256) throw new ApiError(503, "parent_unavailable");
      return { id, kind: c.kind, text, sha256: c.sha256 };
    });
  };

  // Approved catalog skills of the family that the parent does not carry: the cheap single-workflow arm's alternates.
  // Approved catalog text only (same class as parentRelease.items), never anything from runs.
  const alternateItems = (parent: ReleaseRow, family: string): { id: string; kind: string; text: string; sha256: string }[] => {
    const get = db.prepare("SELECT kind, sha256, status FROM achl_catalog_item WHERE scope = ? AND item_ref = ?");
    const out: { id: string; kind: string; text: string; sha256: string }[] = [];
    for (const e of SEED_CATALOG) {
      if (e.family !== family || e.kind !== "skill" || parent.itemIds.includes(e.ref)) continue;
      const c = get.get(SEED_SCOPE, e.ref) as { kind: string; sha256: string; status: string } | undefined;
      if (!c || c.status !== "approved") continue;
      try {
        const text = readFileSync(join(settings.dataDir, "catalog", c.sha256), "utf8");
        if (sha(text) === c.sha256) out.push({ id: e.ref, kind: c.kind, text, sha256: c.sha256 });
      } catch {
        // an alternate whose text is not at hand is simply not offered
      }
    }
    return out;
  };

  const parseTools = (v: unknown): string[] | undefined => {
    if (v === undefined) return undefined; // absent means: inherit the parent's list, never empty
    if (!Array.isArray(v) || v.length > 20 || !v.every((t) => typeof t === "string" && TOOL.test(t))) bad("invalid_manifest");
    return v as string[];
  };

  // items + manifest (+ lesson) from the learner. Only item content and the two tool lists are taken from it.
  const parseDraft = (itemsRaw: unknown, manifestRaw: unknown, lessonRaw?: unknown): Draft => {
    if (!Array.isArray(itemsRaw) || itemsRaw.length === 0 || itemsRaw.length > MAX_ITEMS) bad("invalid_items");
    const items: Item[] = [];
    const blockers: string[] = [];
    const seen = new Set<string>();
    for (const it of itemsRaw as unknown[]) {
      if (!isObj(it)) bad("invalid_items");
      const o = it as Record<string, unknown>;
      if (typeof o.kind !== "string" || typeof o.text !== "string" || o.text.length > MAX_ITEM_CHARS || typeof o.id !== "string" || o.id.length > 300) bad("invalid_items");
      if (o.kind === "code" || o.kind === "plugin") {
        blockers.push(o.kind); // its path is never used: the content is not packaged
        continue;
      }
      const id = idOf(o.id, "invalid_items");
      if (seen.has(id)) bad("invalid_items");
      seen.add(id);
      if (o.kind !== "prompt" && o.kind !== "skill") bad("invalid_items");
      const digest = sha(o.text as string);
      if (o.sha256 !== undefined && o.sha256 !== digest) bad("invalid_items");
      items.push({ id, kind: o.kind as "prompt" | "skill", text: o.text as string, sha256: digest });
    }
    const m = manifestRaw === undefined || manifestRaw === null ? {} : manifestRaw;
    if (!isObj(m)) bad("invalid_manifest");
    only(m as Record<string, unknown>, ["active", "deferred"], "invalid_manifest");
    const d: Draft = { items, blockers, active: parseTools((m as Record<string, unknown>).active), deferred: parseTools((m as Record<string, unknown>).deferred) };
    if (lessonRaw !== undefined && lessonRaw !== null) {
      if (!isObj(lessonRaw)) bad("invalid_lesson");
      const l = lessonRaw as Record<string, unknown>;
      const f = (k: string, req: boolean): string => {
        const v = l[k];
        if (v === undefined && !req) return "";
        return typeof v === "string" && v.length > 0 && v.length <= 4000 ? v : bad("invalid_lesson");
      };
      d.lesson = { cue: f("cue", true), lesson: f("lesson", true), evidence: f("evidence", true), confidence: f("confidence", false) };
    }
    return d;
  };

  // Full package input from the parent release: identity, checks and limits always come from the parent.
  const packageInput = (parent: ReleaseRow, ident: CellIdentity, d: Draft): PackageInput => {
    const prompts = d.items.filter((i) => i.kind === "prompt");
    const skills = d.items.filter((i) => i.kind === "skill");
    if (prompts.length !== 1 || skills.length !== 1) throw new ApiError(422, "invalid_draft");
    const pm = parent.manifest;
    const active = d.active ?? pm.active;
    const deferred = d.deferred ?? pm.deferred;
    const items: PackageItem[] = d.items.map((i) => ({ id: i.id, kind: i.kind, text: i.text }));
    let lessonId: string | undefined;
    if (d.lesson) {
      const text = `cue: ${d.lesson.cue}\nlesson: ${d.lesson.lesson}\nevidence: ${d.lesson.evidence}\n${d.lesson.confidence ? `confidence: ${d.lesson.confidence}\n` : ""}`;
      lessonId = `lesson-${sha(text).slice(0, 12)}`;
      items.push({ id: lessonId, kind: "lesson", text, profile: pm.profile, language: ident.language });
    }
    const tag = sha(JSON.stringify([parent.digest, d.items.map((i) => [i.id, i.sha256]).sort(), lessonId ?? null, active, deferred])).slice(0, 12);
    return {
      release: `${pm.family}-cand-${tag}`,
      family: pm.family,
      profile: pm.profile,
      image: pm.image,
      policy: pm.policy,
      promptId: prompts[0]!.id,
      skillId: skills[0]!.id,
      ...(lessonId ? { lessonId } : {}),
      active,
      deferred,
      checks: pm.checks,
      limits: pm.limits,
      items,
    };
  };

  // ---- triggers and studies -----------------------------------------------------------------------------------

  // The key the learner sees names nothing: scope, cell, parent and window stay behind this HMAC.
  const opaque = (t: Trigger): string => {
    const key = (db.prepare("SELECT value FROM achl_meta WHERE key = 'cell_ref_key'").get() as { value: string } | undefined)?.value ?? "";
    return createHmac("sha256", Buffer.from(key, "hex")).update(`study:${t.studyKey}`).digest("hex");
  };

  const triggers = (): Trigger[] => findTriggers(db, settings.thresholdProfile, clock()).filter((t) => t.scope === SEED_SCOPE);

  const naturalStudy = (t: Trigger): StudyRow | undefined =>
    db
      .prepare(
        "SELECT id, cell, parent_digest, code, status, lease_expires_at FROM achl_study WHERE scope = ? AND cell = ? AND parent_digest = ? AND code = ? AND window_end = ? AND fixture_revision = ?",
      )
      .get(SEED_SCOPE, t.cell, t.parent, t.code, t.window.split("..")[1] ?? "", t.fixtureRev) as StudyRow | undefined;

  const lapsed = (s: StudyRow): boolean => LIVE.includes(s.status) && (s.lease_expires_at ?? 0) <= clock();

  // What a study may be started for now: no canary, no other live study, and no recorded study unless its lease lapsed.
  const startable = (t: Trigger): boolean => {
    if (stableOf(t.cell).candidate !== null || !getCellIdentity(db, t.cell) || !cellSolver(db, t.cell)) return false;
    const live = db.prepare("SELECT id, status, lease_expires_at FROM achl_study WHERE scope = ? AND cell = ? AND status IN ('leased', 'reproduced')").get(SEED_SCOPE, t.cell) as
      | StudyRow
      | undefined;
    const nat = naturalStudy(t);
    if (live) return nat !== undefined && nat.id === live.id && lapsed(nat);
    return nat === undefined;
  };

  app.get(
    "/internal/achl/triggers",
    route("triggers", () => {
      const out = triggers()
        .filter(startable)
        .map((t) => {
          const family = getCellIdentity(db, t.cell)!.family;
          const { dev, holdout } = fixtureLists(family);
          return { studyKey: opaque(t), cellRef: t.cellRef, code: t.code, fixtureIds: [...dev, ...holdout].filter((f) => f.codes.includes(t.code)).map((f) => f.id) };
        });
      return { body: out };
    }),
  );

  app.post(
    "/internal/achl/studies",
    route("study_create", (req, ids) => {
      const b = isObj(req.body) ? req.body : {};
      only(b, ["studyKey"]);
      if (typeof b.studyKey !== "string" || b.studyKey.length === 0 || b.studyKey.length > 600) bad("invalid_studyKey");
      const t = triggers().find((x) => opaque(x) === b.studyKey);
      if (!t) throw new ApiError(409, "no_such_trigger");
      const ident = getCellIdentity(db, t.cell);
      if (!ident || t.cell === GENERAL_CELL) throw new ApiError(409, "no_such_trigger");
      solverProvider(t.cell); // 412 when the cell's pinned route is no longer qualified
      const dep = stableOf(t.cell);
      if (dep.stable !== t.parent) throw new ApiError(409, "parent_not_live");

      let studyId: string;
      const nat = naturalStudy(t);
      if (nat && lapsed(nat)) {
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
      ids.push(studyId);
      touch(studyId);
      const { parent } = parentOf(getStudy(studyId)!);
      const { dev, holdout } = fixtureLists(ident.family);
      return {
        body: {
          studyId,
          family: ident.family,
          profile: settings.thresholdProfile,
          devFixtureIds: dev.map((f) => f.id),
          holdoutFixtureIds: holdout.map((f) => f.id),
          parentRelease: { digest: parent.digest, items: parentItems(parent), tools: { active: parent.manifest.active, deferred: parent.manifest.deferred } },
          alternateItems: alternateItems(parent, ident.family),
          budgetUsd: remaining(db, studyId) ?? 0,
        },
      };
    }),
  );

  app.patch(
    "/internal/achl/studies/:id",
    route("study_patch", (req, ids) => {
      const id = idOf(req.params.id, "invalid_studyId");
      ids.push(id);
      const b = isObj(req.body) ? req.body : {};
      only(b, ["status", "heartbeat"]);
      const s = getStudy(id);
      if (!s) throw new ApiError(404, "study_not_found");
      const status = b.status;
      if (status === undefined && b.heartbeat === undefined) bad("invalid_status");
      if (status !== undefined && !(STUDY_STATUSES as readonly unknown[]).includes(status)) bad("invalid_status");
      if (b.heartbeat !== undefined) touch(id); // a heartbeat extends the lease even when the status is unchanged
      if (status === s.status) return { body: { ok: true } }; // idempotent
      if (!LIVE.includes(s.status)) throw new ApiError(409, "study_closed");
      if (status === undefined) {
        touch(id); // heartbeat: a lapsed lease can be taken over by POST /studies, a live one is simply extended
        return { body: { ok: true } };
      }
      if (status === "reproduced") {
        if (s.status !== "leased") throw new ApiError(409, "study_closed");
        // The learner's claim is not evidence: the BE must have recorded a parent-arm rollout of a fixture tagged with the study code that returned it.
        const codes = new Map(listFixtures(db, { status: "approved" }).map((f) => [f.id, f.codes as string[]]));
        const rows = db.prepare("SELECT fixture_id, pinned_identities FROM achl_evaluation WHERE scope = ? AND study_id = ? AND arm = 'parent' AND accepted = 0").all(SEED_SCOPE, id) as { fixture_id: string; pinned_identities: string }[];
        if (!rows.some((r) => codes.get(r.fixture_id)?.includes(s.code) && (JSON.parse(r.pinned_identities) as { code?: string }).code === s.code)) throw new ApiError(409, "reproduction_unverified");
      }
      db.prepare("UPDATE achl_study SET status = ?, lease_expires_at = ? WHERE scope = ? AND id = ? AND status IN ('leased', 'reproduced')").run(
        status as string,
        clock() + LEASE_MS,
        SEED_SCOPE,
        id,
      );
      return { body: { ok: true } };
    }),
  );

  // ---- fixtures -----------------------------------------------------------------------------------------------

  app.get(
    "/internal/achl/fixtures",
    route("fixtures", (req) => {
      const split = req.query.split;
      const family = req.query.family;
      if (split !== "dev" && split !== "holdout") bad("invalid_split");
      if (family !== undefined && !(typeof family === "string" && (FAMILIES as readonly string[]).includes(family))) bad("invalid_family");
      const rows = listFixtures(db, { split: split as "dev" | "holdout", status: "approved", ...(family ? { family: family as never } : {}) });
      return {
        body: rows.map((f) =>
          split === "dev"
            ? { id: f.id, revision: f.revision, family: f.family, split: f.split, group: f.group, codes: f.codes, digest: f.digest, prompt: f.prompt, inputs: f.inputs, requiredChecks: f.requiredChecks, checkTemplate: f.checkTemplate }
            : // holdout: identity and grouping only. No prompt, inputs, check template or reference snapshot.
              { id: f.id, revision: f.revision, family: f.family, split: f.split, group: f.group, codes: f.codes, digest: f.digest },
        ),
      };
    }),
  );

  // ---- rollouts and editor sessions (both hold the learning slot inside OneShot) -------------------------------

  const failure = (e: unknown): never => {
    if (e instanceof ApiError) throw e;
    const m = e instanceof Error ? e.message : "";
    const known: Record<string, [number, string]> = {
      achl_disabled: [503, "achl_disabled"],
      learning_slot_busy: [503, "learning_slot_busy"],
      editor_role_unset: [412, "editor_role_unset"],
      route_not_qualified: [412, "route_not_qualified"],
      solver_unpinned: [412, "solver_unpinned"],
      fixture_not_found: [404, "fixture_not_found"],
      template_not_found: [404, "template_not_found"],
      editor_failed: [502, "editor_failed"],
      shutting_down: [503, "shutting_down"],
    };
    const k = known[m];
    throw k ? new ApiError(k[0], k[1]) : new ApiError(502, "run_failed");
  };

  // At most QUEUE_CAP requests per study wait for the slot; the budget is checked again inside the slot (guard), right before the run.
  const inflight = new Map<string, number>();
  app.locals.achlInflight = inflight; // observable queue depth (tests wait on it instead of sleeping)
  const queued = async <T>(studyId: string, fn: () => Promise<T>): Promise<T> => {
    const n = inflight.get(studyId) ?? 0;
    if (n >= QUEUE_CAP) throw new ApiError(429, "study_queue_full");
    inflight.set(studyId, n + 1);
    try {
      return await fn();
    } finally {
      const left = (inflight.get(studyId) ?? 1) - 1;
      if (left <= 0) inflight.delete(studyId);
      else inflight.set(studyId, left);
    }
  };

  // Every rollout the BE ran, recorded from its own result (never from learner input). The arm names what ran: the parent or a candidate digest.
  const armOf = (study: StudyRow, digest: string): string => (digest === study.parent_digest ? "parent" : `cand:${digest}`);
  const recordRollout = (study: StudyRow, fixtureId: string, split: string, r: { code: string; verdicts: unknown; chargeUsd: number | null; packageDigest: string }): void => {
    const arm = armOf(study, r.packageDigest);
    const attempt = (db.prepare("SELECT COUNT(*) AS n FROM achl_evaluation WHERE scope = ? AND study_id = ? AND arm = ? AND fixture_id = ?").get(SEED_SCOPE, study.id, arm, fixtureId) as { n: number }).n + 1;
    db.prepare(
      "INSERT INTO achl_evaluation(scope, id, study_id, arm, fixture_id, seed, attempt, pinned_identities, verdicts, cost_micro, score_status, accepted) VALUES (?, ?, ?, ?, ?, 0, ?, ?, ?, ?, NULL, 0)",
    ).run(
      SEED_SCOPE, `ro-${randomUUID()}`, study.id, arm, fixtureId, attempt,
      JSON.stringify({ parentDigest: study.parent_digest, packageDigest: r.packageDigest, split, code: r.code }),
      JSON.stringify(r.verdicts), Math.round((r.chargeUsd ?? 0) * MICRO),
    );
  };

  // Baseline and candidate outcomes on every holdout fixture, from the BE's own records; null when any is missing (or the digest is the parent).
  const holdoutVerdicts = (study: StudyRow, family: string, digest: string): { fixtureId: string; baseline: boolean; candidate: boolean }[] | null => {
    const ids = fixtureLists(family).holdout.map((f) => f.id);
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
  };

  app.post(
    "/internal/achl/rollouts",
    route("rollout", async (req, ids) => {
      const b = isObj(req.body) ? req.body : {};
      only(b, ["studyId", "fixtureId", "packageDraft", "releaseDigest"]);
      const study = liveStudy(b.studyId);
      ids.push(study.id);
      const fixtureId = idOf(b.fixtureId, "invalid_fixtureId");
      const { parent, ident } = parentOf(study);
      const fixture = listFixtures(db, { status: "approved" }).find((f) => f.id === fixtureId && f.family === ident.family);
      if (!fixture) throw new ApiError(404, "fixture_not_found");
      if ((b.packageDraft === undefined) === (b.releaseDigest === undefined)) bad("invalid_package");
      let pkg: { packageDraft: PackageInput } | { packageDigest: string };
      if (b.packageDraft !== undefined) {
        if (!isObj(b.packageDraft)) bad("invalid_package");
        const pd = b.packageDraft as Record<string, unknown>;
        only(pd, ["items", "manifest", "lesson"], "invalid_package");
        const d = parseDraft(pd.items, pd.manifest, pd.lesson); // the lesson runs with the package: what is evaluated is what becomes the candidate
        if (d.blockers.length > 0) throw new ApiError(422, "not_packageable");
        pkg = { packageDraft: packageInput(parent, ident, d) };
      } else {
        const rel = getRelease(db, idOf(b.releaseDigest, "invalid_package"));
        if (!rel || rel.cell !== study.cell || ["rejected", "suspended", "retired"].includes(rel.status)) throw new ApiError(404, "release_not_found");
        pkg = { packageDigest: rel.digest };
      }
      guardBudget(study.id);
      const profile = { profileId: ident.profile, provider: solverProvider(study.cell) };
      try {
        const result = await queued(study.id, () => oneshot.runFixture({ fixtureId, ...pkg, profile, origin: "eval", studyId: study.id, guard: () => guardBudget(study.id) }));
        touch(study.id);
        recordRollout(study, fixtureId, fixture.split, result);
        if (fixture.split === "holdout") {
          // The holdout task content stays with the BE: numbers and verdicts only, no trajectory and no deliverables.
          const metrics = result.metrics ? Object.fromEntries(Object.entries(result.metrics).filter(([, v]) => typeof v === "number")) : null;
          return { body: { code: result.code, verdicts: result.verdicts, metrics, chargeUsd: result.chargeUsd, packageDigest: result.packageDigest } };
        }
        return { body: result };
      } catch (e) {
        return failure(e);
      }
    }),
  );

  const b64 = /^[A-Za-z0-9+/]*={0,2}$/;
  app.post(
    "/internal/achl/editor-sessions",
    route("editor_session", async (req, ids) => {
      const b = isObj(req.body) ? req.body : {};
      only(b, ["studyId", "mission", "contextTarB64"]);
      const study = liveStudy(b.studyId);
      ids.push(study.id);
      if (typeof b.mission !== "string" || b.mission.length === 0 || b.mission.length > MAX_MISSION_CHARS) bad("invalid_mission");
      if (typeof b.contextTarB64 !== "string" || b.contextTarB64.length % 4 !== 0 || !b64.test(b.contextTarB64)) bad("invalid_context");
      const contextTar = Buffer.from(b.contextTarB64 as string, "base64");
      try {
        readTar(contextTar); // refuses links, unsafe names and oversized archives before anything runs
      } catch {
        bad("invalid_context");
      }
      if (!roleProvider(db, "editor")) throw new ApiError(412, "editor_role_unset");
      guardBudget(study.id);
      try {
        const r = await queued(study.id, () => oneshot.runEditor({ studyId: study.id, contextTar, mission: b.mission as string, guard: () => guardBudget(study.id) }));
        touch(study.id);
        // Only the harness tree goes back, with the `harness/` prefix removed (the learner extracts it into its own harness dir).
        const tree = new Map<string, Buffer>();
        for (const [p, data] of readTar(r.tree)) if (p.startsWith("harness/")) tree.set(p.slice("harness/".length), data);
        return { body: { treeTarB64: writeTar(tree).toString("base64"), text: r.text, chargeUsd: r.chargeUsd } };
      } catch (e) {
        return failure(e);
      }
    }),
  );

  // ---- evaluations ----------------------------------------------------------------------------------------------

  // The evaluation is built from the BE's own rollout records for the study and package digest. What the learner reports must match them.
  app.post(
    "/internal/achl/evaluations",
    route("evaluation", (req, ids) => {
      const b = isObj(req.body) ? req.body : {};
      only(b, ["studyId", "evaluationId", "packageDigest", "parentDigest", "scoreStatus", "verdicts", "costs"]);
      const study = liveStudy(b.studyId, true);
      ids.push(study.id);
      const evaluationId = idOf(b.evaluationId, "invalid_evaluationId");
      ids.push(evaluationId);
      const packageDigest = idOf(b.packageDigest, "invalid_packageDigest");
      const parentDigest = idOf(b.parentDigest, "invalid_parentDigest");
      if (typeof b.scoreStatus !== "string" || !SUITE_STATUSES.includes(b.scoreStatus)) bad("invalid_scoreStatus");
      if (!Array.isArray(b.verdicts) || b.verdicts.length > 200) bad("invalid_verdicts");
      const reported = (b.verdicts as unknown[]).map((v) => {
        if (!isObj(v) || typeof v.baseline !== "boolean" || typeof v.candidate !== "boolean") return bad("invalid_verdicts");
        return { fixtureId: idOf((v as Record<string, unknown>).fixtureId, "invalid_verdicts"), baseline: v.baseline, candidate: v.candidate };
      });
      if (b.costs !== undefined) {
        const usd = isObj(b.costs) ? b.costs.usd : undefined;
        if (typeof usd !== "number" || !Number.isFinite(usd) || usd < 0) bad("invalid_costs"); // reported cost is never stored: the BE's charges are
      }
      const { ident } = parentOf(study);
      const served = holdoutVerdicts(study, ident.family, packageDigest);
      if (!served) throw new ApiError(409, "evidence_incomplete");
      const same = (a: unknown[], c: unknown[]): boolean => JSON.stringify([...a].map((x) => JSON.stringify(x)).sort()) === JSON.stringify([...c].map((x) => JSON.stringify(x)).sort());
      if (parentDigest !== study.parent_digest || !same(reported, served)) throw new ApiError(409, "evaluation_mismatch");
      const exists = db.prepare("SELECT 1 FROM achl_evaluation WHERE scope = ? AND id = ?").get(SEED_SCOPE, evaluationId);
      if (exists) throw new ApiError(409, "evaluation_exists");
      const attempt = (db.prepare("SELECT COUNT(*) AS n FROM achl_evaluation WHERE scope = ? AND study_id = ? AND arm = 'paired'").get(SEED_SCOPE, study.id) as { n: number }).n + 1;
      const cost = (
        db
          .prepare(`SELECT COALESCE(SUM(cost_micro), 0) AS c FROM achl_evaluation WHERE scope = ? AND study_id = ? AND accepted = 0 AND arm IN ('parent', ?) AND fixture_id IN (${served.map(() => "?").join(",")})`)
          .get(SEED_SCOPE, study.id, `cand:${packageDigest}`, ...served.map((v) => v.fixtureId)) as { c: number }
      ).c;
      db.prepare(
        "INSERT INTO achl_evaluation(scope, id, study_id, arm, fixture_id, seed, attempt, pinned_identities, verdicts, cost_micro, score_status, accepted) VALUES (?, ?, ?, 'paired', '*', 0, ?, ?, ?, ?, ?, 1)",
      ).run(SEED_SCOPE, evaluationId, study.id, attempt, JSON.stringify({ parentDigest: study.parent_digest, packageDigest }), JSON.stringify(served), cost, b.scoreStatus as string);
      return { body: { id: evaluationId } };
    }),
  );

  // ---- candidates -----------------------------------------------------------------------------------------------

  const parseSuites = (v: unknown): Record<string, string> => {
    if (!isObj(v) || Object.keys(v).length > 8) return bad("invalid_suiteResults");
    for (const [k, s] of Object.entries(v)) if (!/^[A-Za-z0-9_]{1,20}$/.test(k) || !SUITE_STATUSES.includes(s as string)) bad("invalid_suiteResults");
    return v as Record<string, string>;
  };

  const statusOf = (d: "eligible" | "hold" | "reject" | "review"): ReleaseStatus | null =>
    d === "eligible" ? null : d === "review" ? "review" : d === "hold" ? "held" : "rejected"; // eligible stays `candidate`: canary-ready, and audited

  app.post(
    "/internal/achl/candidates",
    route("candidate", (req, ids) => {
      const b = isObj(req.body) ? req.body : {};
      // `diff` is the learner's own path report. It may only add risk; cell, risk class, parent and status are never accepted.
      only(b, ["studyId", "items", "manifest", "diff", "lesson", "evaluationId", "evidence", "suiteResults"]);
      const study = liveStudy(b.studyId, true);
      ids.push(study.id);
      const evaluationId = idOf(b.evaluationId, "invalid_evaluationId");
      const evidence = parseEvidence(b.evidence);
      const suites = parseSuites(b.suiteResults);
      const draft = parseDraft(b.items, b.manifest, b.lesson);
      if (b.diff !== undefined) {
        if (!Array.isArray(b.diff) || b.diff.length > 500) bad("invalid_diff");
        for (const d of b.diff as unknown[]) {
          const kind = isObj(d) ? d.kind : undefined;
          if (kind === "code" || kind === "plugin" || kind === "unknown") draft.blockers.push(kind);
          else if (!["prompt", "tool_guidance", "skill"].includes(kind as string)) draft.blockers.push("unknown");
        }
      }
      const { parent, ident } = parentOf(study);
      const packaged = draft.blockers.length === 0;
      let built: ReturnType<typeof buildPackage> | undefined;
      if (packaged) {
        try {
          built = buildPackage(settings.dataDir, packageInput(parent, ident, draft));
        } catch (e) {
          if (e instanceof ApiError) throw e;
          throw new ApiError(422, "invalid_draft");
        }
      }
      const digest = built
        ? built.digest
        : sha(JSON.stringify([parent.digest, [...draft.blockers].sort(), draft.items.map((i) => [i.id, i.sha256]).sort()]));
      ids.push(digest);

      // Evidence integrity, rechecked here: the learner's own verdict is never enough.
      const reasons: string[] = [];
      if (stableOf(study.cell).stable !== study.parent_digest) reasons.push("STALE_PARENT_RELEASE");
      if (packaged) {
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
        const served = holdoutVerdicts(study, ident.family, digest);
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
      const profile = (db.prepare("SELECT threshold_profile AS p FROM achl_deployment WHERE scope = ? AND cell = ?").get(SEED_SCOPE, study.cell) as { p: string } | undefined)?.p ?? settings.thresholdProfile;
      const record = (risk: RiskClass, status: ReleaseStatus | null): QualificationReply => {
        const reply = finalDecision(risk, checked);
        audit(db, { actor: "learner", policy: profile, reasons: [`DECISION_${reply.decision.toUpperCase()}`, `RISK_${reply.riskClass}`, ...reply.reasonCodes], digests: [digest] });
        void status;
        return reply;
      };

      let status: ReleaseStatus;
      let reply: QualificationReply;
      if (!built) {
        const risk = classifyRisk(draft.blockers.map((kind) => ({ kind })));
        reply = tx(db, () => record(risk, null));
        status = statusOf(reply.decision) ?? "candidate";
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
                },
                settings.dataDir,
              );
            }
            const r = record(rel.riskClass, null);
            let st: ReleaseStatus = rel.status;
            const next = statusOf(r.decision);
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
      return { body: { digest, status, riskClass: reply.riskClass } };
    }),
  );

  // ---- errors: codes only, never messages -----------------------------------------------------------------------

  app.use((_req: Request, res: Response) => {
    note("not_found", []); // the bearer check ran first, so only authenticated callers reach here
    res.status(404).json({ error: "not_found" });
  });
  app.use((err: unknown, _req: Request, res: Response, next: NextFunction) => {
    if (res.headersSent) return next(err);
    if (err instanceof ApiError) return void res.status(err.status).json({ error: err.code });
    const type = typeof err === "object" && err !== null ? (err as { type?: string }).type : undefined;
    if (type === "entity.too.large") {
      note("payload_too_large", []);
      return void res.status(413).json({ error: "payload_too_large" });
    }
    if (type === "entity.parse.failed") {
      note("invalid_json", []);
      return void res.status(400).json({ error: "invalid_json" });
    }
    res.status(500).json({ error: "internal_error" });
  });
  return app;
}
