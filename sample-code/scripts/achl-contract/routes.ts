import { judgeRoute, qualifyCell, type RouteFault, type RouteProbe } from "../../app/achl/routes-policy.js";
import type { Json, Registry, Staged } from "./stage.js";

// No live provider exists here: the probe returns fixed, valid counters and says so (`live: false`).
const StaticProbe: RouteProbe = {
  measure: () => ({ ttftMs: 120, p95Ms: 900, availableMemoryMb: 2048, tokenBreakdown: { input: 1000, output: 200, cached: 100, reasoning: 100 }, billedCostUsd: 0, live: false }),
};

export function routeCase(op: string, input: Json, reg: Registry): Staged {
  const profile = reg.profiles.find((p) => p.profileId === input.profileId) ?? { profileId: String(input.profileId) };
  return {
    done() {
      const r = op === "qualify_cell"
        ? qualifyCell(profile, input.workload, StaticProbe)
        : judgeRoute({ profile, fault: input.fault as RouteFault, billedCostUsd: input.billedCostUsd });
      return { ...r, solverVersion: profile.solverVersion ?? "unknown", editorVersion: reg.editorVersion, judgeVersion: reg.judgeVersion };
    },
  };
}
