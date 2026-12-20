// Boot-time seeding of AGENT_MODELS into the database. Logs names only, never a key or URL.
// Rule: env seeds a value when the DB has none or when the env value changed since the last seed (a non-secret hash in achl_meta),
// so a restart never undoes an admin's un-qualification, budget cut or role change made in the UI. Audit actor: "env-seed".
import { createHash } from "node:crypto";
import type { DatabaseSync } from "node:sqlite";
import type { Settings } from "./config.js";
import { applyRoute } from "./achl/admin.js";
import { setBudget } from "./achl/budget.js";
import { tx } from "./achl/db.js";
import { SEED_SCOPE } from "./achl/fixtures.js";
import { setRole, roleProvider } from "./achl/model-roles.js";
import { audit } from "./achl/releases.js";
import type { ProviderStore } from "./store.js";

const ACTOR = "env-seed";
const hash = (...parts: (string | number | null)[]): string => createHash("sha256").update(JSON.stringify(parts)).digest("hex").slice(0, 16);

/** Returns true (and records the hash) when `key` is new or its value changed since the last seed. */
function changed(db: DatabaseSync, key: string, value: string): boolean {
  const cur = db.prepare("SELECT value FROM achl_meta WHERE key = ?").get(key) as { value: string } | undefined;
  return cur?.value !== value;
}
const remember = (db: DatabaseSync, key: string, value: string): void => void db.prepare("INSERT OR REPLACE INTO achl_meta(key, value) VALUES (?, ?)").run(key, value);

/** Providers always; routes, editor role and budget only when `achlDb` is given (ACHL on and its catalog seeded). Returns name -> providers.id. */
export function seedEnvModels(store: ProviderStore, achlDb: DatabaseSync | null, settings: Settings, log: (line: string) => void = console.log): Map<string, string> {
  const cfg = settings.envModels;
  const ids = new Map<string, string>();
  if (!cfg) return ids;
  for (const m of cfg.models) {
    const id = store.upsertEnvProvider({ name: m.name, baseUrl: m.baseUrl, model: m.model, apiKey: m.apiKey });
    ids.set(m.name, id);
    if (achlDb) {
      const key = `env-seed:route:${m.name}`;
      const h = hash(id, m.model, m.kind, m.priceInUsdPerMtok, m.priceOutUsdPerMtok, m.contextWindow, m.maxOutputTokens);
      const hasRoute = achlDb.prepare("SELECT 1 FROM achl_route WHERE scope = ? AND provider_id = ?").get(SEED_SCOPE, id) !== undefined;
      // Same code path as PUT /api/achl/admin/routes/:providerId, so revision bumps and cell seeding apply.
      if (!hasRoute || changed(achlDb, key, h)) {
        applyRoute(achlDb, settings, id, { qualified: true, localOnly: m.kind === "local", region: m.kind === "local" ? "local" : "remote", inputUsdPerMtok: m.priceInUsdPerMtok, outputUsdPerMtok: m.priceOutUsdPerMtok, contextWindow: m.contextWindow, maxOutputTokens: m.maxOutputTokens }, ACTOR);
        remember(achlDb, key, h);
      }
    }
    log(`env model ${m.name} (${m.kind}) seeded`);
  }
  if (achlDb) {
    const db = achlDb;
    if (cfg.editorModel) {
      const id = ids.get(cfg.editorModel)!;
      const h = hash(id);
      if (!roleProvider(db, "editor") || changed(db, "env-seed:editor", h)) {
        tx(db, () => {
          setRole(db, "editor", id);
          audit(db, { actor: ACTOR, reasons: ["ROLE_SET"] });
          remember(db, "env-seed:editor", h);
        });
      }
    }
    if (cfg.budgetUsd !== null) {
      const h = hash(cfg.budgetUsd);
      const has = db.prepare("SELECT 1 FROM achl_budget WHERE scope = ? AND kind = 'study'").get(SEED_SCOPE) !== undefined;
      if (!has || changed(db, "env-seed:budget", h)) {
        tx(db, () => {
          setBudget(db, SEED_SCOPE, cfg.budgetUsd!);
          audit(db, { actor: ACTOR, reasons: ["BUDGET_SET"] });
          remember(db, "env-seed:budget", h);
        });
      }
    }
  }
  for (const name of store.envManagedNames()) if (!ids.has(name)) log(`provider ${name} was seeded from env earlier and is no longer env-managed; it stays in the database but its endpoint is no longer allowlisted unless listed in AGENT_PROVIDER_ALLOWLIST / AGENT_TRUSTED_LOCAL_URLS`);
  return ids;
}
