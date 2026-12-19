import type { DatabaseSync } from "node:sqlite";
import type { Settings } from "../config.js";
import { listFixtures, SEED_SCOPE } from "./fixtures.js";
import type { OneShot } from "./oneshot.js";
import { cellKey, getCellIdentity, seedCellIdentity } from "./releases.js";
import { loadTemplates } from "./suggest.js";

// Ruling P-2: a sweep is recorded with origin `sweep`, not `eval`. Triggers count `sweep` runs (origin <> 'eval'), so the
// stable release is watched even when no user traffic exists. Study fixture rollouts stay `eval` and never trigger.
// Spec deviation: the design names the sweep origin `eval`; the ac-map records this.

/** The single qualified solver route, or null when there are none or several (no pinned solver). */
export function soleSolverProvider(db: DatabaseSync): string | null {
  const rows = db
    .prepare(
      "SELECT provider_id FROM achl_route r WHERE scope = ? AND qualification IN ('live-qualified', 'mocked', 'mocked_ok') AND route_revision = (SELECT MAX(route_revision) FROM achl_route WHERE scope = r.scope AND provider_id = r.provider_id)",
    )
    .all(SEED_SCOPE) as { provider_id: string }[];
  return rows.length === 1 ? rows[0]!.provider_id : null;
}

export interface SweepResult {
  runs: number;
  failed: number; // runs that threw (infrastructure), not checker failures
}

/** Runs each family's stable release on its approved dev fixtures, one at a time on the learning slot. */
export async function runSweep(
  deps: { db: DatabaseSync; settings: Settings; oneshot: Pick<OneShot, "runFixture"> },
  opts: { family?: string; limitPerFamily?: number; provider?: string } = {},
): Promise<SweepResult> {
  const { db, settings, oneshot } = deps;
  const provider = opts.provider ?? soleSolverProvider(db);
  if (!provider) throw new Error("solver_unpinned");
  const out: SweepResult = { runs: 0, failed: 0 };
  for (const template of loadTemplates(db)) {
    if (opts.family && template.family !== opts.family) continue;
    const cell = cellKey(seedCellIdentity(template, { image: settings.achlImage }));
    const stable = (db.prepare("SELECT stable_digest FROM achl_deployment WHERE scope = ? AND cell = ?").get(SEED_SCOPE, cell) as { stable_digest: string | null } | undefined)?.stable_digest;
    const ident = getCellIdentity(db, cell);
    if (!stable || !ident) continue;
    const fixtures = listFixtures(db, { family: template.family, split: "dev", status: "approved" }).slice(0, opts.limitPerFamily ?? Infinity);
    for (const f of fixtures) {
      try {
        await oneshot.runFixture({ fixtureId: f.id, packageDigest: stable, profile: { profileId: ident.profile, provider }, origin: "sweep" });
        out.runs += 1;
      } catch {
        out.failed += 1;
      }
    }
  }
  return out;
}
