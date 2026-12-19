import type { DatabaseSync } from "node:sqlite";
import { ApiError } from "../store.js";

export type ModelRole = "editor" | "selector";

// ponytail: single default scope; pass scope when multi-tenant roles are needed.
export function setRole(db: DatabaseSync, role: ModelRole, providerId: string, scope = "default"): void {
  if (!db.prepare("SELECT 1 FROM providers WHERE id = ?").get(providerId)) throw new ApiError(404, "provider_not_found");
  db.prepare("INSERT INTO achl_model_role(scope, role, provider_id) VALUES (?, ?, ?) ON CONFLICT(scope, role) DO UPDATE SET provider_id = excluded.provider_id").run(scope, role, providerId);
}

export function roleProvider(db: DatabaseSync, role: ModelRole, scope = "default"): string | null {
  const row = db.prepare("SELECT provider_id FROM achl_model_role WHERE scope = ? AND role = ?").get(scope, role) as { provider_id: string } | undefined;
  return row?.provider_id ?? null;
}
