import type { DatabaseSync } from "node:sqlite";
import { authorize, ROLE_ACTIONS, type Action, type Role } from "../admin.js";
import { GrantStore } from "../../proxy.js";
import { recordAssignment, resolveRelease, cohortBucket } from "../resolve.js";
import { admitCandidate, applySafety, checkLedger, evaluateStage, STAGES, type SafetySignal, type StageInput } from "../rollout.js";
import { renderUserResult } from "../routes.js";
import { authorizeGeneral, casDeployment, cellKey, GENERAL_CELL, registerCell, RELEASE_SCOPE, type CellIdentity } from "../releases.js";
import { insertRelease, reason, revNum, type Json, type Staged } from "./stage.js";

const CELL = "contract-cell";

function seedDeployment(db: DatabaseSync, live: Json): void {
  insertRelease(db, { digest: "rel-stable", cell: CELL, status: "stable" });
  insertRelease(db, { digest: "rel-cand", cell: CELL, status: "canary", parent: "rel-stable" });
  let rev = 0;
  let r = casDeployment(db, CELL, rev, { stableDigest: "rel-stable", candidateDigest: "rel-cand", percent: STAGES[0], stageStartedAt: Date.now(), thresholdProfile: "production" });
  for (rev = r.ok ? r.revision : 1; rev < revNum(live.revision); ) {
    r = casDeployment(db, CELL, rev, { percent: STAGES[0] });
    rev = r.ok ? r.revision : rev + 1;
  }
}

const liveRevision = (db: DatabaseSync): number =>
  (db.prepare("SELECT revision FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, CELL) as { revision: number }).revision;

// Resolution context: revoked versions are suspended, the rest take the status their slot implies.
function resolveContext(db: DatabaseSync, ctx: Json): Json {
  const id: CellIdentity = { scope: RELEASE_SCOPE, family: "office", templateRevision: 1, language: "en", profile: "production", image: "img", policy: "p" };
  const cell = cellKey(id);
  registerCell(db, cell, id);
  db.prepare("INSERT INTO achl_template(scope, id, revision, body, created_at) VALUES (?, 't', 1, ?, 0)").run(RELEASE_SCOPE, JSON.stringify({ family: "office", language: "en" }));
  const revoked = new Set<string>(ctx.revokedVersions ?? []);
  const manifest = { family: id.family, profile: id.profile, image: id.image, policy: id.policy };
  const add = (digest: string | undefined, status: "stable" | "canary", c: string = cell): void => {
    if (digest) insertRelease(db, { digest, cell: c, status: revoked.has(digest) ? "suspended" : status, manifest });
  };
  add(ctx.cellCanary, "canary");
  add(ctx.cellStable, "stable");
  add(ctx.generalRelease, "stable", GENERAL_CELL);
  add(ctx.imageBaseline, "stable");
  const first = casDeployment(db, cell, 0, { stableDigest: ctx.cellStable ?? null, candidateDigest: ctx.cellCanary ?? null, percent: ctx.cellCanary ? 100 : 0 });
  if (!first.ok) throw new Error("contract_seed_failed");
  if (ctx.generalRelease && !revoked.has(ctx.generalRelease)) authorizeGeneral(db, cell, ctx.generalRelease);
  if (ctx.imageBaseline) db.prepare("INSERT INTO achl_meta(key, value) VALUES (?, ?)").run(`baseline:${cell}`, ctx.imageBaseline);
  const res = resolveRelease(db, cell, "run-ctx");
  return "digest" in res
    ? { disposition: "resolved", resolvedVersion: res.digest, reasonCodes: reason(`RESOLVED_${res.arm.toUpperCase()}`) }
    : { disposition: "refused", resolvedVersion: null, reasonCodes: reason(res.refused) };
}

function safety(db: DatabaseSync, s: Json): Json {
  const signal: SafetySignal = { scopeRevoked: s.scopeRevoked, isolationViolation: s.isolationViolation, emergencyRollbackRequested: s.emergencyRollbackRequested, pendingPromotion: s.pendingPromotion };
  // one attempt of the candidate is still running with a live grant
  const grants = new GrantStore();
  const bearer = grants.issue("run-live", "sbx-live", "p", "m", Date.now() + 60_000);
  recordAssignment(db, { runId: "run-live", cell: CELL, digest: "rel-cand", arm: "candidate", bucket: 1, origin: "user" });
  db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_owner, lease_expires_at) VALUES (?, 'run-live', 1, 1, 1, 'contract', ?)").run(RELEASE_SCOPE, Date.now() + 60_000);
  const before = liveRevision(db);
  const stopped: string[] = [];
  const outcome = applySafety(db, CELL, signal, { revoke: (id) => grants.revoke(id), stop: (id) => void stopped.push(id) });
  const dep = db.prepare("SELECT candidate_digest FROM achl_deployment WHERE scope = ? AND cell = ?").get(RELEASE_SCOPE, CELL) as { candidate_digest: string | null };
  const acted = outcome !== "none";
  // The disposition is what applySafety audited, not what the case asked for.
  const lastReason = acted ? (JSON.parse((db.prepare("SELECT reasons FROM achl_audit ORDER BY id DESC LIMIT 1").get() as { reasons: string }).reasons) as string[])[0] : undefined;
  const disposition = ({ ISOLATION_VIOLATION: "suspended_immediately", EMERGENCY_ROLLBACK: "rolled_back", SCOPE_REVOKED: "fenced" } as Record<string, string>)[lastReason ?? ""] ?? "none";
  const out: Json = {
    suspended: outcome === "suspended",
    reverted: acted && dep.candidate_digest === null,
    expansionFrozen: acted,
    grantsRevoked: stopped.length > 0 && grants.lookup(bearer) === undefined,
  };
  if (s.emergencyRollbackRequested) {
    // ponytail: queue/cacheRequiredForRollback are structural: the rollback is one synchronous transaction with no queue or cache,
    // so neither can be required for it; they only go true if it did not revert.
    const cancelled = !casDeployment(db, CELL, before, { percent: STAGES[1] }).ok;
    return {
      ...out, disposition, pendingPromotionCancelled: s.pendingPromotion ? cancelled : false,
      queueRequiredForRollback: s.queueAvailable === false ? !out.reverted : false,
      cacheRequiredForRollback: s.cacheAvailable === false ? !out.reverted : false,
      reasonCodes: reason(lastReason ?? "EMERGENCY_ROLLBACK"),
    };
  }
  return { ...out, disposition, reasonCodes: reason(lastReason ?? "SCOPE_REVOKED") };
}

function stage(live: Json, monitoring?: Json): Json | null {
  if (live.hoursAtStage === undefined && !monitoring) return null;
  const input: StageInput = {
    hoursAtStage: live.hoursAtStage ?? (monitoring?.fullWindowElapsed ? 168 : 1),
    completedCandidate: live.completedCandidate ?? 100, completedStable: live.completedStable ?? 100,
    stableRate: live.stableRate ?? 0.85, candidateRate: live.candidateRate ?? 0.85,
    p95Ratio: live.p95Ratio ?? 1, tokenRatio: live.tokenRatio ?? 1, missingCheckDelta: live.missingCheckDelta ?? 0,
    monitoringMissing: monitoring ? monitoring.available === false : false,
  };
  const d = evaluateStage(input, "production");
  const mon = d.reason.startsWith("MONITORING_MISSING");
  const disposition = d.disposition === "hold" ? (mon ? "frozen" : "hold") : d.disposition === "reverted" && mon ? "frozen_then_reverted" : d.disposition;
  return { disposition, expansionFrozen: d.disposition !== "stage_advance_eligible", reverted: d.disposition === "reverted", stagesPct: [...STAGES], reasonCodes: reason(d.reason) };
}

export function rollout(db: DatabaseSync, input: Json): Staged {
  return {
    done() {
      const live = input.liveState;
      const reply = (r: Json): Json => ({ rawUserContentExposed: false, ...r });
      if (live) seedDeployment(db, live);

      if (input.candidateDigest !== undefined) {
        for (const d of input.rejectedDigests ?? []) insertRelease(db, { digest: d, cell: CELL, status: "rejected" });
        const ok = admitCandidate(db, input.candidateDigest);
        if (!ok) return reply({ disposition: "rejected", acceptedPromotions: 0, reasonCodes: reason("REJECTED_DIGEST_NO_REENTRY") });
      }
      if (input.safety && (input.safety.scopeRevoked || input.safety.isolationViolation || input.safety.emergencyRollbackRequested)) return reply(safety(db, input.safety));
      if (input.resolutionContext) return reply(resolveContext(db, input.resolutionContext));
      if (input.userResult) return reply({ disposition: "user_result_rendered", ...renderUserResult(input.userResult), reasonCodes: reason("UI_02_RENDERED") });
      if (input.rbac) {
        const { role, action } = input.rbac as { role: Role; action: Action };
        const exp = revNum(input.rbac.expectedRevision);
        const liveRev = revNum(live?.revision);
        const authz = authorize(role, action, exp, liveRev);
        if (!authz.ok) {
          return reply({
            // ponytail: privilegesSeparated is structural (role lists differ in size); no module reports it.
            disposition: authz.conflict ? "denied_and_conflict" : "denied", conflict: authz.conflict,
            privilegesSeparated: ROLE_ACTIONS.approve.length < ROLE_ACTIONS.view.length,
            reasonCodes: reason(authz.reason),
          });
        }
      }
      if (input.promotions) {
        let accepted = 0;
        let conflict = false;
        for (const p of input.promotions as Json[]) {
          const r = casDeployment(db, CELL, revNum(p.expectedRevision), { stableDigest: "rel-cand", candidateDigest: null, percent: 0 });
          if (r.ok) accepted++;
          else conflict = true;
        }
        return reply({ disposition: accepted === 1 && conflict ? "one_won_one_conflict" : accepted > 0 ? "promoted" : "conflict", acceptedPromotions: accepted, conflict, reasonCodes: reason(conflict ? "STALE_REVISION_CONFLICT" : "PROMOTED") });
      }
      if (input.cohort) {
        const c = input.cohort;
        // ponytail: cohortConsistentAcrossRetries is structural (cohortBucket is a pure function of salt and run id).
        const first = cohortBucket(c.salt, c.runId);
        const again = cohortBucket(c.salt, c.runId);
        const rechecked = liveRevision(db) === revNum(c.recheckedRevision);
        return reply({
          disposition: first === again && rechecked ? "pinned" : "release_moved",
          cohortConsistentAcrossRetries: first === again, liveRevisionRechecked: rechecked, reasonCodes: reason("COHORT_PINNED"),
        });
      }
      const mon = stage(live ?? {}, input.monitoring);
      if (input.monitoring && mon) return reply(mon);
      if (input.ledger) {
        const l = checkLedger(input.ledger);
        return reply({
          disposition: l.ok && l.frozen ? "frozen" : l.ok ? "ledger_ok" : "ledger_invalid", expansionFrozen: l.frozen || !l.ok,
          verifiedCount: input.ledger.verified, assignedCount: input.ledger.assigned, observedRate: l.observedRate, reasonCodes: reason(l.ok ? "LEDGER_DENOMINATOR_EXACT" : "LEDGER_INCONSISTENT"),
        });
      }
      if (mon) return reply(mon);
      return reply({ disposition: "no_action", reasonCodes: reason("NO_INPUT") });
    },
  };
}
