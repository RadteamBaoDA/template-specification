import { createHash } from "node:crypto";
import type { DatabaseSync } from "node:sqlite";
import { Router, type Request, type Response } from "express";
import type { Settings } from "../config.js";
import { ApiError } from "../store.js";
import { nowMs, tx } from "./db.js";
import { FAMILIES, CHECK_CODES, type Family, type FixtureTask } from "./templates.js";
import { listFixtures, SEED_SCOPE } from "./fixtures.js";
import { setBudget, setRoutePrice, reconcileUnknown } from "./budget.js";
import { setRole, type ModelRole } from "./model-roles.js";
import { cancelHolder } from "./learning-slot.js";
import { checkLedger, ledgerFor, applySafety, isEmergencyOff, EMERGENCY_KEY, STAGES, revertDeployments, type Fence } from "./rollout.js";
import { getRelease, casDeployment, setReleaseStatus, audit, RELEASE_SCOPE, reactivateRelease, restorable, servableContent, revokeItem, routeProfile, seedBaselineReleases } from "./releases.js";
import type { GrantStore } from "../proxy.js";
import { needsFixture, type Profile } from "./triggers.js";

// feedback_down_high: at least FEEDBACK_MIN votes in the last 7 UTC days and more than half of them down (D-11: admin signal only).
const FEEDBACK_MIN = 10;
export function feedbackDownHigh(db: DatabaseSync, cell: string, nowMs_: number): boolean {
  const since = new Date(nowMs_ - 7 * 86_400_000).toISOString().slice(0, 10);
  const rows = db.prepare("SELECT vote, SUM(n) AS n FROM achl_feedback_daily WHERE scope = ? AND cell = ? AND day >= ? GROUP BY vote").all(RELEASE_SCOPE, cell, since) as {
    vote: string;
    n: number;
  }[];
  const down = rows.find((r) => r.vote === "down")?.n ?? 0;
  const up = rows.find((r) => r.vote === "up")?.n ?? 0;
  return down + up >= FEEDBACK_MIN && down * 2 > down + up;
}

// Role of the caller. The operator token is `approver`; the x-achl-role header can only lower it (testing).
export const ROLE_ACTIONS = {
  view: ["viewer", "operator", "approver"],
  pause: ["operator", "approver"],
  approve: ["approver"],
  rollback: ["operator", "approver"],
  configure: ["operator", "approver"],
  emergency: ["approver"],
} as const;
export type Role = "viewer" | "operator" | "approver";
export type Action = keyof typeof ROLE_ACTIONS;
const RANK: Record<Role, number> = { viewer: 0, operator: 1, approver: 2 };

export type Authz = { ok: true } | { ok: false; reason: "RBAC_DENIED" | "STALE_UI_CONFLICT"; conflict: boolean };

// Role first, then the UI revision: a viewer gets RBAC_DENIED even when the revision is stale, and `conflict` still says so.
export function authorize(role: Role, action: Action, expectedRevision: number | undefined, liveRevision: number | undefined): Authz {
  const conflict = expectedRevision !== undefined && liveRevision !== undefined && expectedRevision !== liveRevision;
  if (!(ROLE_ACTIONS[action] as readonly string[]).includes(role)) return { ok: false, reason: "RBAC_DENIED", conflict };
  if (conflict) return { ok: false, reason: "STALE_UI_CONFLICT", conflict: true };
  return { ok: true };
}

export function roleOf(req: Request): Role {
  const h = req.headers["x-achl-role"];
  if (h === undefined) return "approver";
  const v = String(h);
  if (!Object.hasOwn(RANK, v)) return "viewer";
  return v as Role;
}

export { isEmergencyOff };

// Startup: a switch thrown at runtime stays thrown until an approver turns it back on.
export function applyPersistedEmergency(db: DatabaseSync, settings: Settings): void {
  if (isEmergencyOff(db)) settings.achlEnabled = false;
}

export interface AdminDeps {
  db: DatabaseSync;
  settings: Settings;
  // Emergency switch: outstanding ACHL grants are revoked with it.
  grants?: GrantStore;
  // Revokes the grant and stops an attempt that a safety action fenced.
  fence?: Fence;
  // ACHL_ENABLED=0 at boot: the router answers GET only (audit, cells, releases, fixtures).
  readOnly?: boolean;
}

const ID = /^[\w.:@-]{1,100}$/;
const CELL = /^[0-9a-f]{32}$/;
const bodyOf = (req: Request): Record<string, unknown> => (typeof req.body === "object" && req.body !== null ? (req.body as Record<string, unknown>) : {});
const revisionIn = (b: Record<string, unknown>): number => {
  if (!Number.isInteger(b.expectedRevision) || (b.expectedRevision as number) < 0) throw new ApiError(422, "invalid_expectedRevision");
  return b.expectedRevision as number;
};

/** The PUT /routes/:providerId logic (merge, revision bump, price, cell seeding); also the env-model seeding path. */
export function applyRoute(db: DatabaseSync, settings: Settings, providerId: string, b: Record<string, unknown>, actor = "admin"): { providerId: string; qualification: string; routeRevision: number; profile: string } {
  const prov = db.prepare("SELECT model FROM providers WHERE id = ?").get(providerId) as { model: string } | undefined;
  if (!prov) throw new ApiError(404, "provider_not_found");
  if (typeof b.qualified !== "boolean") throw new ApiError(422, "invalid_qualified");
  const isPrice = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v) && v >= 0 && v <= 10_000;
  if ((b.inputUsdPerMtok !== undefined && !isPrice(b.inputUsdPerMtok)) || (b.outputUsdPerMtok !== undefined && !isPrice(b.outputUsdPerMtok))) throw new ApiError(422, "invalid_price");
  const cur = db
    .prepare(
      `SELECT r.route_revision AS rev, r.model_id, r.capabilities, r.local_only, r.region, p.input_usd_per_mtok AS i, p.output_usd_per_mtok AS o
         FROM achl_route r LEFT JOIN achl_route_price p ON p.scope = r.scope AND p.provider_id = r.provider_id AND p.route_revision = r.route_revision
        WHERE r.scope = ? AND r.provider_id = ? ORDER BY r.route_revision DESC LIMIT 1`,
    )
    .get(SEED_SCOPE, providerId) as { rev: number; model_id: string | null; capabilities: string | null; local_only: number; region: string | null; i: number | null; o: number | null } | undefined;
  const inP = (b.inputUsdPerMtok as number | undefined) ?? cur?.i ?? null;
  const outP = (b.outputUsdPerMtok as number | undefined) ?? cur?.o ?? null;
  if (b.qualified && (inP === null || outP === null)) throw new ApiError(422, "invalid_price");
  const caps = b.capabilities ?? (cur ? (JSON.parse(cur.capabilities ?? "[]") as unknown) : []);
  if (!Array.isArray(caps) || caps.length > 32 || !caps.every((c) => typeof c === "string" && c.length <= 40)) throw new ApiError(422, "invalid_capabilities");
  const region = b.region ?? cur?.region ?? "local";
  if (typeof region !== "string" || region.length === 0 || region.length > 40) throw new ApiError(422, "invalid_region");
  if (b.localOnly !== undefined && typeof b.localOnly !== "boolean") throw new ApiError(422, "invalid_localOnly");
  const localOnly = (b.localOnly === undefined ? cur?.local_only === 1 : b.localOnly === true) ? 1 : 0;
  const qualification = b.qualified ? "live-qualified" : "unqualified";
  const capsJson = JSON.stringify(caps);
  const termsChanged = cur !== undefined && (capsJson !== (cur.capabilities ?? "[]") || region !== (cur.region ?? "local") || localOnly !== cur.local_only || inP !== cur.i || outP !== cur.o || (cur.model_id !== null && cur.model_id !== prov.model));
  const rev = cur === undefined ? 1 : termsChanged ? cur.rev + 1 : cur.rev;
  tx(db, () => {
    db.prepare(
      "INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification, model_id) VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?) ON CONFLICT(scope, provider_id, route_revision) DO UPDATE SET capabilities = excluded.capabilities, local_only = excluded.local_only, region = excluded.region, qualification = excluded.qualification, model_id = excluded.model_id",
    ).run(SEED_SCOPE, providerId, rev, capsJson, localOnly, region, qualification, prov.model);
    if (inP !== null && outP !== null) setRoutePrice(db, SEED_SCOPE, providerId, rev, inP, outP);
    audit(db, { actor, reasons: [b.qualified ? "ROUTE_QUALIFIED" : "ROUTE_UNQUALIFIED"], digests: [providerId] });
  });
  // The qualified route's profile gets its cells (idempotent). Without a seeded catalog there is nothing to build from.
  const profile = routeProfile(providerId, prov.model, rev);
  if (b.qualified && settings.achlEnabled && db.prepare("SELECT 1 FROM achl_catalog_item WHERE scope = ? LIMIT 1").get(SEED_SCOPE)) {
    seedBaselineReleases(db, settings.dataDir, { image: settings.achlImage, profile, thresholdProfile: settings.thresholdProfile });
  }
  return { providerId, qualification, routeRevision: rev, profile };
}

export function achlAdminRouter(deps: AdminDeps): Router {
  const { db, settings } = deps;
  const router = Router();
  if (deps.readOnly) {
    router.use((req, res, next) => {
      if (req.method === "GET") next();
      else res.status(503).json({ error: "achl_disabled" });
    });
  }
  // Under the runtime/persisted emergency switch nothing writes ("no writers") except the way back (re-enable), the
  // rollback of a cell and the revocation of a catalog item.
  router.use((req, res, next) => {
    if (req.method === "GET" || !isEmergencyOff(db)) return next();
    if (req.method === "POST" && /^\/(emergency|cells\/[^/]+\/rollback|items\/[^/]+\/revoke)$/.test(req.path)) return next();
    res.status(423).json({ error: "emergency_off" });
  });
  const now = (): number => nowMs();

  const revisionOf = (cell: string): number =>
    (db.prepare("SELECT revision FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, cell) as { revision: number } | undefined)?.revision ?? 0;

  // Enforces the role and, when given, the UI revision. Writes the 403 / 409 itself and reports whether to go on.
  const gate = (req: Request, res: Response, action: Action, expected: number | undefined, cell?: string): boolean => {
    const live = cell === undefined ? undefined : revisionOf(cell);
    const r = authorize(roleOf(req), action, expected, live);
    if (r.ok) return true;
    if (r.reason === "RBAC_DENIED") res.status(403).json({ error: "rbac_denied" });
    else res.status(409).json({ error: "stale_revision" });
    return false;
  };

  const emergencySet = (enabled: boolean): void => {
    tx(db, () => {
      if (enabled) {
        db.prepare("DELETE FROM achl_meta WHERE key = ?").run(EMERGENCY_KEY);
      } else {
        db.prepare("INSERT OR REPLACE INTO achl_meta(key, value) VALUES (?, '1')").run(EMERGENCY_KEY);
      }
      audit(db, { actor: "admin", reasons: [enabled ? "EMERGENCY_ENABLED" : "EMERGENCY_DISABLED"] });
    });
    settings.achlEnabled = enabled;
    if (!enabled) {
      deps.grants?.revokeAchl();
      // Stop the learning slot holder, then end every live study: no new adaptive work until re-enabled.
      cancelHolder(db);
      db.prepare("UPDATE achl_study SET status = 'failed', lease_owner = NULL, lease_expires_at = NULL WHERE scope = ? AND status IN ('leased', 'reproduced')").run(SEED_SCOPE);
    }
  };

  // The active threshold profile, so every decision in the UI can carry it even before a cell exists.
  router.get("/profile", (req, res) => {
    if (!gate(req, res, "view", undefined)) return;
    res.json({ profile: settings.thresholdProfile });
  });

  router.get("/cells", (req, res) => {
    if (!gate(req, res, "view", undefined)) return;
    const t = now();
    const needs = new Set(needsFixture(db, settings.thresholdProfile as Profile, t).map((n) => n.cell));
    const out = (db.prepare("SELECT cell, revision, stable_digest, candidate_digest, percent, stage_started_at, threshold_profile FROM achl_deployment WHERE scope = ?").all(RELEASE_SCOPE) as {
      cell: string; revision: number; stable_digest: string | null; candidate_digest: string | null; percent: number; stage_started_at: number | null; threshold_profile: string;
    }[]).map((d) => {
      const since = d.stage_started_at ?? t;
      const rate = (digest: string | null) => (digest === null ? null : checkLedger(ledgerFor(db, d.cell, digest, since)).observedRate);
      return {
        cell: d.cell,
        deployment: { revision: d.revision, stable: d.stable_digest, candidate: d.candidate_digest, percent: d.percent, stageStartedAt: d.stage_started_at, profile: d.threshold_profile },
        rates: { candidate: rate(d.candidate_digest), stable: rate(d.stable_digest) },
        // Labelled apart so operator traffic (synthetic_traffic) and sweeps are never mistaken for user runs.
        runsByOrigin: Object.fromEntries(
          (db.prepare("SELECT origin, SUM(runs) AS n FROM achl_bucket WHERE scope = ? AND cell = ? GROUP BY origin").all(RELEASE_SCOPE, d.cell) as { origin: string; n: number }[]).map((r) => [r.origin, r.n]),
        ),
        flags: { needs_fixture: needs.has(d.cell), feedback_down_high: feedbackDownHigh(db, d.cell, t) },
      };
    });
    res.json(out);
  });

  router.get("/releases/:digest", (req, res) => {
    if (!gate(req, res, "view", undefined)) return;
    const r = getRelease(db, String(req.params.digest));
    if (!r) throw new ApiError(404, "not_found");
    res.json({ digest: r.digest, parent: r.parent, cell: r.cell, status: r.status, riskClass: r.riskClass, itemIds: r.itemIds, studyId: r.studyId, evaluationId: r.evaluationId, createdAt: r.createdAt });
  });

  // review -> canary at the first stage, or a suspended release is reactivated to review (FR-REL-04: explicit approval).
  router.post("/releases/:digest/approve", (req, res) => {
    if (!gate(req, res, "approve", undefined)) return;
    const digest = String(req.params.digest);
    const r = getRelease(db, digest);
    if (!r) throw new ApiError(404, "not_found");
    const b = bodyOf(req);
    const expected = revisionIn(b);
    if (!gate(req, res, "approve", expected, r.cell)) return;
    if (r.status === "suspended") {
      try {
        reactivateRelease(db, digest, "admin");
      } catch (e) {
        if (e instanceof Error && e.message === "release_not_restorable") throw new ApiError(409, "release_not_restorable");
        throw e;
      }
      res.json({ digest, status: "review" });
      return;
    }
    if (r.status !== "review") throw new ApiError(409, "not_approvable");
    const dep = db.prepare("SELECT candidate_digest, stable_digest FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, r.cell) as
      | { candidate_digest: string | null; stable_digest: string | null }
      | undefined;
    if (dep?.candidate_digest) throw new ApiError(409, "candidate_in_progress");
    // The risk class was computed against the parent: refuse a release that no longer sits on the served stable release.
    if (r.parent !== (dep?.stable_digest ?? null)) throw new ApiError(409, "stale_parent");
    // One transaction, compare-and-set first: a lost race leaves the release in review.
    const cas = tx(db, () => {
      if (!servableContent(db, r)) return "not_restorable" as const;
      const c = casDeployment(db, r.cell, expected, { candidateDigest: digest, percent: STAGES[0], stageStartedAt: now() });
      if (c.ok) setReleaseStatus(db, digest, "canary", "admin", ["ADMIN_APPROVED"]);
      return c;
    });
    if (cas === "not_restorable") throw new ApiError(409, "release_not_restorable");
    if (!cas.ok) {
      res.status(409).json({ error: "stale_revision" });
      return;
    }
    res.json({ digest, status: "canary", revision: cas.revision });
  });

  router.post("/cells/:cell/pause", (req, res) => {
    if (!gate(req, res, "pause", undefined)) return;
    const cell = String(req.params.cell);
    if (!CELL.test(cell)) throw new ApiError(404, "not_found");
    const b = bodyOf(req);
    const expected = revisionIn(b);
    if (!gate(req, res, "pause", expected, cell)) return;
    const cas = casDeployment(db, cell, expected, { percent: 0 });
    if (!cas.ok) {
      res.status(409).json({ error: "stale_revision" });
      return;
    }
    audit(db, { actor: "admin", reasons: ["CANARY_PAUSED"], revision: cas.revision });
    res.json({ cell, revision: cas.revision, percent: 0 });
  });

  // A paused canary starts again from the first stage with a fresh stage clock.
  router.post("/cells/:cell/resume", (req, res) => {
    if (!gate(req, res, "pause", undefined)) return;
    const cell = String(req.params.cell);
    if (!CELL.test(cell)) throw new ApiError(404, "not_found");
    const b = bodyOf(req);
    const expected = revisionIn(b);
    if (!gate(req, res, "pause", expected, cell)) return;
    const dep = db.prepare("SELECT candidate_digest, percent FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, cell) as { candidate_digest: string | null; percent: number } | undefined;
    if (!dep) throw new ApiError(404, "not_found");
    if (dep.candidate_digest === null || dep.percent !== 0) throw new ApiError(409, "not_paused");
    const cas = casDeployment(db, cell, expected, { percent: STAGES[0], stageStartedAt: now() });
    if (!cas.ok) {
      res.status(409).json({ error: "stale_revision" });
      return;
    }
    audit(db, { actor: "admin", reasons: ["CANARY_RESUMED"], revision: cas.revision });
    res.json({ cell, revision: cas.revision, percent: STAGES[0] });
  });

  router.post("/cells/:cell/rollback", (req, res) => {
    if (!gate(req, res, "rollback", undefined)) return;
    const cell = String(req.params.cell);
    if (!CELL.test(cell)) throw new ApiError(404, "not_found");
    const b = bodyOf(req);
    const expected = revisionIn(b);
    if (!gate(req, res, "rollback", expected, cell)) return;
    const dep = db.prepare("SELECT stable_digest, candidate_digest, previous_stable_digest FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, cell) as
      | { stable_digest: string | null; candidate_digest: string | null; previous_stable_digest: string | null }
      | undefined;
    if (!dep) throw new ApiError(404, "not_found");
    if (dep.candidate_digest !== null) {
      // The canary is reverted at once: no queue, no cache.
      applySafety(db, cell, { emergencyRollbackRequested: true, actor: "admin" });
      res.json({ cell, outcome: "canary_reverted" });
      return;
    }
    const prev = dep.previous_stable_digest;
    if (dep.stable_digest === null || prev === null || getRelease(db, prev)?.status !== "retired") throw new ApiError(409, "nothing_to_roll_back");
    // Never re-serve revoked content or a release whose evidence was erased.
    if (!restorable(db, prev)) throw new ApiError(409, "release_not_restorable");
    const cur = dep.stable_digest;
    // One transaction, compare-and-set first: a lost race changes no status, and there is never a second stable release.
    const cas = tx(db, () => {
      const c = casDeployment(db, cell, expected, { stableDigest: prev, previousStableDigest: null });
      if (!c.ok) return c;
      if (getRelease(db, cur)?.status === "stable") setReleaseStatus(db, cur, "suspended", "admin", ["ROLLBACK_SUSPENDED"]);
      setReleaseStatus(db, prev, "stable", "admin", ["ROLLBACK_RESTORED"]);
      return c;
    });
    if (!cas.ok) {
      res.status(409).json({ error: "stale_revision" });
      return;
    }
    res.json({ cell, outcome: "stable_rolled_back", revision: cas.revision });
  });

  // Production caller of the safety signals (isolation or capability violation, revoked scope). The fence revokes the
  // grants and stops the attempts of the suspended release; their late receipts then fail the epoch fence.
  router.post("/cells/:cell/safety", (req, res) => {
    if (!gate(req, res, "emergency", undefined)) return;
    const cell = String(req.params.cell);
    if (!CELL.test(cell)) throw new ApiError(404, "not_found");
    const signal = bodyOf(req).signal;
    if (signal !== "isolation_violation" && signal !== "scope_revoked") throw new ApiError(422, "invalid_signal");
    const digest = bodyOf(req).digest;
    if (digest !== undefined && (typeof digest !== "string" || !/^[0-9a-f]{64}$/.test(digest))) throw new ApiError(422, "invalid_digest");
    if (digest !== undefined) {
      const d = db.prepare("SELECT stable_digest, candidate_digest FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, cell) as
        | { stable_digest: string | null; candidate_digest: string | null }
        | undefined;
      // Nothing is contained for a digest that is not served in this cell.
      if (!d || (digest !== d.stable_digest && digest !== d.candidate_digest)) throw new ApiError(409, "digest_not_deployed");
    }
    const sig = signal === "isolation_violation" ? { isolationViolation: true } : { scopeRevoked: true };
    const disposition = applySafety(db, cell, { ...sig, ...(digest === undefined ? {} : { digest }), actor: "admin" }, deps.fence);
    res.json({ cell, disposition });
  });

  router.get("/fixtures", (req, res) => {
    if (!gate(req, res, "view", undefined)) return;
    res.json(listFixtures(db).map((f) => ({ id: f.id, revision: f.revision, family: f.family, codes: f.codes, split: f.split, status: f.status, origin: f.origin })));
  });

  // An operator-added fixture starts as draft. Only an approval makes it usable for a study.
  router.post("/fixtures", (req, res) => {
    if (!gate(req, res, "configure", undefined)) return;
    const b = bodyOf(req);
    const id = b.id;
    if (typeof id !== "string" || !ID.test(id)) throw new ApiError(422, "invalid_id");
    if (!(FAMILIES as readonly string[]).includes(b.family as string)) throw new ApiError(422, "invalid_family");
    if (b.split !== "dev" && b.split !== "holdout") throw new ApiError(422, "invalid_split");
    const known = new Set(CHECK_CODES.map((c) => c.code));
    if (!Array.isArray(b.codes) || b.codes.length < 1 || b.codes.length > 5 || !b.codes.every((c) => typeof c === "string" && known.has(c))) {
      throw new ApiError(422, "invalid_codes");
    }
    if (typeof b.prompt !== "string" || b.prompt.length === 0 || b.prompt.length > 20_000) throw new ApiError(422, "invalid_prompt");
    if (!Array.isArray(b.requiredChecks) || !b.requiredChecks.every((c) => typeof c === "string")) throw new ApiError(422, "invalid_requiredChecks");
    const task: FixtureTask = {
      id,
      revision: 1,
      family: b.family as Family,
      codes: b.codes as string[],
      group: typeof b.group === "string" && b.group.length <= 100 ? b.group : id,
      split: b.split,
      status: "draft",
      origin: "operator",
      prompt: b.prompt,
      inputs: {},
      checkTemplate: b.checkTemplate ?? null,
      requiredChecks: b.requiredChecks as string[],
      digest: "",
      seed: 0,
    };
    const digest = createHash("sha256").update(JSON.stringify(task), "utf8").digest("hex");
    task.digest = digest;
    const rev = (db.prepare("SELECT MAX(revision) AS r FROM achl_fixture WHERE scope = ? AND id = ?").get(SEED_SCOPE, id) as { r: number | null }).r ?? 0;
    if (rev > 0) throw new ApiError(409, "fixture_exists");
    db.prepare("INSERT INTO achl_fixture(scope, id, revision, family, codes, grp, split, digest, generator_seed, body) VALUES (?, ?, 1, ?, ?, ?, ?, ?, NULL, ?)").run(
      SEED_SCOPE, id, task.family, JSON.stringify(task.codes), task.group, task.split, digest, JSON.stringify(task),
    );
    audit(db, { actor: "admin", reasons: ["FIXTURE_DRAFTED"], digests: [id] });
    res.status(201).json({ id, status: "draft" });
  });

  const setFixtureStatus = (id: string, to: "approved" | "revoked"): { revision: number } => {
    const row = db.prepare("SELECT revision, body FROM achl_fixture WHERE scope = ? AND id = ? ORDER BY revision DESC LIMIT 1").get(SEED_SCOPE, id) as
      | { revision: number; body: string }
      | undefined;
    if (!row) throw new ApiError(404, "not_found");
    const task = JSON.parse(row.body) as FixtureTask;
    task.status = to;
    db.prepare("UPDATE achl_fixture SET body = ? WHERE scope = ? AND id = ? AND revision = ?").run(JSON.stringify(task), SEED_SCOPE, id, row.revision);
    audit(db, { actor: "admin", reasons: [to === "approved" ? "FIXTURE_APPROVED" : "FIXTURE_REVOKED"], digests: [id] });
    return { revision: row.revision };
  };
  router.post("/fixtures/:id/approve", (req, res) => {
    if (!gate(req, res, "approve", undefined)) return;
    res.json({ id: String(req.params.id), status: "approved", ...setFixtureStatus(String(req.params.id), "approved") });
  });
  router.post("/fixtures/:id/revoke", (req, res) => {
    if (!gate(req, res, "configure", undefined)) return;
    res.json({ id: String(req.params.id), status: "revoked", ...setFixtureStatus(String(req.params.id), "revoked") });
  });

  router.put("/roles/:role", (req, res) => {
    if (!gate(req, res, "configure", undefined)) return;
    const role = String(req.params.role);
    if (role !== "editor" && role !== "selector") throw new ApiError(422, "invalid_role");
    const providerId = bodyOf(req).providerId;
    if (typeof providerId !== "string" || providerId.length === 0 || providerId.length > 200) throw new ApiError(422, "invalid_providerId");
    setRole(db, role as ModelRole, providerId);
    audit(db, { actor: "admin", reasons: ["ROLE_SET"] });
    res.json({ role, providerId });
  });

  router.put("/budget", (req, res) => {
    if (!gate(req, res, "configure", undefined)) return;
    const limit = bodyOf(req).limitUsd;
    if (typeof limit !== "number" || !Number.isFinite(limit) || limit < 0) throw new ApiError(422, "invalid_budget");
    setBudget(db, SEED_SCOPE, limit);
    audit(db, { actor: "admin", reasons: ["BUDGET_SET"] });
    res.json({ limitUsd: limit });
  });

  // Route qualification and price: the two rows a newcomer would otherwise insert by hand. Each qualified route is a pinned solver
  // profile with its own cells. The operator attests the
  // qualification; prices are required with it, because an unpriced route turns every charge into an unknown one (402).
  router.get("/routes", (req, res) => {
    if (!gate(req, res, "view", undefined)) return;
    const rows = db
      .prepare(
        `SELECT r.provider_id, r.route_revision, r.qualification, r.capabilities, r.local_only, r.region, p.input_usd_per_mtok AS i, p.output_usd_per_mtok AS o
           FROM achl_route r LEFT JOIN achl_route_price p ON p.scope = r.scope AND p.provider_id = r.provider_id AND p.route_revision = r.route_revision
          WHERE r.scope = ? AND r.route_revision = (SELECT MAX(route_revision) FROM achl_route WHERE scope = r.scope AND provider_id = r.provider_id) ORDER BY r.provider_id`,
      )
      .all(SEED_SCOPE) as Record<string, unknown>[];
    res.json(rows.map((r) => ({
      providerId: r.provider_id, routeRevision: r.route_revision, qualification: r.qualification, capabilities: JSON.parse((r.capabilities as string | null) ?? "[]") as unknown,
      localOnly: r.local_only === 1, region: r.region, inputUsdPerMtok: r.i ?? null, outputUsdPerMtok: r.o ?? null,
    })));
  });

  // Merge semantics: omitted fields keep the stored row. A change of capabilities, region, localOnly or price opens a new
  // route_revision (FR-MDL-02/03: a different route needs fresh eligibility and its own cells); a pure qualification toggle
  // edits in place. Several providers may be qualified: each pinned profile has its own cells.
  router.put("/routes/:providerId", (req, res) => {
    if (!gate(req, res, "configure", undefined)) return;
    res.json(applyRoute(db, settings, String(req.params.providerId), bodyOf(req)));
  });

  // Ceiling, spend and the studies whose unknown charges block paid work (ids and counts only).
  router.get("/budget", (req, res) => {
    if (!gate(req, res, "view", undefined)) return;
    const ceil = db.prepare("SELECT ceiling_micro FROM achl_budget WHERE scope = ? AND kind = 'study'").get(SEED_SCOPE) as { ceiling_micro: number } | undefined;
    const spent = (db.prepare("SELECT COALESCE(SUM(amount_micro), 0) AS s FROM achl_charge WHERE scope = ?").get(SEED_SCOPE) as { s: number }).s;
    const unreconciled = db
      .prepare("SELECT study_id AS studyId, COUNT(*) AS n FROM achl_charge_unknown u WHERE u.scope = ? AND NOT EXISTS (SELECT 1 FROM achl_charge_reconcile r WHERE r.unknown_id = u.id) GROUP BY study_id ORDER BY study_id")
      .all(SEED_SCOPE);
    res.json({ limitUsd: ceil ? ceil.ceiling_micro / 1_000_000 : null, spentUsd: spent / 1_000_000, unreconciled });
  });

  // Reconciles a study's unknown charges: `usd` is the real cost, or null to write them off without a charge.
  router.post("/studies/:id/reconcile", (req, res) => {
    if (!gate(req, res, "configure", undefined)) return;
    const id = String(req.params.id);
    const usd = bodyOf(req).usd;
    if (usd !== null && (typeof usd !== "number" || !Number.isFinite(usd) || usd < 0 || usd > 10_000)) throw new ApiError(422, "invalid_usd");
    let n: number;
    try {
      n = tx(db, () => {
        const done = reconcileUnknown(db, id, usd);
        audit(db, { actor: "admin", reasons: ["CHARGE_RECONCILED"], digests: [id] });
        return done;
      });
    } catch (e) {
      if (e instanceof Error && e.message === "achl_unknown_study") throw new ApiError(404, "not_found");
      throw e;
    }
    res.json({ id, reconciled: n });
  });

  // Operator revocation of a catalog item (design 6.2): every release that references it is suspended and any deployment
  // pointing at one reverts, in one transaction.
  router.post("/items/:id/revoke", (req, res) => {
    if (!gate(req, res, "emergency", undefined)) return;
    const id = String(req.params.id);
    if (!ID.test(id) || !db.prepare("SELECT 1 FROM achl_catalog_item WHERE scope = ? AND item_ref = ?").get(RELEASE_SCOPE, id)) throw new ApiError(404, "not_found");
    tx(db, () => {
      revokeItem(db, id);
      revertDeployments(db);
      audit(db, { actor: "admin", reasons: ["ITEM_REVOKED"], digests: [id] });
    });
    res.json({ id, status: "revoked" });
  });

  // An admin release of a blocked upload (secret_blocked or scan_failed). Audited with the file id only.
  router.post("/files/:id/release", (req, res) => {
    if (!gate(req, res, "approve", undefined)) return;
    const id = String(req.params.id);
    const r = db
      .prepare("UPDATE achl_file SET released_by = 'admin' WHERE scope = ? AND id = ? AND scan_status IN ('secret_blocked', 'scan_failed') AND released_by IS NULL")
      .run(SEED_SCOPE, id);
    if (Number(r.changes) !== 1) throw new ApiError(404, "not_found");
    audit(db, { actor: "admin", reasons: ["FILE_RELEASED"], digests: [id] });
    res.json({ id, released: true });
  });

  router.post("/emergency", (req, res) => {
    if (!gate(req, res, "emergency", undefined)) return;
    const enabled = bodyOf(req).enabled;
    if (typeof enabled !== "boolean") throw new ApiError(422, "invalid_enabled");
    emergencySet(enabled);
    res.json({ enabled });
  });

  router.get("/audit", (req, res) => {
    if (!gate(req, res, "view", undefined)) return;
    const raw = Number(req.query.limit ?? 100);
    const limit = Number.isInteger(raw) ? Math.min(Math.max(raw, 1), 500) : 100;
    const rows = db
      .prepare("SELECT id, actor, policy, reasons, digests, revision, created_at FROM achl_audit WHERE scope = ? ORDER BY id DESC LIMIT ?")
      .all(RELEASE_SCOPE, limit) as Record<string, unknown>[];
    res.json(rows.map((r) => ({ ...r, reasons: r.reasons ? JSON.parse(r.reasons as string) : null, digests: r.digests ? JSON.parse(r.digests as string) : null })));
  });

  return router;
}
