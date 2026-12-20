import type { DatabaseSync } from "node:sqlite";
import type { Settings } from "../config.js";
import { listFixtures, SEED_SCOPE } from "./fixtures.js";
import type { OneShot } from "./oneshot.js";
import { cellKey, getCellIdentity, qualifiedRoutes, seedCellIdentity } from "./releases.js";
import { loadTemplates } from "./suggest.js";

// Ruling P-2: a sweep is recorded with origin `sweep`, not `eval`. Triggers count `sweep` runs (origin <> 'eval'), so the
// stable release is watched even when no user traffic exists. Study fixture rollouts stay `eval` and never trigger.
// Spec deviation: the design names the sweep origin `eval`; the ac-map records this.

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
  const routes = qualifiedRoutes(db).filter((r) => !opts.provider || r.providerId === opts.provider);
  if (routes.length === 0) throw new Error("no_qualified_route"); // nothing is seeded for learning without one
  const out: SweepResult = { runs: 0, failed: 0 };
  for (const route of routes) for (const template of loadTemplates(db)) {
    if (opts.family && template.family !== opts.family) continue;
    const cell = cellKey(seedCellIdentity(template, { image: settings.achlImage, profile: route.profile }));
    const stable = (db.prepare("SELECT stable_digest FROM achl_deployment WHERE scope = ? AND cell = ?").get(SEED_SCOPE, cell) as { stable_digest: string | null } | undefined)?.stable_digest;
    const ident = getCellIdentity(db, cell);
    if (!stable || !ident) continue;
    const fixtures = listFixtures(db, { family: template.family, split: "dev", status: "approved" }).slice(0, opts.limitPerFamily ?? Infinity);
    for (const f of fixtures) {
      try {
        await oneshot.runFixture({ fixtureId: f.id, packageDigest: stable, profile: { profileId: ident.profile, provider: route.providerId }, origin: "sweep" });
        out.runs += 1;
      } catch {
        out.failed += 1;
      }
    }
  }
  return out;
}
