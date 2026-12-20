// Boot-time seeding of AGENT_MODELS into the database. Idempotent; logs names only, never a key or URL.
import type { DatabaseSync } from "node:sqlite";
import type { Settings } from "./config.js";
import { applyRoute } from "./achl/admin.js";
import { setBudget } from "./achl/budget.js";
import { SEED_SCOPE } from "./achl/fixtures.js";
import { setRole } from "./achl/model-roles.js";
import type { ProviderStore } from "./store.js";

/** Providers always; routes, editor role and budget only when `achlDb` is given (ACHL on and its catalog seeded). Returns name -> providers.id. */
export function seedEnvModels(store: ProviderStore, achlDb: DatabaseSync | null, settings: Settings, log: (line: string) => void = console.log): Map<string, string> {
  const cfg = settings.envModels;
  const ids = new Map<string, string>();
  if (!cfg) return ids;
  for (const m of cfg.models) {
    const id = store.upsertEnvProvider({ name: m.name, baseUrl: m.baseUrl, model: m.model, apiKey: m.apiKey });
    ids.set(m.name, id);
    // Same code path as PUT /api/achl/admin/routes/:providerId, so revision bumps and cell seeding apply.
    if (achlDb) applyRoute(achlDb, settings, id, { qualified: true, localOnly: m.kind === "local", region: m.kind === "local" ? "local" : "remote", inputUsdPerMtok: m.priceInUsdPerMtok, outputUsdPerMtok: m.priceOutUsdPerMtok });
    log(`env model ${m.name} (${m.kind}) seeded`);
  }
  if (achlDb) {
    if (cfg.editorModel) setRole(achlDb, "editor", ids.get(cfg.editorModel)!);
    if (cfg.budgetUsd !== null) setBudget(achlDb, SEED_SCOPE, cfg.budgetUsd);
  }
  for (const name of store.envManagedNames()) if (!ids.has(name)) log(`provider ${name} was seeded from env earlier and is no longer env-managed; it stays in the database`);
  return ids;
}
