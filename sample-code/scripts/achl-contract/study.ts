import type { DatabaseSync } from "node:sqlite";
import { charge, CHARGE_KINDS, remaining, setBudget, type ChargeKind } from "../../app/achl/budget.js";
import { SEED_SCOPE } from "../../app/achl/fixtures.js";
import { enforce, erase, RETENTION_DAYS } from "../../app/achl/retention.js";
import { admitStudy, cellInCanary, findTriggers, utcDay, type Trigger } from "../../app/achl/triggers.js";
import { DAY_MS, insertRelease, reason, revNum, type Json, type Staged } from "./stage.js";

const EXCLUDED_CODE: Record<string, string> = { cancelled: "UNKNOWN", infraFailed: "PROVIDER_ERROR", missingCheck: "CHECK_UNAVAILABLE" };

// A bucket row with `eligible` runs of which `failures` failed; exclusions leave the denominator.
function seedBuckets(db: DatabaseSync, input: Json, now: number): void {
  const put = (scope: string, day: string, code: string, outcome: string, runs: number): void => {
    if (runs <= 0) return;
    db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES (?, ?, ?, 0, 'user', ?, ?, ?, ?) ON CONFLICT DO UPDATE SET runs = runs + excluded.runs").run(
      scope, input.cell, input.parent, day, code, outcome, runs,
    );
  };
  for (const t of input.tenants ?? []) {
    for (const b of t.buckets ?? []) {
      const day = utcDay(now - b.daysAgo * DAY_MS);
      const failures = b.failures ?? 0;
      put(t.tenantId, day, "OK", "verified", Math.max(0, (b.eligible ?? 0) - failures));
      put(t.tenantId, day, b.code ?? input.code, "failed", failures);
      for (const [k, code] of Object.entries(EXCLUDED_CODE)) put(t.tenantId, day, code, "excluded", b[k] ?? 0);
    }
  }
}

// The fixture catalog must hold an approved fixture for every code the case fails on.
function seedFixture(db: DatabaseSync, input: Json): void {
  const codes = new Set<string>([input.code].filter(Boolean));
  for (const t of input.tenants ?? []) for (const b of t.buckets ?? []) if (b.code) codes.add(b.code);
  const revision = revNum(input.fixtureRev);
  const body = { id: "contract-fixture", revision, family: "workbuddy_office", codes: [...codes], group: "g", split: "dev", status: "approved", origin: "seed" };
  db.prepare("INSERT INTO achl_fixture(scope, id, revision, family, codes, grp, split, digest, generator_seed, body) VALUES (?, 'contract-fixture', ?, 'workbuddy_office', ?, 'g', 'dev', 'd', 1, ?)").run(
    SEED_SCOPE, revision, JSON.stringify([...codes]), JSON.stringify(body),
  );
}

function seedStudyRow(db: DatabaseSync, scope: string, id: string, cell: string, status: string): void {
  db.prepare("INSERT INTO achl_study(scope, id, cell, parent_digest, code, window_end, fixture_revision, status) VALUES (?, ?, ?, '', ?, ?, 0, ?)").run(scope, id, cell, id, "-", status);
}

export function study(db: DatabaseSync, caseId: string, input: Json): Staged {
  if (input.retentionCheck) return { done: () => retention(db, input.retentionCheck) };

  const now = Date.now();
  const hasHistory = (input.tenants ?? []).length > 0;
  // A cell that is in canary or has a live study is one that would otherwise trigger.
  const input2: Json = !hasHistory && (input.inCanary || input.activeStudyKeys)
    ? { ...input, tenants: [{ tenantId: SEED_SCOPE, buckets: [{ daysAgo: 1, eligible: 200, failures: 20 }] }] }
    : input;
  seedBuckets(db, input2, now);
  seedFixture(db, input2);
  const scopes: string[] = (input2.tenants ?? []).map((t: Json) => t.tenantId);

  const b = input.budget;
  if (b?.configured) {
    for (const scope of scopes) {
      setBudget(db, scope, b.limitUsd);
      seedStudyRow(db, scope, `spend-${scope}`, "_spend", "closed");
      if (b.spentUsd) charge(db, `spend-${scope}`, "solver", b.spentUsd);
      for (const [kind, usd] of Object.entries(b.charges ?? {})) {
        if ((CHARGE_KINDS as readonly string[]).includes(kind)) charge(db, `spend-${scope}`, kind as ChargeKind, usd as number);
      }
    }
  }
  for (const scope of scopes) {
    for (const key of input.activeStudyKeys ?? []) seedStudyRow(db, scope, `live-${scope}-${key}`, key, "leased");
    if (input.inCanary) {
      db.prepare("INSERT OR IGNORE INTO achl_deployment(scope, cell, revision, cohort_salt, percent, threshold_profile) VALUES (?, ?, 0, 's', 0, 'production')").run(scope, input.cell);
      db.prepare("UPDATE achl_deployment SET candidate_digest = ?, percent = 5 WHERE scope = ? AND cell = ?").run("canary-candidate", scope, input.cell);
    }
  }

  const unadmitted = (disposition: string, codes: string[]): Json => ({ disposition, studyAdmitted: false, paidWorkPerformed: false, studyKey: null, reasonCodes: codes });
  const trigger: Trigger | undefined = findTriggers(db, "production", now)[0];
  if (!trigger) return { done: () => unadmitted("no_study", ["BELOW_SCOPED_THRESHOLD"]) };
  const admit = admitStudy(db, trigger, { inCanary: cellInCanary(db, trigger.scope, trigger.cell), activeStudy: false, profile: "production" });
  if (!admit.admitted) return { done: () => unadmitted(admit.disposition, [admit.reason]) };

  const base: Json = {
    disposition: "study_admitted", studyAdmitted: true, paidWorkPerformed: false, studyKey: trigger.studyKey,
    eligibleCount: trigger.eligible, excludedCount: trigger.excluded, failureCount: trigger.failures,
    failureRate: trigger.failures / trigger.eligible, selectedCode: trigger.code, reasonCodes: ["STUDY_ADMITTED"],
  };
  if (!input.reproduction && !input.editAttempts && !input.workbookCounterexample) return { done: () => base };
  // The learner is told the BE's remaining budget, as production's budgetUsd is (null or unset: 0, no paid work).
  const budgetUsd = remaining(db, `spend-${trigger.scope}`) ?? 0;
  return {
    py: { op: "study_arms", input: { ...input, budget: { ...input.budget, budgetUsd } } },
    done(py) {
      // A learner failure is its own outcome, not a business denial; the study stays leased for the BE to lapse.
      if (!py || py.error) return { ...base, disposition: "arms_unavailable", paidWorkPerformed: false, reasonCodes: ["ARMS_UNAVAILABLE"] };
      const { stop, reasonCodes, ...arms } = py;
      if (stop) {
        return { ...base, ...arms, studyAdmitted: false, paidWorkPerformed: false, studyKey: null, reasonCodes: reasonCodes };
      }
      return { ...base, ...arms, reasonCodes: [...base.reasonCodes, ...reasonCodes] };
    },
  };
}

// Explicit erasure invalidates lineage; normal expiry keeps qualified evidence unless that lineage was erased.
function retention(db: DatabaseSync, rc: Json): Json {
  seedStudyRow(db, SEED_SCOPE, "study-retained", "c", "done");
  const evaluationId = rc.hasIndependentQualifiedEvidence ? "eval-qualified" : null;
  if (evaluationId) {
    db.prepare("INSERT INTO achl_evaluation(scope, id, study_id, arm, fixture_id, seed, attempt, pinned_identities, accepted) VALUES (?, ?, 'study-retained', 'candidate', 'f', 1, 1, '{}', 1)").run(SEED_SCOPE, evaluationId);
  }
  insertRelease(db, { digest: "rel-from-study", cell: "c", status: "stable", studyId: "study-retained", evaluationId });
  const invalidated = rc.explicitErasure ? erase(db, { studyId: "study-retained" }).suspendedReleases > 0 : false;
  enforce(db, Date.now() + (RETENTION_DAYS.aggregate + 10) * DAY_MS);
  const rel = db.prepare("SELECT status FROM achl_release WHERE digest = 'rel-from-study'").get() as { status: string } | undefined;
  const ev = evaluationId ? db.prepare("SELECT 1 FROM achl_evaluation WHERE id = ?").get(evaluationId) !== undefined : false;
  return {
    disposition: "retention_enforced", retentionDays: RETENTION_DAYS, erasureInvalidatedLineage: invalidated,
    normalExpiryPreservedEvidence: ev && rel?.status === "stable", reasonCodes: reason("RETENTION_ENFORCED"),
  };
}
