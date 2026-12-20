import type { DatabaseSync } from "node:sqlite";
import type { Grant, GrantStore, Usage } from "../proxy.js";
import { tx } from "./db.js";

export const CHARGE_KINDS = ["solver", "editor", "teacher", "judge"] as const;
export type ChargeKind = (typeof CHARGE_KINDS)[number];
const LEARNING_BUDGET_KIND = "study";
export const MICRO = 1_000_000;
const UNRECONCILED = "NOT EXISTS (SELECT 1 FROM achl_charge_reconcile r WHERE r.unknown_id = u.id)";
let failures = 0;

// Count of usage events that could be neither charged nor recorded as unknown. Payload-free.
export function budgetFailures(): number {
  return failures;
}

// Number of unreconciled unknown charges in a scope; any of them blocks new paid work (FR-LRN-06).
export function unreconciledUnknowns(db: DatabaseSync, scope: string): number {
  return (db.prepare(`SELECT COUNT(*) AS n FROM achl_charge_unknown u WHERE u.scope = ? AND ${UNRECONCILED}`).get(scope) as { n: number }).n;
}

// Reconciles a study's unknown charges; a known amount is recorded as one charge. Returns rows reconciled.
export function reconcileUnknown(db: DatabaseSync, studyId: string, usd: number | null): number {
  const scope = studyScope(db, studyId);
  if (scope === null) throw new Error("achl_unknown_study");
  if (usd !== null && (!Number.isFinite(usd) || usd < 0)) throw new Error("achl_invalid_charge");
  return tx(db, () => {
    const rows = db.prepare(`SELECT u.id, u.kind FROM achl_charge_unknown u WHERE u.scope = ? AND u.study_id = ? AND ${UNRECONCILED} ORDER BY u.id`).all(scope, studyId) as {
      id: number;
      kind: string;
    }[];
    if (rows.length === 0) return 0;
    const micro = usd === null ? null : Math.round(usd * MICRO);
    rows.forEach((r, i) =>
      db.prepare("INSERT INTO achl_charge_reconcile(unknown_id, amount_micro, reconciled_at) VALUES (?, ?, ?)").run(r.id, i === 0 ? micro : null, Date.now()),
    );
    if (micro !== null) {
      db.prepare("INSERT INTO achl_charge(scope, study_id, kind, amount_micro, created_at) VALUES (?, ?, ?, ?, ?)").run(scope, studyId, rows[0]!.kind, micro, Date.now());
      db.prepare("UPDATE achl_study SET spend_micro = spend_micro + ? WHERE scope = ? AND id = ?").run(micro, scope, studyId);
    }
    return rows.length;
  });
}

// Sets the learning spend ceiling for a scope, in USD.
export function setBudget(db: DatabaseSync, scope: string, limitUsd: number): void {
  if (!Number.isFinite(limitUsd) || limitUsd < 0) throw new Error("achl_invalid_budget");
  db.prepare(
    "INSERT INTO achl_budget(scope, kind, ceiling_micro) VALUES (?, ?, ?) ON CONFLICT(scope, kind) DO UPDATE SET ceiling_micro = excluded.ceiling_micro",
  ).run(scope, LEARNING_BUDGET_KIND, Math.round(limitUsd * MICRO));
}

// Sets the per-route price (USD per million tokens) used to cost a charge.
export function setRoutePrice(
  db: DatabaseSync,
  scope: string,
  providerId: string,
  routeRevision: number,
  inputUsdPerMtok: number,
  outputUsdPerMtok: number,
): void {
  db.prepare(
    "INSERT INTO achl_route_price(scope, provider_id, route_revision, input_usd_per_mtok, output_usd_per_mtok) VALUES (?, ?, ?, ?, ?) ON CONFLICT(scope, provider_id, route_revision) DO UPDATE SET input_usd_per_mtok = excluded.input_usd_per_mtok, output_usd_per_mtok = excluded.output_usd_per_mtok",
  ).run(scope, providerId, routeRevision, inputUsdPerMtok, outputUsdPerMtok);
}

function studyScope(db: DatabaseSync, studyId: string): string | null {
  const row = db.prepare("SELECT scope FROM achl_study WHERE id = ?").get(studyId) as { scope: string } | undefined;
  return row?.scope ?? null;
}

// Records one charge. A null cost is recorded as unknown and blocks further paid work for the scope.
export function charge(db: DatabaseSync, studyId: string, kind: ChargeKind, usd: number | null): void {
  if (!(CHARGE_KINDS as readonly string[]).includes(kind)) throw new Error("achl_invalid_charge_kind");
  const scope = studyScope(db, studyId);
  if (scope === null) throw new Error("achl_unknown_study");
  tx(db, () => {
    if (usd === null) {
      db.prepare("INSERT INTO achl_charge_unknown(scope, study_id, kind, created_at) VALUES (?, ?, ?, ?)").run(scope, studyId, kind, Date.now());
      return;
    }
    if (!Number.isFinite(usd) || usd < 0) throw new Error("achl_invalid_charge");
    const micro = Math.round(usd * MICRO);
    db.prepare("INSERT INTO achl_charge(scope, study_id, kind, amount_micro, created_at) VALUES (?, ?, ?, ?, ?)").run(scope, studyId, kind, micro, Date.now());
    db.prepare("UPDATE achl_study SET spend_micro = spend_micro + ? WHERE scope = ? AND id = ?").run(micro, scope, studyId);
  });
}

// Remaining scope budget in USD, or null when the budget is unset or the study has an unknown charge.
export function remaining(db: DatabaseSync, studyId: string): number | null {
  const scope = studyScope(db, studyId);
  if (scope === null) return null;
  const unknown = (db.prepare(`SELECT COUNT(*) AS n FROM achl_charge_unknown u WHERE u.scope = ? AND u.study_id = ? AND ${UNRECONCILED}`).get(scope, studyId) as { n: number }).n;
  if (unknown > 0) return null;
  const budget = db.prepare("SELECT ceiling_micro FROM achl_budget WHERE scope = ? AND kind = ?").get(scope, LEARNING_BUDGET_KIND) as
    | { ceiling_micro: number }
    | undefined;
  if (!budget) return null;
  const spent = (db.prepare("SELECT COALESCE(SUM(amount_micro), 0) AS s FROM achl_charge WHERE scope = ?").get(scope) as { s: number }).s;
  return (budget.ceiling_micro - spent) / MICRO;
}

// The one price x usage formula: USD for a usage on a priced route, or null when the usage or the price is unknown.
export function usdFor(db: DatabaseSync, scope: string, providerId: string, routeRevision: number, u: Usage): number | null {
  if (!u.known) return null;
  const p = db
    .prepare("SELECT input_usd_per_mtok AS i, output_usd_per_mtok AS o FROM achl_route_price WHERE scope = ? AND provider_id = ? AND route_revision = ?")
    .get(scope, providerId, routeRevision) as { i: number; o: number } | undefined;
  return p ? (u.input * p.i + u.output * p.o) / MICRO : null;
}

// Wires GrantStore usage into charge. Grants without a study are not charged; an unknown usage or an unpriced route is an unknown charge.
export function wireGrantUsage(db: DatabaseSync, grants: GrantStore): void {
  grants.onUsage = (g: Grant, u: Usage) => {
    if (!g.studyId) return;
    const kind: ChargeKind = g.purpose === "editor" ? "editor" : "solver";
    try {
      const scope = studyScope(db, g.studyId);
      if (scope === null) return;
      const usd = g.achl ? usdFor(db, scope, g.providerId, Number(g.achl.routeRevision), u) : null;
      charge(db, g.studyId, kind, usd);
    } catch {
      // GrantStore swallows hook errors, so a lost charge would be free spend: fall back to unknown, which blocks paid work.
      try {
        charge(db, g.studyId, kind, null);
      } catch {
        failures++;
      }
    }
  };
}
